//! The real `World` of the bot: Telegram, PostgreSQL (tables of the
//! Django app nabtelegramd and nabmessagesd), nabd and the message server.

use std::sync::Arc;

use jiff::Timestamp;
use serde_json::Value;
use tokio::sync::watch;
use tokio_postgres::Client;

use super::api::{Api, Buttons};
use super::bot::World;
use super::health;
use crate::actions::{PodcastRefusal, WeatherRefusal};
use crate::choreographies::Library;
use crate::db::enrolment;
use crate::nabd::Nabd;
use crate::voice::{self, Enrolment, Tone};

pub struct RealWorld {
    pub api: Api,
    pub db: Arc<Client>,
    pub nabd: Arc<Nabd>,
    pub nabd_state: watch::Receiver<Option<String>>,
    pub voice_http: reqwest::Client,
    pub choreographies: Library,
}

impl RealWorld {
    async fn enrolled(&self) -> Result<Enrolment, String> {
        let enrolment = enrolment(&self.db).await;
        if enrolment.enrolled() {
            Ok(enrolment)
        } else {
            Err("Ce lapin n'est pas enrôlé sur un serveur de messages (ligne Messages de la page Services du lapin).".to_owned())
        }
    }
}

impl World for RealWorld {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn choreographies(&self) -> &Library {
        &self.choreographies
    }

    async fn reply(&mut self, chat_id: i64, text: &str, buttons: Buttons) {
        if let Err(error) = self.api.send_message(chat_id, text, &buttons).await {
            tracing::warn!(%error, "sending a Telegram message");
        }
    }

    async fn answer_callback(&mut self, callback_id: &str) {
        // A button too old is refused by Telegram: the press still counts.
        let _ = self.api.answer_callback(callback_id).await;
    }

    async fn send_nabd(&mut self, packet: Value) {
        if let Err(error) = self.nabd.send(&packet).await {
            tracing::error!(%error, "sending to nabd");
        }
    }

    async fn podcasts(&mut self) -> Result<Vec<(i32, String)>, String> {
        crate::actions::podcasts(&self.db)
            .await
            .map_err(|_| "Je n'arrive pas à lire les podcasts du lapin.".to_owned())
    }

    async fn podcast(&mut self, feed_id: i32, expiration: &str) -> Result<Value, String> {
        crate::actions::podcast(&self.db, feed_id, expiration)
            .await
            .map_err(|refusal| {
                match refusal {
                    PodcastRefusal::Unreadable => "Je n'arrive pas à lire les podcasts du lapin.",
                    PodcastRefusal::Unknown => "Ce podcast n'est plus suivi par le lapin.",
                    PodcastRefusal::NotDownloaded => "Ce podcast n'a plus d'épisode.",
                }
                .to_owned()
            })
    }

    async fn say_weather(&mut self) -> Result<(), String> {
        crate::actions::say_weather(&self.db, &self.nabd)
            .await
            .map_err(|refusal| match refusal {
                WeatherRefusal::NoPlace => "La météo n'est pas réglée : choisis une ville dans la ligne Météo de la page Services du lapin.".to_owned(),
                WeatherRefusal::Unreadable => "Je n'arrive pas à lire les réglages de la météo du lapin.".to_owned(),
            })
    }

    async fn override_schedule(&mut self, asleep: bool) {
        crate::actions::override_schedule(&self.db, asleep).await;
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

    async fn rabbit_name(&mut self) -> String {
        let name = enrolment(&self.db).await.rabbit_name;
        if name.is_empty() {
            std::fs::read_to_string("/etc/hostname")
                .map(|host| host.trim().to_owned())
                .unwrap_or_else(|_| "Nabaztag".to_owned())
        } else {
            name
        }
    }

    async fn health_text(&mut self) -> String {
        let figures =
            tokio::task::spawn_blocking(|| health::read_health(std::path::Path::new("/")))
                .await
                .unwrap_or_default();
        let state = self.nabd_state.borrow().clone();
        health::format_health(&figures, &self.rabbit_name().await, state.as_deref())
    }

    async fn voice_rabbits(&mut self) -> Result<Vec<(i64, String)>, String> {
        let enrolment = self.enrolled().await?;
        voice::list_rabbits(&self.voice_http, &enrolment)
            .await
            .map_err(|error| format!("Serveur de messages indisponible : {error}"))
    }

    async fn send_voice_message(
        &mut self,
        text: &str,
        rabbit_ids: Option<Vec<i64>>,
        tone: Tone,
    ) -> Result<(), String> {
        let enrolment = self.enrolled().await?;
        voice::send_message(&self.voice_http, &enrolment, text, rabbit_ids, tone)
            .await
            .map_err(|error| error.to_string())
    }
}
