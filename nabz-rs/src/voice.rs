//! Client of the message server (the part used by the bot).
//!
//! The server speaks French (texte, nom…): its field names stay in this
//! module. It is reachable from the Internet, so its answers are not trusted
//! blindly: no redirection is followed, every failure is a `VoiceError`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::{self, BodyError};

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

/// How the message server says a message (field `ton`). A server that
/// cannot vary its voice says every message in the normal tone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Normal,
    /// More cheerful (`enjoue`, the French word without its accent).
    Enjoue,
    /// Calmer.
    Calme,
}

impl Tone {
    pub const ALL: [Tone; 3] = [Tone::Normal, Tone::Enjoue, Tone::Calme];

    /// Name on the wire, also used in the data of the Telegram buttons.
    pub fn as_str(self) -> &'static str {
        match self {
            Tone::Normal => "normal",
            Tone::Enjoue => "enjoue",
            Tone::Calme => "calme",
        }
    }

    pub fn from_name(name: &str) -> Option<Tone> {
        Self::ALL.into_iter().find(|tone| tone.as_str() == name)
    }

    fn is_normal(&self) -> bool {
        *self == Tone::Normal
    }
}

/// Body of `POST /messages`. The tone is sent only when it is not the
/// normal one: a server older than the field still accepts every message
/// said normally (nothing tells how it would treat an unknown field).
#[derive(Debug, Serialize)]
struct NewMessage<'a> {
    texte: &'a str,
    lapins: Option<Vec<i64>>,
    #[serde(rename = "ton", skip_serializing_if = "Tone::is_normal")]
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
const MAX_AUDIO_BYTES: usize = 5 * 1024 * 1024;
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
    body: &serde_json::Value,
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
            text: item.texte.chars().take(300).collect(),
            sender: item
                .de
                .unwrap_or_default()
                .chars()
                .take(RABBIT_NAME_MAX_LENGTH)
                .collect(),
        })
        .collect())
}

/// Downloads the mp3 of a message (`messages`) or an announcement
/// (`annonces`) to `path`, atomically, at most MAX_AUDIO_BYTES. The path on
/// the server is built here from the number, never taken from an answer.
pub async fn download_audio(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    collection: &str,
    id: i64,
    path: &std::path::Path,
) -> Result<(), VoiceError> {
    let temporary = path.with_extension("part");
    let result = async {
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
        let audio = http::read_limited(&mut response, MAX_AUDIO_BYTES)
            .await
            .map_err(|error| match error {
                BodyError::TooLarge => VoiceError::Unreachable("audio file too large"),
                other => other.into(),
            })?;
        tokio::fs::write(&temporary, &audio)
            .await
            .map_err(|_| VoiceError::Unreachable("cannot write the audio file"))?;
        tokio::fs::rename(&temporary, path)
            .await
            .map_err(|_| VoiceError::Unreachable("cannot write the audio file"))
    }
    .await;
    let _ = tokio::fs::remove_file(&temporary).await;
    result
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

/// Asks the server to say a text for this rabbit only; returns its id.
pub async fn announce(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    text: &str,
) -> Result<i64, VoiceError> {
    #[derive(Deserialize)]
    struct Answer {
        id: i64,
    }
    let answer: Answer = post_json(http, enrolment, "/annonces", &json!({ "texte": text })).await?;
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn tone_names() {
        for tone in Tone::ALL {
            assert_eq!(Tone::from_name(tone.as_str()), Some(tone));
            assert_eq!(serde_json::to_value(tone).ok(), Some(json!(tone.as_str())));
        }
        assert_eq!(Tone::from_name("Enjoue"), None);
        assert_eq!(Tone::from_name("enjoué"), None);
        assert_eq!(Tone::from_name(""), None);
    }
}
