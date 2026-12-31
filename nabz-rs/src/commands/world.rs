//! The rabbit as the commands see it: the [`World`] trait (a fake one in
//! the tests, `desk/tests.rs`), and [`RealRabbit`], the real one
//! (PostgreSQL, nabd, the message server and its voice, the clock,
//! Météo-France, the warren), the same for every channel.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use nabvoices::Tone;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_postgres::Client;

use super::health;
use super::remote::{self, Request};
use super::{Gift, NOT_IN_THE_FAMILY, REMOTE_HELP_OFF};
use crate::actions::{PodcastRefusal, Radio, WeatherRefusal};
use crate::choreographies::Library;
use crate::db::enrolment;
use crate::messages::Speaker;
use crate::nabd::Nabd;
use crate::scheduled::{self, Scheduled};
use crate::voice::{self, Enrolment};
use crate::warren::family::Effect;
use crate::warren::protocol::Signal;
use crate::warren::{Ask, Asks, Household, NotGiven, share};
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
    /// Has the rabbit had the time of the network since it started? Before,
    /// its clock is that of its last stop (no battery): « demain » would
    /// be the wrong day.
    fn clock_set(&self) -> bool;
    /// Is the rabbit enrolled on a message server (a voice to say a
    /// scheduled message)?
    async fn voice_enrolled(&mut self) -> bool;
    /// The time zone of the rabbit (the days and hours of `/programmer`).
    fn zone(&self) -> TimeZone;
    /// The choreographies saved in the web page, and their usages.
    fn choreographies(&self) -> &Library;
    /// The podcasts with an episode: (feed id, name).
    async fn podcasts(&mut self) -> Result<Vec<(i32, String)>, String>;
    /// The packet that plays the episode of a podcast.
    async fn podcast(&mut self, feed_id: i32, expiration: &str) -> Result<Value, String>;
    /// The radios of the list.
    async fn radios(&mut self) -> Result<Vec<Radio>, String>;
    /// The audio books of the library: (number at LibriVox, title), by
    /// title.
    async fn books(&mut self) -> Result<Vec<(i32, String)>, String>;
    /// Is the rabbit asleep (as nabd says)? What it would play is refused
    /// then ([`ASLEEP`], `Command::needs_awake`).
    fn asleep(&self) -> bool;
    async fn send_nabd(&mut self, packet: Value);
    /// Sleeps (true) or wakes up now, as every channel does
    /// ([`crate::actions::sleep_now`]).
    async fn sleep_now(&mut self, asleep: bool);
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
    /// Has this rabbit say `text` in `tone` at `at`, for `asked_by`
    /// (`scheduled::add`); Err: why not.
    async fn schedule(
        &mut self,
        text: &str,
        tone: Tone,
        at: Timestamp,
        asked_by: &str,
    ) -> Result<(), String>;
    /// The messages `asked_by` scheduled, not said yet, the soonest first.
    async fn scheduled(&mut self, asked_by: &str) -> Result<Vec<Scheduled>, String>;
    /// Cancels the message `id` of `asked_by`: whether it was still to say.
    async fn unschedule(&mut self, id: i32, asked_by: &str) -> Result<bool, String>;
    /// Has the rabbit listen to the song around it, for `asked_by` (the
    /// answer is written to them later: Telegram only); Err: why not.
    async fn listen_song(&mut self, asked_by: &str) -> Result<(), String>;
    /// The family of this rabbit (its other rabbits by name); Err: why
    /// not.
    async fn family(&mut self) -> Result<Household, String>;
    /// Sends `gift` to the member `to` (her key in hexadecimal; None: every
    /// other member), through the warren; Err: why not.
    async fn give(&mut self, gift: &Gift, to: Option<&str>) -> Result<(), String>;
    /// Is the box « Aide à distance » of the warren row ticked?
    async fn remote_help_on(&mut self) -> bool;
    /// The remote help does `request` for `asked_by` (checked again, kept
    /// in the row, written for root, `commands::remote`); Err: why not.
    async fn remote_help(&mut self, request: Request, asked_by: &str) -> Result<(), String>;
    /// Asks root for the last errors of the rabbit, for `asked_by`, as the
    /// other actions of the remote help ([`World::remote_help`]); their
    /// text (`commands::journal`) comes later, in a [`Later`], not to hold
    /// the other messages while root reads the journal. Err: why not.
    async fn remote_journal(&mut self, asked_by: &str) -> Result<(), String>;
}

/// An answer written later to the person who asked (`/journal`): who
/// (`asked_by`, as the channel gives it) and the text.
#[derive(Debug)]
pub struct Later {
    pub asked_by: String,
    pub text: String,
}

/// The answer to what the rabbit does not do asleep (`/radio`, `/podcast`,
/// `/morceau`…: `Command::needs_awake`).
pub const ASLEEP: &str = "Le lapin dort : réveille-le d'abord (/reveiller).";

/// The warren is not running (its row off, the clock not set yet).
const WARREN_NOT_READY: &str = "La Garenne n'est pas encore prête : réessaie dans un moment.";
/// The rabbits of the family could not be read.
const FAMILY_UNREADABLE: &str = "Je n'arrive pas à lire la famille du lapin : réessaie plus tard.";
/// The remote help could not be asked of root.
const REMOTE_HELP_FAILED: &str =
    "Je n'arrive pas à transmettre la demande : réessaie plus tard, ou redémarre le lapin.";
/// The last errors could not be read (root did not answer, or failed).
const JOURNAL_FAILED: &str =
    "Je n'arrive pas à lire le journal du lapin : réessaie dans quelques minutes.";
/// `/journal` asked again too soon ([`JOURNAL_EVERY`]).
const JOURNAL_TOO_SOON: &str = "Je viens de lire le journal du lapin : réessaie dans une minute.";
/// Root reads the journal once in this long at most: a person writing
/// `/journal` in a loop does not keep journalctl running on the Pi Zero.
const JOURNAL_EVERY: Duration = Duration::from_secs(60);
/// The actions of the remote help kept for the row.
const REMOTE_HELP_KEPT: i64 = 20;

/// The table of the scheduled messages could not be read or written.
const SCHEDULED_UNREADABLE: &str =
    "Je n'arrive pas à consulter les messages programmés du lapin : réessaie plus tard.";

/// What the real rabbits of the channels have in common, made once by
/// `main.rs`: the texts to say (one queue for nabz), the questions to
/// Météo-France (their places kept a day, their limit of 10 an hour), the
/// asks of the warren (ears, gifts), the reload of the services. Cheap to
/// clone.
#[derive(Debug, Clone)]
pub struct Common {
    pub speaker: Speaker,
    pub weather: Arc<WeatherQueries>,
    pub asks: Asks,
    /// The reload of the two services that prepare the voice of a
    /// scheduled message and say it: a message scheduled or cancelled by
    /// a command is read again by them alone (SIGUSR1, sent by the cards,
    /// reloads every service: here, a person could make Mastodon
    /// reconnect, Telegram poll again… at will).
    pub scheduled_changed: Arc<watch::Sender<()>>,
    /// The requests of `/morceau`, for the song recognition.
    pub songs: crate::song::Requests,
    /// Rung by `/dormir`: the music of a phone stops (the Bluetooth speaker).
    pub bedtime: Arc<crate::speaker::Bedtime>,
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
    /// Where the answers written later go: to the service of the channel
    /// (`people` on Nostr; none on Telegram, which has no `/journal`).
    pub later: Option<mpsc::Sender<Later>>,
    /// The last `/journal` asked of root.
    journal: Option<JournalAsked>,
}

/// A `/journal` asked of root: when, and the task that waits for its
/// answer.
struct JournalAsked {
    at: Instant,
    task: JoinHandle<()>,
}

impl JournalAsked {
    /// May another be asked? Not while this one waits for root (one at a
    /// time), nor within [`JOURNAL_EVERY`].
    fn over(&self) -> bool {
        self.task.is_finished() && self.at.elapsed() >= JOURNAL_EVERY
    }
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
            later: None,
            journal: None,
        })
    }

    async fn enrolled(&self) -> Result<Enrolment, String> {
        let enrolment = enrolment(&self.db).await;
        if enrolment.enrolled() {
            Ok(enrolment)
        } else {
            Err(super::NOT_ENROLLED.to_owned())
        }
    }
}

impl World for RealRabbit {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn clock_set(&self) -> bool {
        crate::services::clock::synchronized_since_boot()
    }

    async fn voice_enrolled(&mut self) -> bool {
        enrolment(&self.db).await.enrolled()
    }

    fn zone(&self) -> TimeZone {
        crate::services::rabbit_zone()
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

    async fn books(&mut self) -> Result<Vec<(i32, String)>, String> {
        let unreadable = |error: tokio_postgres::Error| {
            tracing::warn!(%error, "reading the audio books");
            "Je n'arrive pas à lire les livres audio du lapin.".to_owned()
        };
        self.db
            .query(
                "SELECT id, title FROM nablibrivox_library ORDER BY title, id",
                &[],
            )
            .await
            .map_err(unreadable)?
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
            .collect::<Result<_, tokio_postgres::Error>>()
            .map_err(unreadable)
    }

    fn asleep(&self) -> bool {
        self.nabd_state.borrow().as_deref() == Some("asleep")
    }

    async fn send_nabd(&mut self, packet: Value) {
        if let Err(error) = self.nabd.send(&packet).await {
            tracing::error!(%error, "sending to nabd");
        }
    }

    async fn sleep_now(&mut self, asleep: bool) {
        let packet = crate::actions::sleep_now(&self.db, &self.common.bedtime, asleep).await;
        self.send_nabd(packet).await;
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
        let read = tokio::task::spawn_blocking(|| health::Health {
            address: health::local_address(),
            failed_services: health::failed_services(),
            newer_release: health::newer_release(),
            ..health::read_health(Path::new("/"))
        });
        // nabd-rs asked in parallel (2 s at most if it does not answer).
        let (figures, gestalt) = tokio::join!(read, nabclient::gestalt(crate::nabd::ADDRESS));
        let supply = health::supply_of(&gestalt);
        let room = crate::climate::climate_of(&gestalt);
        let mut figures = figures.unwrap_or_default();
        figures.clock_synchronized = Some(crate::services::clock::synchronized_since_boot());
        figures.supply = supply;
        if let Some(reading) = room.reading() {
            // Corrected by the database, as the alerts and the Rabbit page.
            let correction = crate::climate::settings(&self.db)
                .await
                .map(|settings| settings.correction)
                .unwrap_or_default();
            figures.room = Some(health::RoomFigures {
                reading: nabclient::climate::Reading::new(
                    reading.board,
                    correction,
                    reading.settled,
                    reading.age_s,
                ),
                fahrenheit: crate::climate::speech(&self.db).await.fahrenheit,
            });
        }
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
        if self.common.asks.ask(Ask::Ears(left, right)) {
            Ok(())
        } else {
            Err(WARREN_NOT_READY.to_owned())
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

    async fn schedule(
        &mut self,
        text: &str,
        tone: Tone,
        at: Timestamp,
        asked_by: &str,
    ) -> Result<(), String> {
        let now = self.now();
        let added = async {
            let mut db = crate::db::dedicated().await?;
            scheduled::add(&mut db, text, tone, at, asked_by, now).await
        };
        match added.await {
            Ok(Ok(id)) => {
                tracing::info!(id, "message scheduled");
                // The services that prepare and say it read the table again.
                self.common.scheduled_changed.send_replace(());
                Ok(())
            }
            Ok(Err(refusal)) => Err(super::refused(refusal)),
            Err(error) => {
                tracing::warn!(%error, "scheduling a message");
                Err(SCHEDULED_UNREADABLE.to_owned())
            }
        }
    }

    async fn scheduled(&mut self, asked_by: &str) -> Result<Vec<Scheduled>, String> {
        scheduled::pending_of(&self.db, asked_by)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "reading the scheduled messages");
                SCHEDULED_UNREADABLE.to_owned()
            })
    }

    async fn unschedule(&mut self, id: i32, asked_by: &str) -> Result<bool, String> {
        match scheduled::unschedule(&self.db, id, asked_by).await {
            Ok(cancelled) => {
                if cancelled {
                    tracing::info!(id, "scheduled message cancelled");
                    self.common.scheduled_changed.send_replace(());
                }
                Ok(cancelled)
            }
            Err(error) => {
                tracing::warn!(%error, "cancelling a scheduled message");
                Err(SCHEDULED_UNREADABLE.to_owned())
            }
        }
    }

    async fn listen_song(&mut self, asked_by: &str) -> Result<(), String> {
        let Some(chat_id) = asked_by
            .strip_prefix(nabvoices::ASKED_BY_TELEGRAM)
            .and_then(|chat| chat.parse::<i64>().ok())
        else {
            return Err("Je ne peux répondre que sur Telegram.".to_owned());
        };
        match crate::song::enabled(&self.db).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(
                    "« Quel est ce morceau ? » n'est pas activé : active-le dans sa \
                            ligne de la page Services du lapin (Jeux et surprises)."
                        .to_owned(),
                );
            }
            Err(error) => {
                tracing::warn!(%error, "reading the song recognition settings");
                return Err(
                    "Je n'arrive pas à lire les réglages du lapin : réessaie plus tard.".to_owned(),
                );
            }
        }
        self.common
            .songs
            .ask(chat_id)
            .map_err(|_| "Le lapin écoute déjà un morceau : réessaie dans une minute.".to_owned())
    }

    async fn family(&mut self) -> Result<Household, String> {
        crate::warren::household(&self.db).await.map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "reading the family");
            FAMILY_UNREADABLE.to_owned()
        })
    }

    async fn give(&mut self, gift: &Gift, to: Option<&str>) -> Result<(), String> {
        let signal = match gift {
            Gift::Thinking => Signal::Thinking,
            Gift::Dance(name) => match self.choreographies.model(name).await {
                Some(saved) => Signal::Dance {
                    choreography: saved.choreography,
                },
                None => return Err("Cette chorégraphie n'existe plus.".to_owned()),
            },
            Gift::Share(shared) => match share::offer(&self.db, &self.choreographies, shared).await
            {
                Ok(Ok(offer)) => Signal::Offer(offer),
                Ok(Err(refusal)) => return Err(refusal.text().to_owned()),
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "reading what to share");
                    return Err("Je n'arrive pas à lire les listes du lapin.".to_owned());
                }
            },
        };
        if signal.clear().is_none() {
            return Err(
                "Cette chorégraphie est trop longue pour être envoyée : une minute et quelques \
                 dizaines de pas au plus."
                    .to_owned(),
            );
        }
        let to = match to {
            Some(key) => Some(
                nostr::prelude::PublicKey::from_hex(key)
                    .map_err(|_| NOT_IN_THE_FAMILY.to_owned())?,
            ),
            None => None,
        };
        match self.common.asks.gift(signal, to) {
            Ok(()) => Ok(()),
            Err(NotGiven::NotReady) => Err(WARREN_NOT_READY.to_owned()),
            Err(NotGiven::Stranger) => Err(NOT_IN_THE_FAMILY.to_owned()),
            Err(NotGiven::Waiting(waiting)) => {
                // Her name, for the person (the family as saved).
                let family = crate::warren::household(&self.db).await.unwrap_or_default();
                let name = family
                    .others
                    .iter()
                    .find(|other| other.key == waiting)
                    .map(|other| other.name.as_str())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(super::UNNAMED);
                Err(super::waiting_for(name))
            }
        }
    }

    async fn remote_help_on(&mut self) -> bool {
        remote_help_on(&self.db).await
    }

    async fn remote_help(&mut self, request: Request, asked_by: &str) -> Result<(), String> {
        remote_help(&self.db, Path::new(remote::REQUEST), request, asked_by).await
    }

    async fn remote_journal(&mut self, asked_by: &str) -> Result<(), String> {
        if self.journal.as_ref().is_some_and(|asked| !asked.over()) {
            return Err(JOURNAL_TOO_SOON.to_owned());
        }
        let Some(later) = self.later.clone() else {
            return Err(JOURNAL_FAILED.to_owned());
        };
        let asked = SystemTime::now();
        self.remote_help(Request::Journal, asked_by).await?;
        let task = tokio::spawn(journal_later(
            PathBuf::from(remote::JOURNAL),
            asked,
            asked_by.to_owned(),
            self.zone(),
            later,
        ));
        self.journal = Some(JournalAsked {
            at: Instant::now(),
            task,
        });
        Ok(())
    }
}

/// Waits for the answer of root to `/journal` (in `path`, asked at
/// `asked`), then hands its text, or why there is none, to `later` for
/// `asked_by`.
async fn journal_later(
    path: PathBuf,
    asked: SystemTime,
    asked_by: String,
    zone: TimeZone,
    later: mpsc::Sender<Later>,
) {
    let text = match remote::answer(&path, asked, remote::JOURNAL_PATIENCE).await {
        Ok(entries) => super::journal::text(&entries, &zone),
        Err(error) => {
            tracing::warn!(%error, "remote help: no journal from root");
            JOURNAL_FAILED.to_owned()
        }
    };
    if later.send(Later { asked_by, text }).await.is_err() {
        tracing::debug!("remote help: the journal came after the service stopped");
    }
}

/// The box « Aide à distance » of the warren row (off if unreadable).
async fn remote_help_on(db: &Client) -> bool {
    match db
        .query_one(
            "SELECT remote_help FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await
    {
        Ok(row) => row.try_get(0).unwrap_or(false),
        Err(error) => {
            tracing::warn!(%error, "reading the remote help");
            false
        }
    }
}

/// Asks root for `request` in the file `path`, if the box is ticked and
/// `asked_by` may still restart the rabbit; kept for the row with the name
/// of the person (never her key), the last [`REMOTE_HELP_KEPT`] only.
async fn remote_help(
    db: &Client,
    path: &Path,
    request: Request,
    asked_by: &str,
) -> Result<(), String> {
    if !remote_help_on(db).await {
        return Err(REMOTE_HELP_OFF.to_owned());
    }
    // The name of the person, for the row: never her key.
    let key = asked_by
        .strip_prefix(nabvoices::ASKED_BY_NOSTR)
        .unwrap_or_default();
    let person: String = match db
        .query_opt(
            "SELECT name FROM nabwarrend_human WHERE public_key = $1 AND admin",
            &[&key],
        )
        .await
    {
        Ok(Some(row)) => row.try_get(0).map_err(|_| REMOTE_HELP_FAILED.to_owned())?,
        // Removed, or no longer allowed to restart the rabbit, meanwhile.
        Ok(None) => return Err("Demande expirée, recommence la commande.".to_owned()),
        Err(error) => {
            tracing::warn!(%error, "remote help: reading the person");
            return Err(REMOTE_HELP_FAILED.to_owned());
        }
    };
    let path = path.to_owned();
    let written = tokio::task::spawn_blocking(move || remote::write(&path, request)).await;
    if let Err(error) = written
        .map_err(std::io::Error::other)
        .and_then(|written| written)
    {
        tracing::error!(%error, "remote help: request not written");
        return Err(REMOTE_HELP_FAILED.to_owned());
    }
    tracing::info!(action = request.word(), "remote help asked");
    let kept = async {
        db.execute(
            "INSERT INTO nabwarrend_help (person, action) VALUES ($1, $2)",
            &[&person, &request.word()],
        )
        .await?;
        db.execute(
            "DELETE FROM nabwarrend_help WHERE id NOT IN \
             (SELECT id FROM nabwarrend_help ORDER BY id DESC LIMIT $1)",
            &[&REMOTE_HELP_KEPT],
        )
        .await
    };
    if let Err(error) = kept.await {
        tracing::warn!(%error, "remote help: not kept for the row");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key of the person, in `asked_by` as the Nostr channel gives it.
    fn asked_by(key: &str) -> String {
        format!("{}{key}", nabvoices::ASKED_BY_NOSTR)
    }

    /// `/journal` hands the waiting to a task of its own: the service goes
    /// on with the other messages while root reads the journal, and the
    /// answer comes later, for the person who asked.
    #[tokio::test]
    async fn journal_does_not_hold_the_other_messages() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("journal");
        let (later, mut answers) = mpsc::channel(1);
        let asked = SystemTime::now();
        let task = tokio::spawn(journal_later(
            path.clone(),
            asked,
            asked_by("a"),
            TimeZone::UTC,
            later,
        ));
        tokio::time::sleep(Duration::from_millis(600)).await;
        // Root has not answered yet: nothing, and nothing held.
        assert!(answers.try_recv().is_err());
        assert!(!task.is_finished());
        std::fs::write(&path, "ok\n")?;
        let answer = tokio::time::timeout(Duration::from_secs(5), answers.recv()).await?;
        let answer = answer.ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(answer.asked_by, asked_by("a"));
        assert_eq!(answer.text, crate::commands::journal::NOTHING);
        Ok(())
    }

    /// One `/journal` at a time, and one a minute at most.
    #[tokio::test]
    async fn journal_once_a_minute() -> anyhow::Result<()> {
        let waiting = tokio::spawn(std::future::pending::<()>());
        let long_ago = Instant::now()
            .checked_sub(JOURNAL_EVERY)
            .ok_or_else(|| anyhow::anyhow!("too early a clock"))?;
        let asked = JournalAsked {
            at: long_ago,
            task: waiting,
        };
        // Still waiting for root, a minute later.
        assert!(!asked.over());
        asked.task.abort();
        let finished = JournalAsked {
            at: Instant::now(),
            task: tokio::spawn(async {}),
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        // Answered, but within the minute.
        assert!(finished.task.is_finished() && !finished.over());
        let over = JournalAsked {
            at: long_ago,
            task: finished.task,
        };
        assert!(over.over());
        Ok(())
    }

    /// The actions kept for the row, the most recent first.
    async fn kept(db: &Client) -> anyhow::Result<Vec<(String, String)>> {
        let rows = db
            .query(
                "SELECT person, action FROM nabwarrend_help ORDER BY id DESC",
                &[],
            )
            .await?;
        rows.iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
            .collect()
    }

    /// The box not ticked: no action is asked of root, nothing kept; ticked, a person no longer allowed to restart
    /// the rabbit is refused the same way.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_off_refuses_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_eteinte").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        let lea = "a".repeat(64);
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key, admin) VALUES ('Léa', $1, true), \
             ('Tom', repeat('b', 64), false)",
            &[&lea],
        )
        .await?;
        assert!(!remote_help_on(&db).await);
        for request in [Request::Upgrade, Request::Restart(remote::Unit::Nabz)] {
            assert_eq!(
                remote_help(&db, &path, request, &asked_by(&lea)).await,
                Err(REMOTE_HELP_OFF.to_owned()),
                "{request:?}"
            );
        }
        db.execute("UPDATE nabwarrend_config SET remote_help = true", &[])
            .await?;
        assert!(remote_help_on(&db).await);
        let tom = "b".repeat(64);
        for asked_by in [asked_by(&tom), asked_by("inconnue"), String::new()] {
            let refused = remote_help(&db, &path, Request::Upgrade, &asked_by).await;
            assert!(
                refused.as_ref().is_err_and(|text| text.contains("expirée")),
                "{asked_by} {refused:?}"
            );
        }
        assert!(!path.exists());
        assert!(kept(&db).await?.is_empty());
        Ok(())
    }

    /// An action done: the word written for root, kept for the row with
    /// the name of the person, never her key.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_kept_by_name_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_nom").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        let lea = "c".repeat(64);
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key, admin) VALUES ('Léa', $1, true)",
            &[&lea],
        )
        .await?;
        db.execute("UPDATE nabwarrend_config SET remote_help = true", &[])
            .await?;
        remote_help(
            &db,
            &path,
            Request::Restart(remote::Unit::NabdRs),
            &asked_by(&lea),
        )
        .await
        .map_err(anyhow::Error::msg)?;
        assert_eq!(std::fs::read_to_string(&path)?, "nabd-rs\n");
        assert_eq!(kept(&db).await?, [("Léa".to_owned(), "nabd-rs".to_owned())]);
        let row: String = db
            .query_one("SELECT h::text FROM nabwarrend_help h", &[])
            .await?
            .try_get(0)?;
        assert!(!row.contains(&lea), "{row}");
        Ok(())
    }

    /// The row keeps the last REMOTE_HELP_KEPT actions only.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_keeps_the_last_20_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_vingt").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        let lea = "d".repeat(64);
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key, admin) VALUES ('Léa', $1, true)",
            &[&lea],
        )
        .await?;
        db.execute("UPDATE nabwarrend_config SET remote_help = true", &[])
            .await?;
        let units = remote::Unit::ALL;
        for index in 0..25 {
            let request = Request::Restart(units[index % units.len()]);
            remote_help(&db, &path, request, &asked_by(&lea))
                .await
                .map_err(anyhow::Error::msg)?;
        }
        remote_help(&db, &path, Request::Upgrade, &asked_by(&lea))
            .await
            .map_err(anyhow::Error::msg)?;
        let kept = kept(&db).await?;
        assert_eq!(kept.len(), usize::try_from(REMOTE_HELP_KEPT)?);
        // The most recent first: the upgrade, then the restarts 24 down to 6.
        assert_eq!(kept[0].1, "upgrade");
        assert_eq!(kept[1].1, units[24 % units.len()].name());
        assert_eq!(kept[19].1, units[6 % units.len()].name());
        Ok(())
    }
}
