//! Client of the message server (the part used by the bot).
//!
//! The server speaks French (texte, nom…): its field names stay in this
//! module. It is reachable from the Internet, so its answers are not trusted
//! blindly: no redirection is followed, every failure is a `VoiceError`.

use std::time::Duration;

use nabvoices::Tone;
use nostr::prelude::PublicKey;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::http::{self, BodyError};
use crate::nostr_hub::RelayUrl;

const API: &str = "/api/v1";
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("server unreachable ({0})")]
    Unreachable(&'static str),
    #[error("HTTP {status}: {detail}")]
    Refused { status: u16, detail: String },
}

/// Settings of the Messages card (table nabmessagesd_config).
#[derive(Debug, Clone, Default)]
pub struct Enrolment {
    pub server_url: String,
    pub token: String,
    pub rabbit_name: String,
}

impl Enrolment {
    pub fn enrolled(&self) -> bool {
        !self.server_url.is_empty() && !self.token.is_empty()
    }
}

pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

impl From<BodyError> for VoiceError {
    fn from(error: BodyError) -> Self {
        VoiceError::Unreachable(match error {
            BodyError::TooLarge => "answer too large",
            BodyError::Interrupted => "download interrupted",
            BodyError::Invalid => "unexpected answer",
        })
    }
}

fn kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection"
    } else {
        "network"
    }
}

async fn check(response: reqwest::Response) -> Result<reqwest::Response, VoiceError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    #[derive(Deserialize)]
    struct Detail {
        detail: serde_json::Value,
    }
    let detail = match http::json_limited::<Detail>(response).await {
        // FastAPI: a text, or a list of validation errors.
        Ok(Detail {
            detail: serde_json::Value::String(text),
        }) => text,
        Ok(Detail {
            detail: serde_json::Value::Array(items),
        }) => items
            .iter()
            .filter_map(|item| item["msg"].as_str())
            .collect::<Vec<_>>()
            .join("; "),
        _ => String::new(),
    };
    Err(VoiceError::Refused {
        status: status.as_u16(),
        detail: detail.chars().take(200).collect(),
    })
}

/// Rabbits that can receive a message: (id, name).
pub async fn list_rabbits(
    http: &reqwest::Client,
    enrolment: &Enrolment,
) -> Result<Vec<(i64, String)>, VoiceError> {
    #[derive(Deserialize)]
    struct Rabbit {
        id: i64,
        nom: String,
    }
    #[derive(Deserialize)]
    struct Answer {
        lapins: Vec<Rabbit>,
    }
    let response = http
        .get(format!("{}{API}/lapins", enrolment.server_url))
        .bearer_auth(&enrolment.token)
        .send()
        .await
        .map_err(|error| VoiceError::Unreachable(kind(&error)))?;
    let answer: Answer = http::json_limited(check(response).await?).await?;
    Ok(answer
        .lapins
        .into_iter()
        .map(|rabbit| (rabbit.id, rabbit.nom))
        .collect())
}

/// The field `ton`: sent only when it is not the normal tone (serde).
fn normal_tone(tone: &Tone) -> bool {
    tone.is_normal()
}

/// The field `ton`: its name (serde).
fn tone_name<S: serde::Serializer>(tone: &Tone, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(tone.as_str())
}

/// Body of `POST /messages`. The tone is sent only when it is not the
/// normal one: a server older than the field still accepts every message
/// said normally (nothing tells how it would treat an unknown field).
#[derive(Debug, Serialize)]
struct NewMessage<'a> {
    texte: &'a str,
    lapins: Option<Vec<i64>>,
    #[serde(
        rename = "ton",
        skip_serializing_if = "normal_tone",
        serialize_with = "tone_name"
    )]
    tone: Tone,
}

/// Writes a message to these rabbits (None: every rabbit), in this tone.
pub async fn send_message(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    text: &str,
    rabbit_ids: Option<Vec<i64>>,
    tone: Tone,
) -> Result<(), VoiceError> {
    let body = NewMessage {
        texte: text,
        lapins: rabbit_ids,
        tone,
    };
    let response = http
        .post(format!("{}{API}/messages", enrolment.server_url))
        .bearer_auth(&enrolment.token)
        .json(&body)
        .send()
        .await
        .map_err(|error| VoiceError::Unreachable(kind(&error)))?;
    check(response).await?;
    Ok(())
}

// ---------- Messages and announcements (Messages and Birthdays services) ----------

/// Largest mp3 accepted from the server.
const MAX_AUDIO_BYTES: u64 = 5 * 1024 * 1024;
/// What the download of an mp3 holds before writing it (not the whole
/// file: the memory of nabz is bounded).
const AUDIO_WRITE_BUFFER: usize = 64 * 1024;
/// Limits of the server (configuration of the message server).
pub const RABBIT_NAME_MAX_LENGTH: usize = 60;

/// A message ready for this rabbit.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: i64,
    pub text: String,
    /// Name of the rabbit that wrote it, "" for the administrator.
    pub sender: String,
}

/// State of an announcement (text said for this rabbit only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synthesis {
    Waiting,
    Ready,
    Failed,
}

async fn get_json<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    path: &str,
) -> Result<T, VoiceError> {
    let response = http
        .get(format!("{}{API}{path}", enrolment.server_url))
        .bearer_auth(&enrolment.token)
        .send()
        .await
        .map_err(|error| VoiceError::Unreachable(kind(&error)))?;
    Ok(http::json_limited(check(response).await?).await?)
}

async fn post_json<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    path: &str,
    body: &impl Serialize,
) -> Result<T, VoiceError> {
    let response = http
        .post(format!("{}{API}{path}", enrolment.server_url))
        .bearer_auth(&enrolment.token)
        .json(body)
        .send()
        .await
        .map_err(|error| VoiceError::Unreachable(kind(&error)))?;
    Ok(http::json_limited(check(response).await?).await?)
}

/// Messages ready for this rabbit and not delivered yet.
pub async fn fetch_messages(
    http: &reqwest::Client,
    enrolment: &Enrolment,
) -> Result<Vec<Message>, VoiceError> {
    #[derive(Deserialize)]
    struct Item {
        id: i64,
        texte: String,
        de: Option<String>,
    }
    #[derive(Deserialize)]
    struct Answer {
        messages: Vec<Item>,
    }
    let answer: Answer = get_json(http, enrolment, "/messages").await?;
    Ok(answer
        .messages
        .into_iter()
        .map(|item| Message {
            id: item.id,
            text: item.texte.chars().take(nabvoices::MAX_TEXT).collect(),
            sender: item
                .de
                .unwrap_or_default()
                .chars()
                .take(RABBIT_NAME_MAX_LENGTH)
                .collect(),
        })
        .collect())
}

/// Why [`download_audio`] failed when the file cannot be written (the
/// card full, or read-only): the service of the voices prepared says it.
pub const AUDIO_NOT_WRITTEN: &str = "cannot write the audio file";

/// Downloads the mp3 of a message (`messages`) or an announcement
/// (`annonces`) to `path`, atomically, at most MAX_AUDIO_BYTES. Written as
/// it arrives, beside `path` (`.part`, removed after a failure or when the
/// download is given up), then renamed: never the whole file in memory,
/// never a part of it at `path`. The path on the server is
/// built here from the number, never taken from an answer.
pub async fn download_audio(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    collection: &str,
    id: i64,
    path: &std::path::Path,
) -> Result<(), VoiceError> {
    const TOO_LARGE: VoiceError = VoiceError::Unreachable("audio file too large");
    const NOT_WRITTEN: VoiceError = VoiceError::Unreachable(AUDIO_NOT_WRITTEN);
    let temporary = PartFile(path.with_extension("part"));
    async {
        let mut response = check(
            http.get(format!(
                "{}{API}/{collection}/{id}/audio",
                enrolment.server_url
            ))
            .bearer_auth(&enrolment.token)
            .send()
            .await
            .map_err(|error| VoiceError::Unreachable(kind(&error)))?,
        )
        .await?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_AUDIO_BYTES)
        {
            return Err(TOO_LARGE);
        }
        let file = tokio::fs::File::create(&temporary.0)
            .await
            .map_err(|_| NOT_WRITTEN)?;
        let mut file = tokio::io::BufWriter::with_capacity(AUDIO_WRITE_BUFFER, file);
        let mut size: u64 = 0;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| VoiceError::from(BodyError::Interrupted))?
        {
            size = size.saturating_add(chunk.len() as u64);
            if size > MAX_AUDIO_BYTES {
                return Err(TOO_LARGE);
            }
            file.write_all(&chunk).await.map_err(|_| NOT_WRITTEN)?;
        }
        file.flush().await.map_err(|_| NOT_WRITTEN)?;
        drop(file);
        tokio::fs::rename(&temporary.0, path)
            .await
            .map_err(|_| NOT_WRITTEN)
    }
    .await
}

/// The part of a download, removed when dropped: after a failure, or when
/// the download is given up (its task stopped) halfway. After the rename,
/// there is nothing left to remove.
struct PartFile(std::path::PathBuf);

impl Drop for PartFile {
    fn drop(&mut self) {
        // A small file, removed at once: not worth a task of its own.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Tells the server the message was handed to the rabbit.
pub async fn acknowledge(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    message_id: i64,
) -> Result<(), VoiceError> {
    let _: serde_json::Value = post_json(
        http,
        enrolment,
        &format!("/messages/{message_id}/remis"),
        &json!({}),
    )
    .await?;
    Ok(())
}

/// Body of `POST /annonces`; the tone as in [`NewMessage`].
#[derive(Debug, Serialize)]
struct NewAnnouncement<'a> {
    texte: &'a str,
    #[serde(
        rename = "ton",
        skip_serializing_if = "normal_tone",
        serialize_with = "tone_name"
    )]
    tone: Tone,
}

/// Asks the server to say a text for this rabbit only, in this tone;
/// returns its id.
pub async fn announce(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    text: &str,
    tone: Tone,
) -> Result<i64, VoiceError> {
    #[derive(Deserialize)]
    struct Answer {
        id: i64,
    }
    let body = NewAnnouncement { texte: text, tone };
    let answer: Answer = post_json(http, enrolment, "/annonces", &body).await?;
    Ok(answer.id)
}

/// State of an announcement and, if it failed, the reason given.
pub async fn announcement_state(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    id: i64,
) -> Result<(Synthesis, String), VoiceError> {
    #[derive(Deserialize)]
    struct Answer {
        statut: String,
        erreur: Option<String>,
    }
    let answer: Answer = get_json(http, enrolment, &format!("/annonces/{id}")).await?;
    let state = match answer.statut.as_str() {
        "attente" | "synthese" => Synthesis::Waiting,
        "pret" => Synthesis::Ready,
        "erreur" => Synthesis::Failed,
        _ => return Err(VoiceError::Unreachable("unknown state")),
    };
    Ok((state, answer.erreur.unwrap_or_default()))
}

// ---------- Doorbell (Messages service) ----------

/// The relays of a doorbell the rabbit listens to, at most.
pub const DOORBELL_MAX_RELAYS: usize = 2;

/// The doorbell of the message server: the key it signs its rings with,
/// and the relays it rings on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doorbell {
    pub server: PublicKey,
    pub relays: Vec<RelayUrl>,
}

/// Gives the server the Nostr key of this rabbit (`PUT /nostr`); returns
/// its doorbell, or None for a server without one (404, 405: older, or
/// without Nostr). Of the relays given, the first
/// [`DOORBELL_MAX_RELAYS`] valid ones are kept (the others are not
/// relays, or are unencrypted beyond the house); none valid, or a key
/// that is not one, is an unexpected answer.
pub async fn register_doorbell(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    rabbit: &PublicKey,
) -> Result<Option<Doorbell>, VoiceError> {
    #[derive(Deserialize)]
    struct Answer {
        cle: String,
        relais: Vec<String>,
    }
    let response = http
        .put(format!("{}{API}/nostr", enrolment.server_url))
        .bearer_auth(&enrolment.token)
        .json(&json!({ "cle": rabbit.to_hex() }))
        .send()
        .await
        .map_err(|error| VoiceError::Unreachable(kind(&error)))?;
    if matches!(response.status().as_u16(), 404 | 405) {
        return Ok(None);
    }
    let answer: Answer = http::json_limited(check(response).await?).await?;
    let server = PublicKey::from_hex(&answer.cle)
        .map_err(|_| VoiceError::Unreachable("invalid doorbell key"))?;
    let mut relays: Vec<RelayUrl> = Vec::new();
    for url in answer.relais.iter().filter_map(|url| RelayUrl::parse(url)) {
        if relays.len() < DOORBELL_MAX_RELAYS && !relays.contains(&url) {
            relays.push(url);
        }
    }
    if relays.is_empty() {
        return Err(VoiceError::Unreachable("no valid doorbell relay"));
    }
    Ok(Some(Doorbell { server, relays }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::Keys;

    fn body(tone: Tone) -> serde_json::Value {
        serde_json::to_value(NewMessage {
            texte: "Coucou",
            lapins: Some(vec![2]),
            tone,
        })
        .unwrap_or_default()
    }

    #[test]
    fn normal_tone_is_not_sent() {
        assert_eq!(
            body(Tone::default()),
            json!({"texte": "Coucou", "lapins": [2]})
        );
    }

    #[test]
    fn other_tones_are_sent() {
        assert_eq!(body(Tone::Enjoue)["ton"], "enjoue");
        assert_eq!(body(Tone::Calme)["ton"], "calme");
    }

    /// The enrolment of a fake server at `url` (its path is not read).
    fn fake_server(url: &str) -> Enrolment {
        Enrolment {
            server_url: url.trim_end_matches('/').to_owned(),
            token: "jeton".to_owned(),
            rabbit_name: "Lapinou".to_owned(),
        }
    }

    /// The names in `folder`, sorted.
    fn files(folder: &std::path::Path) -> anyhow::Result<Vec<String>> {
        let mut names = std::fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<anyhow::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    /// An mp3 at the limit is written whole, with or without its length.
    #[tokio::test]
    async fn audio_written_whole() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("7.mp3");
        let audio: Vec<u8> = (0..MAX_AUDIO_BYTES).map(|index| index as u8).collect();
        for chunked in [false, true] {
            let url = crate::http::tests::serve(audio.clone(), chunked).await?;
            download_audio(&http_client()?, &fake_server(&url), "messages", 7, &path).await?;
            assert!(std::fs::read(&path)? == audio, "chunked: {chunked}");
            assert_eq!(files(folder.path())?, ["7.mp3"]);
        }
        Ok(())
    }

    /// An mp3 beyond the limit is refused, by its length or as it arrives:
    /// nothing left in the folder, an older file at the path kept.
    #[tokio::test]
    async fn audio_too_large_refused() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("annonce-3.mp3");
        let audio = vec![0; MAX_AUDIO_BYTES as usize + 1];
        for chunked in [false, true] {
            let url = crate::http::tests::serve(audio.clone(), chunked).await?;
            let result =
                download_audio(&http_client()?, &fake_server(&url), "annonces", 3, &path).await;
            assert!(
                matches!(result, Err(VoiceError::Unreachable("audio file too large"))),
                "chunked: {chunked}, {result:?}"
            );
            assert!(files(folder.path())?.is_empty(), "chunked: {chunked}");
        }
        std::fs::write(&path, "ancien")?;
        let url = crate::http::tests::serve(audio, true).await?;
        let result =
            download_audio(&http_client()?, &fake_server(&url), "annonces", 3, &path).await;
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&path)?, "ancien");
        assert_eq!(files(folder.path())?, ["annonce-3.mp3"]);
        Ok(())
    }

    /// A download given up halfway (its task stopped while the server is
    /// still sending): no part left in the folder.
    #[tokio::test]
    async fn audio_part_removed_when_given_up() -> anyhow::Result<()> {
        use std::time::Duration;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("7.mp3");
        // 1000 bytes announced, 100 sent: the server then waits.
        let mut answer = b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n".to_vec();
        answer.extend_from_slice(&[0; 100]);
        let url = crate::http::tests::serve_answer(answer).await?;
        let (http, enrolment) = (http_client()?, fake_server(&url));
        let mut download = Box::pin(download_audio(&http, &enrolment, "messages", 7, &path));
        // Until the part is there, then given up.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while files(folder.path())?.is_empty() {
            anyhow::ensure!(tokio::time::Instant::now() < deadline, "no part written");
            let step = tokio::time::timeout(Duration::from_millis(10), &mut download).await;
            anyhow::ensure!(step.is_err(), "the download ended: {step:?}");
        }
        assert_eq!(files(folder.path())?, ["7.part"]);
        drop(download);
        assert!(files(folder.path())?.is_empty());
        Ok(())
    }

    /// An error of the server is told, and nothing is written.
    #[tokio::test]
    async fn audio_refused_by_the_server() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("7.mp3");
        let body = r#"{"detail": "inconnu"}"#;
        let url = crate::http::tests::serve_answer(
            format!(
                "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
        )
        .await?;
        let result =
            download_audio(&http_client()?, &fake_server(&url), "messages", 7, &path).await;
        assert!(
            matches!(&result, Err(VoiceError::Refused { status: 404, detail }) if detail == "inconnu"),
            "{result:?}"
        );
        assert!(files(folder.path())?.is_empty());
        Ok(())
    }

    /// Serves one answer with this status and JSON body; returns its URL
    /// and the request received (head and body), once answered.
    async fn serve_capturing(
        status: &str,
        body: &str,
    ) -> anyhow::Result<(String, tokio::sync::oneshot::Receiver<String>)> {
        use tokio::io::AsyncReadExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", listener.local_addr()?);
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (sender, request) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut received = Vec::new();
            let mut buffer = [0; 1024];
            // The head, then the body by its length.
            loop {
                let text = String::from_utf8_lossy(&received);
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break;
                    }
                }
                match socket.read(&mut buffer).await {
                    Ok(0) | Err(_) => return,
                    Ok(read) => received.extend_from_slice(&buffer[..read]),
                }
            }
            let _ = socket.write_all(answer.as_bytes()).await;
            let _ = socket.shutdown().await;
            let _ = sender.send(String::from_utf8_lossy(&received).into_owned());
        });
        Ok((url, request))
    }

    const SERVER_KEY: &str = "fe5479d9edc7117081e25b4ad434f6ba059b87d536799e5d66e204be1422d317";

    fn doorbell_answer(relays: &[&str]) -> String {
        json!({"cle": SERVER_KEY, "relais": relays}).to_string()
    }

    /// The key of the rabbit is given with its token; the doorbell of the
    /// server comes back.
    #[tokio::test]
    async fn doorbell_registered() -> anyhow::Result<()> {
        let rabbit = Keys::generate().public_key();
        let (url, request) = serve_capturing(
            "200 OK",
            &doorbell_answer(&["wss://relais.example.org", "wss://autre.example.org/nostr"]),
        )
        .await?;
        let doorbell = register_doorbell(&http_client()?, &fake_server(&url), &rabbit).await?;
        assert_eq!(
            doorbell,
            Some(Doorbell {
                server: PublicKey::from_hex(SERVER_KEY)?,
                relays: ["wss://relais.example.org", "wss://autre.example.org/nostr"]
                    .iter()
                    .filter_map(|url| RelayUrl::parse(url))
                    .collect(),
            })
        );
        let request = request.await?;
        assert!(
            request.starts_with("PUT /api/v1/nostr HTTP/1.1\r\n"),
            "{request}"
        );
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer jeton\r\n")
        );
        let body = request.split_once("\r\n\r\n").map_or("", |(_, body)| body);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body)?,
            json!({"cle": rabbit.to_hex()})
        );
        Ok(())
    }

    /// An older server (404, 405): no doorbell, and no error.
    #[tokio::test]
    async fn doorbell_of_an_older_server() -> anyhow::Result<()> {
        for status in ["404 Not Found", "405 Method Not Allowed"] {
            let (url, _) = serve_capturing(status, r#"{"detail": "Not Found"}"#).await?;
            let rabbit = Keys::generate().public_key();
            let doorbell = register_doorbell(&http_client()?, &fake_server(&url), &rabbit).await;
            assert!(matches!(doorbell, Ok(None)), "{status}: {doorbell:?}");
        }
        Ok(())
    }

    /// Of the relays given, only the first two valid ones are kept; none
    /// valid, or a key that is not one, is an error (the rabbit only polls).
    #[tokio::test]
    async fn doorbell_relays_checked() -> anyhow::Result<()> {
        let rabbit = Keys::generate().public_key();
        let given = [
            "https://relais.example.org",
            "ws://relais.example.org",
            "wss://relais.example.org/?x=1",
            "wss://un.example.org",
            "wss://UN.example.org",
            "ws://relais.lan:7777",
            "wss://trois.example.org",
        ];
        let (url, _) = serve_capturing("200 OK", &doorbell_answer(&given)).await?;
        let doorbell = register_doorbell(&http_client()?, &fake_server(&url), &rabbit)
            .await?
            .map(|doorbell| {
                doorbell
                    .relays
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            });
        assert_eq!(
            doorbell,
            Some(vec![
                "wss://un.example.org".to_owned(),
                "ws://relais.lan:7777".to_owned()
            ])
        );
        for answer in [
            doorbell_answer(&["https://relais.example.org", "ws://relais.example.org"]),
            doorbell_answer(&[]),
            json!({"cle": "pas une clé", "relais": ["wss://un.example.org"]}).to_string(),
            json!({"relais": ["wss://un.example.org"]}).to_string(),
        ] {
            let (url, _) = serve_capturing("200 OK", &answer).await?;
            let doorbell = register_doorbell(&http_client()?, &fake_server(&url), &rabbit).await;
            assert!(
                matches!(doorbell, Err(VoiceError::Unreachable(_))),
                "{answer}: {doorbell:?}"
            );
        }
        let (url, _) = serve_capturing("401 Unauthorized", r#"{"detail": "jeton"}"#).await?;
        let doorbell = register_doorbell(&http_client()?, &fake_server(&url), &rabbit).await;
        assert!(matches!(
            doorbell,
            Err(VoiceError::Refused { status: 401, .. })
        ));
        Ok(())
    }

    /// An announcement in the normal tone is the body of 1.7 (a server
    /// older than the field takes it); another tone is named.
    #[test]
    fn tone_of_an_announcement() {
        let body = |tone| {
            serde_json::to_value(NewAnnouncement {
                texte: "Coucou",
                tone,
            })
            .unwrap_or_default()
        };
        assert_eq!(body(Tone::Normal), json!({"texte": "Coucou"}));
        for tone in [Tone::Enjoue, Tone::Calme] {
            assert_eq!(body(tone), json!({"texte": "Coucou", "ton": tone.as_str()}));
        }
    }
}
