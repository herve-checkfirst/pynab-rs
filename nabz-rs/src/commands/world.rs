//! The rabbit as the commands see it: the [`World`] trait (a fake one in
//! the tests, `desk/tests.rs`), and [`RealRabbit`], the real one
//! (PostgreSQL, nabd, the message server and its voice, the clock,
//! Météo-France, the warren), the same for every channel.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use meteofrance::rain::Language;
use nabvoices::Tone;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_postgres::Client;

use super::health;
use super::remote::{self, Request};
use super::{Channel, Gift, NOT_IN_THE_FAMILY, REMOTE_HELP_OFF};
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
    /// Has the rabbit play the radio `packet` ([`crate::actions::radio`])
    /// for `asked_by`: the answer of nabd is waited for in a task of its
    /// own ([`nabclient::play`]), then written to them in a [`Later`]: the
    /// radio plays, waits for its turn, or why not ([`radio_played`]).
    async fn play_radio(&mut self, packet: Value, asked_by: &str);
    /// Sleeps (true) or wakes up now, as every channel does
    /// ([`crate::actions::sleep_now`]).
    async fn sleep_now(&mut self, asleep: bool);
    /// Asks the weather service to say the forecast of today, then of
    /// tomorrow, as the voice commands do; Err: why it cannot (no place).
    async fn say_weather(&mut self) -> Result<(), String>;
    /// The weather of a city or of a day (`/meteo Moscou dimanche`): the
    /// answer to write at once, and the forecast to say, if any.
    async fn weather_of(&mut self, question: &str) -> Answer;
    /// The rain within the hour at the town of the Weather row, a title
    /// then a sentence (`/pluie`); Err: why not (no town, out of
    /// metropolitan France, Météo-France down).
    async fn rain_hour(&mut self) -> Result<String, String>;
    /// Whether `asked_by` (a Telegram account) asked to be written to when
    /// the rain comes near.
    async fn rain_alerted(&mut self, asked_by: &str) -> bool;
    /// Writes to `asked_by` (a Telegram account) when the rain comes near,
    /// from now on or no longer; Err: why not.
    async fn set_rain_alerts(&mut self, asked_by: &str, on: bool) -> Result<(), String>;
    /// A new exquisite corpse, by the row of the Services page (its
    /// styles, the names of the family) in the language of the rabbit
    /// (`/cadavre`); Err: why not.
    async fn corpse(&mut self) -> Result<String, String>;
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
    /// The ears find their position again, as the gesture « Recaler les
    /// oreilles » does (nabd's packet `ears_home`); Err: why not.
    async fn home_ears(&mut self) -> Result<(), String>;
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
    /// Is the switch « Permettre l'aide à distance » of the warren row on
    /// (for every channel), the row itself on?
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

/// An answer written later to the person who asked (`/journal`,
/// `/radio`): who (`asked_by`, as the channel gives it) and the text.
#[derive(Debug)]
pub struct Later {
    pub asked_by: String,
    pub text: String,
}

impl Later {
    /// Hands the answer to the service of the channel (`later`), unless it
    /// stopped meanwhile.
    async fn send(self, later: &mpsc::Sender<Later>) {
        if later.send(self).await.is_err() {
            tracing::debug!("an answer came after the service stopped");
        }
    }
}

/// The Weather row could not be read.
const WEATHER_UNREADABLE: &str = "Je n'arrive pas à lire les réglages de la météo du lapin.";
/// No town in the Weather row.
const NO_WEATHER_PLACE: &str = "La météo n'est pas réglée : choisis une ville dans la ligne Météo \
                                de la page Services du lapin.";
/// `/pluie` out of metropolitan France.
const NO_RAIN_HERE: &str = "La pluie dans l'heure n'est donnée qu'en France métropolitaine : \
                            pas pour la ville du lapin.";
/// The settings of the rain of an account could not be written.
const RAIN_NOT_SAVED: &str = "Je n'arrive pas à enregistrer ton choix : réessaie dans un moment.";
/// `/cadavre`, the row not read.
const CORPSE_UNREADABLE: &str =
    "Je n'arrive pas à lire les réglages des cadavres exquis : réessaie dans un moment.";
/// `/cadavre`, no sentence drawn (the lists of words broken: tested in
/// nabcadavre).
const CORPSE_NOT_DRAWN: &str = "Je n'arrive pas à tirer une phrase : réessaie dans un moment.";

/// The answer to what the rabbit does not do asleep (`/radio`, `/podcast`,
/// `/morceau`…: `Command::needs_awake`).
pub const ASLEEP: &str = "Le lapin dort : réveille-le d'abord (/reveiller).";

/// The rabbit speaks or listens: the ears are not searched.
const EARS_BUSY: &str = "Le lapin est occupé : réessaie quand il aura fini.";
/// The rabbit plays (a radio, a podcast, a message…): it stops with a
/// press on its head.
const EARS_PLAYING: &str = "Le lapin joue quelque chose (la radio, par exemple) : appuie \
                            d'abord sur sa tête pour l'arrêter, puis réessaie.";
/// A driver of the ears before tagtagtag-ears 1.1 (nabz 1.14).
const EARS_OLD_DRIVER: &str = "Ce lapin ne sait pas encore remettre ses oreilles droites à \
                               distance : mets-le à jour (page Système), puis réessaie.";
/// nabd did not answer, or not as expected.
const EARS_FAILED: &str = "Je n'arrive pas à remettre les oreilles droites : réessaie dans un \
                           moment.";
/// `/recaler` again within [`EARS_HOME_EVERY_SECS`].
const EARS_TOO_SOON: &str = "Je viens de remettre mes oreilles droites : réessaie dans une minute.";
/// The ears are searched once a minute at most by the commands, whatever
/// the channel (s): a person writing `/recaler` in a loop does not wear
/// out their motors.
const EARS_HOME_EVERY_SECS: u64 = 60;
/// How long nabd may take to answer `ears_home` (2 s at most for its idle
/// lock: the search itself is not waited for).
const EARS_HOME_WAIT: Duration = Duration::from_secs(5);

/// What nabd answered to `ears_home`, as the commands say it.
fn ears_homed(answer: anyhow::Result<Value>) -> Result<(), String> {
    let answer = answer.map_err(|error| {
        tracing::warn!("ears_home: {error:#}");
        EARS_FAILED.to_owned()
    })?;
    match (answer["status"].as_str(), answer["class"].as_str()) {
        (Some("ok"), _) => Ok(()),
        (_, Some("StateError")) if answer["state"] == "asleep" => Err(ASLEEP.to_owned()),
        (_, Some("StateError")) if answer["state"] == "playing" => Err(EARS_PLAYING.to_owned()),
        (_, Some("StateError")) => Err(EARS_BUSY.to_owned()),
        (_, Some("EarsError")) => Err(EARS_OLD_DRIVER.to_owned()),
        _ => {
            tracing::warn!(%answer, "ears_home");
            Err(EARS_FAILED.to_owned())
        }
    }
}

/// `/radio`: the radio started (no answer of nabd within
/// [`nabclient::curl::RADIO_WAIT`], or its stream ended by itself).
const RADIO_PLAYS: &str = "C'est parti : la radio joue. 📻 Si le lapin reste muet, essaie-en une \
                           autre.";
/// `/radio` while the rabbit plays: the radio waits for its turn.
const RADIO_WAITS: &str = "Le lapin finit ce qu'il joue, puis lance la radio. 📻 Si une radio \
                           joue déjà, appuie sur sa tête pour l'arrêter.";
/// What a radio ends with when its address may be wrong
/// ([`nabclient::curl::CurlFailure::address_suspect`]).
const RADIO_CHECK_ADDRESS: &str = "Vérifie son adresse, ou demande à qui règle le lapin de \
                                   chercher cette radio avec Trouver une radio.";
/// What a radio whose server failed otherwise ends with.
const RADIO_TRY_LATER: &str = "Réessaie plus tard, ou demande à qui règle le lapin de chercher \
                               cette radio avec Trouver une radio (ligne Radio de la page \
                               Services).";
/// nabd refused the radio without saying why, or was not reached.
const RADIO_FAILED: &str = "Le lapin n'a pas pu lancer la radio : réessaie dans un moment.";

/// The answer of `/pluie`: a title naming the `town` of the Weather row
/// (when it has a name), then the rain within the hour in a `summary`.
fn rain_text(town: &str, summary: &str) -> String {
    if town.is_empty() {
        format!("Pluie dans l'heure\n{summary}")
    } else {
        format!("Pluie dans l'heure à {town}\n{summary}")
    }
}

/// What became of a radio ([`nabclient::play`]), as `/radio` says it (the
/// Radios page reads it the same way, `play_now` of nabweb-rs): it plays,
/// or waits for its turn; stopped within the wait, nothing more to say
/// (None: another radio, or the person, stopped it); a server that curl
/// could not open, why in words ([`nabclient::curl::radio_reason`]) and
/// what to do; any other refusal, or nabd not reached, logged.
fn radio_played(played: anyhow::Result<nabclient::Played>) -> Option<String> {
    use nabclient::curl::{CurlFailure, RadioOutcome};
    let answer = match played {
        Ok(nabclient::Played::Playing) => return Some(RADIO_PLAYS.to_owned()),
        Ok(nabclient::Played::Waiting) => return Some(RADIO_WAITS.to_owned()),
        Ok(nabclient::Played::Answered(answer)) => answer,
        Err(error) => {
            tracing::warn!("radio: {error:#}");
            return Some(RADIO_FAILED.to_owned());
        }
    };
    let text = match nabclient::curl::radio_outcome(&answer) {
        RadioOutcome::Plays => RADIO_PLAYS.to_owned(),
        RadioOutcome::Stopped => return None,
        RadioOutcome::Curl(code) => {
            tracing::warn!(%answer, "radio refused by nabd");
            let then = if CurlFailure::address_suspect(code) {
                RADIO_CHECK_ADDRESS
            } else {
                RADIO_TRY_LATER
            };
            format!("{} {then}", nabclient::curl::radio_reason(code, true))
        }
        RadioOutcome::Refused => {
            tracing::warn!(%answer, "radio refused by nabd");
            RADIO_FAILED.to_owned()
        }
    };
    Some(text)
}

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
pub const JOURNAL_TOO_SOON: &str =
    "Je viens de lire le journal du lapin : réessaie dans une minute.";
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
    /// The last `/journal` asked of root, whatever the channel.
    pub journal: JournalTurn,
    /// The last `/recaler` done, whatever the channel.
    pub ears_home: EarsTurn,
    /// The address of the rabbit on the Internet for `/etat`, whatever the
    /// channel, kept [`nabhttp::stun::KEPT_FOR`].
    pub internet_address: Arc<nabhttp::stun::Cache>,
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
    /// (the receiver given by [`RealRabbit::new`]).
    later: mpsc::Sender<Later>,
}

/// The answers written later (`/journal`, one at a time; `/radio`) that
/// wait for the service of the channel.
const LATER_WAITING: usize = 4;

/// A `/journal` asked of root: when, and the task that waits for its
/// answer.
#[derive(Debug)]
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

/// The turn of `/journal`, shared by the channels (Telegram and Nostr):
/// root has one answer file, and journalctl runs once a minute at most on
/// the Pi Zero, whoever asks. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct JournalTurn(Arc<tokio::sync::Mutex<Option<JournalAsked>>>);

impl JournalTurn {
    /// If it is the turn of a `/journal` ([`JournalAsked::over`]): `ask`
    /// (the remote help, checked), then `wait` for the answer of root in a
    /// task of its own. The turn is held meanwhile: two channels asking at
    /// once get one journal, and a refused `ask` takes no turn.
    pub(crate) async fn take<W>(
        &self,
        ask: impl Future<Output = Result<(), String>>,
        wait: impl FnOnce() -> W,
    ) -> Result<(), String>
    where
        W: Future<Output = ()> + Send + 'static,
    {
        let mut last = self.0.lock().await;
        if last.as_ref().is_some_and(|asked| !asked.over()) {
            return Err(JOURNAL_TOO_SOON.to_owned());
        }
        ask.await?;
        *last = Some(JournalAsked {
            at: Instant::now(),
            task: tokio::spawn(wait()),
        });
        Ok(())
    }
}

/// When the commands last had the ears searched (Unix s), shared by the
/// channels: one search a minute at most ([`EARS_HOME_EVERY_SECS`]). Cheap
/// to clone.
#[derive(Debug, Clone, Default)]
pub struct EarsTurn(Arc<tokio::sync::Mutex<Option<u64>>>);

impl EarsTurn {
    /// `home` (nabd's search) at `now` (Unix s), unless the last one was
    /// within [`EARS_HOME_EVERY_SECS`]; a refused `home` (busy, asleep…)
    /// takes no turn.
    async fn take(
        &self,
        now: u64,
        home: impl Future<Output = Result<(), String>>,
    ) -> Result<(), String> {
        let mut last = self.0.lock().await;
        if crate::warren::protocol::too_soon(*last, EARS_HOME_EVERY_SECS, now) {
            return Err(EARS_TOO_SOON.to_owned());
        }
        home.await?;
        *last = Some(now);
        Ok(())
    }
}

impl RealRabbit {
    /// The rabbit of a channel, and the answers written later to its
    /// people (`/journal`, `/radio`), for its service to send.
    pub fn new(
        db: Arc<Client>,
        nabd: Arc<Nabd>,
        nabd_state: watch::Receiver<Option<String>>,
        common: Common,
    ) -> reqwest::Result<(RealRabbit, mpsc::Receiver<Later>)> {
        let (later, answers) = mpsc::channel(LATER_WAITING);
        let rabbit = RealRabbit {
            db,
            nabd,
            nabd_state,
            voice_http: voice::http_client()?,
            choreographies: Library::default(),
            common,
            says_texts: false,
            later,
        };
        Ok((rabbit, answers))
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

    async fn play_radio(&mut self, mut packet: Value, asked_by: &str) {
        packet["request_id"] = "radio".into();
        let later = self.later.clone();
        let asked_by = asked_by.to_owned();
        tokio::spawn(async move {
            let wait = nabclient::curl::RADIO_WAIT;
            let played = nabclient::play(crate::nabd::ADDRESS, &packet, wait).await;
            if let Some(text) = radio_played(played) {
                Later { asked_by, text }.send(&later).await;
            }
        });
    }

    async fn sleep_now(&mut self, asleep: bool) {
        let packet = crate::actions::sleep_now(&self.db, &self.common.bedtime, asleep).await;
        self.send_nabd(packet).await;
    }

    async fn say_weather(&mut self) -> Result<(), String> {
        crate::actions::say_weather(&self.db, &self.nabd)
            .await
            .map_err(|refusal| match refusal {
                WeatherRefusal::NoPlace => NO_WEATHER_PLACE.to_owned(),
                WeatherRefusal::Unreadable => WEATHER_UNREADABLE.to_owned(),
            })
    }

    async fn weather_of(&mut self, question: &str) -> Answer {
        let today = crate::services::local_now().date();
        let query = weather_query::parse(question, today);
        let rabbit = weather_query::rabbit(&self.db).await;
        self.common.weather.answer(&query, &rabbit, today).await
    }

    async fn rain_hour(&mut self) -> Result<String, String> {
        let Some(place) = weather_query::rabbit(&self.db).await.place else {
            return Err(NO_WEATHER_PLACE.to_owned());
        };
        let hour = match self.common.weather.rain((place.lat, place.lon)).await {
            Ok(hour) => hour,
            Err(meteofrance::Error::NotHere) => return Err(NO_RAIN_HERE.to_owned()),
            Err(error) => {
                return Err(weather_query::unavailable(
                    weather_query::Lang::French,
                    error,
                ));
            }
        };
        let summary = hour.summary(self.now(), &self.zone(), Language::French);
        Ok(rain_text(&place.name, &summary))
    }

    async fn rain_alerted(&mut self, asked_by: &str) -> bool {
        let Some(chat_id) = Channel::telegram_chat(asked_by) else {
            return false;
        };
        self.db
            .query_opt(
                "SELECT rain_alerts FROM nabtelegramd_account WHERE chat_id = $1",
                &[&chat_id],
            )
            .await
            .inspect_err(|error| tracing::warn!(%error, "reading the rain of an account"))
            .ok()
            .flatten()
            .and_then(|row| row.try_get(0).ok())
            .unwrap_or(false)
    }

    async fn corpse(&mut self) -> Result<String, String> {
        let settings = crate::services::cadavres::settings(&self.db)
            .await
            .map_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "reading the exquisite corpses"
                );
                CORPSE_UNREADABLE.to_owned()
            })?;
        crate::services::cadavres::draw(&settings)
            .map(|drawn| drawn.text)
            .ok_or_else(|| CORPSE_NOT_DRAWN.to_owned())
    }

    async fn set_rain_alerts(&mut self, asked_by: &str, on: bool) -> Result<(), String> {
        let Some(chat_id) = Channel::telegram_chat(asked_by) else {
            return Err(RAIN_NOT_SAVED.to_owned());
        };
        match self
            .db
            .execute(
                "UPDATE nabtelegramd_account SET rain_alerts = $1 WHERE chat_id = $2",
                &[&on, &chat_id],
            )
            .await
        {
            Ok(1) => Ok(()),
            Ok(_) => Err(RAIN_NOT_SAVED.to_owned()),
            Err(error) => {
                tracing::warn!(%error, "saving the rain of an account");
                Err(RAIN_NOT_SAVED.to_owned())
            }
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
        let read = tokio::task::spawn_blocking(|| health::Health {
            address: health::local_address(),
            failed_services: health::failed_services(),
            newer_release: health::newer_release(),
            ..health::read_health(Path::new("/"))
        });
        // nabd-rs and the STUN server asked in parallel (2 s at most each if
        // they do not answer). The server of the System page: its setting
        // (`stun_server`) is STUN_SERVER but in the tests of nabweb-rs.
        let internet_address = self
            .common
            .internet_address
            .address(nabweb_settings::STUN_SERVER, nabhttp::stun::TIMEOUT);
        let (figures, gestalt, internet_address) = tokio::join!(
            read,
            nabclient::gestalt(crate::nabd::ADDRESS),
            internet_address
        );
        let supply = health::supply_of(&gestalt);
        let room = crate::climate::climate_of(&gestalt);
        let mut figures = figures.unwrap_or_default();
        figures.clock_synchronized = Some(crate::services::clock::synchronized_since_boot());
        figures.supply = supply;
        figures.internet_address = internet_address;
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

    async fn home_ears(&mut self) -> Result<(), String> {
        let ears_home = nabclient::gestures::EARS_HOME_PACKET;
        let packet = serde_json::json!({"type": ears_home, "request_id": ears_home});
        let now = u64::try_from(self.now().as_second()).unwrap_or(0);
        let home = async {
            ears_homed(nabclient::request(crate::nabd::ADDRESS, &packet, EARS_HOME_WAIT).await)
        };
        self.common.ears_home.take(now, home).await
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
        let Some(chat_id) = Channel::telegram_chat(asked_by) else {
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
        let later = self.later.clone();
        let zone = self.zone();
        let turn = self.common.journal.clone();
        let asked = SystemTime::now();
        let ask = self.remote_help(Request::Journal, asked_by);
        let wait = || {
            journal_later(
                PathBuf::from(remote::JOURNAL),
                asked,
                asked_by.to_owned(),
                zone,
                later,
            )
        };
        turn.take(ask, wait).await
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
        Ok(entries) => {
            // The Wi-Fi networks of the house, masked: the bus is asked once
            // a minute at most ([`JOURNAL_EVERY`]), its wait bounded, even
            // for an empty journal.
            let networks = super::journal::known_networks().await;
            super::journal::text(&entries, &zone, &networks)
        }
        Err(error) => {
            tracing::warn!(%error, "remote help: no journal from root");
            JOURNAL_FAILED.to_owned()
        }
    };
    Later { asked_by, text }.send(&later).await;
}

/// The switch « Permettre l'aide à distance » of the warren row, for
/// Telegram as for Nostr (off if unreadable). The row off hides it on the
/// page, where it is kept as it was: off too, as it shows.
async fn remote_help_on(db: &Client) -> bool {
    match db
        .query_one(
            "SELECT enabled AND remote_help FROM nabwarrend_config WHERE id = 1",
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

/// The width of `nabwarrend_help.person`, in characters.
const HELPER_WIDTH: usize = 40;
/// After the name of a Telegram account in the row: a Telegram name does
/// not pass for a person of the warren.
const FROM_TELEGRAM: &str = " (Telegram)";

/// The name of who asks the remote help (`asked_by`, as the channel gives
/// it), as the row shows it, if she may still restart the rabbit: on
/// Nostr, a person whose box « Peut redémarrer et éteindre le lapin » is
/// ticked; on Telegram, an account still paired (one level, as
/// `/redemarrer`), its name cut to fit with [`FROM_TELEGRAM`] in
/// [`HELPER_WIDTH`] characters. None: removed, or no longer allowed,
/// meanwhile.
async fn helper(db: &Client, asked_by: &str) -> Result<Option<String>, tokio_postgres::Error> {
    if let Some(key) = Channel::Nostr.person(asked_by) {
        let row = db
            .query_opt(
                "SELECT name FROM nabwarrend_human WHERE public_key = $1 AND admin",
                &[&key],
            )
            .await?;
        return row.map(|row| row.try_get(0)).transpose();
    }
    let Some(chat) = Channel::telegram_chat(asked_by) else {
        return Ok(None);
    };
    let row = db
        .query_opt(
            "SELECT name FROM nabtelegramd_account WHERE chat_id = $1",
            &[&chat],
        )
        .await?;
    let name: Option<String> = row.map(|row| row.try_get(0)).transpose()?;
    Ok(name.map(|name| from_telegram(&name)))
}

/// The name of a Telegram account as the row shows it: cut to fit with
/// [`FROM_TELEGRAM`] in [`HELPER_WIDTH`] characters.
fn from_telegram(name: &str) -> String {
    let room = HELPER_WIDTH - FROM_TELEGRAM.chars().count();
    let mut shown: String = name.chars().take(room).collect();
    shown.push_str(FROM_TELEGRAM);
    shown
}

/// Asks root for `request` in the file `path`, if the switch is on and
/// `asked_by` may still restart the rabbit ([`helper`]); kept for the row
/// first (no action without its trace), with the name of the person (never
/// her key nor her chat), the last [`REMOTE_HELP_KEPT`] only.
async fn remote_help(
    db: &Client,
    path: &Path,
    request: Request,
    asked_by: &str,
) -> Result<(), String> {
    if !remote_help_on(db).await {
        return Err(REMOTE_HELP_OFF.to_owned());
    }
    let person = match helper(db, asked_by).await {
        Ok(Some(person)) => person,
        Ok(None) => return Err("Demande expirée, recommence la commande.".to_owned()),
        Err(error) => {
            tracing::warn!(%error, "remote help: reading the person");
            return Err(REMOTE_HELP_FAILED.to_owned());
        }
    };
    if let Err(error) = db
        .execute(
            "INSERT INTO nabwarrend_help (person, action) VALUES ($1, $2)",
            &[&person, &request.word()],
        )
        .await
    {
        tracing::error!(%error, "remote help: not kept for the row, not asked");
        return Err(REMOTE_HELP_FAILED.to_owned());
    }
    if let Err(error) = db
        .execute(
            "DELETE FROM nabwarrend_help WHERE id NOT IN \
             (SELECT id FROM nabwarrend_help ORDER BY id DESC LIMIT $1)",
            &[&REMOTE_HELP_KEPT],
        )
        .await
    {
        tracing::warn!(%error, "remote help: the old actions not removed");
    }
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key of the person, in `asked_by` as the Nostr channel gives it.
    fn asked_by(key: &str) -> String {
        format!("{}{key}", nabvoices::ASKED_BY_NOSTR)
    }

    #[test]
    fn rain_of_the_town() {
        assert_eq!(
            rain_text("Brest", "Pas de pluie prévue."),
            "Pluie dans l'heure à Brest\nPas de pluie prévue."
        );
        assert_eq!(
            rain_text("", "Sec jusqu'à 18:10, puis pluie faible jusqu'à 19:00."),
            "Pluie dans l'heure\nSec jusqu'à 18:10, puis pluie faible jusqu'à 19:00."
        );
    }

    /// Each answer of nabd to `ears_home`, as `/recaler` says it: the
    /// sleep, the busy rabbit, the old driver, anything else (pynab's nabd
    /// does not know the packet) and no answer.
    #[test]
    fn ears_homed_answers() {
        let answered = |answer: Value| ears_homed(Ok(answer));
        assert_eq!(answered(serde_json::json!({"status": "ok"})), Ok(()));
        let state = |state: &str| serde_json::json!({"status": "error", "class": "StateError", "state": state});
        assert_eq!(answered(state("asleep")), Err(ASLEEP.to_owned()));
        assert_eq!(answered(state("playing")), Err(EARS_PLAYING.to_owned()));
        assert_eq!(answered(state("recording")), Err(EARS_BUSY.to_owned()));
        assert_eq!(answered(state("idle")), Err(EARS_BUSY.to_owned()));
        assert_eq!(
            answered(serde_json::json!({"status": "error", "class": "EarsError"})),
            Err(EARS_OLD_DRIVER.to_owned())
        );
        assert_eq!(
            answered(serde_json::json!({"status": "error", "class": "MalformedPacket"})),
            Err(EARS_FAILED.to_owned())
        );
        assert_eq!(
            ears_homed(Err(anyhow::anyhow!("nabd did not answer"))),
            Err(EARS_FAILED.to_owned())
        );
    }

    /// Each fate of a radio, as `/radio` says it: it plays, or its stream
    /// ended by itself; it waits for its turn; stopped within the wait,
    /// nothing; a server that curl could not open, why and what to do (the
    /// address to check, or later); another refusal, or nabd not reached
    /// (nothing sent), a failure.
    #[test]
    fn radio_played_answers() {
        use nabclient::Played;
        assert_eq!(
            radio_played(Ok(Played::Playing)).as_deref(),
            Some(RADIO_PLAYS)
        );
        assert_eq!(
            radio_played(Ok(Played::Waiting)).as_deref(),
            Some(RADIO_WAITS)
        );
        let answered = |answer: Value| radio_played(Ok(Played::Answered(answer)));
        assert_eq!(
            answered(serde_json::json!({"status": "ok"})).as_deref(),
            Some(RADIO_PLAYS)
        );
        assert_eq!(answered(serde_json::json!({"status": "canceled"})), None);
        let curl = |code: i64| {
            answered(serde_json::json!({"status": "error", "class": "SoundError", "curl": code}))
        };
        assert_eq!(
            curl(56).as_deref(),
            Some(
                format!("Le serveur de cette radio a coupé la connexion. {RADIO_TRY_LATER}")
                    .as_str()
            )
        );
        for suspect in [6, 22] {
            let text = curl(suspect).unwrap_or_default();
            assert!(text.ends_with(RADIO_CHECK_ADDRESS), "{suspect}: {text}");
        }
        let unknown = curl(3).unwrap_or_default();
        assert!(
            unknown.starts_with("Le lapin n'arrive pas à joindre le serveur"),
            "an unknown code: {unknown}"
        );
        assert!(unknown.ends_with(RADIO_TRY_LATER), "{unknown}");
        assert_eq!(
            answered(serde_json::json!({"status": "error", "class": "MalformedPacket"})).as_deref(),
            Some(RADIO_FAILED)
        );
        assert_eq!(
            radio_played(Err(anyhow::anyhow!("nabd did not greet in time"))).as_deref(),
            Some(RADIO_FAILED)
        );
    }

    /// `/recaler` twice in a minute, whatever the channel: the second is
    /// told to wait, nabd is not asked; a refused search (busy) takes no
    /// turn; a minute later, the ears are searched again.
    #[tokio::test]
    async fn ears_home_once_a_minute() {
        let turn = EarsTurn::default();
        let (telegram, nostr) = (turn.clone(), turn.clone());
        let busy = telegram.take(1000, async { Err(EARS_BUSY.to_owned()) });
        assert_eq!(busy.await, Err(EARS_BUSY.to_owned()));
        assert_eq!(telegram.take(1000, async { Ok(()) }).await, Ok(()));
        let asked = std::sync::atomic::AtomicBool::new(false);
        let again = nostr.take(1059, async {
            asked.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(again.await, Err(EARS_TOO_SOON.to_owned()));
        assert!(!asked.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(nostr.take(1060, async { Ok(()) }).await, Ok(()));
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

    /// The turn of `/journal`, whatever the channel: twice in a minute,
    /// the second waits; two channels at once, one journal; a refused ask
    /// (the switch off, the role taken away) takes no turn.
    #[tokio::test]
    async fn journal_turn_shared_by_the_channels() -> anyhow::Result<()> {
        let turn = JournalTurn::default();
        // Refused: no turn taken, the next one may ask.
        let refused = turn
            .take(async { Err(REMOTE_HELP_OFF.to_owned()) }, || async {})
            .await;
        assert_eq!(refused, Err(REMOTE_HELP_OFF.to_owned()));
        // Telegram and Nostr at once (as two services, one clone each):
        // one asks root, the other is told to wait.
        let (telegram, nostr) = (turn.clone(), turn.clone());
        let slow = || async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok(())
        };
        let (first, second) = tokio::join!(
            telegram.take(slow(), || async {}),
            nostr.take(slow(), || async {})
        );
        let mut answers = [first, second];
        answers.sort();
        assert_eq!(answers, [Ok(()), Err(JOURNAL_TOO_SOON.to_owned())]);
        // Root answered, within the minute: still too soon.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let again = turn.take(async { Ok(()) }, || async {}).await;
        assert_eq!(again, Err(JOURNAL_TOO_SOON.to_owned()));
        // The services stopped and started again (the warren row switched
        // off and on, a failure): their rabbits go, the turn of `Common`,
        // made once by main.rs, stays.
        drop((telegram, nostr));
        let restarted = turn.clone();
        let again = restarted.take(async { Ok(()) }, || async {}).await;
        assert_eq!(again, Err(JOURNAL_TOO_SOON.to_owned()));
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

    /// The switch off (or on, the warren row off): no action is asked of
    /// root, nothing kept, on Telegram as on Nostr; on, a person no longer
    /// allowed to restart the rabbit is refused the same way.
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
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, 'Zoé', now())",
            &[],
        )
        .await?;
        let zoe = format!("{}42", nabvoices::ASKED_BY_TELEGRAM);
        // Off; then on, but the warren row off (the switch hidden).
        for row in ["", "UPDATE nabwarrend_config SET remote_help = true"] {
            if !row.is_empty() {
                db.execute(row, &[]).await?;
            }
            assert!(!remote_help_on(&db).await);
            for request in [
                Request::Upgrade,
                Request::Restart(remote::Unit::Nabz),
                Request::Journal,
            ] {
                for asked_by in [asked_by(&lea), zoe.clone()] {
                    assert_eq!(
                        remote_help(&db, &path, request, &asked_by).await,
                        Err(REMOTE_HELP_OFF.to_owned()),
                        "{request:?} {asked_by}"
                    );
                }
            }
        }
        db.execute("UPDATE nabwarrend_config SET enabled = true", &[])
            .await?;
        assert!(remote_help_on(&db).await);
        let tom = "b".repeat(64);
        let unpaired = format!("{}43", nabvoices::ASKED_BY_TELEGRAM);
        for asked_by in [
            asked_by(&tom),
            asked_by("inconnue"),
            String::new(),
            unpaired,
            format!("{}Zoé", nabvoices::ASKED_BY_TELEGRAM),
            // A Nostr key given as a Telegram chat, and the other way.
            format!("{}{lea}", nabvoices::ASKED_BY_TELEGRAM),
            asked_by("42"),
        ] {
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
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, remote_help = true",
            &[],
        )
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

    /// On Telegram, an account paired is allowed, as `/redemarrer`: kept
    /// for the row with its name, never its chat.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_from_telegram_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_telegram").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) \
             VALUES (987654321, 'Zoé', now())",
            &[],
        )
        .await?;
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, remote_help = true",
            &[],
        )
        .await?;
        let zoe = format!("{}987654321", nabvoices::ASKED_BY_TELEGRAM);
        remote_help(&db, &path, Request::Upgrade, &zoe)
            .await
            .map_err(anyhow::Error::msg)?;
        assert_eq!(std::fs::read_to_string(&path)?, "upgrade\n");
        assert_eq!(
            kept(&db).await?,
            [("Zoé (Telegram)".to_owned(), "upgrade".to_owned())]
        );
        let row: String = db
            .query_one("SELECT h::text FROM nabwarrend_help h", &[])
            .await?
            .try_get(0)?;
        assert!(!row.contains("987654321"), "{row}");
        Ok(())
    }

    /// A Telegram name too long for the row (up to 100 characters, many
    /// of two bytes): cut, by characters, to fit with « (Telegram) » in
    /// 40, and the action kept.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_long_telegram_name_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_nom_long").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        let name = "Éléonore-Hélène ".repeat(7);
        let name: String = name.chars().take(100).collect();
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, $1, now())",
            &[&name],
        )
        .await?;
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, remote_help = true",
            &[],
        )
        .await?;
        let asked_by = format!("{}42", nabvoices::ASKED_BY_TELEGRAM);
        remote_help(&db, &path, Request::Upgrade, &asked_by)
            .await
            .map_err(anyhow::Error::msg)?;
        let kept = kept(&db).await?;
        let shown: String = name.chars().take(29).collect();
        assert_eq!(
            kept,
            [(format!("{shown} (Telegram)"), "upgrade".to_owned())]
        );
        assert_eq!(kept[0].0.chars().count(), HELPER_WIDTH);
        Ok(())
    }

    /// No action without its trace: the row cannot be written, root is
    /// asked nothing.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn remote_help_not_kept_not_asked_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_aide_sans_trace").await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, 'Zoé', now())",
            &[],
        )
        .await?;
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, remote_help = true",
            &[],
        )
        .await?;
        db.execute("DROP TABLE nabwarrend_help", &[]).await?;
        let asked_by = format!("{}42", nabvoices::ASKED_BY_TELEGRAM);
        assert_eq!(
            remote_help(&db, &path, Request::Upgrade, &asked_by).await,
            Err(REMOTE_HELP_FAILED.to_owned())
        );
        assert!(!path.exists());
        Ok(())
    }

    /// The name of a Telegram account in the row: short, kept whole; long,
    /// cut by characters (not bytes), always with « (Telegram) ».
    #[test]
    fn telegram_name_in_the_row() {
        assert_eq!(from_telegram("Léa"), "Léa (Telegram)");
        assert_eq!(from_telegram(""), " (Telegram)");
        let long = from_telegram(&"é".repeat(41));
        assert_eq!(long, format!("{} (Telegram)", "é".repeat(29)));
        assert_eq!(long.chars().count(), HELPER_WIDTH);
        let exact = "a".repeat(29);
        assert_eq!(from_telegram(&exact), format!("{exact} (Telegram)"));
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
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, remote_help = true",
            &[],
        )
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
