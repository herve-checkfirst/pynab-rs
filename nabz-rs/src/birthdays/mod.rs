//! Birthdays (replaces the Python daemon nabbirthdayd).
//!
//! On each birthday, at the times of its settings card, the rabbit says the
//! wish (a voice prepared in advance: `messages::prepare`) and sings. The card
//! (nabweb-rs): a change, or "Sing now!", sends SIGUSR1 to nabz
//! (systemctl kill).

pub mod schedule;
pub mod wishes;

use std::sync::Arc;

use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::choreographies::{Library, Usage};
use crate::nabd::Nabd;
use crate::services::{clock, data_path, wait_or_reload};
use schedule::Birthday;
use wishes::Wish;

/// Song shipped with nabsurprised (nabd looks into every service's sounds).
const BIRTHDAY_SONG: &str = "nabsurprised/birthday/*.mp3";
const CHOREOGRAPHY: &str = "urn:x-chor:streaming";

/// The birthdays and their wishes. The columns `voice_*` of the table are
/// those of 1.7, which prepared the wishes here: kept for a return to it,
/// no longer read nor written. The default wish is in the language of the
/// rabbit (French if its locale is unknown, as pynab).
pub(crate) async fn read_wishes(db: &Client) -> Result<Vec<Wish>> {
    let locale: String = db
        .query_opt("SELECT locale::text FROM nabd_config WHERE id = 1", &[])
        .await?
        .map(|row| row.try_get(0))
        .transpose()?
        .unwrap_or_else(|| "fr_FR".to_owned());
    let default_wish = nabvoices::default_wish(&locale);
    let rows = db
        .query(
            "SELECT month, day, name, wish FROM nabbirthdayd_birthday",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Wish {
                month: i8::try_from(row.try_get::<_, i32>(0)?).unwrap_or(0),
                day: i8::try_from(row.try_get::<_, i32>(1)?).unwrap_or(0),
                name: row.try_get(2)?,
                wish: row.try_get(3)?,
                default_wish,
            })
        })
        .collect()
}

fn instant(moment: Timestamp) -> i64 {
    moment.as_second()
}

fn moment(instant: i64) -> Timestamp {
    Timestamp::from_second(instant).unwrap_or_default()
}

/// Exact value of `next_performance` once `decision` is saved: unchanged
/// when it is the saved performance (Django writes microseconds: "Sing
/// now!"), whole seconds when nabz wrote it. Clearing the row after the
/// performance must compare with this exact value.
fn stored_when(
    saved_when: Option<Timestamp>,
    saved: &Option<(i64, Vec<String>)>,
    decision: &Option<(i64, Vec<String>)>,
) -> Option<Timestamp> {
    if decision == saved {
        saved_when
    } else {
        decision.as_ref().map(|(when, _)| moment(*when))
    }
}

/// Sings at the scheduled times.
pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>, mut reload: watch::Receiver<()>) -> Result<()> {
    // The times are read on the clock: wait until it is right. Without a
    // battery, the Pi boots hours or days off; a time computed then would
    // be sung at the wrong hour, twice, or never once the clock is set.
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    // The last performance sung: never again, even with the clock set back.
    let mut played = None;
    loop {
        let row = db
            .query_opt(
                "SELECT times, next_performance, next_names FROM nabbirthdayd_config WHERE id = 1",
                &[],
            )
            .await?;
        let (times, saved_when, saved_names): (String, Option<Timestamp>, Option<Value>) = match row
        {
            Some(row) => (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
            None => ("09:00".to_owned(), None, None),
        };
        let names: Vec<String> = saved_names
            .and_then(|names| serde_json::from_value(names).ok())
            .unwrap_or_default();
        let saved = saved_when.map(|when| (instant(when), names));
        let wishes = read_wishes(&db).await?;
        let birthdays: Vec<Birthday> = wishes
            .iter()
            .map(|wish| Birthday {
                month: wish.month,
                day: wish.day,
                name: wish.name.clone(),
            })
            .collect();
        let zone = crate::services::rabbit_zone();
        let now = Timestamp::now().as_second();
        let decision = schedule::due_or_next(
            saved.clone(),
            &birthdays,
            &schedule::parse_times(&times),
            now,
            played,
            &zone,
        );
        let stored = stored_when(saved_when, &saved, &decision);
        if decision != saved {
            let names = decision.as_ref().map(|(_, names)| json!(names));
            db.execute(
                "UPDATE nabbirthdayd_config SET next_performance = $1, next_names = $2 WHERE id = 1",
                &[&stored, &names],
            )
            .await?;
        }
        match decision {
            None => wait_or_reload(&mut reload, None).await?,
            Some((when, _)) if when > now => {
                // By the wall clock: a jump of it moves the time with it.
                tokio::select! {
                    () = clock::sleep_until_wall(moment(when), Timestamp::now) => {}
                    changed = reload.changed() => changed?,
                }
            }
            Some((when, names)) => {
                perform(&nabd, when, &names, &wishes, &zone).await?;
                played = Some(when);
                // Played: forget it, unless "Sing now!" saved another one meanwhile.
                db.execute(
                    "UPDATE nabbirthdayd_config SET next_performance = NULL, next_names = NULL \
                     WHERE id = 1 AND next_performance = $1",
                    &[&stored],
                )
                .await?;
            }
        }
    }
}

/// Says the wishes and sings. If the rabbit is asleep, it sings when it
/// wakes up, until the end of the day of the scheduled time.
async fn perform(
    nabd: &Nabd,
    when: i64,
    names: &[String],
    wishes: &[Wish],
    zone: &TimeZone,
) -> Result<()> {
    let date = schedule::local_date(when, zone).unwrap_or_default();
    let end_of_day =
        schedule::local_instant(date, jiff::civil::Time::constant(23, 59, 59, 0), zone)
            .unwrap_or(when);
    let expiration = moment(end_of_day.max(when + 60));
    let mut audio = wishes::wish_sounds(names, wishes, date, &data_path(nabvoices::VOICES_DIR));
    audio.push(BIRTHDAY_SONG.to_owned());
    tracing::info!(?names, "happy birthday");
    let mut packet = json!({
        "type": "command",
        "sequence": [{ "audio": audio, "choreography": CHOREOGRAPHY }],
        "expiration": crate::services::rfc3339(expiration),
    });
    Library::default().apply(Usage::Birthday, &mut packet).await;
    nabd.send(&packet).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moment_conserve_les_microsecondes() {
        // "Sing now!": Django saves the current time, with microseconds.
        let saved_when = Timestamp::new(1_800_000_000, 123_456_000).ok();
        let saved = saved_when.map(|when| (instant(when), vec!["Léa".to_owned()]));
        // Due: the decision is the saved performance, kept as stored.
        assert_eq!(stored_when(saved_when, &saved, &saved.clone()), saved_when);
        // Another decision is written by nabz, in whole seconds.
        let next = Some((1_800_003_600, vec!["Léa".to_owned()]));
        assert_eq!(
            stored_when(saved_when, &saved, &next),
            Timestamp::from_second(1_800_003_600).ok()
        );
        // Same instant, other names: rewritten too.
        let more = Some((1_800_000_000, vec!["Léa".to_owned(), "Tom".to_owned()]));
        assert_eq!(
            stored_when(saved_when, &saved, &more),
            Timestamp::from_second(1_800_000_000).ok()
        );
        assert_eq!(stored_when(saved_when, &saved, &None), None);
    }
}
