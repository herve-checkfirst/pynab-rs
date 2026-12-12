//! Birthdays (replaces the Python daemon nabbirthdayd).
//!
//! On each birthday, at the times of its settings card, the rabbit says the
//! wish (prepared in advance by the message server) and sings. The card
//! (nabweb-rs): a change, or "Sing now!", sends SIGUSR1 to nabz
//! (systemctl kill).

pub mod schedule;
pub mod wishes;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::choreographies::{Library, Usage};
use crate::nabd::Nabd;
use crate::services::{clock, data_path, wait_or_reload};
use crate::voice::{self, Synthesis, VoiceError};
use schedule::Birthday;
use wishes::{Action, Wish};

/// Song shipped with nabsurprised (nabd looks into every service's sounds).
const BIRTHDAY_SONG: &str = "nabsurprised/birthday/*.mp3";
const CHOREOGRAPHY: &str = "urn:x-chor:streaming";
/// Delay before checking a requested synthesis again, and before retrying
/// after a server error (unreachable, too many requests).
const CHECK_DELAY: Duration = Duration::from_secs(30);
const RETRY_DELAY: Duration = Duration::from_secs(600);

async fn read_wishes(db: &Client) -> Result<Vec<Wish>> {
    let rows = db
        .query(
            "SELECT id, month, day, name, wish, voice_request, voice_request_text, voice_failed_at \
             FROM nabbirthdayd_birthday",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Wish {
                id: row.try_get(0)?,
                month: i8::try_from(row.try_get::<_, i32>(1)?).unwrap_or(0),
                day: i8::try_from(row.try_get::<_, i32>(2)?).unwrap_or(0),
                name: row.try_get(3)?,
                wish: row.try_get(4)?,
                request: row.try_get(5)?,
                request_text: row.try_get(6)?,
                failed_at: row.try_get(7)?,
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

pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>, reload: watch::Receiver<()>) -> Result<()> {
    tokio::try_join!(
        performances(Arc::clone(&db), nabd, reload.clone()),
        prepare_wishes(db, reload),
    )?;
    Ok(())
}

/// Sings at the scheduled times.
async fn performances(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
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
    let mut audio = wishes::wish_sounds(names, wishes, date, &data_path(wishes::VOICES_DIR));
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

/// Prepares the wishes in the background (requests, follows, downloads).
async fn prepare_wishes(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    let http = voice::http_client()?;
    loop {
        let delay = match prepare(&db, &http).await {
            Ok(delay) => delay,
            Err(error) => {
                tracing::error!(%error, "preparing the wishes");
                Some(RETRY_DELAY)
            }
        };
        wait_or_reload(&mut reload, delay).await?;
    }
}

/// One round; returns the delay before the next one (None: nothing to do
/// until the birthdays change).
async fn prepare(db: &Client, http: &reqwest::Client) -> Result<Option<Duration>> {
    let wishes = read_wishes(db).await?;
    let texts: Vec<String> = wishes.iter().map(Wish::text).collect();
    tokio::task::spawn_blocking(move || {
        wishes::remove_unused_files(&data_path(wishes::VOICES_DIR), &texts)
    })
    .await?;
    let enrolment = crate::db::enrolment(db).await;
    if !enrolment.enrolled() {
        return Ok(Some(RETRY_DELAY)); // the rabbit may be enrolled meanwhile
    }
    let folder = &data_path(wishes::VOICES_DIR);
    let now = Timestamp::now();
    let mut delays = Vec::new();
    for mut wish in wishes {
        let text = wish.text();
        let path = wishes::voice_path(folder, &text);
        let action = wishes::next_action(&wish, &text, path.exists(), now);
        let mut error = None;
        let result: Result<(), VoiceError> = async {
            match action {
                Action::Ready => {}
                Action::Failed => {
                    let retry_at = wish.failed_at.unwrap_or(now) + wishes::retry_failed();
                    delays.push(
                        Duration::try_from(retry_at.duration_since(now)).unwrap_or(CHECK_DELAY),
                    );
                }
                Action::Request => {
                    let id = voice::announce(http, &enrolment, &text).await?;
                    wish.request = i32::try_from(id).ok();
                    wish.request_text.clone_from(&text);
                    wish.failed_at = None;
                    error = Some(String::new());
                    delays.push(CHECK_DELAY);
                }
                Action::Check(id) => {
                    match voice::announcement_state(http, &enrolment, i64::from(id)).await? {
                        (Synthesis::Ready, _) => {
                            tokio::fs::create_dir_all(folder).await.map_err(|_| {
                                VoiceError::Unreachable("cannot write the audio file")
                            })?;
                            voice::download_audio(
                                http,
                                &enrolment,
                                "annonces",
                                i64::from(id),
                                &path,
                            )
                            .await?;
                            wish.request = None;
                            error = Some(String::new());
                        }
                        (Synthesis::Failed, reason) => {
                            wish.request = None;
                            wish.failed_at = Some(now);
                            error = Some(reason);
                        }
                        (Synthesis::Waiting, _) => delays.push(CHECK_DELAY),
                    }
                }
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => {}
            Err(VoiceError::Refused { status: 404, .. }) => {
                // The server forgot the request (purged): ask again.
                wish.request = None;
                wish.request_text.clear();
                delays.push(CHECK_DELAY);
            }
            Err(other) => {
                error = Some(other.to_string());
                delays.push(RETRY_DELAY);
            }
        }
        if matches!(action, Action::Ready | Action::Failed) && error.is_none() {
            continue;
        }
        // Only these fields: the card may change the birthday at any time
        // (and nothing happens if it was deleted meanwhile).
        let error: Option<String> = error.map(|text| text.chars().take(300).collect());
        db.execute(
            "UPDATE nabbirthdayd_birthday SET voice_request = $1, voice_request_text = $2, \
             voice_error = COALESCE($3, voice_error), voice_failed_at = $4 WHERE id = $5",
            &[
                &wish.request,
                &wish.request_text,
                &error,
                &wish.failed_at,
                &wish.id,
            ],
        )
        .await?;
    }
    Ok(delays.into_iter().min())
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
