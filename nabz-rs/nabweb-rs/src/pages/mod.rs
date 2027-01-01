//! The pages and their JSON views, one module per Django view module (or
//! per family of twin cards).

pub mod applis;
pub mod automations;
pub mod backup;
pub mod birthdays;
pub mod books;
pub mod cadavres;
pub mod census;
pub mod choreographies;
pub mod climate;
pub mod clock;
pub mod eightball;
pub mod externes;
pub mod frequency;
pub mod gestures;
pub mod help;
pub mod home;
pub mod librivox;
pub mod login;
pub mod mastodon;
pub mod messages;
pub mod micro;
pub mod mqtt;
pub mod nabblockly;
pub mod nabz;
pub mod offers;
pub mod podcasts;
pub mod presence;
pub mod radio_directory;
pub mod radios;
pub mod restore;
pub mod rfid;
pub mod scheduled;
pub mod search;
pub mod songs;
pub mod speaker;
pub mod ssh;
pub mod ssh_access;
pub mod system;
pub mod system_update;
pub mod tags;
pub mod telegram;
pub mod tool_log;
pub mod upgrade;
pub mod warren;
pub mod weather;

use std::time::Duration;

use jiff::Timestamp;

use crate::app::{App, AppError};

/// The kind of a message of a card, and the class of its alert
/// (nabz.css).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    Ok,
    Warn,
    Bad,
}

impl Alert {
    /// The class of its `.alert`.
    pub fn class(self) -> &'static str {
        match self {
            Alert::Ok => "ok",
            Alert::Warn => "warn",
            Alert::Bad => "bad",
        }
    }

    /// Its role: a refusal or a failure is announced at once, the others
    /// politely.
    pub fn role(self) -> &'static str {
        match self {
            Alert::Bad => "alert",
            Alert::Ok | Alert::Warn => "status",
        }
    }
}

/// What the action just done on a card gave, shown once
/// (`data-card-message`).
#[derive(Debug)]
pub struct Message {
    pub kind: Alert,
    pub text: String,
}

impl Message {
    pub fn ok(text: impl Into<String>) -> Message {
        Message {
            kind: Alert::Ok,
            text: text.into(),
        }
    }

    pub fn bad(text: impl Into<String>) -> Message {
        Message {
            kind: Alert::Bad,
            text: text.into(),
        }
    }
}

/// How often a card that asked nabz looks for its answer.
const CARD_POLL: Duration = Duration::from_millis(500);

/// A button of a card that asks nabz and waits for its answer: `ask`, an
/// UPDATE of the row that returns the time of the request, then the
/// service `service` reloaded (SIGUSR1); then `answered`, a SELECT whose
/// first column says whether nabz answered the request `$1`, read every
/// [`CARD_POLL`] for `wait` at most. Its row once answered; None if nabz
/// did not answer in time (it serves a request only within
/// [`nabweb_settings::CARD_REQUEST_VALIDITY`]). The pooled connection goes
/// back between two readings.
pub async fn ask_nabz(
    app: &App,
    service: &str,
    ask: &str,
    answered: &str,
    wait: Duration,
) -> Result<Option<tokio_postgres::Row>, AppError> {
    let asked: Timestamp = {
        let db = app.db.client().await?;
        db.query_one(ask, &[]).await?.try_get(0)?
    };
    app.privileged.reload(service).await;
    let answer = async {
        loop {
            tokio::time::sleep(CARD_POLL).await;
            let db = app.db.client().await?;
            let row = db.query_one(answered, &[&asked]).await?;
            if row.try_get::<_, bool>(0)? {
                return Ok::<_, AppError>(row);
            }
        }
    };
    tokio::time::timeout(wait, answer).await.ok().transpose()
}
