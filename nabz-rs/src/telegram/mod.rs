//! Telegram bot of the rabbit (replaces the Python daemon nabtelegramd).
//!
//! The bot polls Telegram (long polling: nothing to open on the network).
//! Its settings card is in nabweb-rs: token, pairing code and accounts are
//! read from its tables; the card signals a change with SIGUSR1
//! (systemctl kill). The rain within the hour near is written to the
//! accounts that asked for it (`/pluie`, 1.24).

pub mod api;
pub mod bot;
pub mod commands;
pub mod real;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use meteofrance::rain::Warning;
use tokio::sync::{broadcast, watch};
use tokio_postgres::Client;

use crate::commands::world::{Common, RealRabbit, World};
use crate::commands::{Channel, WARN_EVERY};
use crate::happenings::{Happening, Happenings};
use crate::nabd::Nabd;
use crate::scheduled::{warned, warnings_due};
use crate::services::{clock, data_path, wait_or_reload};
use api::{Api, TelegramError};
use bot::Bot;
use real::RealTelegram;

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

/// The next rain within the hour told by the Weather service among the
/// `happened`: the others are not for the bot (its long polling is not cut
/// for them). Err: the sender is gone (it lives in `Shared`: never).
async fn next_rain(happened: &mut broadcast::Receiver<Happening>) -> Result<Warning> {
    loop {
        match happened.recv().await {
            Ok(Happening::Rain(warning)) => return Ok(warning),
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => bail!("happenings: closed"),
        }
    }
}

/// Writes the rain within the hour near ([`next_rain`]) to the accounts
/// that asked for it with `/pluie`, the name of the town of the Weather row
/// in it.
async fn write_rain<T: bot::Telegram>(db: &Client, telegram: &mut T, warning: Warning) {
    let rows = db
        .query(
            "SELECT a.chat_id, coalesce(w.location->>'name', '') \
             FROM nabtelegramd_account a, nabweatherd_config w \
             WHERE a.rain_alerts AND w.id = 1",
            &[],
        )
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "reading the accounts alerted of the rain");
            return;
        }
    };
    let zone = crate::services::rabbit_zone();
    for row in rows {
        let (Ok(chat_id), Ok(town)) = (row.try_get::<_, i64>(0), row.try_get::<_, String>(1))
        else {
            continue;
        };
        let text = crate::services::info::weather::rain::written(warning, &town, &zone);
        telegram.reply(chat_id, &text, Vec::new()).await;
    }
}

/// Runs the bot until an unrecoverable error (database or nabd gone).
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    nabd_state: watch::Receiver<Option<String>>,
    common: Common,
    mut reload: watch::Receiver<()>,
    happenings: Happenings,
) -> Result<()> {
    // The rain told by the Weather service (lost while the bot has no
    // token: nobody would read it).
    let mut happened = happenings.subscribe();
    let http = reqwest::Client::builder().build()?;
    // The answers written later (`/journal`).
    let (rabbit, mut later) = RealRabbit::new(Arc::clone(&db), nabd, nabd_state, common)?;
    let mut bot = Bot::new(
        RealTelegram {
            api: Api::new(http.clone(), String::new()),
            db: Arc::clone(&db),
        },
        rabbit,
    );
    let mut current_token = String::new();
    let voices = data_path(nabvoices::VOICES_DIR);
    let mut warned_at: Option<tokio::time::Instant> = None;
    // What the command menu Telegram has was made for: the remote help on
    // or off (its switch, read again at each turn: a change on the card
    // stops the long polling). None until Telegram took one, for a new bot
    // or while it cannot be reached (at boot, nabz does not wait for the
    // network): tried again at each turn, at the pace of the polling
    // (RETRY while Telegram is unreachable).
    let mut menu_sent_for: Option<bool> = None;
    loop {
        let (token, offset) = settings(&db).await?;
        if token.is_empty() {
            wait_or_reload(&mut reload, None).await?;
            // What was told meanwhile is old news.
            happened = happened.resubscribe();
            continue;
        }
        if token != current_token {
            bot.telegram.api = Api::new(http.clone(), token.clone());
            current_token.clone_from(&token);
            menu_sent_for = None;
            tracing::info!("bot ready");
        }
        let remote_help_on = bot.world.remote_help_on().await;
        if menu_due(menu_sent_for, remote_help_on) {
            menu_sent_for = send_menu(&bot.telegram.api, remote_help_on).await;
        }
        // The warnings of the day before, between two long pollings (at
        // most 25 s late): a timer in the select! below would cut the
        // polling, a new TLS connection each time. Before the time of the
        // network, no warning is right.
        if warned_at.is_none_or(|at| at.elapsed() >= WARN_EVERY) && clock::synchronized_since_boot()
        {
            warned_at = Some(tokio::time::Instant::now());
            let prefix = Channel::Telegram.asked_by_prefix();
            let now = jiff::Timestamp::now();
            for warning in warnings_due(&db, prefix, now, &voices).await {
                if bot.warn(&warning).await {
                    warned(&db, warning.message.id).await;
                }
            }
        }
        // A change on the card, or an answer written later, stops the
        // long polling at once (the updates not confirmed come again).
        let updates = tokio::select! {
            updates = bot.telegram.api.get_updates(offset) => updates,
            changed = reload.changed() => { changed?; continue; }
            Some(answer) = later.recv() => { bot.send_later(&answer).await; continue; }
            warning = next_rain(&mut happened) => {
                write_rain(&db, &mut bot.telegram, warning?).await;
                continue;
            }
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

/// Is the menu for `remote_help_on` to be sent? Telegram has none yet
/// (`sent_for` None), or the one of the other position of the switch.
fn menu_due(sent_for: Option<bool>, remote_help_on: bool) -> bool {
    sent_for != Some(remote_help_on)
}

/// Sends the command menu of the bot for `remote_help_on`
/// ([`commands::menu`]) and returns what Telegram then has ([`menu_taken`]).
async fn send_menu(api: &Api, remote_help_on: bool) -> Option<bool> {
    let result = api.set_commands(&commands::menu(remote_help_on)).await;
    match &result {
        Ok(()) => {}
        // The polling of the same turn says it too.
        Err(error @ TelegramError::Unreachable(_)) => {
            tracing::debug!(%error, "setting the command menu, again later")
        }
        Err(error) => tracing::warn!(%error, "setting the command menu"),
    }
    menu_taken(&result, remote_help_on)
}

/// What the menu Telegram has was made for, after sending the one for
/// `remote_help_on`: that one, but None when Telegram could not be reached
/// (sent again at the next turn). A refusal counts as taken: the same menu
/// would be refused again.
fn menu_taken(result: &Result<(), TelegramError>, remote_help_on: bool) -> Option<bool> {
    match result {
        Err(TelegramError::Unreachable(_)) => None,
        _ => Some(remote_help_on),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Telegram unreachable for the first menu, the switch turned off
    /// meanwhile, then Telegram answers: one menu, without the remote help.
    #[test]
    fn menu_sent_once_for_the_switch_of_the_moment() {
        let mut sent_for = None;
        let mut sent = Vec::new();
        let answers = [
            (true, Err(TelegramError::Unreachable("connection"))),
            (false, Ok(())),
            (false, Ok(())),
            (false, Ok(())),
        ];
        for (remote_help_on, answer) in answers {
            if menu_due(sent_for, remote_help_on) {
                if answer.is_ok() {
                    sent.push(commands::menu(remote_help_on));
                }
                sent_for = menu_taken(&answer, remote_help_on);
            }
        }
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].len(), 19);
        assert_eq!(sent_for, Some(false));
        // The switch on again: the full menu.
        assert!(menu_due(sent_for, true));
        // Refused: not sent again.
        let refused = Err(TelegramError::Refused {
            status: 400,
            description: String::new(),
        });
        assert!(!menu_due(menu_taken(&refused, true), true));
    }
}
