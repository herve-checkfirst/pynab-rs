//! Scheduled messages (service "scheduled messages", new in 1.8): a text
//! this rabbit says at a time chosen in advance, in the card Messages of
//! nabweb-rs or by Telegram and Nostr (`/programmer`). Its voice is
//! prepared before by the service "voices prepared" (`messages::prepare`):
//! at the time, nothing is asked of the network.
//!
//! The rows of `nabmessagesd_scheduled` are read at each round, and
//! [`decide`] tells what to do with them:
//!
//! - due today and not said: marked `said`, then said at once, in the
//!   order of their times (a clock set forward says them all): never said
//!   again, even with the clock set back or nabz restarted between the
//!   two (at worst not said). Voice ready: said as a message;
//!   not ready: a chime and the ears and lights, so that the rabbit still
//!   shows something. Asleep or busy, the rabbit plays it when it is free,
//!   until the end of that day;
//! - of a day gone by: deleted, said or not (a rabbit off all that day says
//!   nothing late). A said one stays until then, for nabd to play it at
//!   wake-up; deleted, its voice goes at the next cleaning of the voices;
//! - otherwise: a sleep until the next time, by the wall clock, or until
//!   the settings change (nabweb-rs sends SIGUSR1).
//!
//! Nothing before the clock is synchronized: without a battery, the Pi
//! boots hours or days off, and would say or delete the wrong rows.
//!
//! The commands of the messaging services use [`add`], [`pending_of`],
//! [`unschedule`], [`warnings_due`] and [`warned`].

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nabvoices::{MAX_SCHEDULED, Refusal, Tone};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::{Client, Row};

use crate::nabd::Nabd;
use crate::presence::greeting::ears_and_lights;
use crate::services::{clock, data_path, rfc3339, wait_or_reload};

/// Played when the voice of a message is not ready at its time: the chime
/// of the clock, with the ears and lights of the welcome.
const CHIME: &str = "nabclockd/signature.mp3";

/// A row of `nabmessagesd_scheduled`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scheduled {
    pub id: i32,
    pub text: String,
    pub tone: Tone,
    pub at: Timestamp,
    pub said: bool,
}

/// What to do with the scheduled messages, now ([`decide`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Decision<'a> {
    /// The rows of a day gone by: to delete.
    Drop(Vec<i32>),
    /// The rows due and not said yet: to say, in this order.
    Say(Vec<&'a Scheduled>),
    /// Nothing to do until then (a time to say, a day to end).
    Sleep(Timestamp),
    /// No row.
    Idle,
}

/// The first instant of the day after the one of `at` in `zone`: a message
/// said that day expires just before it, and is deleted from it.
fn next_day(at: Timestamp, zone: &TimeZone) -> Timestamp {
    at.to_zoned(zone.clone())
        .tomorrow()
        .and_then(|tomorrow| tomorrow.start_of_day())
        .map_or(Timestamp::MAX, |start| start.timestamp())
}

/// Until when nabd may play the message of `at`: the last second of its
/// day (23:59:59 in `zone`), as the birthdays.
pub fn expiration(at: Timestamp, zone: &TimeZone) -> Timestamp {
    next_day(at, zone) - SignedDuration::from_secs(1)
}

/// What to do with `rows`, `now` (pure): first delete those of a day gone
/// by, then say those due, then sleep until the first time to come (the
/// end of the day of one said, to delete it).
pub fn decide<'a>(rows: &'a [Scheduled], now: Timestamp, zone: &TimeZone) -> Decision<'a> {
    let gone: Vec<i32> = rows
        .iter()
        .filter(|row| next_day(row.at, zone) <= now)
        .map(|row| row.id)
        .collect();
    if !gone.is_empty() {
        return Decision::Drop(gone);
    }
    let mut due: Vec<&Scheduled> = rows
        .iter()
        .filter(|row| !row.said && row.at <= now)
        .collect();
    if !due.is_empty() {
        due.sort_by_key(|row| (row.at, row.id));
        return Decision::Say(due);
    }
    rows.iter()
        .map(|row| {
            if row.said {
                next_day(row.at, zone)
            } else {
                row.at
            }
        })
        .min()
        .map_or(Decision::Idle, Decision::Sleep)
}

/// The packet played instead of a voice not ready: the chime and the ears
/// and lights, until `expiration`.
fn chime_packet(expiration: Timestamp) -> Result<Value> {
    let mut packet =
        crate::choreographies::command(&ears_and_lights().data_uri()?, &rfc3339(expiration));
    packet["sequence"][0]["audio"] = json!([CHIME]);
    Ok(packet)
}

fn from_row(row: &Row) -> Result<Scheduled> {
    Ok(Scheduled {
        id: row.try_get(0)?,
        text: row.try_get(1)?,
        // The column is checked: never another name.
        tone: Tone::from_name(row.try_get::<_, &str>(2)?).unwrap_or_default(),
        at: row.try_get(3)?,
        said: row.try_get(4)?,
    })
}

const COLUMNS: &str = "id, text::text, tone::text, at, said";

/// Every row, said or not (`messages::prepare` keeps the voice of a said
/// one until its row goes, the next day).
pub(crate) async fn read(db: &Client) -> Result<Vec<Scheduled>> {
    db.query(
        &format!("SELECT {COLUMNS} FROM nabmessagesd_scheduled"),
        &[],
    )
    .await?
    .iter()
    .map(from_row)
    .collect()
}

/// Says the scheduled messages at their times.
pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>, reload: watch::Receiver<()>) -> Result<()> {
    serve(
        &db,
        &nabd,
        reload,
        clock::synchronized_since_boot,
        &data_path(nabvoices::VOICES_DIR),
    )
    .await
}

/// [`run`], once `synchronized`, the voices in `folder`.
async fn serve(
    db: &Client,
    nabd: &Nabd,
    mut reload: watch::Receiver<()>,
    synchronized: impl Fn() -> bool,
    folder: &Path,
) -> Result<()> {
    while !clock::wait_synchronized(&mut reload, &synchronized).await? {}
    loop {
        let rows = read(db).await?;
        let zone = crate::services::rabbit_zone();
        match decide(&rows, Timestamp::now(), &zone) {
            Decision::Drop(ids) => {
                db.execute(
                    "DELETE FROM nabmessagesd_scheduled WHERE id = ANY($1)",
                    &[&ids],
                )
                .await?;
            }
            Decision::Say(due) => {
                for row in due {
                    // Claimed first, then said: a restart between the two
                    // loses it at worst, never says it twice.
                    let claimed = db
                        .execute(
                            "UPDATE nabmessagesd_scheduled SET said = true \
                             WHERE id = $1 AND NOT said",
                            &[&row.id],
                        )
                        .await?;
                    if claimed == 1 {
                        say(nabd, row, folder, &zone).await?;
                    }
                }
            }
            Decision::Sleep(until) => {
                // By the wall clock: a jump of it moves the time with it.
                tokio::select! {
                    () = clock::sleep_until_wall(until, Timestamp::now) => {}
                    changed = reload.changed() => changed?,
                }
            }
            Decision::Idle => wait_or_reload(&mut reload, None).await?,
        }
    }
}

/// Has nabd say `row`: its voice if ready, the chime otherwise. Nothing of
/// the text in the logs.
async fn say(nabd: &Nabd, row: &Scheduled, folder: &Path, zone: &TimeZone) -> Result<()> {
    let expiration = expiration(row.at, zone);
    if nabvoices::path(folder, &row.text, row.tone).exists() {
        tracing::info!(id = row.id, "scheduled message said");
        let resource = nabvoices::resource(&row.text, row.tone);
        crate::messages::play(nabd, &resource, expiration).await
    } else {
        tracing::info!(
            id = row.id,
            "scheduled message: voice not ready, chime only"
        );
        nabd.send(&chime_packet(expiration)?).await
    }
}

/// Schedules `text` in `tone` at `at` for `asked_by` (`telegram:<chat>`,
/// `nostr:<public key>`; `web` is the card's), `now`; its id, or why not.
/// The limits ([`MAX_SCHEDULED`], [`nabvoices::own_limit`]) are counted
/// under the lock of the table, as nabweb-rs does: never one more, even
/// with nabweb-rs and two messaging services at the same instant. `db`:
/// a connection of its own (the transaction would take in the requests
/// of the other services on a shared one).
pub async fn add(
    db: &mut Client,
    text: &str,
    tone: Tone,
    at: Timestamp,
    asked_by: &str,
    now: Timestamp,
) -> Result<Result<i32, Refusal>> {
    let text = match nabvoices::schedulable(text, at, now) {
        Ok(text) => text,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if !crate::db::enrolment(db).await.enrolled() {
        return Ok(Err(Refusal::NoVoiceServer));
    }
    let limits = (
        i64::try_from(MAX_SCHEDULED)?,
        i64::try_from(nabvoices::own_limit(asked_by))?,
    );
    let transaction = db.transaction().await?;
    transaction.batch_execute(nabvoices::SCHEDULE_LOCK).await?;
    let row = transaction
        .query_one(
            nabvoices::SCHEDULE,
            &[&text, &tone.as_str(), &at, &asked_by, &limits.0, &limits.1],
        )
        .await?;
    transaction.commit().await?;
    Ok(nabvoices::scheduled(row.try_get(0)?, row.try_get(1)?))
}

/// The messages `asked_by` scheduled, not said yet, the soonest first.
pub async fn pending_of(db: &Client, asked_by: &str) -> Result<Vec<Scheduled>> {
    db.query(
        &format!(
            "SELECT {COLUMNS} FROM nabmessagesd_scheduled \
             WHERE asked_by = $1 AND NOT said ORDER BY at, id"
        ),
        &[&asked_by],
    )
    .await?
    .iter()
    .map(from_row)
    .collect()
}

/// Cancels the message `id` of `asked_by`, if not said yet: whether it was.
pub async fn unschedule(db: &Client, id: i32, asked_by: &str) -> Result<bool> {
    let deleted = db
        .execute(
            "DELETE FROM nabmessagesd_scheduled WHERE id = $1 AND asked_by = $2 AND NOT said",
            &[&id, &asked_by],
        )
        .await?;
    Ok(deleted == 1)
}

/// A message whose voice is not ready the day before, and who asked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub asked_by: String,
    pub message: Scheduled,
}

/// The messages scheduled by someone whose `asked_by` starts with `prefix`
/// (`telegram:`, `nostr:`) to warn `now` that their voice is not ready (in
/// `folder`): from [`nabvoices::warning_from`] until their time, not
/// [`warned`] yet. The caller marks each one [`warned`] once sent (or once
/// its person is known to be removed): a warning that could not be sent is
/// tried again at the next look. One messaging service a prefix: nobody
/// else sends these. An error of the database is logged, never returned:
/// this look of each minute does not stop the service that makes it.
pub async fn warnings_due(
    db: &Client,
    prefix: &str,
    now: Timestamp,
    folder: &Path,
) -> Vec<Warning> {
    let due = async {
        let rows = db
            .query(
                &format!(
                    "SELECT {COLUMNS}, asked_by::text, created_at FROM nabmessagesd_scheduled \
                     WHERE NOT said AND NOT warned AND at > $1 AND starts_with(asked_by, $2) \
                     ORDER BY at, id"
                ),
                &[&now, &prefix],
            )
            .await?;
        let mut warnings = Vec::new();
        for row in rows {
            let message = from_row(&row)?;
            let created_at: Timestamp = row.try_get(6)?;
            let due = now >= nabvoices::warning_from(message.at, created_at);
            if due && !nabvoices::path(folder, &message.text, message.tone).exists() {
                warnings.push(Warning {
                    asked_by: row.try_get(5)?,
                    message,
                });
            }
        }
        Ok::<_, anyhow::Error>(warnings)
    };
    due.await.unwrap_or_else(|error| {
        tracing::warn!(error = format!("{error:#}"), "warnings of the day before");
        Vec::new()
    })
}

/// The warning of the message `id` is done: never looked for again. An
/// error is logged (the warning may then be sent once more).
pub async fn warned(db: &Client, id: i32) {
    let marked = db
        .execute(
            "UPDATE nabmessagesd_scheduled SET warned = true WHERE id = $1",
            &[&id],
        )
        .await;
    if let Err(error) = marked {
        tracing::warn!(%error, "warnings of the day before");
    }
}

#[cfg(test)]
pub(crate) mod tests;
