//! Telegram bot of the rabbit (replaces the Python daemon nabtelegramd).
//!
//! The bot polls Telegram (long polling: nothing to open on the network).
//! Its settings card stays in pynab (Django app nabtelegramd): token,
//! pairing code and accounts are read from its tables; the card signals a
//! change with SIGUSR1 (systemctl kill, nabcommon/services.py).

pub mod api;
pub mod bot;
pub mod commands;
pub mod health;
pub mod world;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::nabd::Nabd;
use crate::services::wait_or_reload;
use api::Api;
use bot::Bot;
use world::RealWorld;

const RETRY: Duration = Duration::from_secs(60);

async fn settings(db: &Client) -> Result<(String, Option<i64>)> {
    let row = db
        .query_opt(
            "SELECT token, update_offset FROM nabtelegramd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) => (row.try_get(0)?, row.try_get(1)?),
        None => (String::new(), None),
    })
}

/// Runs the bot until an unrecoverable error (database or nabd gone).
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    nabd_state: watch::Receiver<Option<String>>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let http = reqwest::Client::builder().build()?;
    let mut bot = Bot::new(RealWorld {
        api: Api::new(http.clone(), String::new()),
        db: Arc::clone(&db),
        nabd,
        nabd_state,
        voice_http: crate::voice::http_client()?,
        choreographies: crate::choreographies::Library::default(),
    });
    let mut current_token = String::new();
    loop {
        let (token, offset) = settings(&db).await?;
        if token.is_empty() {
            wait_or_reload(&mut reload, None).await?;
            continue;
        }
        if token != current_token {
            bot.world.api = Api::new(http.clone(), token.clone());
            if let Err(error) = bot.world.api.set_commands(&commands::Command::menu()).await {
                tracing::warn!(%error, "setting the command menu");
            }
            current_token.clone_from(&token);
            tracing::info!("bot ready");
        }
        // A change on the card stops the long polling at once.
        let updates = tokio::select! {
            updates = bot.world.api.get_updates(offset) => updates,
            changed = reload.changed() => { changed?; continue; }
        };
        match updates {
            Ok(updates) => {
                for update in &updates {
                    // The token may have changed during the long polling:
                    // these updates belong to the former bot. The offset is
                    // saved before acting: a command (reboot…) is never
                    // played twice.
                    let saved = db
                        .execute(
                            "UPDATE nabtelegramd_config SET update_offset = $1 \
                             WHERE id = 1 AND token = $2",
                            &[&(update.update_id + 1), &token],
                        )
                        .await?;
                    if saved == 0 {
                        break;
                    }
                    bot.handle(update).await;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "telegram");
                wait_or_reload(&mut reload, Some(RETRY)).await?;
            }
        }
    }
}
