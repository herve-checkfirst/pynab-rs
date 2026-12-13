//! The real Telegram of the bot: its API, and the tables of the Django
//! app nabtelegramd (its accounts, its pairing code).

use std::sync::Arc;

use jiff::Timestamp;
use tokio_postgres::Client;

use super::api::{Api, Buttons};
use super::bot::Telegram;

pub struct RealTelegram {
    pub api: Api,
    pub db: Arc<Client>,
}

impl Telegram for RealTelegram {
    async fn reply(&mut self, chat_id: i64, text: &str, buttons: Buttons) -> bool {
        match self.api.send_message(chat_id, text, &buttons).await {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(%error, "sending a Telegram message");
                false
            }
        }
    }

    async fn answer_callback(&mut self, callback_id: &str) {
        // A button too old is refused by Telegram: the press still counts.
        let _ = self.api.answer_callback(callback_id).await;
    }

    async fn is_paired(&mut self, chat_id: i64) -> bool {
        self.db
            .query_opt(
                "SELECT 1 FROM nabtelegramd_account WHERE chat_id = $1",
                &[&chat_id],
            )
            .await
            .inspect_err(|error| tracing::warn!(%error, "reading accounts"))
            .is_ok_and(|row| row.is_some())
    }

    async fn pairing_code(&mut self) -> (String, Option<Timestamp>) {
        let code = async {
            let row = self
                .db
                .query_opt(
                    "SELECT pairing_code, pairing_expires FROM nabtelegramd_config WHERE id = 1",
                    &[],
                )
                .await?;
            Ok::<_, tokio_postgres::Error>(match row {
                Some(row) => (row.try_get(0)?, row.try_get(1)?),
                None => (String::new(), None),
            })
        };
        match code.await {
            Ok(code) => code,
            Err(error) => {
                tracing::warn!(%error, "reading the pairing code");
                (String::new(), None)
            }
        }
    }

    async fn consume_pairing_code(&mut self, code: &str) -> bool {
        self.db
            .execute(
                "UPDATE nabtelegramd_config SET pairing_code = '' WHERE id = 1 AND pairing_code = $1",
                &[&code],
            )
            .await
            .is_ok_and(|rows| rows == 1)
    }

    async fn add_account(&mut self, chat_id: i64, name: &str) {
        let result = self
            .db
            .execute(
                "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES ($1, $2, now()) \
                 ON CONFLICT (chat_id) DO NOTHING",
                &[&chat_id, &name],
            )
            .await;
        if let Err(error) = result {
            tracing::error!(%error, "saving an account");
        }
    }
}
