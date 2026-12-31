//! The voices prepared in advance (service "voices prepared"): the wishes
//! of the birthdays, the scheduled messages, the resumptions of the audio
//! books, the phrases of the welcome by phone, the phrases of the room
//! (nabz 1.12). Each is a (text, tone) said by the message server for this rabbit
//! only (an announcement), downloaded once into
//! [`nabvoices::VOICES_DIR`] under its name ([`nabvoices::key`]): ready
//! when its file is there, at the moment it is needed, without the network.
//!
//! One worker for every voice, one request at a time, at most half of the
//! limits of the server ([`RATE`]: the other half for the texts said at
//! once), backing off when it refuses ([`BACKOFF_429`]). Each round:
//!
//! 1. the voices wanted are read ([`wanted`]), and, once the clock is
//!    right, the files of the folder that are not one of them removed
//!    (unfinished downloads included), whatever the enrolment says;
//! 2. not enrolled on a message server: nothing more until the settings
//!    change;
//! 3. a request being made: followed (its state read every [`CHECK`], and
//!    at a ring of the doorbell), its voice downloaded once ready;
//! 4. otherwise the first voice missing, the soonest needed first, is asked
//!    of the server, unless it could not say it less than
//!    [`RETRY_FAILED`] ago.
//!
//! The requests and failures are kept in memory ([`Preparer`]): a restart
//! of nabz asks again, once, the voice being made. Nothing of a text in the
//! logs: neither the text nor its name.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use nabvoices::Tone;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_postgres::Client;

use super::{Synthesized, doorbell, wait_ready};
use crate::birthdays::{read_wishes, schedule};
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
/// refused: 401), or of the card (the file cannot be written).
const BACKOFF: Duration = Duration::from_secs(10 * 60);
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

    fn file_name(&self) -> String {
        nabvoices::file_name(&self.key)
    }

    fn path(&self, folder: &Path) -> PathBuf {
        folder.join(self.file_name())
    }
}

/// The voices wanted, from the tables that say texts in advance, the
/// soonest needed first, each once ([`merge`]): the wishes of the
/// birthdays, of the anniversary of the wedding and of the International
/// Rabbit Day (due their next celebration), the scheduled messages (due
/// when they are said; said ones kept until the service of the scheduled
/// messages removes them, the day after), the resumptions of the audio
/// books (one for each book left on the way, at any time), the phrases of
/// the phones whose welcome says one (theirs and those for everyone, with
/// their name; at any time), and the five phrases of the room in the
/// language of the rabbit if its board has a `sensor` ([`room_phrases`];
/// at any time). `now` and `zone` order them, and choose the phrase of the
/// year of the Rabbit Day: [`run`] cleans the voices once the clock is
/// right only.
pub async fn wanted(
    db: &Client,
    now: Timestamp,
    zone: &TimeZone,
    sensor: bool,
) -> Result<Vec<Voice>> {
    let mut voices = Vec::new();
    let today = now.to_zoned(zone.clone()).date();
    for wish in read_wishes(db, today).await? {
        let Some(date) = wish.next_celebration(today) else {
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
    Ok(merge(voices))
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
/// downloads (`.part`); anything else is left.
pub fn remove_unused(folder: &Path, voices: &[Voice]) {
    let kept: HashSet<String> = voices.iter().map(Voice::file_name).collect();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let unused = name.ends_with(".part") || (name.ends_with(".mp3") && !kept.contains(&name));
        if unused {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes the voices no longer wanted ([`remove_unused`]), once the clock
/// is `synchronized` only: a Pi without a battery boots in another year,
/// whose phrase of the Rabbit Day would take the place of the voice
/// prepared for the right one.
async fn clean(folder: &Path, voices: &[Voice], synchronized: bool) -> Result<()> {
    if synchronized {
        let (folder, voices) = (folder.to_owned(), voices.to_vec());
        tokio::task::spawn_blocking(move || remove_unused(&folder, &voices)).await?;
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
    /// Nothing before this delay (a backoff, the rate, a failure to try
    /// again), but a change of the settings.
    Wait(Duration),
    /// Every voice is ready: nothing until the settings change.
    Idle,
}

/// What the service remembers between its rounds (pure: the time is
/// given, nothing read or written here).
#[derive(Debug, Default)]
pub struct Preparer {
    asked: Option<Asked>,
    /// The voices the server could not say (by name), and when.
    failed: HashMap<String, Instant>,
    /// When the requests were accepted, in the last day.
    requests: VecDeque<Instant>,
    /// Nothing asked of the server before this, after an error.
    backoff_until: Option<Instant>,
    /// The refusals for too many requests in a row.
    refusals: usize,
    /// The card was said to be unwritable: not again until a voice is
    /// written.
    unwritable_told: bool,
}

impl Preparer {
    /// The next step for `voices` (`ready`: its file is there), on the
    /// server at `server` (None: not enrolled).
    pub fn next(
        &mut self,
        voices: &[Voice],
        ready: impl Fn(&Voice) -> bool,
        server: Option<&str>,
        now: Instant,
    ) -> Step {
        let Some(server) = server else {
            // Not enrolled: the request was for another server, if any.
            self.asked = None;
            return Step::Idle;
        };
        if self
            .asked
            .as_ref()
            .is_some_and(|asked| asked.server != server)
        {
            // Another server does not know the request: asked again there.
            self.asked = None;
        }
        if self
            .asked
            .as_ref()
            .is_some_and(|asked| !voices.iter().any(|voice| voice.key == asked.key))
        {
            // No longer wanted (cancelled, changed, its phone removed): not
            // followed for nothing while the others wait.
            self.asked = None;
        }
        if let Some(until) = self.backoff_until {
            if until > now {
                return Step::Wait(until - now);
            }
            self.backoff_until = None;
        }
        if let Some(asked) = &self.asked {
            return Step::Follow {
                id: asked.id,
                file: nabvoices::file_name(&asked.key),
            };
        }
        self.failed
            .retain(|_, failed| now.saturating_duration_since(*failed) < RETRY_FAILED);
        let missing = |voice: &Voice| !voice.said && !ready(voice);
        let Some(index) = voices
            .iter()
            .position(|voice| missing(voice) && !self.failed.contains_key(voice.key()))
        else {
            // Only failures left (or nothing): the first to try again.
            return voices
                .iter()
                .filter(|voice| missing(voice))
                .filter_map(|voice| self.failed.get(voice.key()))
                .map(|failed| (*failed + RETRY_FAILED).saturating_duration_since(now))
                .min()
                .map_or(Step::Idle, Step::Wait);
        };
        match self.rate_wait(now) {
            Some(wait) => Step::Wait(wait),
            None => Step::Ask(index),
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
            _ => self.back_off(now),
        }
    }

    /// The request being made was followed to this end (Ready: its voice
    /// downloaded).
    pub fn followed(&mut self, end: &Result<Synthesized, VoiceError>, now: Instant) {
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
            Err(_) => self.back_off(now),
        }
    }

    fn back_off_429(&mut self, now: Instant) {
        let wait = BACKOFF_429[self.refusals.min(BACKOFF_429.len() - 1)];
        self.refusals += 1;
        self.backoff_until = Some(now + wait);
    }

    fn back_off(&mut self, now: Instant) {
        self.backoff_until = Some(now + BACKOFF);
    }
}

/// The service: a round ([`advance`]) after each wait.
pub async fn run(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    let http = voice::http_client()?;
    let folder = data_path(nabvoices::VOICES_DIR);
    let mut preparer = Preparer::default();
    let mut rings = doorbell::rings();
    loop {
        let read = async {
            let sensor = crate::climate::has_sensor(crate::nabd::ADDRESS).await?;
            wanted(
                &db,
                Timestamp::now(),
                &crate::services::rabbit_zone(),
                sensor,
            )
            .await
        };
        let voices = match read.await {
            Ok(voices) => voices,
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "voices prepared: database or nabd"
                );
                wait_or_reload(&mut reload, Some(ROUND_RETRY)).await?;
                continue;
            }
        };
        clean(&folder, &voices, clock::synchronized_since_boot()).await?;
        let enrolment = crate::db::enrolment(&db).await;
        let wait = advance(
            &mut preparer,
            &voices,
            &folder,
            &http,
            &enrolment,
            &mut rings,
            &mut reload,
        )
        .await?;
        wait_or_reload(&mut reload, wait).await?;
    }
}

/// One step of `preparer` ([`Preparer::next`]) for `voices`, done; returns
/// the wait before the next round (None: until the settings change). A
/// change of the settings ends the following of a request at once. An
/// error only when nabz stops.
async fn advance(
    preparer: &mut Preparer,
    voices: &[Voice],
    folder: &Path,
    http: &reqwest::Client,
    enrolment: &Enrolment,
    rings: &mut watch::Receiver<()>,
    reload: &mut watch::Receiver<()>,
) -> Result<Option<Duration>> {
    let server = enrolment
        .enrolled()
        .then_some(enrolment.server_url.as_str());
    let step = preparer.next(
        voices,
        |voice| voice.path(folder).exists(),
        server,
        Instant::now(),
    );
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
    }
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
