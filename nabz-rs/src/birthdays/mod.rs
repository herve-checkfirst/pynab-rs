//! Birthdays (replaces the Python daemon nabbirthdayd).
//!
//! On each birthday, at the times of its settings card, the rabbit says the
//! wish (a voice prepared in advance: `messages::prepare`) and sings. The card
//! (nabweb-rs): a change, or "Sing now!", sends SIGUSR1 to nabz
//! (systemctl kill).
//!
//! Since 1.17, the anniversary of the wedding (in the warren, or on
//! Mastodon) is sung as one more birthday, with the melody of the wedding
//! and its ceremony instead of the song ([`wishes::anniversary`]).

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
/// The melody of the wedding (that of the warren and of Mastodon), played
/// before the wish of an anniversary of the wedding.
const WEDDING_SONG: &str = "nabmastodond/proposal_accepted.mp3";

/// The birthdays and their wishes. The columns `voice_*` of the table are
/// those of 1.7, which prepared the wishes here: kept for a return to it,
/// no longer read nor written. The default wish is in the language of the
/// rabbit (French if its locale is unknown, as pynab).
pub(crate) async fn read_wishes(db: &Client) -> Result<Vec<Wish>> {
    let locale = crate::db::locale(db).await?;
    let default_wish = nabvoices::default_wish(&locale);
    let rows = db
        .query(
            "SELECT month, day, name, wish FROM nabbirthdayd_birthday",
            &[],
        )
        .await?;
    let mut wishes = rows
        .iter()
        .map(|row| {
            Ok(Wish {
                month: i8::try_from(row.try_get::<_, i32>(0)?).unwrap_or(0),
                day: i8::try_from(row.try_get::<_, i32>(1)?).unwrap_or(0),
                name: row.try_get(2)?,
                wish: row.try_get(3)?,
                default_wish,
                wedding: None,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    wishes.extend(anniversaries(db, nabvoices::is_french(&locale)).await?);
    Ok(wishes)
}

/// The anniversary of the wedding of this rabbit (1.17), for the next
/// one from today: one spouse only, in the warren or else on Mastodon
/// ([`nabpresence::warren::SQL_WEDDING`]); its day in the zone of this
/// rabbit.
async fn anniversaries(db: &Client, french: bool) -> Result<Option<Wish>> {
    let Some(row) = db.query_opt(nabpresence::warren::SQL_WEDDING, &[]).await? else {
        return Ok(None);
    };
    let zone = crate::services::rabbit_zone();
    let today = Timestamp::now().to_zoned(zone.clone()).date();
    let (me, spouse): (String, String) = (row.try_get(0)?, row.try_get(1)?);
    let at: i64 = row.try_get(2)?;
    let Ok(at) = Timestamp::from_millisecond(at) else {
        return Ok(None);
    };
    let wedding = at.to_zoned(zone).date();
    Ok(wishes::anniversary(&me, &spouse, wedding, today, french))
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
                wedding: wish.wedding,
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
    // The wishes of the weddings apart (their marker): a birthday of the
    // same name as the couple is still sung as a birthday.
    let (anniversaries, born): (Vec<Wish>, Vec<Wish>) = wishes
        .iter()
        .cloned()
        .partition(|wish| wish.wedding.is_some());
    let named = |of: &[Wish], name: &String| of.iter().any(|wish| &wish.name == name);
    let weddings: Vec<String> = names
        .iter()
        .filter(|name| named(&anniversaries, name))
        .cloned()
        .collect();
    // « Sing now! » without a birthday says « test »: a birthday too.
    let birthdays: Vec<String> = names
        .iter()
        .filter(|name| named(&born, name) || !named(&anniversaries, name))
        .cloned()
        .collect();
    let folder = data_path(nabvoices::VOICES_DIR);
    let mut sequence = Vec::new();
    if !birthdays.is_empty() {
        let mut audio = wishes::wish_sounds(&birthdays, &born, date, &folder);
        audio.push(BIRTHDAY_SONG.to_owned());
        tracing::info!(?birthdays, "happy birthday");
        sequence.push(json!({ "audio": audio, "choreography": CHOREOGRAPHY }));
    }
    if !weddings.is_empty() {
        let mut audio = vec![WEDDING_SONG.to_owned()];
        audio.extend(wishes::wish_sounds(
            &weddings,
            &anniversaries,
            date,
            &folder,
        ));
        // No names in the journal: those of the warren are private.
        tracing::info!("happy wedding anniversary");
        sequence.push(json!({
            "audio": audio,
            "choreography": crate::warren::rabbit::ceremony().data_uri()?,
        }));
    }
    let mut packet = json!({
        "type": "command",
        "sequence": sequence,
        "expiration": crate::services::rfc3339(expiration),
    });
    if !birthdays.is_empty() {
        // The choreography chosen for the birthdays: on the song (the first
        // of the sequence), not on the ceremony.
        Library::default().apply(Usage::Birthday, &mut packet).await;
    }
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

    /// The anniversary of the wedding (1.17): none for a Mastodon couple
    /// of before 1.17 (no date kept), then that of the date kept; the
    /// warren first (one spouse only), named in the warren.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn anniversary_of_the_wedding_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_birthdays_wedding").await?;
        db.batch_execute(
            "UPDATE nabwarrend_config SET name = 'Pompon'; \
             UPDATE nabmastodond_config SET spouse_pairing_state = 'married', \
             spouse_handle = 'eve@example.org', spouse_pairing_date = now() - interval '1 day'",
        )
        .await?;
        assert_eq!(anniversaries(&db, true).await?, None);
        db.execute(
            "UPDATE nabwarrend_config SET mastodon_wed_at = 1800000000000",
            &[],
        )
        .await?;
        let wish = anniversaries(&db, true).await?;
        assert_eq!(
            wish.as_ref().map(|wish| wish.name.as_str()),
            Some("Pompon et eve")
        );
        let key = "a".repeat(64);
        db.execute(
            "INSERT INTO nabwarrend_member (public_key, name, present, changed_at, role) \
             VALUES ($1, 'Caramel', true, 0, 'spouse')",
            &[&key],
        )
        .await?;
        db.execute("UPDATE nabwarrend_config SET wed_at = 1700000000000", &[])
            .await?;
        let wish = anniversaries(&db, false).await?;
        assert_eq!(
            wish.as_ref().map(|wish| (wish.name.as_str(), wish.wedding)),
            Some(("Pompon and Caramel", Some(2023)))
        );
        Ok(())
    }
}
