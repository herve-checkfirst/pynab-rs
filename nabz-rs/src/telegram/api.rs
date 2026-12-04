//! Minimal client of the Telegram Bot API (<https://core.telegram.org/bots/api>).
//!
//! The token is part of every URL: errors never carry the URL (reqwest
//! errors are reduced to their kind).

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Long polling: Telegram keeps `getUpdates` open until a message comes.
pub const LONG_POLL: Duration = Duration::from_secs(25);
const TIMEOUT: Duration = Duration::from_secs(15);

/// Inline buttons: rows of (label, callback data).
pub type Buttons = Vec<Vec<(String, String)>>;

#[derive(Debug, thiserror::Error)]
pub enum TelegramError {
    #[error("Telegram unreachable ({0})")]
    Unreachable(&'static str),
    #[error("Telegram refused the request (HTTP {status}): {description}")]
    Refused { status: u16, description: String },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
    pub callback_query: Option<CallbackQuery>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub chat: Chat,
    pub from: Option<User>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct User {
    pub id: i64,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    pub message: Option<Message>,
    pub data: Option<String>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

/// What went wrong, without the URL (hence without the token).
fn kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection"
    } else if error.is_decode() {
        "unreadable answer"
    } else {
        "network"
    }
}

#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    token: String,
}

impl Api {
    pub fn new(http: reqwest::Client, token: String) -> Self {
        Self { http, token }
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<T, TelegramError> {
        let url = format!("https://api.telegram.org/bot{}/{method}", self.token);
        let response = self
            .http
            .post(url)
            .json(&params)
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| TelegramError::Unreachable(kind(&error)))?;
        let status = response.status().as_u16();
        let envelope: Envelope<T> = response
            .json()
            .await
            .map_err(|error| TelegramError::Unreachable(kind(&error)))?;
        match (envelope.ok, envelope.result) {
            (true, Some(result)) => Ok(result),
            _ => Err(TelegramError::Refused {
                status,
                description: envelope.description.unwrap_or_default(),
            }),
        }
    }

    /// Messages and button presses from `offset` on (waits up to LONG_POLL).
    pub async fn get_updates(&self, offset: Option<i64>) -> Result<Vec<Update>, TelegramError> {
        self.call(
            "getUpdates",
            json!({
                "offset": offset,
                "timeout": LONG_POLL.as_secs(),
                "allowed_updates": ["message", "callback_query"],
            }),
            LONG_POLL + TIMEOUT,
        )
        .await
    }

    /// Plain text (no Markdown: nothing in the text is interpreted), with
    /// optional inline buttons.
    pub async fn send_message(
        &self,
        chat_id: i64,
        text: &str,
        buttons: &Buttons,
    ) -> Result<(), TelegramError> {
        let text: String = text.chars().take(4000).collect();
        let mut params = json!({ "chat_id": chat_id, "text": text });
        if !buttons.is_empty() {
            let keyboard: Vec<Vec<Value>> = buttons
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|(label, data)| json!({ "text": label, "callback_data": data }))
                        .collect()
                })
                .collect();
            params["reply_markup"] = json!({ "inline_keyboard": keyboard });
        }
        self.call::<Value>("sendMessage", params, TIMEOUT).await?;
        Ok(())
    }

    /// Stops the spinner of a pressed button.
    pub async fn answer_callback(&self, callback_id: &str) -> Result<(), TelegramError> {
        self.call::<Value>(
            "answerCallbackQuery",
            json!({ "callback_query_id": callback_id }),
            TIMEOUT,
        )
        .await?;
        Ok(())
    }

    /// The command menu shown by Telegram: [(command, description)].
    pub async fn set_commands(&self, commands: &[(&str, &str)]) -> Result<(), TelegramError> {
        let commands: Vec<Value> = commands
            .iter()
            .map(|(command, description)| json!({ "command": command, "description": description }))
            .collect();
        self.call::<Value>("setMyCommands", json!({ "commands": commands }), TIMEOUT)
            .await?;
        Ok(())
    }
}
