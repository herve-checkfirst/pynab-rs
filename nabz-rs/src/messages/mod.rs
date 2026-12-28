//! Messages of the message server (replaces the Python daemon nabmessagesd).
//!
//! The rabbit polls the message server at the interval of its settings card,
//! downloads the ready messages, says them and confirms the delivery. The
//! card (nabweb-rs): "Check now" or a new interval reset `next_poll` and
//! send SIGUSR1 to nabz (systemctl kill). A server with a [`doorbell`]
//! rings the rabbit as soon as a message is ready: it polls at once, and
//! the regular poll, a fallback then, is spaced out ([`next_interval`]).
//! The texts said on demand (MQTT, the people, the weather of elsewhere)
//! wait their turn in the [`Speaker`].

mod doorbell;
pub mod prepare;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_postgres::Client;
use zeroize::Zeroizing;

use crate::choreographies::{Library, Usage};
use crate::nabd::Nabd;
use crate::nostr_hub::Hub;
use crate::services::{data_path, rfc3339, wait_or_reload};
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
const MESSAGE_EXPIRATION: SignedDuration = SignedDuration::from_hours(24);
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

pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    hub: Hub,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let http = voice::http_client()?;
    let mut doorbell = doorbell::Follower::default();
    let mut rings = doorbell::rings();
    let mut last_poll = None;
    // The last poll failed: the message it found may have rung (its audio
    // not there yet), the next regular poll says nothing of the doorbell.
    let mut last_failed = false;
    loop {
        let settings = settings(&db).await?;
        doorbell.follow(&hub, &http, &settings.enrolment);
        let now = Timestamp::now();
        let Some(due) = poll_due(settings.enrolment.enrolled(), settings.next_poll, now) else {
            wait_or_reload(&mut reload, None).await?;
            continue;
        };
        // Woken by the doorbell, not by the time of a regular poll.
        let mut rung = false;
        if due > now {
            let wait = crate::services::time_until(due, now);
            tokio::select! {
                reloaded = wait_or_reload(&mut reload, Some(wait)) => {
                    reloaded?;
                    continue;
                }
                () = doorbell::rung(&mut rings, last_poll) => rung = true,
            }
        }
        // This poll answers the rings heard so far.
        rings.mark_unchanged();
        last_poll = Some(tokio::time::Instant::now());
        let polled = poll(
            &db,
            &nabd,
            &http,
            &settings.enrolment,
            &data_path(RECEIVED_DIR),
        )
        .await;
        if let Err(error) = &polled {
            tracing::warn!(%error, "message server");
        }
        if !rung && !last_failed && polled.as_ref().is_ok_and(|delivered| *delivered > 0) {
            doorbell.missed(&hub);
        }
        last_failed = polled.is_err();
        let interval = next_interval(settings.interval, doorbell.trusted(&hub), polled.is_err());
        // Next poll one interval later, unless the card changed next_poll
        // meanwhile ("Check now"). Only these fields: the card may save the
        // others at any time.
        db.execute(
            "UPDATE nabmessagesd_config SET last_poll = $1, last_error = $2, \
             next_poll = CASE WHEN next_poll IS NOT DISTINCT FROM $3 THEN $4 ELSE next_poll END \
             WHERE id = 1",
            &[
                &now,
                &polled.err().unwrap_or_default(),
                &settings.next_poll,
                &(Timestamp::now() + interval),
            ],
        )
        .await?;
        tokio::task::spawn_blocking(|| {
            remove_old_files(&data_path(RECEIVED_DIR), SystemTime::now())
        })
        .await?;
    }
}

/// The interval to the next regular poll: that of the card, spaced out to
/// [`nabvoices::DOORBELL_POLL_MINUTES`] while the doorbell is `trusted`
/// ([`doorbell::Follower::trusted`]), unless this poll `failed` (a message
/// whose audio is not there yet, a server away: tried again soon).
fn next_interval(card: SignedDuration, trusted: bool, failed: bool) -> SignedDuration {
    if trusted && !failed {
        card.max(SignedDuration::from_mins(i64::from(
            nabvoices::DOORBELL_POLL_MINUTES,
        )))
    } else {
        card
    }
}

/// One poll, the messages downloaded into `folder` ([`RECEIVED_DIR`]);
/// returns how many messages it said (not those said before, only
/// acknowledged now), or the error to show on the card.
async fn poll(
    db: &Client,
    nabd: &Nabd,
    http: &reqwest::Client,
    enrolment: &Enrolment,
    folder: &Path,
) -> Result<usize, String> {
    let result: Result<usize, String> = async {
        let mut messages = voice::fetch_messages(http, enrolment)
            .await
            .map_err(|error| error.to_string())?;
        messages.truncate(MAX_MESSAGES_PER_POLL);
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(|error| error.to_string())?;
        for message in &messages {
            let path = folder.join(format!("{}.mp3", message.id));
            voice::download_audio(http, enrolment, "messages", message.id, &path)
                .await
                .map_err(|error| error.to_string())?;
        }
        let mut said_now = 0;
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
                let expiration = Timestamp::now() + MESSAGE_EXPIRATION;
                play(nabd, &received(&message.id.to_string()), expiration)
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
                said_now += 1;
            }
            voice::acknowledge(http, enrolment, message.id)
                .await
                .map_err(|error| error.to_string())?;
            tracing::info!(id = message.id, "message delivered");
        }
        Ok(said_now)
    }
    .await;
    result.map_err(|error| error.chars().take(300).collect())
}

/// The resource of `<file>.mp3` of [`RECEIVED_DIR`], for nabd.
fn received(file: &str) -> String {
    format!("nabmessagesd/received/{file}.mp3")
}

/// Plays the sound `resource` as a message (signature, choreography),
/// unless the rabbit could not say it by `expiration` (asleep, busy): a
/// received message, a text said, a scheduled message.
pub(crate) async fn play(nabd: &Nabd, resource: &str, expiration: Timestamp) -> Result<()> {
    let signature = fastrand::usize(1..=SIGNATURE_COUNT);
    let mut packet = message_packet(resource, signature, &rfc3339(expiration));
    Library::default().apply(Usage::Message, &mut packet).await;
    nabd.send(&packet).await
}

/// A text said on demand is said within this delay (a rabbit asleep or
/// busy longer does not say it), then its audio is removed.
const SAID_WITHIN: SignedDuration = SignedDuration::from_mins(10);
const SAID_KEEP: Duration = Duration::from_secs(SAID_WITHIN.as_secs().unsigned_abs() + 60);

/// How long a text said by the server may wait for its voice: a long text
/// on a slow server takes minutes, behind the other texts of its queue.
const SAY_WAIT: Duration = Duration::from_secs(5 * 60);
/// The state of a text being said is read this often, and at each ring of
/// the doorbell.
const SAY_CHECK: Duration = Duration::from_secs(5);
/// The texts waiting to be said ([`Speaker`]): beyond, a text is refused.
pub const SAY_QUEUE: usize = 4;
/// A text that waited longer than this for its turn is not said: so late,
/// it would come out of the blue.
const SAY_STALE: Duration = Duration::from_secs(10 * 60);

/// A text waiting to be said, and when it was asked.
#[derive(Debug)]
struct Waiting {
    text: Zeroizing<String>,
    asked: tokio::time::Instant,
}

/// The texts to say with the voice of the message server (MQTT, the
/// people of the warren row, the weather of elsewhere), one after the
/// other: one queue for nabz, made by `main.rs` and said by the service
/// [`speak`]. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Speaker(mpsc::Sender<Waiting>);

/// The other end of the [`Speaker`], for the service [`speak`] (started
/// again, it takes it back).
#[derive(Debug, Clone)]
pub struct Texts(Arc<tokio::sync::Mutex<mpsc::Receiver<Waiting>>>);

/// [`SAY_QUEUE`] texts already wait: this one is not said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl Speaker {
    pub fn new() -> (Speaker, Texts) {
        let (queue, texts) = mpsc::channel(SAY_QUEUE);
        (
            Speaker(queue),
            Texts(Arc::new(tokio::sync::Mutex::new(texts))),
        )
    }

    /// Has `text` said after the texts waiting (nothing of it in the logs).
    pub fn say(&self, text: String) -> Result<(), Full> {
        self.0
            .try_send(Waiting {
                text: Zeroizing::new(text),
                asked: tokio::time::Instant::now(),
            })
            .map_err(|_| Full)
    }
}

/// The service that says the texts of the [`Speaker`], one after the other.
pub async fn speak(db: Arc<Client>, nabd: Arc<Nabd>, texts: Texts) -> Result<()> {
    let http = voice::http_client()?;
    let mut texts = texts.0.lock().await;
    say_each(&mut texts, |text| {
        let (db, nabd, http) = (Arc::clone(&db), Arc::clone(&nabd), http.clone());
        async move { say_text(&db, &nabd, &http, &text).await }
    })
    .await;
    anyhow::bail!("no more texts to say")
}

/// Says each text of `texts` with `say`, but those that waited longer than
/// [`SAY_STALE`]; returns when every [`Speaker`] is gone.
async fn say_each<F, Saying>(texts: &mut mpsc::Receiver<Waiting>, mut say: F)
where
    F: FnMut(Zeroizing<String>) -> Saying,
    Saying: Future<Output = Result<()>>,
{
    while let Some(waiting) = texts.recv().await {
        if waiting.asked.elapsed() > SAY_STALE {
            tracing::info!("a text to say waited too long: not said");
            continue;
        }
        if let Err(error) = say(waiting.text).await {
            tracing::info!(error = format!("{error:#}"), "a text was not said");
        }
    }
}

/// Says `text` now with the voice of the message server: an announcement
/// for this rabbit, followed until it is ready (at most [`SAY_WAIT`]),
/// downloaded with the received messages, played as one, then removed.
async fn say_text(db: &Client, nabd: &Nabd, http: &reqwest::Client, text: &str) -> Result<()> {
    let enrolment = crate::db::enrolment(db).await;
    anyhow::ensure!(
        enrolment.enrolled(),
        "the rabbit is not enrolled on a message server (Messages row)"
    );
    let mut rings = doorbell::rings();
    let id = voice::announce(http, &enrolment, text, nabvoices::Tone::Normal).await?;
    match wait_ready(http, &enrolment, id, SAY_WAIT, SAY_CHECK, &mut rings).await? {
        Synthesized::Ready => {}
        Synthesized::Failed(reason) => anyhow::bail!("synthesis failed: {reason}"),
        Synthesized::TooLong => anyhow::bail!("synthesis too long"),
    }
    let folder = data_path(RECEIVED_DIR);
    tokio::fs::create_dir_all(&folder).await?;
    let file = format!("annonce-{id}");
    let path = folder.join(format!("{file}.mp3"));
    voice::download_audio(http, &enrolment, "annonces", id, &path).await?;
    play(nabd, &received(&file), Timestamp::now() + SAID_WITHIN).await?;
    tokio::spawn(async move {
        tokio::time::sleep(SAID_KEEP).await;
        let _ = tokio::fs::remove_file(path).await;
    });
    Ok(())
}

/// How the wait for an announcement ended ([`wait_ready`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Synthesized {
    Ready,
    /// The server could not say the text, for this reason.
    Failed(String),
    /// Still waiting at the end of the wait.
    TooLong,
}

/// Waits until the announcement `id` is synthesized, at most `wait`: its
/// state read every `check`, and at once at a ring of the doorbell.
pub(crate) async fn wait_ready(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    id: i64,
    wait: Duration,
    check: Duration,
    rings: &mut watch::Receiver<()>,
) -> Result<Synthesized, voice::VoiceError> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        // A ring during the reading below wakes the wait after it.
        rings.mark_unchanged();
        match voice::announcement_state(http, enrolment, id).await? {
            (voice::Synthesis::Ready, _) => return Ok(Synthesized::Ready),
            (voice::Synthesis::Failed, reason) => return Ok(Synthesized::Failed(reason)),
            (voice::Synthesis::Waiting, _) => {
                let left = deadline.saturating_duration_since(tokio::time::Instant::now());
                if left.is_zero() {
                    return Ok(Synthesized::TooLong);
                }
                tokio::select! {
                    () = tokio::time::sleep(check.min(left)) => {}
                    _ = rings.changed() => {}
                }
            }
        }
    }
}

/// The `message` packet of the sound `resource`: nabd plays the signature
/// (breath number `signature`, given in full so that the same one comes
/// back: a wildcard would be drawn again), the sound, then the signature
/// again.
fn message_packet(resource: &str, signature: usize, expiration: &str) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": [format!("{SIGNATURES}/Respiration{signature:02}.mp3")]},
        "body": [{
            "audio": [resource],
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

    /// A fake message server: answers each request with `answer` (given
    /// its first line, `GET /api/v1/messages HTTP/1.1`); returns its URL and
    /// the first lines of the requests served.
    async fn serve(
        answer: impl Fn(&str) -> Vec<u8> + Send + 'static,
    ) -> Result<(String, Arc<std::sync::Mutex<Vec<String>>>)> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let served = Arc::new(std::sync::Mutex::new(Vec::new()));
        let lines = Arc::clone(&served);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut byte = [0; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    match socket.read(&mut byte).await {
                        Ok(1) => request.push(byte[0]),
                        _ => break,
                    }
                }
                let head = String::from_utf8_lossy(&request).into_owned();
                // The body (an acknowledgement: `{}`), read before closing.
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                let mut body = vec![0; length.min(1024)];
                let _ = socket.read_exact(&mut body).await;
                let line = head.lines().next().unwrap_or_default().to_owned();
                let _ = socket.write_all(&answer(&line)).await;
                let _ = socket.shutdown().await;
                if let Ok(mut lines) = lines.lock() {
                    lines.push(line);
                }
            }
        });
        Ok((url, served))
    }

    /// An answer 200 with this JSON body.
    fn json_answer(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    /// Serves these JSON bodies, one per request, in order and again;
    /// returns the URL and the requests served.
    async fn serve_states(
        bodies: Vec<&'static str>,
    ) -> Result<(String, Arc<std::sync::Mutex<Vec<String>>>)> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        serve(move |_| {
            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            json_answer(bodies[index % bodies.len()])
        })
        .await
    }

    fn enrolment(url: &str) -> Enrolment {
        Enrolment {
            server_url: url.to_owned(),
            token: "jeton".to_owned(),
            rabbit_name: "Lapinou".to_owned(),
        }
    }

    const WAITING: &str = r#"{"id": 3, "statut": "synthese", "ton": "normal"}"#;
    const READY: &str = r#"{"id": 3, "statut": "pret", "ton": "normal"}"#;

    /// A ring of the doorbell: the state is read again at once, not after
    /// SAY_CHECK.
    #[tokio::test]
    async fn a_ring_wakes_the_text_being_said() -> Result<()> {
        let (url, _) = serve_states(vec![WAITING, READY]).await?;
        let (ring, mut rings) = watch::channel(());
        let start = tokio::time::Instant::now();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            ring.send_replace(());
            // Kept until the end of the test: a sender gone is no ring.
            std::future::pending::<()>().await;
        });
        let http = voice::http_client()?;
        let synthesized =
            wait_ready(&http, &enrolment(&url), 3, SAY_WAIT, SAY_CHECK, &mut rings).await?;
        assert_eq!(synthesized, Synthesized::Ready);
        assert!(start.elapsed() < SAY_CHECK, "{:?}", start.elapsed());
        Ok(())
    }

    /// The texts are said in their order, but those that waited too long
    /// (the server slow, the queue full for minutes) are dropped; beyond
    /// SAY_QUEUE waiting, a text is refused at once.
    #[tokio::test(start_paused = true)]
    async fn say_queue_drops_stale_texts() -> Result<()> {
        let (speaker, texts) = Speaker::new();
        speaker
            .say("ancien".to_owned())
            .map_err(|_| anyhow::anyhow!("full"))?;
        tokio::time::advance(SAY_STALE + Duration::from_secs(1)).await;
        for text in ["un", "deux", "trois"] {
            speaker
                .say(text.to_owned())
                .map_err(|_| anyhow::anyhow!("full"))?;
        }
        assert_eq!(speaker.say("cinq".to_owned()), Err(Full));
        drop(speaker);
        let said = std::sync::Mutex::new(Vec::new());
        let mut texts = texts.0.lock().await;
        say_each(&mut texts, |text| {
            if let Ok(mut said) = said.lock() {
                said.push(text.to_string());
            }
            async { Ok(()) }
        })
        .await;
        assert_eq!(
            said.into_inner().unwrap_or_default(),
            ["un", "deux", "trois"]
        );
        Ok(())
    }

    /// Without a ring, the state is read every SAY_CHECK until the end of
    /// the wait (here shorter): then the text is not said.
    #[tokio::test]
    async fn without_a_ring_the_wait_is_bounded() -> Result<()> {
        let (url, served) = serve_states(vec![WAITING]).await?;
        let (_ring, mut rings) = watch::channel(());
        let http = voice::http_client()?;
        let start = tokio::time::Instant::now();
        let result = wait_ready(
            &http,
            &enrolment(&url),
            3,
            Duration::from_secs(1),
            SAY_CHECK,
            &mut rings,
        )
        .await?;
        assert_eq!(result, Synthesized::TooLong);
        assert!(start.elapsed() >= Duration::from_secs(1));
        // Read at the start and at the end of the wait.
        assert_eq!(served.lock().map(|lines| lines.len()).unwrap_or(0), 2);
        Ok(())
    }

    #[test]
    fn a_message_between_two_identical_breaths() {
        let packet = message_packet(&received("7"), 3, "2026-12-01T00:00:00Z");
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

    /// The regular poll, spaced out while the doorbell is trusted (never
    /// more often than the card says), as set otherwise or after a failed
    /// poll (tried again soon).
    #[test]
    fn regular_poll_spaced_out_with_the_doorbell() {
        let spaced = SignedDuration::from_mins(i64::from(nabvoices::DOORBELL_POLL_MINUTES));
        let minute = SignedDuration::from_mins(1);
        let day = SignedDuration::from_hours(24);
        assert_eq!(next_interval(minute, true, false), spaced);
        assert_eq!(next_interval(day, true, false), day);
        assert_eq!(next_interval(minute, false, false), minute);
        assert_eq!(next_interval(minute, true, true), minute);
    }

    /// The message 5 of the fake server, from Pom.
    const MESSAGE_5: &str = r#"{"messages": [{"id": 5, "texte": "Coucou", "de": "Pom"}]}"#;
    const AUDIO: &[u8] = b"ID3 un message";

    /// The polls a ring causes, against a fake server and a fake nabd: a
    /// ring with no message says nothing; a message whose audio is not
    /// there yet is not said (an error, tried again); then it is said once
    /// (breaths, expiration a day later: a rabbit asleep says it at its
    /// waking, as before), and a second ring for the same message (or the
    /// server listing it again, its acknowledgement lost) says nothing more.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn polls_of_the_doorbell_postgres() -> Result<()> {
        use crate::scheduled::tests::{fake_nabd, packets};
        use std::sync::atomic::{AtomicU8, Ordering};
        let db = crate::testdb::scratch_database("nabz_messages_sonnette").await?;
        let (nabd, mut fake) = fake_nabd().await?;
        // 0: no message; 1: message 5 listed, its audio not there; 2: there.
        let stage = Arc::new(AtomicU8::new(0));
        let at = Arc::clone(&stage);
        let (url, served) = serve(move |line| match (at.load(Ordering::Relaxed), line) {
            (0, line) if line.starts_with("GET /api/v1/messages ") => {
                json_answer(r#"{"messages": []}"#)
            }
            (_, line) if line.starts_with("GET /api/v1/messages ") => json_answer(MESSAGE_5),
            (2, line) if line.starts_with("GET /api/v1/messages/5/audio ") => {
                let mut answer =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", AUDIO.len())
                        .into_bytes();
                answer.extend_from_slice(AUDIO);
                answer
            }
            (_, line) if line.starts_with("POST /api/v1/messages/5/remis ") => json_answer("{}"),
            _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
        })
        .await?;
        let (http, enrolment) = (voice::http_client()?, enrolment(&url));
        let folder = tempfile::tempdir()?;
        let poll = || poll(&db, &nabd, &http, &enrolment, folder.path());
        let quiet = Duration::from_millis(300);

        assert_eq!(poll().await, Ok(0));
        assert!(packets(&mut fake, quiet).await.is_empty());

        stage.store(1, Ordering::Relaxed);
        assert!(poll().await.is_err());
        assert!(packets(&mut fake, quiet).await.is_empty());
        let none: Option<tokio_postgres::Row> = db
            .query_opt("SELECT 1 FROM nabmessagesd_received", &[])
            .await?;
        assert!(none.is_none());

        stage.store(2, Ordering::Relaxed);
        let before = Timestamp::now();
        assert_eq!(poll().await, Ok(1));
        let said = packets(&mut fake, quiet).await;
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            said[0]["body"][0]["audio"],
            json!(["nabmessagesd/received/5.mp3"])
        );
        let expiration: Timestamp = said[0]["expiration"].as_str().unwrap_or_default().parse()?;
        assert!(expiration >= before + MESSAGE_EXPIRATION - SignedDuration::from_secs(1));
        assert_eq!(std::fs::read(folder.path().join("5.mp3"))?, AUDIO);

        assert_eq!(poll().await, Ok(0));
        assert!(packets(&mut fake, quiet).await.is_empty());
        let acknowledged = served
            .lock()
            .map(|lines| {
                lines
                    .iter()
                    .filter(|line| line.starts_with("POST /api/v1/messages/5/remis "))
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(acknowledged, 2);
        Ok(())
    }
}
