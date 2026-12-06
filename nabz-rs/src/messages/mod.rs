//! Messages of the message server (replaces the Python daemon nabmessagesd).
//!
//! The rabbit polls the message server at the interval of its settings card,
//! downloads the ready messages, says them and confirms the delivery. The
//! card (nabweb-rs): "Check now" or a new interval reset `next_poll` and
//! send SIGUSR1 to nabz (systemctl kill).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::choreographies::{Library, Usage};
use crate::nabd::Nabd;
use crate::services::{data_path, expires_in, wait_or_reload};
use crate::voice::{self, Enrolment};

/// Downloaded messages, under [`DATA_DIR`](crate::services::DATA_DIR); nabd
/// finds them as `nabmessagesd/received/<id>.mp3`.
pub const RECEIVED_DIR: &str = "nabmessagesd/sounds/nabmessagesd/received";
const CHOREOGRAPHY: &str = "urn:x-chor:streaming";
/// The breaths of the rabbit (as pynab's surprises and Mastodon messages):
/// one, drawn at random, is played before a message and again after it.
const SIGNATURES: &str = "nabsurprised/respirations";
/// Their files, `Respiration01.mp3` to `Respiration12.mp3`.
const SIGNATURE_COUNT: usize = 12;
/// A message waits this long for the rabbit to wake up (one day).
const MESSAGE_EXPIRATION_MINUTES: i64 = 24 * 60;
/// Messages handled per poll (downloaded in memory one at a time); the
/// others wait for the next poll.
const MAX_MESSAGES_PER_POLL: usize = 20;
/// Downloaded files older than this are deleted.
const KEEP_FILES: Duration = Duration::from_secs(2 * 24 * 3600);

/// When to poll next (pure): nothing while not enrolled; the saved time
/// otherwise ("Check now" and a new interval reset it: poll at once).
pub fn poll_due(enrolled: bool, next_poll: Option<Timestamp>, now: Timestamp) -> Option<Timestamp> {
    enrolled.then(|| next_poll.unwrap_or(now))
}

struct Settings {
    enrolment: Enrolment,
    interval: SignedDuration,
    next_poll: Option<Timestamp>,
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_opt(
            "SELECT server_url, token, rabbit_name, poll_minutes, next_poll \
             FROM nabmessagesd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) => Settings {
            enrolment: Enrolment {
                server_url: row.try_get(0)?,
                token: row.try_get(1)?,
                rabbit_name: row.try_get(2)?,
            },
            interval: SignedDuration::from_mins(i64::from(row.try_get::<_, i32>(3)?).max(1)),
            next_poll: row.try_get(4)?,
        },
        None => Settings {
            enrolment: Enrolment::default(),
            interval: SignedDuration::from_mins(5),
            next_poll: None,
        },
    })
}

pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>, mut reload: watch::Receiver<()>) -> Result<()> {
    let http = voice::http_client()?;
    loop {
        let settings = settings(&db).await?;
        let now = Timestamp::now();
        let Some(due) = poll_due(settings.enrolment.enrolled(), settings.next_poll, now) else {
            wait_or_reload(&mut reload, None).await?;
            continue;
        };
        if due > now {
            let wait = crate::services::time_until(due, now);
            wait_or_reload(&mut reload, Some(wait)).await?;
            continue;
        }
        let error = poll(&db, &nabd, &http, &settings.enrolment).await;
        if let Some(error) = &error {
            tracing::warn!(%error, "message server");
        }
        // Next poll one interval later, unless the card changed next_poll
        // meanwhile ("Check now"). Only these fields: the card may save the
        // others at any time.
        db.execute(
            "UPDATE nabmessagesd_config SET last_poll = $1, last_error = $2, \
             next_poll = CASE WHEN next_poll IS NOT DISTINCT FROM $3 THEN $4 ELSE next_poll END \
             WHERE id = 1",
            &[
                &now,
                &error.unwrap_or_default(),
                &settings.next_poll,
                &(Timestamp::now() + settings.interval),
            ],
        )
        .await?;
        tokio::task::spawn_blocking(|| {
            remove_old_files(&data_path(RECEIVED_DIR), SystemTime::now())
        })
        .await?;
    }
}

/// One poll; returns the error to show on the card, if any.
async fn poll(
    db: &Client,
    nabd: &Nabd,
    http: &reqwest::Client,
    enrolment: &Enrolment,
) -> Option<String> {
    let result: Result<(), String> = async {
        let mut messages = voice::fetch_messages(http, enrolment)
            .await
            .map_err(|error| error.to_string())?;
        messages.truncate(MAX_MESSAGES_PER_POLL);
        let folder = data_path(RECEIVED_DIR);
        tokio::fs::create_dir_all(&folder)
            .await
            .map_err(|error| error.to_string())?;
        for message in &messages {
            let path = folder.join(format!("{}.mp3", message.id));
            voice::download_audio(http, enrolment, "messages", message.id, &path)
                .await
                .map_err(|error| error.to_string())?;
        }
        for message in &messages {
            // Already said but not acknowledged (server unreachable last
            // time): acknowledge only, never say a message twice.
            let said = db
                .query_opt(
                    "SELECT 1 FROM nabmessagesd_received WHERE message_id = $1",
                    &[&i32::try_from(message.id).unwrap_or(i32::MAX)],
                )
                .await
                .map_err(|error| error.to_string())?
                .is_some();
            if !said {
                play(nabd, &message.id.to_string(), MESSAGE_EXPIRATION_MINUTES)
                    .await
                    .map_err(|error| error.to_string())?;
                db.execute(
                    "INSERT INTO nabmessagesd_received (message_id, text, sender, received_at) \
                     VALUES ($1, $2, $3, now())",
                    &[
                        &i32::try_from(message.id).unwrap_or(i32::MAX),
                        &message.text,
                        &message.sender,
                    ],
                )
                .await
                .map_err(|error| error.to_string())?;
            }
            voice::acknowledge(http, enrolment, message.id)
                .await
                .map_err(|error| error.to_string())?;
            tracing::info!(id = message.id, "message delivered");
        }
        Ok(())
    }
    .await;
    result.err().map(|error| error.chars().take(300).collect())
}

/// Plays `received/<file>.mp3` as a message (signature, choreography),
/// unless the rabbit could not say it within `minutes`.
async fn play(nabd: &Nabd, file: &str, minutes: i64) -> Result<()> {
    let signature = fastrand::usize(1..=SIGNATURE_COUNT);
    let mut packet = message_packet(file, signature, &expires_in(minutes));
    Library::default().apply(Usage::Message, &mut packet).await;
    nabd.send(&packet).await
}

/// A text said on demand is said within this delay (a rabbit asleep or
/// busy longer does not say it), then its audio is removed.
const SAID_MINUTES: i64 = 10;
const SAID_KEEP: Duration = Duration::from_secs(SAID_MINUTES.unsigned_abs() * 60 + 60);

/// Says `text` now with the voice of the message server (MQTT): an
/// announcement for this rabbit, followed until it is ready (at most
/// `wait`), downloaded with the received messages, played as one, then
/// removed.
pub async fn say_text(
    db: &Client,
    nabd: &Nabd,
    http: &reqwest::Client,
    text: &str,
    wait: Duration,
) -> Result<()> {
    let enrolment = crate::db::enrolment(db).await;
    anyhow::ensure!(
        enrolment.enrolled(),
        "the rabbit is not enrolled on a message server (card Messages)"
    );
    let id = voice::announce(http, &enrolment, text).await?;
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        match voice::announcement_state(http, &enrolment, id).await? {
            (voice::Synthesis::Ready, _) => break,
            (voice::Synthesis::Failed, reason) => anyhow::bail!("synthesis failed: {reason}"),
            (voice::Synthesis::Waiting, _) => {
                anyhow::ensure!(tokio::time::Instant::now() < deadline, "synthesis too long");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let folder = data_path(RECEIVED_DIR);
    tokio::fs::create_dir_all(&folder).await?;
    let file = format!("annonce-{id}");
    let path = folder.join(format!("{file}.mp3"));
    voice::download_audio(http, &enrolment, "annonces", id, &path).await?;
    play(nabd, &file, SAID_MINUTES).await?;
    tokio::spawn(async move {
        tokio::time::sleep(SAID_KEEP).await;
        let _ = tokio::fs::remove_file(path).await;
    });
    Ok(())
}

/// The `message` packet of a received message: nabd plays the signature
/// (breath number `signature`, given in full so that the same one comes
/// back: a wildcard would be drawn again), the message, then the signature
/// again.
fn message_packet(file: &str, signature: usize, expiration: &str) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": [format!("{SIGNATURES}/Respiration{signature:02}.mp3")]},
        "body": [{
            "audio": [format!("nabmessagesd/received/{file}.mp3")],
            "choreography": CHOREOGRAPHY,
        }],
        "expiration": expiration,
    })
}

/// Deletes old messages, and downloads left unfinished (.part).
pub fn remove_old_files(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("mp3" | "part")
        );
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > KEEP_FILES);
        if ours && old {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_between_two_identical_breaths() {
        let packet = message_packet("7", 3, "2026-12-01T00:00:00Z");
        assert_eq!(packet["type"], "message");
        assert_eq!(
            packet["signature"]["audio"],
            json!(["nabsurprised/respirations/Respiration03.mp3"])
        );
        assert_eq!(
            packet["body"][0]["audio"],
            json!(["nabmessagesd/received/7.mp3"])
        );
        assert_eq!(packet["expiration"], "2026-12-01T00:00:00Z");
    }

    /// Every breath that can be drawn exists in the tree.
    #[test]
    fn every_breath_exists() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../donnees/nabsurprised/sounds")
            .join(SIGNATURES);
        for number in 1..=SIGNATURE_COUNT {
            let file = folder.join(format!("Respiration{number:02}.mp3"));
            assert!(file.is_file(), "{}", file.display());
        }
    }

    #[test]
    fn not_enrolled_never_polls() {
        assert_eq!(poll_due(false, None, Timestamp::now()), None);
    }

    #[test]
    fn boot_or_new_interval_polls_at_once() {
        let now = Timestamp::now();
        assert_eq!(poll_due(true, None, now), Some(now));
    }

    #[test]
    fn saved_time_kept() {
        let now = Timestamp::now();
        let later = now + SignedDuration::from_mins(3);
        assert_eq!(poll_due(true, Some(later), now), Some(later));
    }

    #[test]
    fn only_old_messages_and_unfinished_downloads_are_removed() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        for name in ["1.mp3", "2.part", ".gitkeep"] {
            std::fs::write(folder.path().join(name), b"").unwrap_or_default();
        }
        remove_old_files(folder.path(), SystemTime::now());
        assert_eq!(
            std::fs::read_dir(folder.path())
                .map(Iterator::count)
                .unwrap_or(0),
            3
        );
        remove_old_files(folder.path(), SystemTime::now() + KEEP_FILES * 2);
        let left: Vec<_> = std::fs::read_dir(folder.path())
            .map(|entries| entries.flatten().map(|entry| entry.file_name()).collect())
            .unwrap_or_default();
        assert_eq!(left, vec![std::ffi::OsString::from(".gitkeep")]);
    }
}
