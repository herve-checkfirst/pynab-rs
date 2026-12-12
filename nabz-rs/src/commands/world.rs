//! The rabbit as the commands see it: the [`World`] trait (a fake one in
//! the tests, `desk/tests.rs`), and [`RealRabbit`], the real one
//! (PostgreSQL, nabd, the message server and its voice, the clock,
//! Météo-France, the warren), the same for every channel.

use std::sync::Arc;

use jiff::Timestamp;
use serde_json::Value;
use tokio::sync::watch;
use tokio_postgres::Client;

use super::health;
use crate::actions::{PodcastRefusal, Radio, WeatherRefusal};
use crate::choreographies::Library;
use crate::db::enrolment;
use crate::messages::Speaker;
use crate::nabd::Nabd;
use crate::voice::{self, Enrolment, Tone};
use crate::warren::AskedEars;
use crate::warren::family::Effect;
use crate::weather_query::{self, Answer, WeatherQueries};

/// What became of a text to say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Said {
    /// It waits for its turn.
    #[default]
    Queued,
    /// Too many texts already wait: not said.
    Busy,
    /// The rabbit has no voice: it is not enrolled on a message server.
    NoVoice,
}

/// The rabbit, its database and its servers. Errors are the French
/// sentence to answer.
#[allow(async_fn_in_trait)] // used with static dispatch only
pub trait World {
    fn now(&self) -> Timestamp;
    /// The choreographies saved in the web page, and their usages.
    fn choreographies(&self) -> &Library;
    /// The podcasts with an episode: (feed id, name).
    async fn podcasts(&mut self) -> Result<Vec<(i32, String)>, String>;
    /// The packet that plays the episode of a podcast.
    async fn podcast(&mut self, feed_id: i32, expiration: &str) -> Result<Value, String>;
    /// The radios of the NFC tags.
    async fn radios(&mut self) -> Result<Vec<Radio>, String>;
    async fn send_nabd(&mut self, packet: Value);
    /// Overrides the sleep schedule of the clock (true: stay asleep) until
    /// the schedule agrees, as the sleep tag does: otherwise the clock
    /// undoes a sleep or a wakeup ordered outside the schedule.
    async fn override_schedule(&mut self, asleep: bool);
    /// Asks the weather service to say the forecast of today, then of
    /// tomorrow, as the voice commands do; Err: why it cannot (no place).
    async fn say_weather(&mut self) -> Result<(), String>;
    /// The weather of a city or of a day (`/meteo Moscou dimanche`): the
    /// answer to write at once, and the forecast to say, if any.
    async fn weather_of(&mut self, question: &str) -> Answer;
    async fn rabbit_name(&mut self) -> String;
    async fn health_text(&mut self) -> String;
    /// Rabbits enrolled on the message server: (id, name); Err: why not.
    async fn voice_rabbits(&mut self) -> Result<Vec<(i64, String)>, String>;
    async fn send_voice_message(
        &mut self,
        text: &str,
        rabbit_ids: Option<Vec<i64>>,
        tone: Tone,
    ) -> Result<(), String>;
    /// The ears to these positions, as if moved by hand (the family
    /// follows): the warren's, offered on Nostr only.
    fn move_ears(&mut self, left: u8, right: u8) -> Result<(), String>;
    /// The wink that greets a person's text (Nostr).
    async fn wink(&mut self);
    /// « Les lire à voix haute », in the warren row: are the texts of the
    /// people said aloud?
    fn says_texts(&self) -> bool;
    /// Has the rabbit say `text` with the voice of the message server,
    /// after the texts waiting. Never logged.
    async fn say(&mut self, text: String) -> Said;
}

/// What the real rabbits of the channels have in common, made once by
/// `main.rs`: the texts to say (one queue for nabz), the questions to
/// Météo-France (their places kept a day, their limit of 10 an hour), the
/// ears asked of the warren. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Common {
    pub speaker: Speaker,
    pub weather: Arc<WeatherQueries>,
    pub ears: AskedEars,
}

/// The real rabbit.
pub struct RealRabbit {
    pub db: Arc<Client>,
    pub nabd: Arc<Nabd>,
    pub nabd_state: watch::Receiver<Option<String>>,
    pub voice_http: reqwest::Client,
    pub choreographies: Library,
    pub common: Common,
    /// « Les lire à voix haute » (the people's service keeps it up to date).
    pub says_texts: bool,
}

impl RealRabbit {
    pub fn new(
        db: Arc<Client>,
        nabd: Arc<Nabd>,
        nabd_state: watch::Receiver<Option<String>>,
        common: Common,
    ) -> reqwest::Result<RealRabbit> {
        Ok(RealRabbit {
            db,
            nabd,
            nabd_state,
            voice_http: voice::http_client()?,
            choreographies: Library::default(),
            common,
            says_texts: false,
        })
    }

    async fn enrolled(&self) -> Result<Enrolment, String> {
        let enrolment = enrolment(&self.db).await;
        if enrolment.enrolled() {
            Ok(enrolment)
        } else {
            Err("Ce lapin n'est pas inscrit sur un serveur de messages (ligne Messages de la page Services du lapin).".to_owned())
        }
    }
}

impl World for RealRabbit {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn choreographies(&self) -> &Library {
        &self.choreographies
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

    async fn radios(&mut self) -> Result<Vec<Radio>, String> {
        crate::actions::radios(&self.db)
            .await
            .map_err(|_| "Je n'arrive pas à lire les radios du lapin.".to_owned())
    }

    async fn send_nabd(&mut self, packet: Value) {
        if let Err(error) = self.nabd.send(&packet).await {
            tracing::error!(%error, "sending to nabd");
        }
    }

    async fn override_schedule(&mut self, asleep: bool) {
        crate::actions::override_schedule(&self.db, asleep).await;
    }

    async fn say_weather(&mut self) -> Result<(), String> {
        crate::actions::say_weather(&self.db, &self.nabd)
            .await
            .map_err(|refusal| match refusal {
                WeatherRefusal::NoPlace => "La météo n'est pas réglée : choisis une ville dans la ligne Météo de la page Services du lapin.".to_owned(),
                WeatherRefusal::Unreadable => "Je n'arrive pas à lire les réglages de la météo du lapin.".to_owned(),
            })
    }

    async fn weather_of(&mut self, question: &str) -> Answer {
        let today = crate::services::local_now().date();
        let query = weather_query::parse(question, today);
        let rabbit = weather_query::rabbit(&self.db).await;
        self.common.weather.answer(&query, &rabbit, today).await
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

    fn move_ears(&mut self, left: u8, right: u8) -> Result<(), String> {
        if self.common.ears.ask(left, right) {
            Ok(())
        } else {
            Err("La Garenne n'est pas encore prête : réessaie dans un moment.".to_owned())
        }
    }

    async fn wink(&mut self) {
        match crate::warren::rabbit::packets(&Effect::Wink) {
            Ok(packets) => {
                for packet in packets {
                    self.send_nabd(packet).await;
                }
            }
            Err(error) => tracing::warn!(%error, "the wink"),
        }
    }

    fn says_texts(&self) -> bool {
        self.says_texts
    }

    async fn say(&mut self, text: String) -> Said {
        if !enrolment(&self.db).await.enrolled() {
            return Said::NoVoice;
        }
        match self.common.speaker.say(text) {
            Ok(()) => Said::Queued,
            Err(_) => Said::Busy,
        }
    }
}
