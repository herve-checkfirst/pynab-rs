//! Welcome home (presence of the phones over Bluetooth): the rabbit
//! greets someone who comes home after an absence, and may sleep while
//! everyone is away. In the code: `presence`, and `nabpresenced` for its
//! tables and card (the naming of pynab's services).
//!
//! Settings: the card of nabweb-rs (tables nabpresenced_config and
//! nabpresenced_phone, migration 0005_presence; the contract is the crate
//! nabpresence). nabz never touches the Bluetooth chip: it asks nabz-bt (a
//! small privileged daemon) whether each phone answers, one question at a
//! time, spaced ([`household`]). It writes back, for the card, the state of
//! each phone, when it was last seen, and the problem of Bluetooth as a
//! whole. The name a phone gives over Bluetooth never reaches nabz.
//!
//! - A greeting ([`greeting`]) when a phone comes back (seen without a miss
//!   for [`household::SEEN_BEFORE_ARRIVAL`]) after at least the absence of
//!   the card, outside quiet hours (and only once the clock is
//!   synchronized); never for the first state after nabz starts (or after a
//!   change of the phone's address).
//!   After it, a phrase said with the voice of the message server, if the
//!   card asks for it for this phone ([`phrases`]): prepared in advance, a
//!   return asks nothing of the server.
//! - Sleep while everyone is away (off by default): see [`sleep`].
//! - Each return after the absence of the card is told to the webhook of
//!   the automations, if its row sends the events (`welcome_home`, without
//!   the phone nor the person).
//!
//! Privacy: nothing of a person (first name, address, id) nor of the comings
//! and goings (greeting played, phrase said, sleep asked) is ever logged, at
//! any level: in a household of one, a greeting is a return. The first name
//! is read only to be put in the phrases. In the database, a state
//! is never kept more than 24 hours (`nabpresence::status`): emptied at the
//! start, every hour (then the table is vacuumed, so that old versions of
//! its rows do not stay on the SD card), and all of it when the card is
//! turned off. The last answer is kept to the minute. The states in memory
//! are lost with nabz.

pub mod client;
pub mod greeting;
pub mod household;
pub mod phrases;
pub mod sleep;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use nabpresence::Address;
use nabpresence::protocol::{Failure, Outcome, SOCKET};
use nabpresence::settings::{DAY_MINUTES, Greeting, Quiet};
use nabpresence::status::{FORGET, PURGE, Problem, State};
use nabvoices::Tone;
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_postgres::Client;

use crate::choreographies::Library;
use crate::happenings::{Happening, Happenings};
use crate::nabd::Nabd;
use crate::services::{self, clock, wait_or_reload};
use household::{Change, Household};
use sleep::{ClockNow, Home, Sleep};

/// The database is emptied of what is older than 24 hours this often.
const PURGE_EVERY: Duration = Duration::from_secs(3600);
/// A state that does not change is written again this often at most (the
/// card shows when it was last confirmed; fewer writes on the SD card).
const REFRESH: Duration = Duration::from_secs(900);

/// A phone of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub id: i32,
    pub address: Address,
    pub greeting: Greeting,
    /// The phrases one of which may follow the greeting, its first name put
    /// in: its own and those for everyone ([`phrases::SPOKEN`]); none if
    /// its card does not say one.
    pub phrases: Vec<String>,
}

/// The settings of the card, and its phones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub absence: Duration,
    pub quiet: Quiet,
    pub sleep_when_away: bool,
    pub phones: Vec<Phone>,
}

impl Settings {
    /// Phones are asked: the card is on and has phones.
    fn active(&self) -> bool {
        self.enabled && !self.phones.is_empty()
    }
}

/// Minutes of a column, within a day (the column checks it already).
fn minutes(value: i32) -> u16 {
    u16::try_from(value.clamp(0, i32::from(DAY_MINUTES) - 1)).unwrap_or(0)
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_one(
            "SELECT enabled, absence_minutes, quiet_start, quiet_end, sleep_when_away \
             FROM nabpresenced_config WHERE id = 1",
            &[],
        )
        .await?;
    let absence: i32 = row.try_get(1)?;
    let mut spoken: HashMap<i32, Vec<String>> = HashMap::new();
    for phrase in db.query(phrases::SPOKEN, &[]).await? {
        let (name, text): (String, String) = (phrase.try_get(1)?, phrase.try_get(2)?);
        spoken
            .entry(phrase.try_get(0)?)
            .or_default()
            .push(nabvoices::fill(&text, &name));
    }
    let mut phones = Vec::new();
    for phone in db
        .query(
            "SELECT id, address, greeting FROM nabpresenced_phone ORDER BY id",
            &[],
        )
        .await?
    {
        let address: String = phone.try_get(1)?;
        let greeting: String = phone.try_get(2)?;
        let Ok(address) = address.parse() else {
            // Impossible through the card (the table checks it); never said whose.
            tracing::warn!("a phone of the welcome by phone left out: invalid address");
            continue;
        };
        let id = phone.try_get(0)?;
        phones.push(Phone {
            id,
            address,
            greeting: Greeting::from_key(&greeting).unwrap_or(Greeting::EarsAndLights),
            phrases: spoken.remove(&id).unwrap_or_default(),
        });
    }
    Ok(Settings {
        enabled: row.try_get(0)?,
        absence: Duration::from_secs(u64::from(absence.max(0).unsigned_abs()) * 60),
        quiet: Quiet {
            start: minutes(row.try_get(2)?),
            end: minutes(row.try_get(3)?),
        },
        sleep_when_away: row.try_get(4)?,
        phones,
    })
}

/// The clock of the rabbit, for quiet hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// Synchronized (NTP) since the start of the rabbit: until then, its
    /// time may be anything.
    pub synchronized: bool,
    /// Minute of the day, local time.
    pub minute: u16,
}

impl LocalTime {
    /// Quiet hours, or a time that cannot be trusted yet.
    pub fn quiet(self, quiet: Quiet) -> bool {
        !self.synchronized || quiet.contains(self.minute)
    }
}

/// Is a return after `away` a return home, after the absence of the card
/// (the automations hear it, quiet hours or not)?
pub fn back_after_absence(settings: &Settings, away: Duration) -> bool {
    away >= settings.absence
}

/// Is a return after `away`, at `time`, greeted?
pub fn greets(settings: &Settings, away: Duration, time: LocalTime) -> bool {
    back_after_absence(settings, away) && !time.quiet(settings.quiet)
}

/// What the service needs of the rabbit (a fake one in tests).
pub trait Rabbit {
    /// Sends a packet to nabd.
    async fn send(&self, packet: &Value) -> Result<()>;
    fn local_time(&self) -> LocalTime;
    /// Asks nabz-bt whether the phone at `address` answers.
    async fn ask(&self, address: Address) -> Result<Outcome, Problem>;
    /// The saved choreographies.
    fn library(&self) -> &Library;
    /// The folder of the prepared voices ([`nabvoices::VOICES_DIR`]).
    fn voices(&self) -> &Path;
}

/// The real one: nabd, the clock, `/run/nabz-bt.sock`.
struct RealRabbit {
    nabd: Arc<Nabd>,
    library: Library,
    socket: PathBuf,
    voices: PathBuf,
}

impl Rabbit for RealRabbit {
    async fn send(&self, packet: &Value) -> Result<()> {
        self.nabd.send(packet).await
    }

    fn local_time(&self) -> LocalTime {
        let now = services::local_now();
        LocalTime {
            synchronized: clock::synchronized_since_boot(),
            minute: minutes(i32::from(now.hour()) * 60 + i32::from(now.minute())),
        }
    }

    async fn ask(&self, address: Address) -> Result<Outcome, Problem> {
        client::ask_daemon(&self.socket, address).await
    }

    fn library(&self) -> &Library {
        &self.library
    }

    fn voices(&self) -> &Path {
        &self.voices
    }
}

async fn set_state(db: &Client, id: i32, state: State) -> Result<()> {
    db.execute(
        "UPDATE nabpresenced_phone SET state = $2, state_at = now(), \
         last_seen = CASE WHEN $3 THEN date_trunc('minute', now()) ELSE last_seen END \
         WHERE id = $1",
        &[&id, &state.key(), &(state == State::Present)],
    )
    .await?;
    Ok(())
}

async fn reset_states(db: &Client, ids: &[i32]) -> Result<()> {
    db.execute(
        "UPDATE nabpresenced_phone SET state = 'unknown', state_at = NULL WHERE id = ANY($1)",
        &[&ids],
    )
    .await?;
    Ok(())
}

async fn welcome_sleep(db: &Client) -> Result<Sleep> {
    let key: String = db
        .query_one(
            "SELECT welcome_sleep FROM nabpresenced_config WHERE id = 1",
            &[],
        )
        .await?
        .try_get(0)?;
    Ok(Sleep::from_key(&key).unwrap_or_default())
}

async fn set_welcome_sleep(db: &Client, sleep: Sleep) -> Result<()> {
    db.execute(
        "UPDATE nabpresenced_config SET welcome_sleep = $1 WHERE id = 1",
        &[&sleep.key()],
    )
    .await?;
    Ok(())
}

async fn set_problem(db: &Client, problem: Problem) -> Result<()> {
    db.execute(
        "UPDATE nabpresenced_config SET problem = $1 WHERE id = 1",
        &[&problem.key()],
    )
    .await?;
    Ok(())
}

/// What an answer says of Bluetooth as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    /// Bluetooth works.
    Fine,
    /// A problem of Bluetooth as a whole (shown by the card).
    Problem(Problem),
    /// Nothing about it (a failure for one phone only).
    Unchanged,
}

/// The problem of Bluetooth as a whole that a failure of nabz-bt shows, if
/// it concerns more than one phone.
fn bluetooth_wide(failure: Failure) -> Option<Problem> {
    match failure {
        Failure::NoController => Some(Problem::NoController),
        Failure::Controller => Some(Problem::Controller),
        Failure::Remote | Failure::Timeout => None,
    }
}

/// The outcome of the question to nabz-bt, and what it says of Bluetooth.
async fn ask<R: Rabbit>(rabbit: &R, address: Address) -> (Outcome, Health) {
    match rabbit.ask(address).await {
        Ok(outcome @ (Outcome::Present | Outcome::Absent)) => (outcome, Health::Fine),
        Ok(Outcome::Failed(failure)) => (
            Outcome::Failed(failure),
            bluetooth_wide(failure).map_or(Health::Unchanged, Health::Problem),
        ),
        // No answer at all: a failure for the schedule, never an absence.
        Err(problem) => (
            Outcome::Failed(Failure::Controller),
            Health::Problem(problem),
        ),
    }
}

/// The state of the service between two questions.
struct Service {
    house: Household,
    /// The problem last written (None: not yet).
    problem: Option<Problem>,
    /// What the welcome did with the override of the Clock (kept in the
    /// database: a restart of nabz goes on from there).
    sleep: Sleep,
    /// Who was at home at the previous look.
    home_before: Home,
    /// The clock of the rabbit was synchronized at the previous question.
    synchronized: bool,
    /// The state last written of each phone, and when.
    written: HashMap<i32, (State, Instant)>,
    last_purge: Option<Instant>,
    /// The phrase said at the last greeting of each phone (in memory only).
    last_phrase: HashMap<i32, String>,
    /// Draws the phrases.
    random: fastrand::Rng,
}

impl Service {
    fn new(mut random: fastrand::Rng, sleep: Sleep) -> Service {
        Service {
            random: random.fork(),
            last_phrase: HashMap::new(),
            house: Household::new(random),
            problem: None,
            sleep,
            home_before: Home::Unknown,
            synchronized: false,
            written: HashMap::new(),
            last_purge: None,
        }
    }

    async fn note_problem(&mut self, db: &Client, problem: Problem) -> Result<()> {
        if self.problem != Some(problem) {
            if problem != Problem::None {
                tracing::warn!(
                    problem = problem.key(),
                    "welcome by phone: Bluetooth problem"
                );
            }
            set_problem(db, problem).await?;
            self.problem = Some(problem);
        }
        Ok(())
    }

    /// Every hour: what is older than 24 hours goes, and the rate of the
    /// isolated misses (debug, without saying whose).
    async fn purge_if_due(&mut self, db: &Client, now: Instant) -> Result<()> {
        if self
            .last_purge
            .is_some_and(|last| now.saturating_duration_since(last) < PURGE_EVERY)
        {
            return Ok(());
        }
        db.execute(PURGE, &[]).await?;
        // Old versions of the rows go too (no transaction: VACUUM alone).
        db.batch_execute("VACUUM nabpresenced_phone").await?;
        if self.last_purge.is_some() {
            let misses = std::mem::take(&mut self.house.misses);
            // A target of its own: RUST_LOG=info,nabz::presence::radio=debug
            // shows these hourly counts without the debug lines that tell
            // when the household comes and goes (greeting, sleep).
            tracing::debug!(
                target: "nabz::presence::radio",
                questions = misses.questions,
                isolated_misses = misses.isolated,
                "Welcome home: calls missed by phones at home, last hour"
            );
        }
        self.last_purge = Some(now);
        Ok(())
    }

    /// Writes the state of `id`: at once if it changed (or `force`), else at
    /// most every [`REFRESH`].
    async fn write_state(
        &mut self,
        db: &Client,
        id: i32,
        state: State,
        now: Instant,
    ) -> Result<()> {
        let fresh = self.written.get(&id).is_some_and(|(written, at)| {
            *written == state && now.saturating_duration_since(*at) < REFRESH
        });
        if !fresh {
            set_state(db, id, state).await?;
            self.written.insert(id, (state, now));
        }
        Ok(())
    }

    /// The sleep while away, after a change of who is at home (never
    /// logged).
    async fn look_at_sleep(&mut self, db: &Client, settings: &Settings, quiet: bool) -> Result<()> {
        let home = self.house.home(Instant::now());
        let enabled = settings.active() && settings.sleep_when_away;
        if enabled || self.sleep != Sleep::Idle {
            let (scheduled, override_) = clock::schedule_now(db).await?;
            let clock = ClockNow {
                override_,
                scheduled,
            };
            let (sleep, write) =
                sleep::decide(self.sleep, enabled, (self.home_before, home), clock, quiet);
            if let Some(value) = write {
                clock::set_override(db, value).await?;
            }
            if sleep != self.sleep {
                set_welcome_sleep(db, sleep).await?;
                self.sleep = sleep;
            }
        }
        self.home_before = home;
        Ok(())
    }

    /// Not while the rabbit sleeps on the order of someone
    /// ([`sleep::greeting_allowed`]).
    async fn greeting_allowed(&self, db: &Client) -> Result<bool> {
        let (scheduled, override_) = clock::schedule_now(db).await?;
        Ok(sleep::greeting_allowed(
            self.sleep,
            ClockNow {
                override_,
                scheduled,
            },
        ))
    }

    /// The resource of the phrase said after the greeting of `phone`, if
    /// one of its phrases has its voice ready ([`phrases::draw`]). Only the
    /// files of `voices` are looked at: never the message server.
    fn phrase(&mut self, phone: &Phone, voices: &Path) -> Option<String> {
        let ready: Vec<&str> = phone
            .phrases
            .iter()
            .map(String::as_str)
            .filter(|text| nabvoices::path(voices, text, Tone::Normal).exists())
            .collect();
        let last = self.last_phrase.get(&phone.id).map(String::as_str);
        let text = phrases::draw(&ready, last, &mut self.random)?.to_owned();
        let resource = nabvoices::resource(&text, Tone::Normal);
        self.last_phrase.insert(phone.id, text);
        Some(resource)
    }

    /// The first synchronization of the clock (NTP) since the start: the
    /// times of the database may have jumped; everything is purged again and
    /// written anew.
    async fn note_time(&mut self, db: &Client, time: LocalTime) -> Result<()> {
        if time.synchronized && !self.synchronized {
            self.written.clear();
            self.last_purge = None;
            self.purge_if_due(db, Instant::now()).await?;
        }
        self.synchronized = time.synchronized;
        Ok(())
    }
}

/// Follows the phones of the card until nabz stops.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    reload: watch::Receiver<()>,
    happenings: Happenings,
) -> Result<()> {
    let rabbit = RealRabbit {
        nabd,
        library: Library::default(),
        socket: PathBuf::from(SOCKET),
        voices: services::data_path(nabvoices::VOICES_DIR),
    };
    run_with(&db, &rabbit, reload, fastrand::Rng::new(), &happenings).await
}

async fn run_with<R: Rabbit>(
    db: &Client,
    rabbit: &R,
    mut reload: watch::Receiver<()>,
    random: fastrand::Rng,
    happenings: &Happenings,
) -> Result<()> {
    let mut service = Service::new(random, welcome_sleep(db).await?);
    loop {
        service.purge_if_due(db, Instant::now()).await?;
        let settings = settings(db).await?;
        if !settings.active() {
            // Nothing is kept of a card turned off.
            service.house.trackers.clear();
            service.written.clear();
            db.execute(FORGET, &[]).await?;
            service.note_problem(db, Problem::None).await?;
            let quiet = rabbit.local_time().quiet(settings.quiet);
            service.look_at_sleep(db, &settings, quiet).await?;
            wait_or_reload(&mut reload, None).await?;
            continue;
        }
        let phones: Vec<(i32, Address)> = settings
            .phones
            .iter()
            .map(|phone| (phone.id, phone.address))
            .collect();
        let started = service.house.follow(&phones, Instant::now());
        service
            .written
            .retain(|id, _| phones.iter().any(|(phone, _)| phone == id));
        service
            .last_phrase
            .retain(|id, _| phones.iter().any(|(phone, _)| phone == id));
        reset_states(db, &started).await?;
        let quiet = rabbit.local_time().quiet(settings.quiet);
        service.look_at_sleep(db, &settings, quiet).await?;
        while let Some((id, when)) = service.house.next() {
            tokio::select! {
                () = tokio::time::sleep_until(when) => {}
                changed = reload.changed() => {
                    changed?;
                    break;
                }
            }
            let Some(address) = service
                .house
                .trackers
                .get(&id)
                .map(|tracker| tracker.address)
            else {
                break;
            };
            // The period counts from the start of a question, never from its
            // end: a call that lasts (a phone away) does not slow its phone down.
            let asked_at = Instant::now();
            let (outcome, health) = ask(rabbit, address).await;
            match health {
                Health::Fine => service.note_problem(db, Problem::None).await?,
                Health::Problem(problem) => service.note_problem(db, problem).await?,
                Health::Unchanged => {}
            }
            let change = service.house.record(id, outcome, asked_at);
            let now = Instant::now();
            let state = service
                .house
                .trackers
                .get(&id)
                .map_or(State::Unknown, |tracker| tracker.state);
            match change {
                Change::Settled(_) | Change::Left | Change::Arrived { .. } => {
                    service.written.remove(&id);
                }
                Change::Seen | Change::None => {}
            }
            if state != State::Unknown && !matches!(outcome, Outcome::Failed(_)) {
                service.write_state(db, id, state, now).await?;
            }
            let time = rabbit.local_time();
            // The automations hear every return after the absence of the
            // card, quiet hours or not (they choose what to do then).
            if let Change::Arrived { away } = change
                && back_after_absence(&settings, away)
            {
                happenings.tell(Happening::WelcomeHome);
            }
            if let Change::Arrived { away } = change
                && greets(&settings, away, time)
                && service.greeting_allowed(db).await?
                && let Some(phone) = settings.phones.iter().find(|phone| phone.id == id)
            {
                let phrase = service.phrase(phone, rabbit.voices());
                let expiration = services::expires_in(greeting::EXPIRATION_MINUTES);
                let packet = greeting::command(
                    &phone.greeting,
                    rabbit.library(),
                    &expiration,
                    phrase.as_deref(),
                )
                .await?;
                rabbit.send(&packet).await?;
            }
            service.note_time(db, time).await?;
            service
                .look_at_sleep(db, &settings, time.quiet(settings.quiet))
                .await?;
            service.purge_if_due(db, now).await?;
        }
    }
}

#[cfg(test)]
mod tests;
