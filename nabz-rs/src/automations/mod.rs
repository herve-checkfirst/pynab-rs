//! Automations (n8n, Node-RED, Home Assistant without MQTT, Make…), both
//! ways, set in the row Automations of the Connections page (table
//! nabautomationsd_config of nabweb-rs, migration 0019):
//!
//! - [`webhook`]: the rabbit sends its events (button, tags, gestures,
//!   Welcome home, alerts of the Room, falling asleep and waking up) to the
//!   address of the automation, in JSON, each one signed (HMAC-SHA256 of a
//!   secret made by the card, with the time, so that a replay later than 5
//!   minutes is refused, and an identifier to drop one sooner);
//! - [`api`]: the automation drives the rabbit through an HTTP address of
//!   the rabbit (behind nginx, as the interface), protected by a token, with
//!   the same commands as MQTT (`crate::control`). Off by default.

pub mod api;
pub mod webhook;

use anyhow::Result;
use tokio_postgres::Client;

/// The row Automations.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The switch of the row: nothing is sent nor obeyed without it.
    pub enabled: bool,
    /// Where the events go (empty: nowhere).
    pub webhook_url: String,
    /// The key of their signature (hexadecimal, made by the card).
    pub webhook_secret: String,
    /// The HTTP address obeys (off by default).
    pub commands: bool,
    /// SHA-256 (hexadecimal) of the token of the HTTP address; the token
    /// itself is not kept.
    pub token_hash: String,
    /// The command `reboot` is obeyed (off by default).
    pub allow_reboot: bool,
}

/// Without the secret nor the hash of the token, which a log must never
/// show.
impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("enabled", &self.enabled)
            .field("webhook_url", &self.webhook_url)
            .field("webhook_secret", &hidden(&self.webhook_secret))
            .field("commands", &self.commands)
            .field("token_hash", &hidden(&self.token_hash))
            .field("allow_reboot", &self.allow_reboot)
            .finish()
    }
}

/// How a secret is shown in a log: whether there is one, never what.
fn hidden(secret: &str) -> &'static str {
    if secret.is_empty() { "" } else { "…" }
}

/// The row as it stands (its defaults without one: nothing on).
pub async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_opt(
            "SELECT enabled, webhook_url, webhook_secret, commands, token_hash, allow_reboot \
             FROM nabautomationsd_config WHERE id = 1",
            &[],
        )
        .await?;
    let Some(row) = row else {
        return Ok(Settings::default());
    };
    Ok(Settings {
        enabled: row.try_get(0)?,
        webhook_url: row.try_get(1)?,
        webhook_secret: row.try_get(2)?,
        commands: row.try_get(3)?,
        token_hash: row.try_get(4)?,
        allow_reboot: row.try_get(5)?,
    })
}
