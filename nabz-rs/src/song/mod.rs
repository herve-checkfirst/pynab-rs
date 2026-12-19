//! « Quel est ce morceau ? » (service nabsongd, experimental, off by
//! default): on request, the rabbit listens for 10 seconds, nabd-rs computes
//! the signature of the sound (packet `song_signature`; the sound never
//! leaves nabd-rs), the recognition service of Shazam ([`shazam`]) says
//! what it is, and the rabbit says the answer with the voice of its message
//! server. The songs found are kept (table `nabsongd_song`, the last
//! [`KEPT_SONGS`]), shown and deleted by the row of nabweb-rs.
//!
//! Three requests, served one after the other, never while listening:
//!
//! - the button « Quel est ce morceau ? » of the row (nabweb-rs writes
//!   `asked_at` and reloads the services; nabz writes the outcome for the
//!   row to show);
//! - a double click on the head button, only when the service is enabled
//!   (no other service of nabz takes the double click);
//! - `/morceau` on Telegram ([`Requests`]): the answer is also written to
//!   the chat.

pub mod shazam;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_postgres::Client;

use crate::messages::Speaker;
use crate::nabd::{self, Event, Nabd};
use crate::telegram::api::Api;

/// The songs kept in the history; the older ones are deleted.
pub const KEPT_SONGS: i64 = 100;
/// A request of the row is served within this time, never later (a
/// reload long after is no request).
const CARD_REQUEST_VALIDITY: &str = "60 seconds";
/// The longest wait for the signature: nabd's start sound, 10 s of
/// recording, the computation (a few seconds on a Pi Zero W) and its end
/// sound.
const SIGNATURE_WAIT: Duration = Duration::from_secs(40);
/// The request id of the packet `song_signature`.
const REQUEST_ID: &str = "song-signature";
/// The packets of the failure sound expire after this many minutes.
const SOUND_EXPIRATION_MINUTES: i64 = 1;
/// Telegram requests waiting while the rabbit listens; beyond, refused.
const WAITING_REQUESTS: usize = 2;

/// Who asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// The button of the row, at this time (its `asked_at`).
    Card(Timestamp),
    /// The double click on the head.
    Button,
    /// `/morceau`, from this Telegram chat.
    Telegram(i64),
}

/// What became of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Found(shazam::Song),
    Unknown,
    /// The service could not be reached, or answered nonsense.
    Failed,
    /// The service refuses too many requests.
    Limited,
    /// The rabbit is asleep or busy (playing, recording…).
    Busy,
    /// nabd could not record.
    Microphone,
}

impl Outcome {
    /// The column `outcome` of `nabsongd_config` (its CHECK lists them).
    fn code(&self) -> &'static str {
        match self {
            Outcome::Found(_) => "found",
            Outcome::Unknown => "unknown",
            Outcome::Failed => "failed",
            Outcome::Limited => "limited",
            Outcome::Busy => "busy",
            Outcome::Microphone => "microphone",
        }
    }

    /// What the rabbit says, in its language; None: it says nothing (it
    /// sleeps, or plays something else).
    pub fn spoken(&self, french: bool) -> Option<String> {
        let text = match (self, french) {
            (Outcome::Found(song), true) => format!("C'est {}, de {}.", song.title, song.artist),
            (Outcome::Found(song), false) => format!("It's {} by {}.", song.title, song.artist),
            (Outcome::Unknown, true) => "Je ne connais pas ce morceau.".to_owned(),
            (Outcome::Unknown, false) => "I don't know this song.".to_owned(),
            (Outcome::Failed | Outcome::Limited, true) => {
                "Je n'arrive pas à joindre le service de reconnaissance des morceaux.".to_owned()
            }
            (Outcome::Failed | Outcome::Limited, false) => {
                "I can't reach the song recognition service.".to_owned()
            }
            (Outcome::Microphone, true) => "Mon micro n'a rien enregistré.".to_owned(),
            (Outcome::Microphone, false) => "My microphone recorded nothing.".to_owned(),
            (Outcome::Busy, _) => return None,
        };
        Some(text)
    }

    /// The answer written to Telegram (the commands speak French).
    pub fn written(&self) -> String {
        match self {
            Outcome::Found(song) if song.link.is_empty() => {
                format!("🎵 C'est « {} », de {}.", song.title, song.artist)
            }
            Outcome::Found(song) => format!(
                "🎵 C'est « {} », de {}.\n{}",
                song.title, song.artist, song.link
            ),
            Outcome::Unknown => "Je ne connais pas ce morceau. Réessaie plus près de la musique, \
                                 ou un peu plus loin dans le morceau."
                .to_owned(),
            Outcome::Failed => "Le service de reconnaissance n'a pas répondu : vérifie que le \
                                lapin est connecté à Internet, puis réessaie."
                .to_owned(),
            Outcome::Limited => "Le service de reconnaissance refuse les demandes trop \
                                 nombreuses pour l'instant : réessaie dans quelques minutes."
                .to_owned(),
            Outcome::Busy => {
                "Le lapin dort ou est occupé : réessaie quand il sera au repos.".to_owned()
            }
            Outcome::Microphone => "Le lapin n'a pas pu écouter : son micro n'a rien \
                                    enregistré. Redémarre-le, puis réessaie."
                .to_owned(),
        }
    }
}

/// The requests of `/morceau` (Telegram): the chat ids, for the service
/// [`run`]. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Requests(mpsc::Sender<i64>);

/// The other end of the [`Requests`], kept across the restarts of [`run`].
#[derive(Debug, Clone)]
pub struct Asked(Arc<tokio::sync::Mutex<mpsc::Receiver<i64>>>);

/// Too many requests wait already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl Requests {
    pub fn new() -> (Requests, Asked) {
        let (requests, asked) = mpsc::channel(WAITING_REQUESTS);
        (
            Requests(requests),
            Asked(Arc::new(tokio::sync::Mutex::new(asked))),
        )
    }

    /// Asks the service to listen for the Telegram chat `chat_id`.
    pub fn ask(&self, chat_id: i64) -> Result<(), Full> {
        self.0.try_send(chat_id).map_err(|_| Full)
    }
}

/// Is the service enabled on its row? (No row: a base not migrated yet.)
pub async fn enabled(db: &Client) -> Result<bool> {
    let row = db
        .query_opt("SELECT enabled FROM nabsongd_config WHERE id = 1", &[])
        .await?;
    Ok(match row {
        Some(row) => row.try_get(0)?,
        None => false,
    })
}

/// The request of the row not answered yet, if recent.
async fn card_request(db: &Client) -> Result<Option<Timestamp>> {
    let query = format!(
        "SELECT asked_at FROM nabsongd_config WHERE id = 1 AND enabled \
         AND asked_at > now() - interval '{CARD_REQUEST_VALIDITY}' \
         AND answered_at IS DISTINCT FROM asked_at"
    );
    let row = db.query_opt(&query, &[]).await?;
    Ok(row.map(|row| row.try_get(0)).transpose()?)
}

/// The service: waits for a request, listens, answers.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    speaker: Speaker,
    asked: Asked,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let http = shazam::client()?;
    let telegram_http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut asked = asked.0.lock().await;
    let mut events = nabd.events();
    let mut on = enabled(&db).await?;
    loop {
        let origin = tokio::select! {
            changed = reload.changed() => {
                changed?;
                on = enabled(&db).await?;
                match card_request(&db).await? {
                    Some(at) => Origin::Card(at),
                    None => continue,
                }
            }
            event = nabd::next_event(&mut events) => match event {
                Some(Event::Button(button)) if on && button == "double_click" => Origin::Button,
                Some(_) => continue,
                None => anyhow::bail!("nabd gone"),
            },
            chat = asked.recv() => match chat {
                Some(chat) => Origin::Telegram(chat),
                None => anyhow::bail!("no more requests"),
            },
        };
        let outcome = if enabled(&db).await? {
            listen(nabd::ADDRESS, &http).await
        } else {
            // Switched off while a Telegram request waited.
            Outcome::Busy
        };
        let asked_by = match origin {
            Origin::Card(_) => "card",
            Origin::Button => "button",
            Origin::Telegram(_) => "telegram",
        };
        tracing::info!(outcome = outcome.code(), asked_by, "song recognition");
        answer(&db, &nabd, &speaker, &telegram_http, origin, &outcome).await?;
        // Double clicks made while listening are no new request.
        events = events.resubscribe();
    }
}

/// Asks nabd for a signature, then the service what it is.
async fn listen(nabd_address: &str, http: &reqwest::Client) -> Outcome {
    let (signature, samplems) = match signature(nabd_address).await {
        Ok(Signed::Signature {
            uri,
            samplems,
            peaks,
        }) => {
            if peaks == 0 {
                // Silence: nothing to ask.
                return Outcome::Unknown;
            }
            (uri, samplems)
        }
        Ok(Signed::Busy) => return Outcome::Busy,
        Ok(Signed::Microphone) => return Outcome::Microphone,
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "song signature");
            return Outcome::Microphone;
        }
    };
    match shazam::recognise(http, &signature, samplems).await {
        Ok(shazam::Answer::Found(song)) => Outcome::Found(song),
        Ok(shazam::Answer::Unknown) => Outcome::Unknown,
        Err(shazam::Failure::Limited) => Outcome::Limited,
        Err(failure) => {
            tracing::warn!(%failure, "song recognition service");
            Outcome::Failed
        }
    }
}

/// What nabd answered to `song_signature`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Signed {
    Signature {
        uri: String,
        samplems: u64,
        peaks: u64,
    },
    /// Asleep, or busy.
    Busy,
    /// The recording failed.
    Microphone,
}

/// The signature of the sound around the rabbit, on a connection of its
/// own (its answer holds a few kB, for this request only).
async fn signature(nabd_address: &str) -> Result<Signed> {
    let mut packets = nabclient::Packets::connect(nabd_address).await?;
    packets
        .send(&json!({"type": "song_signature", "request_id": REQUEST_ID}))
        .await?;
    let response = tokio::time::timeout(SIGNATURE_WAIT, async {
        loop {
            let Some(packet) = packets.receive().await? else {
                anyhow::bail!("nabd closed the connection");
            };
            if packet["type"] == "response" && packet["request_id"] == REQUEST_ID {
                return Ok(packet);
            }
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("no signature in time"))??;
    signed(&response)
}

/// Reads the answer of nabd.
fn signed(response: &Value) -> Result<Signed> {
    if response["status"] == "ok" {
        let uri = response["signature"]
            .as_str()
            .filter(|uri| uri.starts_with("data:audio/vnd.shazam.sig;base64,"))
            .ok_or_else(|| anyhow::anyhow!("no signature in the answer"))?;
        let samplems = response["samplems"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("no length in the answer"))?;
        return Ok(Signed::Signature {
            uri: uri.to_owned(),
            samplems,
            peaks: response["peaks"].as_u64().unwrap_or_default(),
        });
    }
    match response["class"].as_str() {
        Some("StateError") => Ok(Signed::Busy),
        Some("MicrophoneError") => Ok(Signed::Microphone),
        // An older nabd (pynab's, or nabd-rs before 1.10.0): no such packet.
        _ => anyhow::bail!(
            "nabd refused: {}",
            response["message"].as_str().unwrap_or("no reason")
        ),
    }
}

/// Keeps the song, tells the row, says the answer, writes it to Telegram.
async fn answer(
    db: &Client,
    nabd: &Nabd,
    speaker: &Speaker,
    telegram_http: &reqwest::Client,
    origin: Origin,
    outcome: &Outcome,
) -> Result<()> {
    if let Outcome::Found(song) = outcome {
        keep(db, song).await?;
    }
    if let Origin::Card(asked) = origin {
        db.execute(
            "UPDATE nabsongd_config SET answered_at = $1, outcome = $2 WHERE id = 1",
            &[&asked, &outcome.code()],
        )
        .await?;
    }
    say(db, nabd, speaker, outcome).await?;
    if let Origin::Telegram(chat_id) = origin {
        tell_telegram(db, telegram_http, chat_id, &outcome.written()).await;
    }
    Ok(())
}

/// Keeps a song found, and only the last [`KEPT_SONGS`].
pub async fn keep(db: &Client, song: &shazam::Song) -> Result<()> {
    db.execute(
        "INSERT INTO nabsongd_song (title, artist, link) VALUES ($1, $2, $3)",
        &[&song.title, &song.artist, &song.link],
    )
    .await?;
    db.execute(
        "DELETE FROM nabsongd_song WHERE id NOT IN \
         (SELECT id FROM nabsongd_song ORDER BY heard_at DESC, id DESC LIMIT $1)",
        &[&KEPT_SONGS],
    )
    .await?;
    Ok(())
}

/// Says the answer with the voice of the message server; without one, a
/// failure is the sound of a voice command not understood.
async fn say(db: &Client, nabd: &Nabd, speaker: &Speaker, outcome: &Outcome) -> Result<()> {
    let locale: Option<String> = db
        .query_opt("SELECT locale::text FROM nabd_config WHERE id = 1", &[])
        .await?
        .map(|row| row.try_get(0))
        .transpose()?
        .flatten();
    let french = nabvoices::is_french(locale.as_deref().unwrap_or("fr_FR"));
    let Some(text) = outcome.spoken(french) else {
        return Ok(());
    };
    if crate::db::enrolment(db).await.enrolled() {
        if speaker.say(text).is_err() {
            tracing::warn!("song recognition: too many texts to say");
        }
    } else if !matches!(outcome, Outcome::Found(_)) {
        nabd.send(&json!({
            "type": "command",
            "sequence": [{"audio": ["asr/failed/*.mp3"]}],
            "expiration": crate::services::expires_in(SOUND_EXPIRATION_MINUTES),
        }))
        .await?;
    }
    Ok(())
}

/// Writes the answer to the chat that asked, if it is still paired.
async fn tell_telegram(db: &Client, http: &reqwest::Client, chat_id: i64, text: &str) {
    let settings = async {
        let paired = db
            .query_opt(
                "SELECT 1 FROM nabtelegramd_account WHERE chat_id = $1",
                &[&chat_id],
            )
            .await?
            .is_some();
        let token: Option<String> = db
            .query_opt("SELECT token FROM nabtelegramd_config WHERE id = 1", &[])
            .await?
            .map(|row| row.try_get(0))
            .transpose()?;
        anyhow::Ok(token.filter(|token| paired && !token.is_empty()))
    };
    match settings.await {
        Ok(Some(token)) => {
            let api = Api::new(http.clone(), token);
            if let Err(error) = api.send_message(chat_id, text, &Vec::new()).await {
                tracing::warn!(%error, "song recognition: the answer to Telegram");
            }
        }
        Ok(None) => {}
        Err(error) => tracing::warn!(%error, "song recognition: the Telegram settings"),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::*;

    fn song(link: &str) -> shazam::Song {
        shazam::Song {
            title: "Bohemian Rhapsody".into(),
            artist: "Queen".into(),
            link: link.into(),
        }
    }

    #[test]
    fn said_in_the_language_of_the_rabbit() {
        let found = Outcome::Found(song(""));
        assert_eq!(
            found.spoken(true).as_deref(),
            Some("C'est Bohemian Rhapsody, de Queen.")
        );
        assert_eq!(
            found.spoken(false).as_deref(),
            Some("It's Bohemian Rhapsody by Queen.")
        );
        assert_eq!(
            Outcome::Unknown.spoken(true).as_deref(),
            Some("Je ne connais pas ce morceau.")
        );
        assert_eq!(
            Outcome::Unknown.spoken(false).as_deref(),
            Some("I don't know this song.")
        );
        // The failures of the network differ from a song not known.
        for failure in [Outcome::Failed, Outcome::Limited, Outcome::Microphone] {
            for french in [true, false] {
                assert_ne!(failure.spoken(french), Outcome::Unknown.spoken(french));
                assert!(failure.spoken(french).is_some());
            }
        }
        // Asleep or busy: silent.
        assert_eq!(Outcome::Busy.spoken(true), None);
    }

    #[test]
    fn written_to_telegram_with_the_link() {
        assert_eq!(
            Outcome::Found(song("https://www.shazam.com/track/1")).written(),
            "🎵 C'est « Bohemian Rhapsody », de Queen.\nhttps://www.shazam.com/track/1"
        );
        assert_eq!(
            Outcome::Found(song("")).written(),
            "🎵 C'est « Bohemian Rhapsody », de Queen."
        );
        let others = [
            Outcome::Unknown,
            Outcome::Failed,
            Outcome::Limited,
            Outcome::Busy,
            Outcome::Microphone,
        ];
        for (index, outcome) in others.iter().enumerate() {
            for other in &others[index + 1..] {
                assert_ne!(outcome.written(), other.written());
            }
        }
    }

    #[test]
    fn codes_of_the_column() {
        let codes: Vec<&str> = [
            Outcome::Found(song("")),
            Outcome::Unknown,
            Outcome::Failed,
            Outcome::Limited,
            Outcome::Busy,
            Outcome::Microphone,
        ]
        .iter()
        .map(Outcome::code)
        .collect();
        // The CHECK of migration 0011 lists the same, in 10 characters.
        let check = include_str!("../../nabweb-rs/migrations/0011_songs.sql");
        for code in codes {
            assert!(check.contains(&format!("|{code}")), "{code}");
            assert!(code.len() <= 10, "{code}");
        }
    }

    #[test]
    fn answers_of_nabd() -> Result<()> {
        let uri = "data:audio/vnd.shazam.sig;base64,gCX+yg==";
        assert_eq!(
            signed(&json!({"status": "ok", "signature": uri, "samplems": 10000, "peaks": 42}))?,
            Signed::Signature {
                uri: uri.to_owned(),
                samplems: 10000,
                peaks: 42
            }
        );
        assert_eq!(
            signed(&json!({"status": "error", "class": "StateError", "state": "asleep"}))?,
            Signed::Busy
        );
        assert_eq!(
            signed(&json!({"status": "error", "class": "MicrophoneError", "message": "x"}))?,
            Signed::Microphone
        );
        // Unknown packet (an older nabd), or answers without what is needed.
        for odd in [
            json!({"status": "error", "class": "UnknownPacket"}),
            json!({"status": "ok", "samplems": 10000}),
            json!({"status": "ok", "signature": "https://a.example", "samplems": 1}),
            json!({"status": "ok", "signature": uri, "samplems": -1}),
            json!(null),
        ] {
            assert!(signed(&odd).is_err(), "{odd}");
        }
        Ok(())
    }

    /// A fake nabd answering `song_signature` with `answer` (after a state
    /// packet and an event, as nabd may send meanwhile).
    async fn fake_nabd(answer: Value) -> Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let (reader, mut writer) = stream.into_split();
            writer
                .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\n")
                .await?;
            let mut lines = BufReader::new(reader).lines();
            let line = lines.next_line().await?.unwrap_or_default();
            let packet: Value = serde_json::from_str(&line)?;
            anyhow::ensure!(packet["type"] == "song_signature");
            let mut answer = answer;
            answer["type"] = json!("response");
            answer["request_id"] = packet["request_id"].clone();
            writer
                .write_all(b"{\"type\":\"state\",\"state\":\"recording\"}\n")
                .await?;
            writer.write_all(format!("{answer}\n").as_bytes()).await?;
            anyhow::Ok(())
        });
        Ok(address)
    }

    #[tokio::test]
    async fn signature_asked_of_nabd() -> Result<()> {
        let uri = "data:audio/vnd.shazam.sig;base64,gCX+yg==";
        let address =
            fake_nabd(json!({"status": "ok", "signature": uri, "samplems": 10000, "peaks": 7}))
                .await?;
        assert_eq!(
            signature(&address).await?,
            Signed::Signature {
                uri: uri.to_owned(),
                samplems: 10000,
                peaks: 7
            }
        );
        Ok(())
    }

    #[tokio::test]
    async fn silence_and_refusals_ask_nothing_of_shazam() -> Result<()> {
        // An address that would fail: the service is never reached.
        let http = shazam::client()?;
        let uri = "data:audio/vnd.shazam.sig;base64,gCX+yg==";
        let silence =
            fake_nabd(json!({"status": "ok", "signature": uri, "samplems": 10000, "peaks": 0}))
                .await?;
        assert_eq!(listen(&silence, &http).await, Outcome::Unknown);
        let asleep =
            fake_nabd(json!({"status": "error", "class": "StateError", "state": "asleep"})).await?;
        assert_eq!(listen(&asleep, &http).await, Outcome::Busy);
        let deaf = fake_nabd(json!({"status": "error", "class": "MicrophoneError"})).await?;
        assert_eq!(listen(&deaf, &http).await, Outcome::Microphone);
        Ok(())
    }

    #[tokio::test]
    async fn requests_wait_in_a_short_queue() -> Result<()> {
        let (requests, asked) = Requests::new();
        for chat in 0..WAITING_REQUESTS {
            assert_eq!(requests.ask(i64::try_from(chat)?), Ok(()));
        }
        assert_eq!(requests.ask(99), Err(Full));
        assert_eq!(asked.0.lock().await.recv().await, Some(0));
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn songs_kept_and_card_requests_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_morceaux").await?;
        // Off by default: no request of the row is served.
        assert!(!enabled(&db).await?);
        db.execute("UPDATE nabsongd_config SET asked_at = now()", &[])
            .await?;
        assert_eq!(card_request(&db).await?, None);
        db.execute("UPDATE nabsongd_config SET enabled = true", &[])
            .await?;
        let asked = card_request(&db).await?;
        assert!(asked.is_some());
        // Answered: not served twice; the outcome is one of the CHECK.
        db.execute(
            "UPDATE nabsongd_config SET answered_at = asked_at, outcome = $1",
            &[&Outcome::Microphone.code()],
        )
        .await?;
        assert_eq!(card_request(&db).await?, None);
        // Too old: no request.
        db.execute(
            "UPDATE nabsongd_config SET asked_at = now() - interval '2 minutes'",
            &[],
        )
        .await?;
        assert_eq!(card_request(&db).await?, None);

        for index in 0..=KEPT_SONGS {
            let mut kept = song("https://www.shazam.com/track/1");
            kept.title = format!("Morceau {index}");
            keep(&db, &kept).await?;
        }
        let rows = db
            .query("SELECT title FROM nabsongd_song ORDER BY id DESC", &[])
            .await?;
        assert_eq!(i64::try_from(rows.len())?, KEPT_SONGS);
        let newest: String = rows
            .first()
            .map(|row| row.try_get(0))
            .transpose()?
            .unwrap_or_default();
        assert_eq!(newest, format!("Morceau {KEPT_SONGS}"));
        let oldest: String = rows
            .last()
            .map(|row| row.try_get(0))
            .transpose()?
            .unwrap_or_default();
        assert_eq!(oldest, "Morceau 1");
        Ok(())
    }
}
