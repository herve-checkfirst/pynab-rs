//! The voices prepared in advance (service "voices prepared"): the wishes
//! of the birthdays, the scheduled messages, the resumptions of the audio
//! books, the phrases of the welcome by phone, the phrases of the room
//! (nabz 1.12), the phrases of the rain within the hour (1.24). Each is a
//! (text, tone) kept in [`nabvoices::VOICES_DIR`] under its name
//! ([`nabvoices::key`]): ready when its file is there, at the moment it is
//! needed, without the network. Two makers
//! ([`Preparer::next`]): the message server (an announcement for this
//! rabbit only, an mp3 downloaded once), or, without one or while it fails
//! ([`SERVER_DOWN`]), the rabbit itself (1.23: nabz-piper, minutes a text, a
//! WAV; `crate::piper`).
//!
//! One worker for every voice, one request or computation at a time. The
//! server: at most half of its limits ([`RATE`]: the other half for the
//! texts said at once), backing off when it refuses ([`BACKOFF_429`]). The
//! rabbit: the voices urgent (due within [`URGENT`]: a message said as soon
//! as ready, a wish of tomorrow) at once, the others at night only. Each
//! round:
//!
//! 1. the voices wanted are read ([`wanted`]), and, once the clock is
//!    right, the files of the folder that are not one of them removed
//!    (unfinished ones included; those the rabbit computed kept a while:
//!    [`remove_unused`]), whatever the maker;
//! 2. the rabbit must make its voices itself and lacks the Piper model of
//!    its language: downloaded (the voices it computed with another one
//!    removed: [`forget_other_model`]);
//! 3. no maker: nothing more until the settings change (espeak-ng missing:
//!    looked for again after [`BACKOFF`]);
//! 4. a request being made: followed (its state read every [`CHECK`], and
//!    at a ring of the doorbell), its voice downloaded once ready;
//! 5. otherwise the first voice missing, the soonest needed first, is asked
//!    of the server, or computed, unless it could not be said less than
//!    [`RETRY_FAILED`] ago.
//!
//! The requests and failures are kept in memory ([`Preparer`]): a restart
//! of nabz asks again, once, the voice being made (or computes it again).
//! Nothing of a text in the logs: neither the text nor its name.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nabvoices::{LocalState, Origin, PiperVoice, Tone};
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_postgres::Client;

use super::{Synthesized, doorbell, wait_ready};
use crate::birthdays::{read_wishes, schedule};
use crate::piper::{Computed, Piper};
use crate::services::{clock, data_path, wait_or_reload};
use crate::voice::{self, AUDIO_NOT_WRITTEN, Enrolment, VoiceError};

/// Requests asked of the server, at most, in an hour and in a day: half of
/// its limits for the announcements of a rabbit (20 and 60).
const RATE: [(usize, Duration); 2] = [
    (10, Duration::from_secs(3600)),
    (30, Duration::from_secs(24 * 3600)),
];
/// The waits after successive refusals for too many requests (429), the
/// last one repeated; back to the first after a request accepted.
const BACKOFF_429: [Duration; 4] = [
    Duration::from_secs(10 * 60),
    Duration::from_secs(20 * 60),
    Duration::from_secs(40 * 60),
    Duration::from_secs(60 * 60),
];
/// The wait after any other error of the server (unreachable, token
/// refused: 401), or of the card (the file cannot be written); and before
/// espeak-ng is looked for again.
const BACKOFF: Duration = Duration::from_secs(10 * 60);
/// How long the message server may fail (unreachable, its token refused,
/// failing) before the rabbit prepares its voices itself
/// ([`nabvoices::SERVER_QUIET`] then left for the web interface).
const SERVER_DOWN: Duration = Duration::from_secs(6 * 3600);
/// A text the server could not say is asked again after this delay (the
/// failure may be temporary).
const RETRY_FAILED: Duration = Duration::from_secs(24 * 3600);
/// The state of the request being made is read this often (and at a ring
/// of the doorbell)…
const CHECK: Duration = Duration::from_secs(60);
/// … for at most this long, before a new round (the voices wanted read
/// again, the cleaning); renewed while the server is still making it.
const FOLLOW: Duration = Duration::from_secs(3600);
/// The wait after an error of the database.
const ROUND_RETRY: Duration = Duration::from_secs(10 * 60);
/// The due of a voice needed at any time (a phrase of the welcome): after
/// every dated one.
const ANY_TIME: Timestamp = Timestamp::MAX;
/// The longest period of [`RATE`] (its last): older requests are forgotten.
const LONGEST_PERIOD: Duration = RATE[1].1;
/// The voices the rabbit computes itself due within this are computed at
/// once, at any hour (a message said as soon as ready is due when it was
/// written); the others at night only.
const URGENT: SignedDuration = SignedDuration::from_hours(48);
/// The hours of the night (local time, from 1 am to 6 am excluded) when
/// the rabbit computes the voices that are not urgent, even awake.
const NIGHT_HOURS: std::ops::Range<i8> = 1..6;
/// Voices that are not urgent waiting for the night: the time read again
/// this often.
const NIGHT_CHECK: Duration = Duration::from_secs(15 * 60);
/// A download of the Piper model that failed is tried again after this.
const FETCH_RETRY: Duration = Duration::from_secs(3600);
/// A voice computed by the rabbit (minutes of work) no longer wanted is
/// kept this long after it was last wanted: the wishes of a year come back
/// the next…
const KEEP_COMPUTED: Duration = Duration::from_secs(400 * 24 * 3600);
/// … within this room (the voices computed and no longer wanted), the
/// oldest removed first.
const KEEP_COMPUTED_BYTES: u64 = 150 * 1024 * 1024;
/// When a voice computed is last wanted is its date (mtime), renewed once
/// older than this: not a write at each round.
const RENEW_AFTER: Duration = Duration::from_secs(24 * 3600);

/// A voice to have ready ([`Voice::new`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    text: String,
    tone: Tone,
    /// Its name ([`nabvoices::key`] of the text and the tone), worked out
    /// once.
    key: String,
    /// When it is needed: the soonest is made first.
    pub due: Timestamp,
    /// Already said (a scheduled message of today, that nabd may still
    /// play when the rabbit wakes up): its file is kept, never asked for.
    pub said: bool,
}

impl Voice {
    pub fn new(text: String, tone: Tone, due: Timestamp, said: bool) -> Voice {
        Voice {
            key: nabvoices::key(&text, tone),
            text,
            tone,
            due,
            said,
        }
    }

    fn key(&self) -> &str {
        &self.key
    }

    /// Its file in `folder` made by `origin`.
    fn file(&self, folder: &Path, origin: Origin) -> PathBuf {
        folder.join(nabvoices::file_name(&self.key, origin))
    }

    /// Its file from the server in `folder`.
    #[cfg(test)]
    fn path(&self, folder: &Path) -> PathBuf {
        self.file(folder, Origin::Server)
    }

    /// Its file is in `folder`, from the server or the rabbit.
    fn ready(&self, folder: &Path) -> bool {
        nabvoices::prepared(folder, &self.text, self.tone)
    }

    /// Urgent at `wall`: due within [`URGENT`].
    fn urgent(&self, wall: Timestamp) -> bool {
        self.due <= wall.checked_add(URGENT).unwrap_or(Timestamp::MAX)
    }
}

/// The voices wanted, from the tables that say texts in advance, the
/// soonest needed first, each once ([`merge`]): the wishes of the
/// birthdays, of the anniversary of the wedding and of the International
/// Rabbit Day (due their next celebration), the scheduled messages (due
/// when they are said; said ones kept until the service of the scheduled
/// messages removes them, the day after; a message said as soon as ready,
/// `as_ready`, is due when it was written, its `at`: urgent), the
/// resumptions of the audio books (one for each book left on the way, at
/// any time), the phrases of the phones whose welcome says one (theirs and
/// those for everyone, with their name; at any time), the five phrases of
/// the room in the language of the rabbit if its board has a `sensor`
/// ([`room_phrases`]; at any time), the ten of the rain within the hour if
/// it is said aloud ([`rain_phrases`]; at any time), and the exquisite
/// corpses drawn in advance (at any time; done ones kept until the service
/// removes them, with their voices, an hour later). `now` and `zone`
/// order them, and choose the phrase of the year of the Rabbit Day: [`run`]
/// cleans the voices once the clock is right only.
pub async fn wanted(
    db: &Client,
    now: Timestamp,
    zone: &TimeZone,
    sensor: bool,
) -> Result<Vec<Voice>> {
    let mut voices = Vec::new();
    let today = now.to_zoned(zone.clone()).date();
    for wish in read_wishes(db, today).await? {
        let Some(date) = wish.feast.next(today) else {
            continue; // a day of no year: never sung
        };
        let midnight = schedule::local_timestamp(date, jiff::civil::Time::midnight(), zone)
            .unwrap_or(ANY_TIME);
        voices.push(Voice::new(wish.text(), Tone::Normal, midnight, false));
    }
    for message in crate::scheduled::read(db).await? {
        voices.push(Voice::new(
            message.text,
            message.tone,
            message.at,
            message.said,
        ));
    }
    // The resumptions of the audio books: one for each book left on the
    // way, at any time.
    for text in crate::librivox::resume_texts(db).await? {
        voices.push(Voice::new(text, Tone::Normal, ANY_TIME, false));
    }
    // The same reading as the welcome's: the same texts, the same voices.
    for row in db.query(crate::presence::phrases::SPOKEN, &[]).await? {
        let (name, phrase): (String, String) = (row.try_get(1)?, row.try_get(2)?);
        voices.push(Voice::new(
            nabvoices::fill(&phrase, &name),
            Tone::Normal,
            ANY_TIME,
            false,
        ));
    }
    for phrase in room_phrases(db, sensor).await? {
        voices.push(Voice::new(phrase.to_owned(), Tone::Normal, ANY_TIME, false));
    }
    for phrase in rain_phrases(db).await? {
        voices.push(Voice::new(phrase.to_owned(), Tone::Normal, ANY_TIME, false));
    }
    // The exquisite corpses drawn in advance (1.25): at any time, the rabbit
    // computes them at night; a sentence done is kept until removed.
    for row in db.query(crate::services::cadavres::PHRASES, &[]).await? {
        voices.push(Voice::new(
            row.try_get(0)?,
            Tone::Normal,
            ANY_TIME,
            row.try_get(1)?,
        ));
    }
    Ok(merge(voices))
}

/// The phrases of the rain within the hour, in the language of the
/// rabbit, if the Weather row says it aloud (1.24): none otherwise, not to
/// compute them for nothing.
async fn rain_phrases(db: &Client) -> Result<Vec<&'static str>> {
    let aloud = db
        .query_opt(
            "SELECT rain_aloud FROM nabweatherd_config WHERE id = 1",
            &[],
        )
        .await?
        .map(|row| row.try_get::<_, bool>(0))
        .transpose()?
        .unwrap_or(false);
    if !aloud {
        return Ok(Vec::new());
    }
    let language = meteofrance::rain::Language::french(crate::db::french(db).await?);
    Ok(meteofrance::rain::phrases(language).to_vec())
}

/// The phrases of the room (the word of the air, the alerts), in the
/// language of the rabbit, if its board has a `sensor`: none for the recent
/// boards, without one. Not the history of the room: a backup restored has
/// none, its voices would be cleaned away.
async fn room_phrases(db: &Client, sensor: bool) -> Result<Vec<&'static str>> {
    if !sensor {
        return Ok(Vec::new());
    }
    Ok(nabclient::climate::phrases(crate::db::french(db).await?).to_vec())
}

/// The voices sorted by due (stable: the order of the tables for the same
/// due), each (text, tone) once: due the soonest of its copies, said if
/// every copy is.
pub fn merge(mut voices: Vec<Voice>) -> Vec<Voice> {
    voices.sort_by_key(|voice| voice.due);
    let mut merged: Vec<Voice> = Vec::with_capacity(voices.len());
    let mut seen: HashMap<String, usize> = HashMap::new();
    for voice in voices {
        match seen.get(voice.key()) {
            Some(&index) => merged[index].said &= voice.said,
            None => {
                seen.insert(voice.key.clone(), merged.len());
                merged.push(voice);
            }
        }
    }
    merged
}

/// Removes from `folder` the voices none of `voices` is, and the unfinished
/// files (`.part`); anything else is left. The voices the rabbit computed
/// (minutes each) are kept [`KEEP_COMPUTED`] after they were last wanted
/// (their date: renewed while wanted), within [`KEEP_COMPUTED_BYTES`], the
/// oldest removed first. `now`: the time of the system, set.
pub fn remove_unused(folder: &Path, voices: &[Voice], now: SystemTime) {
    let wanted: HashSet<&str> = voices.iter().map(Voice::key).collect();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    // The voices computed no longer wanted: (last wanted, size, file).
    let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.ends_with(".part") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let Some(origin) = Origin::of_file(&name) else {
            continue;
        };
        let key = name.split('.').next().unwrap_or_default();
        let modified = entry
            .metadata()
            .and_then(|file| Ok((file.modified()?, file.len())));
        match (origin, wanted.contains(key), modified) {
            (Origin::Server, false, _) => {
                let _ = std::fs::remove_file(&path);
            }
            (Origin::Rabbit, true, Ok((modified, _))) => {
                if age(now, modified) >= RENEW_AFTER {
                    let _ = std::fs::File::open(&path).and_then(|file| file.set_modified(now));
                }
            }
            (Origin::Rabbit, false, Ok((modified, size))) => {
                if age(now, modified) >= KEEP_COMPUTED {
                    let _ = std::fs::remove_file(&path);
                } else {
                    kept.push((modified, size, path));
                }
            }
            _ => {}
        }
    }
    // Beyond the room, the oldest go first.
    kept.sort_by_key(|(modified, ..)| *modified);
    let mut total: u64 = kept.iter().map(|(_, size, _)| *size).sum();
    for (_, size, path) in kept {
        if total <= KEEP_COMPUTED_BYTES {
            break;
        }
        let _ = std::fs::remove_file(path);
        total = total.saturating_sub(size);
    }
}

/// How long before `now` a file was modified (none if after: a clock set
/// back).
fn age(now: SystemTime, modified: SystemTime) -> Duration {
    now.duration_since(modified).unwrap_or_default()
}

/// Removes the voices computed by the rabbit from `folder`: another Piper
/// model made them ([`forget_other_model`]).
fn remove_computed(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if Origin::of_file(&entry.file_name().to_string_lossy()) == Some(Origin::Rabbit) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The mark in [`nabvoices::VOICES_DIR`] of the Piper model the voices
/// computed by the rabbit were made with: its name.
const COMPUTED_WITH: &str = "modele-piper";

/// The voices computed in `folder` with another Piper model than `model`
/// (the rabbit changed language) removed, whoever makes the voices now:
/// another language would be heard. The mark then names `model`.
fn forget_other_model(folder: &Path, model: &str) {
    let mark = folder.join(COMPUTED_WITH);
    if std::fs::read_to_string(&mark).is_ok_and(|name| name == model) {
        return;
    }
    remove_computed(folder);
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&mark, model));
    if let Err(error) = written {
        tracing::warn!(%error, "voices prepared: the mark of the Piper model not written");
    }
}

/// Removes the voices no longer wanted ([`remove_unused`]), once the clock
/// is `synchronized` only: a Pi without a battery boots in another year,
/// whose phrase of the Rabbit Day would take the place of the voice
/// prepared for the right one.
async fn clean(folder: &Path, voices: &[Voice], synchronized: bool) -> Result<()> {
    if synchronized {
        let (folder, voices) = (folder.to_owned(), voices.to_vec());
        tokio::task::spawn_blocking(move || remove_unused(&folder, &voices, SystemTime::now()))
            .await?;
    }
    Ok(())
}

/// The request being made.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// The announcement on the server.
    id: i64,
    /// The voice asked: downloaded under this name.
    key: String,
    /// The server asked (its address): another one does not know the id.
    server: String,
}

/// What to do now ([`Preparer::next`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Follow the request being made: its announcement, its file.
    Follow { id: i64, file: String },
    /// Ask the server for this voice (an index of the voices given).
    Ask(usize),
    /// Compute this voice here, with the Piper model of the rabbit.
    Compute(usize),
    /// Download the Piper model of the rabbit.
    Fetch,
    /// Nothing before this delay (a backoff, the rate, a failure to try
    /// again, the night), but a change of the settings.
    Wait(Duration),
    /// Every voice is ready: nothing until the settings change.
    Idle,
}

impl Step {
    /// The sooner of two steps: something to do, the first first; else the
    /// shorter wait.
    fn sooner(self, other: Step) -> Step {
        match (self, other) {
            (Step::Wait(first), Step::Wait(second)) => Step::Wait(first.min(second)),
            (first @ (Step::Idle | Step::Wait(_)), Step::Idle) => first,
            (Step::Idle | Step::Wait(_), other) => other,
            (first, _) => first,
        }
    }
}

/// What the rabbit can make its voices with, this round.
#[derive(Debug, Clone, Copy)]
pub struct Makers<'a> {
    /// The message server it is enrolled on (its address).
    pub server: Option<&'a str>,
    /// Whether it can compute them itself with the Piper model of its
    /// language ([`nabvoices::local_ready`]).
    pub local: LocalState,
}

/// When a step is decided.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    pub now: Instant,
    /// The wall clock: the voices due within [`URGENT`] are urgent.
    pub wall: Timestamp,
    /// The rabbit computes the voices that are not urgent ([`night`]).
    pub night: bool,
}

/// The night, for the voices that are not urgent: the rabbit `asleep`, or
/// the [`NIGHT_HOURS`] (`hour`: the local one), for a rabbit that never
/// sleeps.
pub fn night(asleep: bool, hour: i8) -> bool {
    asleep || NIGHT_HOURS.contains(&hour)
}

/// What the service remembers between its rounds (pure: the time is
/// given, nothing read or written here).
#[derive(Debug, Default)]
pub struct Preparer {
    asked: Option<Asked>,
    /// The voices that could not be said (by name), and when: by the
    /// server or by the rabbit.
    failed: HashMap<String, Instant>,
    /// When the requests were accepted, in the last day.
    requests: VecDeque<Instant>,
    /// Nothing asked of the server before this, after an error.
    backoff_until: Option<Instant>,
    /// The refusals for too many requests in a row.
    refusals: usize,
    /// The server fails since then (unreachable, its token refused, no
    /// announcements, failing); None since it last answered.
    down_since: Option<Instant>,
    /// Nothing computed by the rabbit before this, after an error.
    local_until: Option<Instant>,
    /// The Piper model not downloaded again before this, after a failure.
    fetch_until: Option<Instant>,
    /// The Piper model checked (its SHA-256) since nabz started, before its
    /// first computation: a backup restored, a card that ages.
    checked: Option<&'static str>,
    /// The card was said to be unwritable: not again until a voice is
    /// written.
    unwritable_told: bool,
}

impl Preparer {
    /// The next step for `voices` (`ready`: its file is there), with
    /// `makers` at `at`. The rabbit computes its voices itself without a
    /// server, or while its server fails ([`Self::server_quiet`]); the
    /// server, if any, is still tried (as often as its backoff lets): it
    /// answers again one day. Its Piper model missing: downloaded first.
    pub fn next(
        &mut self,
        voices: &[Voice],
        ready: impl Fn(&Voice) -> bool,
        makers: Makers,
        at: Moment,
    ) -> Step {
        let now = at.now;
        self.forget_request(voices, makers.server);
        self.failed
            .retain(|_, failed| now.saturating_duration_since(*failed) < RETRY_FAILED);
        let on_its_own = makers.server.is_none() || self.server_quiet(now);
        let local = match makers.local {
            _ if !on_its_own => Step::Idle,
            LocalState::Ready => self.local_step(voices, &ready, at),
            // Installed after nabz started (nabz-systeme ajouter).
            LocalState::NoEspeak => Step::Wait(BACKOFF),
            LocalState::Missing | LocalState::Downloading(_) => {
                match self.fetch_until.filter(|until| *until > now) {
                    None => return Step::Fetch,
                    Some(until) => Step::Wait(until - now),
                }
            }
        };
        match makers.server {
            Some(_) => self.server_step(voices, &ready, now).sooner(local),
            None => local,
        }
    }

    /// The server fails since [`SERVER_DOWN`] at least (since its last
    /// answer): the rabbit prepares its voices itself.
    pub fn server_quiet(&self, now: Instant) -> bool {
        self.down_since
            .is_some_and(|since| now.saturating_duration_since(since) >= SERVER_DOWN)
    }

    /// The request being made forgotten if the server that knows it is not
    /// the one of `server`, or if its voice is no longer wanted.
    fn forget_request(&mut self, voices: &[Voice], server: Option<&str>) {
        let forgotten = self.asked.as_ref().is_some_and(|asked| {
            // Not enrolled, or another server (it does not know the
            // request: asked again there), or no longer wanted (cancelled,
            // changed, its phone removed: not followed for nothing while
            // the others wait).
            server != Some(asked.server.as_str())
                || !voices.iter().any(|voice| voice.key == asked.key)
        });
        if forgotten {
            self.asked = None;
        }
    }

    /// The voice missing (neither said, nor ready, nor failed lately) the
    /// soonest needed, if any.
    fn first_missing(&self, voices: &[Voice], ready: &impl Fn(&Voice) -> bool) -> Option<usize> {
        voices.iter().position(|voice| {
            !voice.said && !ready(voice) && !self.failed.contains_key(voice.key())
        })
    }

    /// Only failures left (or nothing): the wait until the first is tried
    /// again.
    fn retry_step(&self, voices: &[Voice], ready: &impl Fn(&Voice) -> bool, now: Instant) -> Step {
        voices
            .iter()
            .filter(|voice| !voice.said && !ready(voice))
            .filter_map(|voice| self.failed.get(voice.key()))
            .map(|failed| (*failed + RETRY_FAILED).saturating_duration_since(now))
            .min()
            .map_or(Step::Idle, Step::Wait)
    }

    /// The step of the server: its backoff, its request being made, the
    /// next voice asked within [`RATE`].
    fn server_step(
        &mut self,
        voices: &[Voice],
        ready: &impl Fn(&Voice) -> bool,
        now: Instant,
    ) -> Step {
        if let Some(until) = self.backoff_until {
            if until > now {
                return Step::Wait(until - now);
            }
            self.backoff_until = None;
        }
        if let Some(asked) = &self.asked {
            return Step::Follow {
                id: asked.id,
                file: nabvoices::file_name(&asked.key, Origin::Server),
            };
        }
        let Some(index) = self.first_missing(voices, ready) else {
            return self.retry_step(voices, ready, now);
        };
        match self.rate_wait(now) {
            Some(wait) => Step::Wait(wait),
            None => Step::Ask(index),
        }
    }

    /// The step of the rabbit: the first voice missing computed if it is
    /// urgent, or at night; else the night waited for.
    fn local_step(&self, voices: &[Voice], ready: &impl Fn(&Voice) -> bool, at: Moment) -> Step {
        if let Some(until) = self.local_until.filter(|until| *until > at.now) {
            return Step::Wait(until - at.now);
        }
        match self.first_missing(voices, ready) {
            Some(index) if at.night || voices[index].urgent(at.wall) => Step::Compute(index),
            Some(_) => Step::Wait(NIGHT_CHECK),
            None => self.retry_step(voices, ready, at.now),
        }
    }

    /// How long before a request keeps within [`RATE`]; None: now.
    fn rate_wait(&mut self, now: Instant) -> Option<Duration> {
        while self
            .requests
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) >= LONGEST_PERIOD)
        {
            self.requests.pop_front();
        }
        RATE.iter()
            .filter_map(|(count, period)| {
                // In order: the requests within the period end the queue.
                // Full: until the oldest of its last `count` leaves it.
                let oldest = self
                    .requests
                    .iter()
                    .rev()
                    .take_while(|at| now.saturating_duration_since(**at) < *period)
                    .nth(count.checked_sub(1)?)?;
                Some((*oldest + *period).saturating_duration_since(now))
            })
            .max()
    }

    /// The server accepted the request for the voice `key`.
    pub fn asked(&mut self, key: String, id: i64, server: &str, now: Instant) {
        self.asked = Some(Asked {
            id,
            key,
            server: server.to_owned(),
        });
        self.requests.push_back(now);
        self.refusals = 0;
        self.down_since = None;
    }

    /// The request for the voice `key` was refused, or not heard. A
    /// refusal is an answer of the server: it counts in [`RATE`] (texts
    /// refused one after the other would make a burst).
    pub fn ask_failed(&mut self, key: String, error: &VoiceError, now: Instant) {
        if matches!(error, VoiceError::Refused { .. }) {
            self.requests.push_back(now);
        }
        match error {
            VoiceError::Refused { status: 429, .. } => self.back_off_429(now),
            // The text itself refused (too long, invalid…): as a synthesis
            // that failed.
            VoiceError::Refused { status, .. } if *status < 500 && ![401, 404].contains(status) => {
                self.failed.insert(key, now);
            }
            // Unreachable, the token refused, no announcements (404), the
            // server failing.
            _ => self.back_off(now, error),
        }
    }

    /// The request being made was followed to this end (Ready: its voice
    /// downloaded).
    pub fn followed(&mut self, end: &Result<Synthesized, VoiceError>, now: Instant) {
        if end.is_ok() {
            self.down_since = None;
        }
        match end {
            // Downloaded: the voice is ready.
            Ok(Synthesized::Ready) => {
                self.asked = None;
                self.refusals = 0;
            }
            Ok(Synthesized::Failed(_)) => {
                if let Some(asked) = self.asked.take() {
                    self.failed.insert(asked.key, now);
                }
            }
            // Still being made: followed again.
            Ok(Synthesized::TooLong) => {}
            // Forgotten by the server (purged, or another rabbit's id):
            // asked again.
            Err(VoiceError::Refused { status: 404, .. }) => self.asked = None,
            Err(VoiceError::Refused { status: 429, .. }) => self.back_off_429(now),
            // Unreachable, the file not written: followed again later.
            Err(error) => self.back_off(now, error),
        }
    }

    /// The rabbit computed the voice `key` to this end; `removed`: its
    /// Piper model did not read, and was not the one downloaded (it is
    /// downloaded again).
    pub fn computed(&mut self, key: String, end: &Computed, removed: bool, now: Instant) {
        match end {
            Computed::Done => {}
            // The text itself (as the server refusing it), too long to
            // compute, or killed while computed (short of memory…): tried
            // again a day later, the others go on.
            Computed::Refused | Computed::TooLong | Computed::Failed(_) => {
                self.failed.insert(key, now);
            }
            // Downloaded again at once.
            Computed::Unreadable if removed => self.fetch_until = None,
            // The model is the one downloaded, yet does not read: not in a
            // loop of downloads.
            Computed::Unreadable => self.local_until = Some(now + RETRY_FAILED),
            // Not the text: the tools.
            Computed::NoEspeak | Computed::NotRun(_) => self.local_until = Some(now + BACKOFF),
        }
    }

    /// The Piper model was downloaded (`done`), or not: tried again after
    /// [`FETCH_RETRY`].
    pub fn fetched(&mut self, done: bool, now: Instant) {
        self.fetch_until = (!done).then_some(now + FETCH_RETRY);
    }

    fn back_off_429(&mut self, now: Instant) {
        let wait = BACKOFF_429[self.refusals.min(BACKOFF_429.len() - 1)];
        self.refusals += 1;
        self.backoff_until = Some(now + wait);
    }

    /// Waits [`BACKOFF`] after `error`; the server fails from then (but for
    /// a card that cannot be written).
    fn back_off(&mut self, now: Instant, error: &VoiceError) {
        self.backoff_until = Some(now + BACKOFF);
        if !matches!(error, VoiceError::Unreachable(AUDIO_NOT_WRITTEN)) {
            self.down_since.get_or_insert(now);
        }
    }
}

/// What the rabbit computes its voices with: its tools, and its Piper
/// model this round.
pub(crate) struct Rabbit<'a> {
    /// How nabz-piper is started.
    pub piper: &'a Piper,
    /// The client of the downloads of the models ([`crate::http::https_downloads`]).
    pub downloads: &'a reqwest::Client,
    /// The folder of the Piper models ([`nabvoices::PIPER_DIR`]).
    pub dir: &'a Path,
    /// The model of the rabbit's language ([`nabvoices::piper_voice`]).
    pub voice: Option<PiperVoice>,
}

/// The service: a round ([`advance`]) after each wait.
pub async fn run(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    let http = voice::http_client()?;
    let downloads = crate::http::https_downloads()?;
    let piper = Piper::default();
    let folder = data_path(nabvoices::VOICES_DIR);
    let piper_dir = data_path(nabvoices::PIPER_DIR);
    let mut preparer = Preparer::default();
    let mut rings = doorbell::rings();
    loop {
        let read = async {
            let sensor = crate::climate::has_sensor(crate::nabd::ADDRESS).await?;
            let voices = wanted(
                &db,
                Timestamp::now(),
                &crate::services::rabbit_zone(),
                sensor,
            )
            .await?;
            let locale = crate::db::locale(&db).await?;
            let asleep = clock::bedtime(&db).await?;
            anyhow::Ok((voices, locale, asleep))
        };
        let (voices, locale, asleep) = match read.await {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "voices prepared: database or nabd"
                );
                wait_or_reload(&mut reload, Some(ROUND_RETRY)).await?;
                continue;
            }
        };
        let model = nabvoices::piper_voice(&locale);
        if let Some(model) = model {
            let folder = folder.clone();
            tokio::task::spawn_blocking(move || forget_other_model(&folder, model.name)).await?;
        }
        clean(&folder, &voices, clock::synchronized_since_boot()).await?;
        let enrolment = crate::db::enrolment(&db).await;
        let rabbit = Rabbit {
            piper: &piper,
            downloads: &downloads,
            dir: &piper_dir,
            voice: model,
        };
        let state = nabvoices::local_ready(&piper_dir, &locale);
        let night = night(asleep, crate::services::local_now().hour());
        let wait = advance(
            &mut preparer,
            &voices,
            &folder,
            &http,
            &enrolment,
            &rabbit,
            state,
            night,
            &mut rings,
            &mut reload,
        )
        .await?;
        let quiet = enrolment.enrolled() && preparer.server_quiet(Instant::now());
        mark_server_quiet(&piper_dir, quiet).await;
        wait_or_reload(&mut reload, wait).await?;
    }
}

/// Leaves [`nabvoices::SERVER_QUIET`] in `dir` (the [`nabvoices::PIPER_DIR`])
/// while the server the rabbit is enrolled on is `quiet` (the rabbit
/// prepares its voices itself): the web interface tells it. Removed once
/// it answers again.
async fn mark_server_quiet(dir: &Path, quiet: bool) {
    if quiet == nabvoices::server_quiet(dir) {
        return;
    }
    let mark = dir.join(nabvoices::SERVER_QUIET);
    let done = if quiet {
        async {
            tokio::fs::create_dir_all(dir).await?;
            tokio::fs::write(&mark, b"").await
        }
        .await
    } else {
        tokio::fs::remove_file(&mark).await
    };
    if let Err(error) = done {
        tracing::warn!(%error, "voices prepared: the mark of the quiet server not changed");
    }
}

/// One step of `preparer` ([`Preparer::next`]) for `voices`, with the
/// server of `enrolment` and the rabbit in `state` (`night`: [`night`]),
/// done; returns the wait before the next round (None:
/// until the settings change). A change of the settings (`reload`) ends the
/// following of a request at once (or a ring of the doorbell: `rings`), not
/// a computation nor a download. An error only when nabz stops.
#[allow(clippy::too_many_arguments)]
async fn advance(
    preparer: &mut Preparer,
    voices: &[Voice],
    folder: &Path,
    http: &reqwest::Client,
    enrolment: &Enrolment,
    rabbit: &Rabbit<'_>,
    state: LocalState,
    night: bool,
    rings: &mut watch::Receiver<()>,
    reload: &mut watch::Receiver<()>,
) -> Result<Option<Duration>> {
    let makers = Makers {
        server: enrolment
            .enrolled()
            .then_some(enrolment.server_url.as_str()),
        local: state,
    };
    let at = Moment {
        now: Instant::now(),
        wall: Timestamp::now(),
        night,
    };
    let step = preparer.next(voices, |voice| voice.ready(folder), makers, at);
    match step {
        Step::Idle => Ok(None),
        Step::Wait(wait) => Ok(Some(wait)),
        Step::Ask(index) => {
            let voice = &voices[index];
            match voice::announce(http, enrolment, &voice.text, voice.tone).await {
                Ok(id) => {
                    preparer.asked(voice.key.clone(), id, &enrolment.server_url, Instant::now())
                }
                Err(error) => {
                    tracing::info!(%error, "voices prepared: request refused");
                    preparer.ask_failed(voice.key.clone(), &error, Instant::now());
                }
            }
            Ok(Some(Duration::ZERO))
        }
        Step::Follow { id, file } => {
            let end = tokio::select! {
                end = wait_ready(http, enrolment, id, FOLLOW, CHECK, rings) => end,
                changed = reload.changed() => {
                    changed?;
                    // Read again at once (another server, other voices).
                    return Ok(Some(Duration::ZERO));
                }
            };
            let end = match end {
                Ok(Synthesized::Ready) => download(http, enrolment, id, &folder.join(file))
                    .await
                    .map(|()| Synthesized::Ready),
                other => other,
            };
            match &end {
                Ok(Synthesized::Ready) => {
                    tracing::info!("voice prepared");
                    preparer.unwritable_told = false;
                }
                Ok(Synthesized::Failed(_)) => {
                    tracing::info!("voices prepared: the server could not say a text");
                }
                Ok(Synthesized::TooLong) => {}
                Err(VoiceError::Unreachable(AUDIO_NOT_WRITTEN)) if !preparer.unwritable_told => {
                    tracing::warn!("voices prepared: {AUDIO_NOT_WRITTEN} (card full?)");
                    preparer.unwritable_told = true;
                }
                Err(VoiceError::Unreachable(AUDIO_NOT_WRITTEN)) => {}
                Err(error) => tracing::info!(%error, "voices prepared: server"),
            }
            preparer.followed(&end, Instant::now());
            Ok(Some(Duration::ZERO))
        }
        Step::Compute(index) => {
            let voice = &voices[index];
            let (end, removed) = compute(voice, folder, rabbit, &mut preparer.checked).await;
            match &end {
                Computed::Done => tracing::info!("voice computed by the rabbit"),
                other => {
                    tracing::info!(end = %other, "voices prepared: not computed by the rabbit")
                }
            }
            preparer.computed(voice.key.clone(), &end, removed, Instant::now());
            Ok(Some(Duration::ZERO))
        }
        Step::Fetch => {
            let done = match rabbit.voice {
                Some(model) => {
                    match crate::piper::fetch(rabbit.downloads, &model, rabbit.dir).await {
                        Ok(()) => {
                            tracing::info!(model = model.name, "Piper model downloaded");
                            true
                        }
                        Err(error) => {
                            tracing::info!(%error, "Piper model not downloaded");
                            false
                        }
                    }
                }
                None => false,
            };
            preparer.fetched(done, Instant::now());
            Ok(Some(Duration::ZERO))
        }
    }
}

/// Computes `voice` with the Piper model of the rabbit into `folder`; and
/// whether the model, unreadable and not the one downloaded, was removed.
/// The model is first `checked` (its SHA-256), once a start of nabz.
async fn compute(
    voice: &Voice,
    folder: &Path,
    rabbit: &Rabbit<'_>,
    checked: &mut Option<&'static str>,
) -> (Computed, bool) {
    let Some(model) = rabbit.voice else {
        return (Computed::NotRun("no Piper model".to_owned()), false);
    };
    if *checked != Some(model.name) {
        if !crate::piper::intact(&model, rabbit.dir).await {
            crate::piper::remove(&model, rabbit.dir).await;
            return (Computed::Unreadable, true);
        }
        *checked = Some(model.name);
    }
    if let Err(error) = tokio::fs::create_dir_all(folder).await {
        return (
            Computed::NotRun(format!("{AUDIO_NOT_WRITTEN}: {error}")),
            false,
        );
    }
    let end = rabbit
        .piper
        .say(
            &model.model_path(rabbit.dir),
            &voice.file(folder, Origin::Rabbit),
            &voice.text,
            voice.tone,
        )
        .await;
    let removed = end == Computed::Unreadable && !crate::piper::intact(&model, rabbit.dir).await;
    if removed {
        crate::piper::remove(&model, rabbit.dir).await;
    }
    (end, removed)
}

/// Downloads the voice of the announcement `id` to `path` (its folder made
/// if needed).
async fn download(
    http: &reqwest::Client,
    enrolment: &Enrolment,
    id: i64,
    path: &Path,
) -> Result<(), VoiceError> {
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(|_| VoiceError::Unreachable(AUDIO_NOT_WRITTEN))?;
    }
    voice::download_audio(http, enrolment, "annonces", id, path).await
}

#[cfg(test)]
mod tests;
