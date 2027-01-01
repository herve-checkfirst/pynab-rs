//! The routes of the Rabbit page (`static/nabweb/nabz/nabz.js`; born in
//! pynab's nabweb/nabz.py): the state of the rabbit, its sleep and the
//! Stop button, the speaker volume, the sounds of the rabbit; and the
//! "shut down" NFC tag.
//! Answers: `{"status": "ok", …}` or `{"status": "error", "message": …}`
//! with an HTTP error code.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::sse::Event;
use axum::response::{IntoResponse, Response, Sse};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::app::{App, AppError, json_error, json_ok, page_lang, refused_asleep};
use crate::i18n::Lang;
use crate::nabd::{NabdError, Watched};
use nabweb_settings::volume;

const SOUND_EXTENSIONS: [&str; 3] = ["mp3", "wav", "ogg"];
/// nabd answers a command at the end of the sound: the answer is not
/// awaited longer, the sound is then considered as started.
pub(crate) const PLAY_WAIT: Duration = Duration::from_secs(2);
/// A sound not started within this delay (rabbit asleep…) is dropped.
pub(crate) const PLAY_EXPIRATION: Duration = Duration::from_secs(120);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(30);
const GESTALT_WAIT: Duration = Duration::from_secs(1);
/// nabd-rs keeps the tone in a file (synced) before answering.
const TONE_WAIT: Duration = Duration::from_secs(5);
/// The largest gain of the bass or the treble, in dB (MAX_GAIN of nabd-rs's
/// tone.rs, which checks it again).
const MAX_GAIN: i64 = 6;
/// Says MAX_GAIN (a test checks it).
const TONE_BOUNDS: &str = "Bass and treble: whole numbers from −6 to +6.";
const TONE_UNAVAILABLE: &str = "The bass and treble could not be set: the rabbit is not answering.";
const VOLUME_UNAVAILABLE: &str = "The volume could not be set: the rabbit is not answering.";
/// nabd answers a sleep once the rabbit is asleep (after what it plays).
const SLEEP_WAIT: Duration = Duration::from_secs(5);
/// After a sleep or a wakeup, how long the page waits for nabd to say the
/// rabbit is as asked: its ears move first (up to about 6 s measured on a
/// Pi Zero W), and nabd answers the gestalt only once they have stopped.
const SLEEP_STATE_WAIT: Duration = Duration::from_secs(10);
/// After a stop, how long the page waits for the rabbit to leave the
/// playing state (its command ends at once, its next one may start).
const STOP_WAIT: Duration = Duration::from_secs(2);
/// How often the state is asked again, after a stop or a sleep.
const STATE_POLL: Duration = Duration::from_millis(200);
/// Said when a click on the head would not stop what plays either.
const NOT_STOPPABLE: &str = "This cannot be stopped: wait until the rabbit has finished.";
const SHUTDOWN_MODES: [&str; 2] = ["shutdown", "reboot"];
const LOCAL_ADDRESSES: [&str; 2] = ["127.0.0.1", "::1"];
/// Listing the folders reads every sound (seconds on a Pi Zero).
const FOLDERS_CACHE: Duration = Duration::from_secs(600);

/// A sound or a folder of sounds as nabd names them (`app/…/file.mp3`),
/// never outside the sounds (no `..`).
pub fn valid_sound_path(value: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = value.as_bytes();
    bytes.first().is_some_and(|&b| allowed(b))
        && bytes.len() <= 201
        && bytes.iter().all(|&b| allowed(b) || b"./-".contains(&b))
        && !value.split('/').any(|part| part == "..")
}

/// `fr_FR/…`: sounds of one language.
fn is_locale_dir(relative: &str) -> bool {
    let b = relative.as_bytes();
    b.len() >= 6
        && b[..2].iter().all(u8::is_ascii_lowercase)
        && b[2] == b'_'
        && b[3..5].iter().all(u8::is_ascii_uppercase)
        && b[5] == b'/'
}

fn is_sound(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SOUND_EXTENSIONS.contains(&extension))
        && path.is_file()
}

/// `sounds/` directories of the applications.
fn sound_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("sounds"))
        .filter(|sounds| sounds.is_dir())
        .collect()
}

/// Files under `directory`, without following links to directories.
fn files_under(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files_under(&entry.path(), files),
            Ok(_) => files.push(entry.path()),
            Err(_) => {}
        }
    }
}

/// Playable sounds of every service (`app/…/file.mp3`), as nabd finds
/// them: in the rabbit's language, or common to all languages.
pub fn sound_resources(root: &Path, locale: &str) -> Vec<String> {
    let prefix = format!("{locale}/");
    let mut resources = BTreeSet::new();
    for sounds in sound_dirs(root) {
        let mut files = Vec::new();
        files_under(&sounds, &mut files);
        for path in files.iter().filter(|path| is_sound(path)) {
            let Some(relative) = path.strip_prefix(&sounds).ok().and_then(Path::to_str) else {
                continue;
            };
            if let Some(resource) = relative.strip_prefix(&prefix) {
                resources.insert(resource.to_owned());
            } else if !is_locale_dir(relative) {
                resources.insert(relative.to_owned());
            }
        }
    }
    resources.into_iter().collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Folder {
    folder: String,
    count: usize,
}

/// Folders and their number of sounds.
pub fn folders(resources: &[String]) -> Vec<Folder> {
    let mut counts = BTreeMap::new();
    for resource in resources {
        let folder = resource.rsplit_once('/').map_or("", |(folder, _)| folder);
        *counts.entry(folder).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(folder, count)| Folder {
            folder: folder.to_owned(),
            count,
        })
        .collect()
}

/// Sounds directly in a folder, in the rabbit's language or common to all.
pub fn folder_sounds(root: &Path, locale: &str, folder: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for sounds in sound_dirs(root) {
        for directory in [sounds.join(locale).join(folder), sounds.join(folder)] {
            let Ok(entries) = std::fs::read_dir(&directory) else {
                continue;
            };
            for path in entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
            {
                if let (true, Some(name)) =
                    (is_sound(&path), path.file_name().and_then(|n| n.to_str()))
                {
                    names.insert(name.to_owned());
                }
            }
        }
    }
    names
        .into_iter()
        .map(|name| format!("{folder}/{name}"))
        .collect()
}

/// Folders of sounds by locale, kept a while.
#[derive(Default)]
pub struct SoundsCache(Mutex<HashMap<String, (Instant, Vec<Folder>)>>);

impl SoundsCache {
    async fn folders(&self, root: &Path, locale: &str) -> Result<Vec<Folder>, AppError> {
        if let Ok(cache) = self.0.lock()
            && let Some((time, folders)) = cache.get(locale)
            && time.elapsed() < FOLDERS_CACHE
        {
            return Ok(folders.clone());
        }
        let (root, owned_locale) = (root.to_owned(), locale.to_owned());
        let found =
            tokio::task::spawn_blocking(move || folders(&sound_resources(&root, &owned_locale)))
                .await?;
        if let Ok(mut cache) = self.0.lock() {
            cache.insert(locale.to_owned(), (Instant::now(), found.clone()));
        }
        Ok(found)
    }
}

async fn sounds_of(app: &App, locale: &str, folder: &str) -> Result<Vec<String>, AppError> {
    let (root, locale, folder) = (
        app.settings.data_dir.clone(),
        locale.to_owned(),
        folder.to_owned(),
    );
    Ok(tokio::task::spawn_blocking(move || folder_sounds(&root, &locale, &folder)).await?)
}

/// The JSON object of a request; anything else counts as empty.
fn json_body(body: &[u8]) -> Map<String, Value> {
    match serde_json::from_slice(body) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// Volume after running nabz-volume (with a value: set it, kept after a
/// reboot), or None if the tool is missing, stuck or fails.
async fn run_volume_tool(app: &App, value: Option<u8>) -> Option<u8> {
    let value = value.map(|value| value.to_string());
    let mut command = vec![volume::TOOL];
    command.extend(value.as_deref());
    match app.privileged.run(&command, None).await {
        Ok(output) => volume::parse(&output),
        Err(error) => {
            tracing::warn!("volume: {error:#}");
            None
        }
    }
}

/// The volume as the page reads it; 503, said in the language of the
/// rabbit, if nabz-volume does not answer.
async fn volume_answer(app: &App, volume: Option<u8>) -> Response {
    match volume {
        Some(volume) => json_ok(json!({ "volume": volume })),
        None => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            page_lang(app).await.t(VOLUME_UNAVAILABLE),
        ),
    }
}

/// GET: speaker volume (0-100).
pub async fn volume(State(app): State<Arc<App>>) -> Response {
    volume_answer(&app, run_volume_tool(&app, None).await).await
}

/// POST `{"volume": N}`: set and keep it.
pub async fn set_volume(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let volume = json_body(&body)
        .get("volume")
        .and_then(Value::as_u64)
        .and_then(|volume| u8::try_from(volume).ok())
        .filter(|volume| *volume <= 100);
    let Some(volume) = volume else {
        return json_error(StatusCode::BAD_REQUEST, "volume: 0-100");
    };
    volume_answer(&app, run_volume_tool(&app, Some(volume)).await).await
}

/// The answer of nabd-rs to a `tone` packet, as the page reads it:
/// `{"bass": n, "treble": n}`; 503, said in the language of the rabbit, if
/// nabd-rs refuses or does not answer.
async fn tone_answer(app: &App, packet: Value) -> Response {
    let failure = match app.nabd.request(packet, TONE_WAIT, false).await {
        Ok(answer) if answer["status"] == "ok" => {
            return json_ok(json!({"bass": answer["bass"], "treble": answer["treble"]}));
        }
        Ok(answer) => answer.to_string(),
        Err(error) => error.to_string(),
    };
    tracing::warn!(failure, "tone not set");
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        page_lang(app).await.t(TONE_UNAVAILABLE),
    )
}

/// GET: the bass and treble of the speaker (dB).
pub async fn tone(State(app): State<Arc<App>>) -> Response {
    tone_answer(&app, json!({"type": "tone"})).await
}

/// POST `{"bass": n, "treble": n}` (whole numbers, −6 to 6 dB): set and
/// keep them (nabd-rs applies them to the sound playing too).
pub async fn set_tone(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let body = json_body(&body);
    let gain = |name: &str| {
        body.get(name)
            .and_then(Value::as_i64)
            .filter(|gain| (-MAX_GAIN..=MAX_GAIN).contains(gain))
    };
    let (Some(bass), Some(treble)) = (gain("bass"), gain("treble")) else {
        return json_error(
            StatusCode::BAD_REQUEST,
            page_lang(&app).await.t(TONE_BOUNDS),
        );
    };
    tone_answer(
        &app,
        json!({"type": "tone", "bass": bass, "treble": treble}),
    )
    .await
}

/// GET: sound folders; GET `?folder=…`: the sounds of a folder.
pub async fn sounds(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let Some(folder) = query.get("folder") else {
        let folders = app.sounds.folders(&app.settings.data_dir, &locale).await?;
        return Ok(json_ok(json!({ "folders": folders })));
    };
    if !valid_sound_path(folder) {
        return Ok(json_error(StatusCode::BAD_REQUEST, "invalid folder"));
    }
    let sounds = sounds_of(&app, &locale, folder).await?;
    Ok(json_ok(json!({ "sounds": sounds })))
}

/// POST `{"sound": "nabsurprised/a.mp3"}`: play this sound on the rabbit;
/// POST `{"folder": "nabsurprised"}`: one of its sounds at random. Refused
/// while it sleeps (the volume's Test, the Listen of a sound).
pub async fn play(State(app): State<Arc<App>>, body: Bytes) -> Result<Response, AppError> {
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let locale = app.locale().await?;
    let body = json_body(&body);
    let sound = if let Some(folder) = body.get("folder") {
        let mut choices = match folder.as_str().filter(|folder| valid_sound_path(folder)) {
            Some(folder) => sounds_of(&app, &locale, folder).await?,
            None => Vec::new(),
        };
        if choices.is_empty() {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                "invalid or empty folder",
            ));
        }
        choices.swap_remove(fastrand::usize(..choices.len()))
    } else {
        let sound = body
            .get("sound")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let folder = sound.rsplit_once('/').map_or("", |(folder, _)| folder);
        if !valid_sound_path(sound)
            || !sounds_of(&app, &locale, folder)
                .await?
                .iter()
                .any(|s| s == sound)
        {
            return Ok(json_error(StatusCode::BAD_REQUEST, "unknown sound"));
        }
        sound.to_owned()
    };
    let expiration = jiff::Timestamp::now() + PLAY_EXPIRATION;
    let packet = json!({
        "type": "command",
        "sequence": [{"audio": [sound]}],
        "expiration": expiration.to_string(),
    });
    Ok(crate::app::play_now(
        &app,
        packet,
        PLAY_WAIT,
        json!({ "sound": sound }),
        crate::app::Sound::Other,
    )
    .await)
}

/// What the Rabbit page shows of the rabbit, from nabd's gestalt: its state,
/// the positions of its ears and, from nabd-rs, the colours of its LEDs
/// (`hardware.leds`). Followed live (`LiveState`, `/nabz/live`), the drawing
/// shows the LEDs of any rabbit of nabd-rs. From a single gestalt, only those
/// of a simulated rabbit: a snapshot of a real one could freeze a frame of an
/// animation, so the drawing shows the configured heartbeat while awake (as
/// with pynab's nabd, or a list nabweb cannot read).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RabbitState {
    /// nabd answered.
    pub known: bool,
    pub asleep: bool,
    /// Awake and doing nothing: a gesture does its action (the live trial
    /// of the Gestures section).
    pub idle: bool,
    /// It plays something (a radio, a podcast…): the Stop button shows.
    pub playing: bool,
    /// The state, translated ("Awake", "Asleep"…), or why it is unknown.
    pub label: String,
    /// The drawing, for screen readers.
    pub description: String,
    /// Positions of the left and right ears (0 upright, 17 per turn), if
    /// nabd knows them.
    pub ears: Option<[u8; 2]>,
    /// What the LEDs are asked to show, if nabd-rs tells it.
    pub leds: Option<Leds>,
    /// nabd-rs runs on simulated hardware (`hardware.simulated`): the
    /// drawing shows its LEDs even from a single gestalt.
    pub simulated: bool,
}

/// What an LED is asked to show, from nabd-rs's gestalt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Led {
    /// `#rrggbb` in lowercase, `#000000` when off.
    pub color: String,
    /// nabd-rs makes the LED pulse toward this colour: from black to the
    /// colour and back to black, `PULSE_PERIOD_MS` per cycle (`false`:
    /// steady).
    pub pulse: bool,
    /// Where a pulsing LED is in its cycle, in ms (the `visual` packets of
    /// nabd-rs only): the drawing joins the same cycle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase_ms: Option<u64>,
}

/// One cycle of a pulsing LED in nabd-rs (`PULSING_RATE` × 2 ×
/// `PULSING_STEPS` in its leds.rs), and of its drawing (nabz.css: 2 s each
/// way).
const PULSE_PERIOD_MS: u64 = 4000;
/// The positions of an ear: 0 (upright) to 16 (`MAX_POSITION` of nabd-rs).
const EAR_POSITIONS: u8 = 17;
/// A turn of the ears when nabd does not tell it: the simulator's 4 s.
const DEFAULT_TURN_MS: u64 = 4000;
/// The longest turn or move believed: longer is an error of nabd.
const LONGEST_MOVE_MS: u64 = 60_000;

/// The five LEDs by name; nabd-rs lists them in this order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Leds {
    pub nose: Led,
    pub left: Led,
    pub center: Led,
    pub right: Led,
    pub bottom: Led,
}

impl Leds {
    fn all(&self) -> [&Led; 5] {
        [
            &self.nose,
            &self.left,
            &self.center,
            &self.right,
            &self.bottom,
        ]
    }

    /// Only the heartbeat, or nothing: the bottom LED off or pulsing, the
    /// others off. Otherwise its lights move (a choreography, a radio…).
    fn at_rest(&self) -> bool {
        let off = |led: &Led| led.color == "#000000";
        self.all()[..4].iter().all(|led| off(led)) && (off(&self.bottom) || self.bottom.pulse)
    }
}

/// An LED in nabd-rs's gestalt or `visual` packet: `{"color": "rrggbb",
/// "pulse": false}`, and `phase_ms` for a pulsing one in `visual`.
fn led(shown: &Value) -> Option<Led> {
    let color = shown["color"].as_str()?;
    if color.len() != 6 || !color.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let pulse = shown["pulse"].as_bool()?;
    Some(Led {
        color: format!("#{}", color.to_ascii_lowercase()),
        pulse,
        phase_ms: shown["phase_ms"]
            .as_u64()
            .filter(|phase| pulse && *phase < PULSE_PERIOD_MS),
    })
}

/// The LEDs in nabd-rs's gestalt: nose, left, center, right, bottom. One
/// of them unreadable: none (the drawing keeps the heartbeat).
fn leds(shown: &Value) -> Option<Leds> {
    let [nose, left, center, right, bottom] = shown.as_array()?.as_slice() else {
        return None;
    };
    Some(Leds {
        nose: led(nose)?,
        left: led(left)?,
        center: led(center)?,
        right: led(right)?,
        bottom: led(bottom)?,
    })
}

/// The position of an ear in nabd's status: `ok (position=6)`.
fn ear_position(status: &Value) -> Option<u8> {
    status
        .as_str()?
        .strip_prefix("ok (position=")?
        .strip_suffix(')')?
        .parse()
        .ok()
}

/// What the description says of an ear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EarNews {
    /// Nothing: its position is known, or nabd says nothing of it (pynab's
    /// nabd).
    Fine,
    /// Its status in the gestalt is not a position: it does not respond.
    Silent,
    /// Followed live, nabd-rs does not know where it is (turned by hand and
    /// not found again yet, just after the start, or broken).
    Unknown,
}

/// The drawing, for screen readers: its state, its lights when the drawing
/// shows them (`leds`), and the ears it cannot place. It changes only when
/// one of them does, not at each frame of a dance.
fn description(lang: Lang, asleep: bool, leds: Option<&Leds>, ears: [EarNews; 2]) -> String {
    let state = if asleep {
        "The rabbit: asleep, LEDs off."
    } else if leds.is_some_and(|leds| !leds.at_rest()) {
        "The rabbit: awake, its lights are moving."
    } else {
        "The rabbit: awake, heartbeat on."
    };
    let said =
        |news: EarNews, both: &'static str, left: &'static str, right: &'static str| match ears
            .map(|ear| ear == news)
        {
            [true, true] => Some(both),
            [true, false] => Some(left),
            [false, true] => Some(right),
            [false, false] => None,
        };
    let silent = said(
        EarNews::Silent,
        "Its ears do not respond.",
        "Its left ear does not respond.",
        "Its right ear does not respond.",
    );
    let unknown = said(
        EarNews::Unknown,
        "The position of its ears is not known.",
        "The position of its left ear is not known.",
        "The position of its right ear is not known.",
    );
    [Some(state), silent, unknown]
        .into_iter()
        .flatten()
        .map(|sentence| lang.t(sentence))
        .collect::<Vec<_>>()
        .join(" ")
}

impl RabbitState {
    /// From nabd's answer to `gestalt`, or its error.
    pub fn of(lang: Lang, gestalt: Result<Value, NabdError>) -> RabbitState {
        let gestalt = match gestalt {
            Ok(gestalt) => gestalt,
            Err(error) => {
                let label = crate::app::NabdRefusal::of(&error).msgid;
                return RabbitState {
                    known: false,
                    asleep: false,
                    idle: false,
                    playing: false,
                    label: lang.t(label).to_owned(),
                    description: lang.t("The rabbit: its state is unknown.").to_owned(),
                    ears: None,
                    leds: None,
                    simulated: false,
                };
            }
        };
        let state = gestalt["state"].as_str().unwrap_or_default();
        let hardware = &gestalt["hardware"];
        let ears = ear_position(&hardware["left_ear_status"])
            .zip(ear_position(&hardware["right_ear_status"]))
            .map(|(left, right)| [left, right]);
        let label = match state {
            "idle" => "Awake",
            "asleep" => "Asleep",
            "playing" => "Playing",
            "recording" => "Listening",
            "interactive" => "Busy",
            _ => "Unknown state",
        };
        let asleep = state == "asleep";
        let leds = leds(&hardware["leds"]);
        let simulated = hardware["simulated"] == true;
        // An ear whose status is given but not a position (pynab's nabd and
        // the `visual` packets give none: nothing said).
        let silent = ["left_ear_status", "right_ear_status"].map(|status| {
            if !hardware[status].is_null() && ear_position(&hardware[status]).is_none() {
                EarNews::Silent
            } else {
                EarNews::Fine
            }
        });
        let drawn = leds.as_ref().filter(|_| simulated);
        RabbitState {
            known: true,
            asleep,
            idle: state == "idle",
            playing: state == "playing",
            label: lang.t(label).to_owned(),
            description: description(lang, asleep, drawn, silent),
            ears,
            leds,
            simulated,
        }
    }
}

/// nabd's answer to `gestalt`.
pub async fn gestalt(app: &App) -> Result<Value, NabdError> {
    app.nabd
        .request(json!({"type": "gestalt"}), GESTALT_WAIT, false)
        .await
}

/// The state of the rabbit, asked to nabd.
pub async fn rabbit_state(app: &App, lang: Lang) -> RabbitState {
    RabbitState::of(lang, gestalt(app).await)
}

/// Does the rabbit have an accelerometer, from its `gestalt`? `null` (no
/// chip) or absent (pynab's nabd, before nabz 1.11): no. nabd not
/// answering: yes, so that the settings stay at hand.
pub fn has_accelerometer(gestalt: &Result<Value, NabdError>) -> bool {
    match gestalt {
        Ok(gestalt) => !gestalt["hardware"]["accelerometer"].is_null(),
        Err(_) => true,
    }
}

/// GET: the state of the rabbit.
pub async fn state(State(app): State<Arc<App>>) -> Response {
    let lang = page_lang(&app).await;
    json_ok(json!(rabbit_state(&app, lang).await))
}

/// How an ear moves, from a `visual` packet of nabd-rs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EarMotion {
    /// Where the ear stops (0 to 16): where it is, once `remaining_ms` is 0.
    pub target: u8,
    /// Time left before it stops, in ms; negative: it turns backward.
    pub remaining_ms: i64,
}

/// What the Rabbit page streams (`/nabz/live`): the state as `/nabz/state`
/// gives it, the moves of the ears and how long a turn takes. The drawing
/// shows the LEDs of any rabbit here (they come from a stream, not from a
/// snapshot).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveState {
    #[serde(flatten)]
    pub state: RabbitState,
    /// Left and right; `None` when nabd-rs does not know (a broken ear, or
    /// one turned by hand and not found again yet).
    pub motion: [Option<EarMotion>; 2],
    pub turn_ms: u64,
}

impl LiveState {
    /// From a `visual` packet of nabd-rs (PROTOCOL.md, `watch`).
    pub fn of(lang: Lang, frame: Value) -> LiveState {
        let hardware = &frame["hardware"];
        let motion = [0, 1].map(|index| {
            let ear = &hardware["ears"][index];
            Some(EarMotion {
                target: ear["target"]
                    .as_u64()
                    .and_then(|target| u8::try_from(target).ok())
                    .filter(|target| *target < EAR_POSITIONS)?,
                remaining_ms: ear["remaining_ms"]
                    .as_i64()
                    .filter(|ms| ms.unsigned_abs() <= LONGEST_MOVE_MS)
                    .unwrap_or_default(),
            })
        });
        let turn_ms = hardware["turn_ms"]
            .as_u64()
            .filter(|ms| (1..=LONGEST_MOVE_MS).contains(ms))
            .unwrap_or(DEFAULT_TURN_MS);
        let mut state = RabbitState::of(lang, Ok(frame));
        state.ears = motion[0].zip(motion[1]).map(|(l, r)| [l.target, r.target]);
        state.description = description(
            lang,
            state.asleep,
            state.leds.as_ref(),
            motion.map(|ear| match ear {
                Some(_) => EarNews::Fine,
                None => EarNews::Unknown,
            }),
        );
        LiveState {
            state,
            motion,
            turn_ms,
        }
    }
}

/// Streams open at once, at most: each holds a connection to nabd and makes
/// it compute the drawing (a Pi Zero W has one core). Beyond: 503, and the
/// page shows the rabbit without following it.
pub const LIVE_STREAMS: usize = 4;
/// A stream ends after this: the browser opens another, its session checked
/// again (a password changed since closes it).
const LIVE_LIFETIME: Duration = Duration::from_secs(600);

/// GET: an authenticated stream of `LiveState` (Server-Sent Events), from a
/// `watch` connection to nabd-rs, and of the gestures of the accelerometer
/// as events named `gesture` (`{"gesture": "tap"}`): the trial of the
/// Gestures section. It ends when nabd closes it or is silent
/// too long, after `LIVE_LIFETIME`, or when the server stops; closing the
/// page closes the connection to nabd too. 503 when nabd does not know
/// `watch` (pynab's nabd), or `LIVE_STREAMS` are already open.
pub async fn live(State(app): State<Arc<App>>) -> Response {
    let Ok(permit) = Arc::clone(&app.live_streams).try_acquire_owned() else {
        tracing::debug!("live: {LIVE_STREAMS} streams already open");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let lang = page_lang(&app).await;
    let connection = match app.nabd.watch().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::debug!(%error, "live: no watch from nabd");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let ends = tokio::time::Instant::now() + LIVE_LIFETIME;
    let held = (permit, app.activity.begin());
    let frames = futures_util::stream::unfold(
        (connection, held, app.stopping.subscribe()),
        move |(mut connection, held, mut stopping)| async move {
            let watched = tokio::select! {
                _ = stopping.wait_for(|stopped| *stopped) => return None,
                () = tokio::time::sleep_until(ends) => return None,
                watched = connection.watched() => watched,
            };
            let watched = watched
                .inspect_err(|error| tracing::debug!(%error, "live: nabd"))
                .ok()?;
            let event = match watched {
                Watched::Visual(frame) => Event::default().json_data(LiveState::of(lang, frame)),
                Watched::Gesture(gesture) => Event::default()
                    .event("gesture")
                    .json_data(json!({ "gesture": gesture })),
            };
            Some((event, (connection, held, stopping)))
        },
    );
    (
        [("x-accel-buffering", "no"), ("cache-control", "no-store")],
        Sse::new(frames),
    )
        .into_response()
}

/// POST `{"asleep": true|false}`: sleep or wake up now, whatever the
/// schedule of the clock says, as the sleep tag, Telegram and MQTT do
/// (nabz: actions.rs): the override holds until the next change of the
/// schedule. Answers the new state. The override is written first, so
/// that the clock does not undo the change; refused by nabd, it is put
/// back as it was.
pub async fn sleep(State(app): State<Arc<App>>, body: Bytes) -> Result<Response, AppError> {
    const OVERRIDE: &str = "UPDATE nabclockd_config SET sleep_wakeup_override = $1 WHERE id = 1";
    let Some(asleep) = json_body(&body).get("asleep").and_then(Value::as_bool) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "asleep: true or false"));
    };
    let lang = page_lang(&app).await;
    let db = app.db.client().await?;
    // The row of the clock exists once read.
    crate::pages::clock::ClockConfig::load(&db).await?;
    let before: Option<bool> = db
        .query_one(
            "SELECT sleep_wakeup_override FROM nabclockd_config WHERE id = 1",
            &[],
        )
        .await?
        .try_get(0)?;
    db.execute(OVERRIDE, &[&asleep]).await?;
    let packet = json!({"type": if asleep { "sleep" } else { "wakeup" }});
    match app.nabd.request(packet, SLEEP_WAIT, false).await {
        // Still playing something: the rabbit falls asleep afterwards.
        Ok(_) | Err(NabdError::Timeout(_)) => {}
        Err(error) => {
            db.execute(OVERRIDE, &[&before]).await?;
            let message = crate::app::NabdRefusal::logged(&error).msgid;
            return Ok(json_error(StatusCode::BAD_GATEWAY, lang.t(message)));
        }
    }
    // Right after its answer, nabd may still say the state before, or not
    // answer the gestalt in time (see SLEEP_STATE_WAIT): asked again until the
    // rabbit is as asked (still playing, it falls asleep afterwards).
    // Otherwise the page would keep the old button, or say the rabbit does not
    // answer.
    let deadline = Instant::now() + SLEEP_STATE_WAIT;
    let mut state = rabbit_state(&app, lang).await;
    while !(state.known && state.asleep == asleep) && Instant::now() < deadline {
        tokio::time::sleep(STATE_POLL).await;
        state = rabbit_state(&app, lang).await;
    }
    Ok(json_ok(json!(state)))
}

/// POST: stops what the rabbit plays, as a click on its head does (nabd's
/// `stop`, the Stop button of the Rabbit page). Answers the new state, once
/// the rabbit no longer plays (or after [`STOP_WAIT`]). Nothing playing any
/// more is no error: the button was out of date, the state hides it.
pub async fn stop(State(app): State<Arc<App>>) -> Response {
    let lang = page_lang(&app).await;
    match app
        .nabd
        .request(json!({"type": "stop"}), GESTALT_WAIT, false)
        .await
    {
        Ok(answer) if answer["status"] == "ok" || answer["class"] == "NotPlaying" => {}
        Ok(answer) if answer["class"] == "NotCancelable" => {
            return json_error(StatusCode::CONFLICT, lang.t(NOT_STOPPABLE));
        }
        Ok(answer) => {
            tracing::warn!(%answer, "stop refused by nabd");
            return json_error(StatusCode::BAD_GATEWAY, lang.t(crate::app::REFUSED));
        }
        Err(error) => {
            let message = crate::app::NabdRefusal::logged(&error).msgid;
            return json_error(StatusCode::BAD_GATEWAY, lang.t(message));
        }
    }
    let deadline = Instant::now() + STOP_WAIT;
    let mut state = rabbit_state(&app, lang).await;
    while state.playing && Instant::now() < deadline {
        tokio::time::sleep(STATE_POLL).await;
        state = rabbit_state(&app, lang).await;
    }
    json_ok(json!(state))
}

/// Address of the client: nginx proxies every request and appends the one
/// it saw to `X-Forwarded-For` (the last value).
fn client_address(headers: &HeaderMap) -> &str {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .map_or("", str::trim)
}

/// GET `?mode=shutdown|reboot`: shut down or reboot the rabbit. Webhook of
/// the "shut down" NFC tag, called by the rabbit itself
/// (`http://127.0.0.1/nabz/shutdown`), without login: refused from any
/// other address.
pub async fn shutdown(
    State(app): State<Arc<App>>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    // HEAD runs GET handlers: it must not shut the rabbit down.
    if method == Method::HEAD {
        return json_error(StatusCode::METHOD_NOT_ALLOWED, "GET only");
    }
    if !LOCAL_ADDRESSES.contains(&client_address(&headers)) {
        return json_error(StatusCode::FORBIDDEN, "only the rabbit itself (NFC tag)");
    }
    let mode = query.get("mode").map_or("shutdown", String::as_str);
    if !SHUTDOWN_MODES.contains(&mode) {
        return json_error(StatusCode::BAD_REQUEST, "mode: shutdown or reboot");
    }
    let packet = json!({"type": "shutdown", "mode": mode});
    match app.nabd.request(packet, SHUTDOWN_WAIT, false).await {
        Ok(_) => json_ok(json!({ "mode": mode })),
        Err(error) => json_error(StatusCode::BAD_GATEWAY, &error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use crate::nabd::tests::{fake_nabd, scripted_nabd};
    use axum::body::Body;
    use axum::extract::Request;

    #[test]
    fn ear_positions() {
        assert_eq!(ear_position(&json!("ok (position=6)")), Some(6));
        assert_eq!(ear_position(&json!("ok (position=0)")), Some(0));
        assert_eq!(ear_position(&json!("ok (position unknown)")), None);
        assert_eq!(ear_position(&json!("broken")), None);
        assert_eq!(ear_position(&json!("ok (position=300)")), None);
        assert_eq!(ear_position(&json!("ok (position=-1)")), None);
        assert_eq!(ear_position(&json!(6)), None);
        assert_eq!(ear_position(&Value::Null), None);
    }

    /// A `visual` packet of nabd-rs, as PROTOCOL.md gives it.
    fn visual(state: &str, ears: Value, leds: Value) -> Value {
        json!({"type": "visual", "state": state, "hardware": {
            "simulated": false, "turn_ms": 4500, "ears": ears, "leds": leds,
        }})
    }

    /// What a fake nabd-rs does once `watch` is answered.
    #[derive(Clone, Copy)]
    enum Watched {
        /// Sends one `visual` packet, then closes the connection.
        OnceThenClose,
        /// Sends nothing more.
        Silent,
        /// Sends a `visual` packet, again every this often.
        Every(Duration),
    }

    /// A fake nabd-rs for `watch`: answers it `ok`, then does as `watched`
    /// says. Each connection closed by nabweb is reported on the channel.
    async fn watching_nabd(
        watched: Watched,
    ) -> anyhow::Result<(String, tokio::sync::mpsc::UnboundedReceiver<()>)> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (closed, closings) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((connection, _)) = listener.accept().await {
                let closed = closed.clone();
                tokio::spawn(async move {
                    let (reader, mut writer) = connection.into_split();
                    let mut lines = BufReader::new(reader).lines();
                    let frame = format!(
                        "{}\r\n",
                        visual(
                            "idle",
                            json!([{"target": 3, "remaining_ms": 0}, null]),
                            json!(null)
                        )
                    );
                    let state = format!("{}\r\n", json!({"type": "state", "state": "idle"}));
                    let _ = writer.write_all(state.as_bytes()).await;
                    // Every packet answered ok, up to `watch` (`mode` first).
                    loop {
                        let Ok(Some(line)) = lines.next_line().await else {
                            return;
                        };
                        let packet: Value = serde_json::from_str(&line).unwrap_or_default();
                        let ok = json!({"type": "response", "status": "ok", "request_id": packet["request_id"]});
                        let _ = writer.write_all(format!("{ok}\r\n").as_bytes()).await;
                        if packet["type"] == "watch" {
                            break;
                        }
                    }
                    let sending = async {
                        match watched {
                            Watched::OnceThenClose => {
                                let _ = writer.write_all(frame.as_bytes()).await;
                            }
                            Watched::Silent => std::future::pending().await,
                            Watched::Every(period) => loop {
                                if writer.write_all(frame.as_bytes()).await.is_err() {
                                    break;
                                }
                                tokio::time::sleep(period).await;
                            },
                        }
                    };
                    // Until nabweb closes its side (or it is closed here).
                    tokio::select! {
                        () = sending => {}
                        _ = async { while let Ok(Some(_)) = lines.next_line().await {} } => {
                            let _ = closed.send(());
                        }
                    }
                });
            }
        });
        Ok((address, closings))
    }

    /// The next event of a stream: its state, or None once it has ended.
    async fn next_state(body: &mut axum::body::Body) -> anyhow::Result<Option<Value>> {
        use http_body_util::BodyExt;
        let Some(frame) = body.frame().await.transpose()? else {
            return Ok(None);
        };
        let data = frame.into_data().unwrap_or_default();
        let text = std::str::from_utf8(&data)?;
        Ok(Some(serde_json::from_str(
            text.trim().trim_start_matches("data:"),
        )?))
    }

    #[tokio::test]
    async fn live_view() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", |packet| {
            vec![
                json!({"type":"response", "status":"ok", "request_id":packet["request_id"]}),
                json!({"type":"state", "state":"playing"}),
                visual(
                    "playing",
                    json!([{"target": 14, "remaining_ms": -650}, null]),
                    Value::Array(vec![
                        json!({"color":"123456","pulse":true,"phase_ms":1250});
                        5
                    ]),
                ),
            ]
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let response = test.get("/nabz/live").await?;
        assert_eq!(response.headers()["x-accel-buffering"], "no");
        // The gestures asked for first: a connection that watches takes no
        // other packet (PROTOCOL.md).
        assert_eq!(
            packets.recv().await.unwrap_or_default(),
            json!({"type": "mode", "mode": "idle", "events": ["gesture"]})
        );
        assert_eq!(packets.recv().await.unwrap_or_default()["type"], "watch");
        let mut body = response.into_body();
        let state = next_state(&mut body)
            .await?
            .ok_or_else(|| anyhow::anyhow!("no state"))?;
        assert_eq!(state["playing"], true);
        assert_eq!(state["leds"]["right"]["phase_ms"], 1250);
        assert_eq!(state["leds"]["right"]["color"], "#123456");
        assert_eq!(
            state["motion"],
            json!([{"target": 14, "remaining_ms": -650}, null])
        );
        // One ear unknown: no positions as /nabz/state gives them.
        assert_eq!(state["ears"], Value::Null);
        assert_eq!(state["turn_ms"], 4500);
        // In the language of the rabbit (French by default).
        assert_eq!(
            state["description"],
            "Le lapin : éveillé, ses lumières s'animent. La position de son oreille droite n'est pas connue."
        );
        // The server stops: the stream ends, so that the requests drain.
        test.app.stopping.send_replace(true);
        assert!(
            tokio::time::timeout(Duration::from_secs(1), next_state(&mut body))
                .await??
                .is_none()
        );
        Ok(())
    }

    /// The next event of a stream as sent: `event:` and `data:` lines.
    async fn next_text(body: &mut axum::body::Body) -> anyhow::Result<Option<String>> {
        use http_body_util::BodyExt;
        let Some(frame) = body.frame().await.transpose()? else {
            return Ok(None);
        };
        let data = frame.into_data().unwrap_or_default();
        Ok(Some(std::str::from_utf8(&data)?.trim().to_owned()))
    }

    /// The gestures of nabd-rs reach the page as events named `gesture`,
    /// between the states; one this version does not know is left out.
    #[tokio::test]
    async fn live_gestures() -> anyhow::Result<()> {
        let (address, _) = scripted_nabd("idle", |packet| {
            let mut answer =
                vec![json!({"type":"response", "status":"ok", "request_id":packet["request_id"]})];
            if packet["type"] == "watch" {
                answer.extend([
                    json!({"type": "gesture_event", "gesture": "nod", "time": 1.5}),
                    json!({"type": "gesture_event", "gesture": "double_tap", "time": 2.5}),
                    visual("idle", json!([null, null]), json!(null)),
                ]);
            }
            answer
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut body = test.get("/nabz/live").await?.into_body();
        let gesture = next_text(&mut body).await?.unwrap_or_default();
        assert_eq!(
            gesture.replace(": ", ":"),
            "event:gesture\ndata:{\"gesture\":\"double_tap\"}"
        );
        let state = next_text(&mut body).await?.unwrap_or_default();
        assert!(state.starts_with("data:"), "{state}");
        assert!(state.contains("\"idle\":true"), "{state}");
        test.app.stopping.send_replace(true);
        Ok(())
    }

    #[tokio::test]
    async fn live_unsupported_daemon() -> anyhow::Result<()> {
        let (address, _) = scripted_nabd("idle", |packet| {
            vec![json!({"type":"response", "status":"error", "request_id":packet["request_id"]})]
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let response = test.get("/nabz/live").await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    /// nabd closes the connection: the stream ends, and the request with
    /// it (nabweb-rs may stop once idle).
    #[tokio::test]
    async fn live_ends_when_nabd_closes() -> anyhow::Result<()> {
        let (address, _closings) = watching_nabd(Watched::OnceThenClose).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut body = test.get("/nabz/live").await?.into_body();
        assert!(next_state(&mut body).await?.is_some());
        assert!(
            tokio::time::timeout(Duration::from_secs(5), next_state(&mut body))
                .await??
                .is_none()
        );
        drop(body);
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// nabd-rs sends a frame at least every 10 s: silent 15 s, it is gone.
    #[tokio::test]
    async fn live_times_out_without_liveness() -> anyhow::Result<()> {
        let (address, _closings) = watching_nabd(Watched::Silent).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut body = test.get("/nabz/live").await?.into_body();
        // The connection is open: only the clock of the test moves now.
        tokio::time::pause();
        let began = tokio::time::Instant::now();
        assert!(next_state(&mut body).await?.is_none());
        assert!(began.elapsed() >= Duration::from_secs(15));
        Ok(())
    }

    /// A stream ends after LIVE_LIFETIME even while nabd keeps sending: the
    /// browser opens another, and the session is checked again.
    #[tokio::test]
    async fn live_lifetime() -> anyhow::Result<()> {
        let (address, mut closings) =
            watching_nabd(Watched::Every(Duration::from_secs(10))).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut body = test.get("/nabz/live").await?.into_body();
        tokio::time::pause();
        let began = tokio::time::Instant::now();
        let mut states = 0;
        while next_state(&mut body).await?.is_some() {
            states += 1;
        }
        // Counted from the opening of the stream, just before the clock was paused.
        let lifetime = LIVE_LIFETIME - Duration::from_secs(1);
        assert!(began.elapsed() >= lifetime, "{:?}", began.elapsed());
        assert!(states >= 50, "{states} states");
        drop(body);
        assert_eq!(closings.recv().await, Some(()));
        Ok(())
    }

    /// The page closed: the connection to nabd closes too, and nabweb-rs is
    /// idle again.
    #[tokio::test]
    async fn live_client_drop_releases_nabd_connection() -> anyhow::Result<()> {
        let (address, mut closings) =
            watching_nabd(Watched::Every(Duration::from_secs(10))).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut body = test.get("/nabz/live").await?.into_body();
        assert!(next_state(&mut body).await?.is_some());
        assert_eq!(test.app.activity.idle_for(), None);
        drop(body);
        let closed = tokio::time::timeout(Duration::from_secs(5), closings.recv()).await?;
        assert_eq!(closed, Some(()));
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// LIVE_STREAMS at most; one closed frees its place.
    #[tokio::test]
    async fn live_streams_are_limited() -> anyhow::Result<()> {
        let (address, _closings) = watching_nabd(Watched::Every(Duration::from_secs(10))).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let mut open = Vec::new();
        for _ in 0..LIVE_STREAMS {
            let response = test.get("/nabz/live").await?;
            assert_eq!(response.status(), StatusCode::OK);
            open.push(response);
        }
        let refused = test.get("/nabz/live").await?;
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
        drop(open.pop());
        assert_eq!(test.get("/nabz/live").await?.status(), StatusCode::OK);
        Ok(())
    }

    /// What `LiveState` keeps of a `visual` packet it cannot fully read.
    #[test]
    fn live_state_of_odd_packets() -> anyhow::Result<()> {
        let pulsing = |phase: Value| json!({"color": "ff0000", "pulse": true, "phase_ms": phase});
        let leds = Value::Array(vec![
            json!({"color": "000000", "pulse": false}),
            pulsing(json!(4000)),
            pulsing(json!(-1)),
            json!({"color": "00ff00", "pulse": false, "phase_ms": 100}),
            pulsing(json!(3999)),
        ]);
        let ears =
            json!([{"target": 17, "remaining_ms": 10}, {"target": 16, "remaining_ms": "soon"}]);
        let mut frame = visual("idle", ears, leds);
        frame["hardware"]["turn_ms"] = json!(0);
        let live = serde_json::to_value(LiveState::of(Lang::English, frame))?;
        assert_eq!(
            live["motion"],
            json!([null, {"target": 16, "remaining_ms": 0}])
        );
        assert_eq!(live["turn_ms"], DEFAULT_TURN_MS);
        // A phase out of the cycle, or of a steady LED: not given.
        assert!(live["leds"]["left"].get("phase_ms").is_none());
        assert!(live["leds"]["center"].get("phase_ms").is_none());
        assert!(live["leds"]["right"].get("phase_ms").is_none());
        assert_eq!(live["leds"]["bottom"]["phase_ms"], 3999);
        // An unreadable list of LEDs stays null (the drawing keeps the heartbeat).
        let unreadable = visual(
            "idle",
            json!([null, null]),
            json!([{"color": "zzzzzz", "pulse": false}]),
        );
        let live = serde_json::to_value(LiveState::of(Lang::English, unreadable))?;
        assert_eq!(live["leds"], Value::Null);
        assert_eq!(live["motion"], json!([null, null]));
        assert_eq!(
            live["description"],
            "The rabbit: awake, heartbeat on. The position of its ears is not known."
        );
        Ok(())
    }

    /// The description for screen readers: the state, the lights while the
    /// drawing shows them, the ears it cannot place.
    #[test]
    fn descriptions_of_the_drawing() {
        let steady = |color: &str| json!({"color": color, "pulse": false});
        let heartbeat = json!([
            steady("000000"),
            steady("000000"),
            steady("000000"),
            steady("000000"),
            {"color": "ff00ff", "pulse": true},
        ]);
        let dancing = json!([
            steady("ff0000"),
            steady("000000"),
            steady("000000"),
            steady("000000"),
            steady("000000"),
        ]);
        let ok = |position: u8| json!(format!("ok (position={position})"));
        let of = |state: &str, simulated: bool, leds: &Value, left: Value| {
            RabbitState::of(
                Lang::French,
                Ok(json!({"state": state, "hardware": {
                    "simulated": simulated, "leds": leds,
                    "left_ear_status": left, "right_ear_status": ok(0),
                }})),
            )
            .description
        };
        assert_eq!(
            of("idle", true, &heartbeat, ok(0)),
            "Le lapin : éveillé, battement de cœur allumé."
        );
        assert_eq!(
            of("idle", true, &dancing, ok(0)),
            "Le lapin : éveillé, ses lumières s'animent."
        );
        // A real rabbit from a single gestalt: the drawing shows the heartbeat.
        assert_eq!(
            of("idle", false, &dancing, ok(0)),
            "Le lapin : éveillé, battement de cœur allumé."
        );
        assert_eq!(
            of("asleep", true, &dancing, json!("broken")),
            "Le lapin : endormi, LED éteintes. Son oreille gauche ne répond pas."
        );
        // pynab's nabd gives no status of the ears: nothing said of them.
        let pynab = RabbitState::of(Lang::English, Ok(json!({"state": "idle", "hardware": {}})));
        assert_eq!(pynab.description, "The rabbit: awake, heartbeat on.");
        let live = |left: Value, right: Value| {
            LiveState::of(
                Lang::French,
                visual("idle", json!([left, right]), heartbeat.clone()),
            )
            .state
            .description
        };
        let at = json!({"target": 0, "remaining_ms": 0});
        // Followed live, an ear nabd-rs cannot place is not said to be broken:
        // it may just have been turned by hand.
        assert_eq!(
            live(at.clone(), Value::Null),
            "Le lapin : éveillé, battement de cœur allumé. La position de son oreille droite n'est pas connue."
        );
        assert_eq!(
            live(Value::Null, Value::Null),
            "Le lapin : éveillé, battement de cœur allumé. La position de ses oreilles n'est pas connue."
        );
        assert_eq!(
            live(at.clone(), at),
            "Le lapin : éveillé, battement de cœur allumé."
        );
    }

    #[test]
    fn states_of_the_rabbit() {
        let gestalt = |state: &str, left: &str, right: &str| {
            Ok(json!({
                "state": state,
                "hardware": {"left_ear_status": left, "right_ear_status": right},
            }))
        };
        let awake = RabbitState::of(
            Lang::English,
            gestalt("idle", "ok (position=3)", "ok (position=5)"),
        );
        assert!(awake.known && !awake.asleep);
        assert_eq!(awake.label, "Awake");
        assert_eq!(awake.ears, Some([3, 5]));
        let asleep = RabbitState::of(Lang::French, gestalt("asleep", "broken", "ok (position=5)"));
        assert!(asleep.known && asleep.asleep);
        assert_eq!(asleep.label, "Endormi");
        // One ear unknown: no position drawn.
        assert_eq!(asleep.ears, None);
        let playing = RabbitState::of(Lang::English, gestalt("playing", "", ""));
        assert!(playing.known && playing.playing && !playing.asleep);
        assert!(!awake.playing && !asleep.playing);
        let odd = RabbitState::of(Lang::English, gestalt("dancing", "", ""));
        assert!(odd.known && !odd.asleep && !odd.playing);
        assert_eq!(odd.label, "Unknown state");
        let gone = RabbitState::of(Lang::French, Err(NabdError::NotRunning));
        assert!(!gone.known && !gone.asleep && !gone.playing);
        assert_eq!(gone.label, Lang::French.t(crate::app::NOT_RUNNING));
        assert!(
            gone.label.starts_with("Le lapin ne répond pas."),
            "{}",
            gone.label
        );
    }

    /// The LEDs and the simulation, from the `hardware` of nabd-rs.
    #[test]
    fn leds_of_the_rabbit() -> anyhow::Result<()> {
        let of = |hardware: Value| {
            RabbitState::of(
                Lang::English,
                Ok(json!({"state": "idle", "hardware": hardware})),
            )
        };
        let steady = |color: &str| json!({"color": color, "pulse": false});
        let five = json!([
            steady("000000"),
            steady("FF0000"),
            steady("00ff00"),
            steady("0000ff"),
            {"color": "ff00ff", "pulse": true},
        ]);
        let shown = of(json!({"leds": five, "simulated": true}));
        assert!(shown.simulated);
        // As the page reads it: by name.
        let page = serde_json::to_value(&shown)?;
        assert_eq!(
            page["leds"]["bottom"],
            json!({"color": "#ff00ff", "pulse": true})
        );
        assert_eq!(page["simulated"], true);
        let leds = shown
            .leds
            .ok_or_else(|| anyhow::anyhow!("five LEDs not read"))?;
        let led = |color: &str, pulse| Led {
            color: color.to_owned(),
            pulse,
            phase_ms: None,
        };
        assert_eq!(
            leds,
            Leds {
                nose: led("#000000", false),
                left: led("#ff0000", false),
                center: led("#00ff00", false),
                right: led("#0000ff", false),
                bottom: led("#ff00ff", true),
            }
        );
        // A real rabbit of nabd-rs: the LEDs, no simulation.
        let real = of(json!({"leds": five, "simulated": false}));
        assert!(real.leds.is_some() && !real.simulated);
        // pynab's nabd: neither; the drawing keeps the heartbeat.
        let pynab = of(json!({"left_ear_status": "ok (position=0)"}));
        assert_eq!((pynab.leds, pynab.simulated), (None, false));
        let null = of(json!({"leds": null, "simulated": "yes"}));
        assert_eq!((null.leds, null.simulated), (None, false));
        // Four good LEDs after `first`.
        let after = |first: Value| {
            let mut list = vec![first];
            list.extend(std::iter::repeat_n(steady("ff00ff"), 4));
            Value::Array(list)
        };
        let malformed = [
            json!("ff00ff"),
            json!({"nose": steady("ff00ff")}),
            Value::Array(vec![steady("ff00ff"); 4]),
            Value::Array(vec![steady("ff00ff"); 6]),
            after(steady("ff00f")),
            after(steady("#ff00ff")),
            after(steady("gg00ff")),
            after(steady("ff00ff0")),
            after(json!({"color": "ff00ff"})),
            after(json!({"color": "ff00ff", "pulse": "no"})),
            after(json!(6)),
        ];
        assert!(of(json!({"leds": after(steady("ff00ff"))})).leds.is_some());
        for leds in malformed {
            assert_eq!(of(json!({"leds": leds})).leds, None, "{leds}");
        }
        let gone = RabbitState::of(Lang::English, Err(NabdError::NotRunning));
        assert_eq!((gone.leds, gone.simulated), (None, false));
        Ok(())
    }

    #[tokio::test]
    async fn state_view() -> anyhow::Result<()> {
        let gestalt = json!({
            "type": "response", "status": "ok", "state": "asleep",
            "hardware": {"left_ear_status": "ok (position=10)", "right_ear_status": "ok (position=10)"},
        });
        let (address, _packets) = fake_nabd("asleep", Some(gestalt)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let state = body_json(test.get("/nabz/state").await?).await?;
        assert_eq!(state["status"], "ok");
        assert_eq!(state["asleep"], true);
        assert_eq!(state["ears"], json!([10, 10]));
        // pynab's gestalt: no LEDs, not simulated.
        assert_eq!(
            (&state["leds"], &state["simulated"]),
            (&Value::Null, &json!(false))
        );
        let no_nabd = TestApp::new(|_| {})?;
        let state = body_json(no_nabd.get("/nabz/state").await?).await?;
        assert_eq!(state["known"], false);
        Ok(())
    }

    /// A fake nabd whose answer to `stop` is `stop`, and whose gestalts
    /// say `states` one after the other (then the last one).
    async fn stopping_nabd(
        stop: Value,
        states: &'static [&'static str],
    ) -> std::io::Result<(String, tokio::sync::mpsc::UnboundedReceiver<Value>)> {
        let asked = std::sync::atomic::AtomicUsize::new(0);
        crate::nabd::tests::scripted_nabd("playing", move |packet| {
            let mut answer = if packet["type"] == "stop" {
                stop.clone()
            } else {
                let index = asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let state = states[index.min(states.len() - 1)];
                json!({"type": "response", "status": "ok", "state": state, "hardware": {}})
            };
            answer["request_id"] = packet["request_id"].clone();
            vec![answer]
        })
        .await
    }

    async fn post_stop(test: &TestApp) -> anyhow::Result<Response> {
        test.send(test.request("POST", "/nabz/stop")?.body(Body::empty())?)
            .await
    }

    /// Stop: nabd is asked to stop, then the state until it no longer plays.
    #[tokio::test]
    async fn stop_then_the_new_state() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = stopping_nabd(ok, &["playing", "idle"]).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = post_stop(&test).await?;
        assert_eq!(answer.status(), StatusCode::OK);
        let state = body_json(answer).await?;
        assert_eq!(state["status"], "ok", "{state}");
        assert_eq!(state["playing"], false, "{state}");
        assert_eq!(packets.recv().await.unwrap_or_default()["type"], "stop");
        assert_eq!(packets.recv().await.unwrap_or_default()["type"], "gestalt");
        assert_eq!(packets.recv().await.unwrap_or_default()["type"], "gestalt");
        Ok(())
    }

    /// Something else starts at once (the next command): the page does not
    /// wait more than STOP_WAIT, and shows it playing.
    #[tokio::test]
    async fn stop_does_not_wait_forever() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, _packets) = stopping_nabd(ok, &["playing"]).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let asked = Instant::now();
        let state = body_json(post_stop(&test).await?).await?;
        assert!(asked.elapsed() < STOP_WAIT + Duration::from_secs(2));
        assert_eq!(state["playing"], true, "{state}");
        Ok(())
    }

    /// Nothing playing any more (the button out of date): no error, the
    /// state; a command that a click does not stop: said, 409.
    #[tokio::test]
    async fn stop_with_nothing_to_stop() -> anyhow::Result<()> {
        let not_playing =
            json!({"type": "response", "status": "error", "class": "NotPlaying", "message": "x"});
        let (address, _packets) = stopping_nabd(not_playing, &["idle"]).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = post_stop(&test).await?;
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(body_json(answer).await?["playing"], false);

        let not_cancelable = json!({"type": "response", "status": "error", "class": "NotCancelable", "message": "x"});
        let (address, _packets) = stopping_nabd(not_cancelable, &["playing"]).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = post_stop(&test).await?;
        assert_eq!(answer.status(), StatusCode::CONFLICT);
        let answer = body_json(answer).await?;
        assert_eq!(answer["message"], Lang::French.t(NOT_STOPPABLE));
        assert_ne!(Lang::French.t(NOT_STOPPABLE), NOT_STOPPABLE, "translated");

        let odd = json!({"type": "response", "status": "error", "class": "MalformedPacket", "message": "x"});
        let (address, _packets) = stopping_nabd(odd, &["playing"]).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        assert_eq!(post_stop(&test).await?.status(), StatusCode::BAD_GATEWAY);

        // No nabd: said in everyday words.
        let test = TestApp::new(|_| {})?;
        let answer = post_stop(&test).await?;
        assert_eq!(answer.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            body_json(answer).await?["message"],
            Lang::French.t(crate::app::NOT_RUNNING)
        );
        Ok(())
    }

    /// Only `{"asleep": true|false}`: checked before anything is written.
    #[tokio::test]
    async fn sleep_needs_a_boolean() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        for body in [
            "",
            "{}",
            r#"{"asleep": "yes"}"#,
            r#"{"asleep": 1}"#,
            "[true]",
        ] {
            let request = test
                .request("POST", "/nabz/sleep")?
                .header("content-type", "application/json")
                .body(Body::from(body))?;
            let response = test.send(request).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
        }
        Ok(())
    }

    /// Asleep now: the clock is told to leave it so, then nabd. Its first
    /// state after the sleep is the one before (as on a Pi Zero W): asked
    /// again, the answer is the rabbit as asked.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sleep_overrides_the_clock() -> anyhow::Result<()> {
        use std::sync::Mutex;
        // (asleep as asked, gestalts answered since the sleep or the wakeup)
        let rabbit = Mutex::new((false, 0));
        let (address, mut packets) = scripted_nabd("idle", move |packet| {
            let mut rabbit = rabbit.lock().unwrap_or_else(|e| e.into_inner());
            match packet["type"].as_str() {
                Some("sleep") => *rabbit = (true, 0),
                Some("wakeup") => *rabbit = (false, 0),
                _ => rabbit.1 += 1,
            }
            let (asleep, gestalts) = *rabbit;
            let state = if asleep == (gestalts > 1) {
                "asleep"
            } else {
                "idle"
            };
            vec![json!({"type": "response", "status": "ok", "state": state,
                "hardware": {}, "request_id": packet["request_id"]})]
        })
        .await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        for asleep in [true, false] {
            let request = test
                .request("POST", "/nabz/sleep")?
                .header("content-type", "application/json")
                .body(Body::from(json!({ "asleep": asleep }).to_string()))?;
            let answer = body_json(test.send(request).await?).await?;
            assert_eq!(answer["status"], "ok", "{answer}");
            let override_: Option<bool> = test
                .app
                .db
                .client()
                .await?
                .query_one("SELECT sleep_wakeup_override FROM nabclockd_config", &[])
                .await?
                .try_get(0)?;
            assert_eq!(override_, Some(asleep));
            assert_eq!(answer["asleep"], asleep, "{answer}");
            let packet = packets.recv().await.unwrap_or_default();
            assert_eq!(packet["type"], if asleep { "sleep" } else { "wakeup" });
            // Then the state, twice: the one before, then the one asked.
            for _ in 0..2 {
                assert_eq!(packets.recv().await.unwrap_or_default()["type"], "gestalt");
            }
        }
        Ok(())
    }

    /// nabd out of reach: an error, and the override left as it was.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sleep_refused_changes_nothing() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let request = test
            .request("POST", "/nabz/sleep")?
            .header("content-type", "application/json")
            .body(Body::from(json!({ "asleep": true }).to_string()))?;
        let answer = test.send(request).await?;
        assert_eq!(answer.status(), StatusCode::BAD_GATEWAY);
        let override_: Option<bool> = test
            .app
            .db
            .client()
            .await?
            .query_one("SELECT sleep_wakeup_override FROM nabclockd_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(override_, None);
        Ok(())
    }

    /// The override of the clock, as it is in the database.
    async fn sleep_override(test: &TestApp) -> anyhow::Result<Option<bool>> {
        Ok(test
            .app
            .db
            .client()
            .await?
            .query_one("SELECT sleep_wakeup_override FROM nabclockd_config", &[])
            .await?
            .try_get(0)?)
    }

    /// Asked to sleep while forced awake, nabd out of reach: 502, and the
    /// override put back to false, not emptied.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sommeil_refuse_restaure_une_valeur_non_nulle() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        crate::pages::clock::ClockConfig::load(&db).await?;
        db.execute(
            "UPDATE nabclockd_config SET sleep_wakeup_override = false WHERE id = 1",
            &[],
        )
        .await?;
        let request = test
            .request("POST", "/nabz/sleep")?
            .header("content-type", "application/json")
            .body(Body::from(json!({ "asleep": true }).to_string()))?;
        assert_eq!(test.send(request).await?.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(sleep_override(&test).await?, Some(false));
        Ok(())
    }

    /// nabd takes the sleep but does not answer in time (still playing):
    /// the override stays, the rabbit falls asleep afterwards.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sommeil_timeout_garde_le_forcage() -> anyhow::Result<()> {
        let (address, mut packets) = fake_nabd("playing", None).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let request = test
            .request("POST", "/nabz/sleep")?
            .header("content-type", "application/json")
            .body(Body::from(json!({ "asleep": true }).to_string()))?;
        let answer = test.send(request).await?;
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(packets.recv().await.unwrap_or_default()["type"], "sleep");
        assert_eq!(sleep_override(&test).await?, Some(true));
        Ok(())
    }

    #[test]
    fn sound_paths() {
        assert!(valid_sound_path("nabsurprised/a.mp3"));
        assert!(valid_sound_path("nabclockd/hours"));
        assert!(!valid_sound_path(""));
        assert!(!valid_sound_path("/etc/passwd"));
        assert!(!valid_sound_path("nabclockd/../../etc"));
        assert!(!valid_sound_path(".hidden"));
        assert!(!valid_sound_path("a b"));
        assert!(!valid_sound_path(&"a".repeat(202)));
        assert!(valid_sound_path("a..b/c"));
    }

    /// Sounds of two services, French and common.
    fn sounds_tree(root: &Path) -> std::io::Result<()> {
        for file in [
            "nabclockd/sounds/fr_FR/hours/1.mp3",
            "nabclockd/sounds/fr_FR/hours/2.mp3",
            "nabclockd/sounds/en_US/hours/1.mp3",
            "nabclockd/sounds/en_US/only-english/1.mp3",
            "nabsurprised/sounds/nabsurprised/a.mp3",
            "nabsurprised/sounds/nabsurprised/b.wav",
            "nabsurprised/sounds/nabsurprised/notes.txt",
            "nabsurprised/sounds/nabsurprised/deeper/c.ogg",
            "nabsurprised/sounds/top.mp3",
        ] {
            let path = root.join(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, "")?;
        }
        Ok(())
    }

    #[test]
    fn sounds_as_nabd_finds_them() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        sounds_tree(directory.path())?;
        let resources = sound_resources(directory.path(), "fr_FR");
        assert_eq!(
            resources,
            [
                "hours/1.mp3",
                "hours/2.mp3",
                "nabsurprised/a.mp3",
                "nabsurprised/b.wav",
                "nabsurprised/deeper/c.ogg",
                "top.mp3",
            ]
        );
        assert_eq!(
            folders(&resources),
            [
                Folder {
                    folder: "".into(),
                    count: 1
                },
                Folder {
                    folder: "hours".into(),
                    count: 2
                },
                Folder {
                    folder: "nabsurprised".into(),
                    count: 2
                },
                Folder {
                    folder: "nabsurprised/deeper".into(),
                    count: 1
                },
            ]
        );
        assert_eq!(
            folder_sounds(directory.path(), "fr_FR", "nabsurprised"),
            ["nabsurprised/a.mp3", "nabsurprised/b.wav"]
        );
        assert_eq!(
            folder_sounds(directory.path(), "en_US", "hours"),
            ["hours/1.mp3"]
        );
        assert!(folder_sounds(directory.path(), "fr_FR", "missing").is_empty());
        Ok(())
    }

    /// A fake sudo for nabz-volume ($1): prints the volume given, or 35.
    fn fake_sudo(directory: &Path) -> anyhow::Result<String> {
        let script = directory.join("fake-sudo");
        crate::fake_tools::executable(&script, "#!/bin/sh\necho \"${2:-35}\"\n")?;
        Ok(script.to_string_lossy().into_owned())
    }

    /// The bass and treble: read from nabd-rs, set within bounds only,
    /// unavailable without nabd-rs.
    #[tokio::test]
    async fn tone_views() -> anyhow::Result<()> {
        let (address, mut packets) = crate::nabd::tests::scripted_nabd("idle", |packet| {
            let (bass, treble) = match (packet.get("bass"), packet.get("treble")) {
                (Some(bass), Some(treble)) => (bass.clone(), treble.clone()),
                _ => (json!(2), json!(-1)),
            };
            vec![json!({"type": "response", "request_id": "tone", "status": "ok", "bass": bass, "treble": treble})]
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let get = test.request("GET", "/nabz/tone")?.body(Body::empty())?;
        assert_eq!(
            body_json(test.send(get).await?).await?,
            json!({"status": "ok", "bass": 2, "treble": -1})
        );
        assert_eq!(
            packets.recv().await.map(|p| p["type"].clone()),
            Some(json!("tone"))
        );
        let set = |body: &str| -> anyhow::Result<Request> {
            Ok(test
                .request("POST", "/nabz/tone")?
                .body(Body::from(body.to_owned()))?)
        };
        let response = test.send(set(r#"{"bass": -6, "treble": 6}"#)?).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "bass": -6, "treble": 6})
        );
        let sent = packets.recv().await.unwrap_or_default();
        assert_eq!(
            (sent["bass"].clone(), sent["treble"].clone()),
            (json!(-6), json!(6))
        );
        for bad in [
            r#"{"bass": 7, "treble": 0}"#,
            r#"{"bass": 0, "treble": -7}"#,
            r#"{"bass": 1.5, "treble": 0}"#,
            r#"{"bass": 1}"#,
            r#"{"bass": -9223372036854775808, "treble": 0}"#,
            "[]",
        ] {
            let response = test.send(set(bad)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
            assert_eq!(
                body_json(response).await?["message"],
                "Basses et aigus : nombres entiers de −6 à +6."
            );
        }
        assert!(packets.try_recv().is_err(), "nothing sent for a refusal");
        assert!(TONE_BOUNDS.contains(&format!("−{MAX_GAIN} to +{MAX_GAIN}")));
        let broken = TestApp::new(|settings| settings.nabd = "127.0.0.1:1".to_owned())?;
        let get = broken.request("GET", "/nabz/tone")?.body(Body::empty())?;
        let response = broken.send(get).await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_json(response).await?["message"],
            "Les basses et aigus n'ont pas pu être réglés : le lapin ne répond pas."
        );
        Ok(())
    }

    #[tokio::test]
    async fn volume_views() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let sudo = fake_sudo(scripts.path())?;
        let test = TestApp::new(|settings| settings.sudo = vec![sudo])?;
        let get = test.request("GET", "/nabz/volume")?.body(Body::empty())?;
        let response = test.send(get).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "volume": 35})
        );

        let set = |body: &str| -> anyhow::Result<Request> {
            Ok(test
                .request("POST", "/nabz/volume")?
                .body(Body::from(body.to_owned()))?)
        };
        let response = test.send(set(r#"{"volume": 60}"#)?).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "volume": 60})
        );
        for bad in [
            r#"{"volume": 101}"#,
            r#"{"volume": true}"#,
            r#"{"volume": 5.0}"#,
            "[]",
            "x",
        ] {
            let response = test.send(set(bad)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
            assert_eq!(
                body_json(response).await?,
                json!({"status": "error", "message": "volume: 0-100"})
            );
        }

        let broken = TestApp::new(|_| {})?;
        let get = broken.request("GET", "/nabz/volume")?.body(Body::empty())?;
        let response = broken.send(get).await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_json(response).await?["message"],
            "Le volume n'a pas pu être réglé : le lapin ne répond pas."
        );
        Ok(())
    }

    #[tokio::test]
    async fn shutdown_tag() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        // No login: the rabbit calls it through nginx.
        let call = |method: &str, uri: &str, client: &str| {
            Request::builder()
                .method(method)
                .uri(uri)
                .header("x-forwarded-for", client)
                .body(Body::empty())
        };
        let response = test
            .send(call(
                "GET",
                "/nabz/shutdown?mode=reboot",
                "192.0.2.2, 127.0.0.1",
            )?)
            .await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "mode": "reboot"})
        );
        let sent = packets.recv().await;
        assert_eq!(
            sent,
            Some(json!({"type": "shutdown", "mode": "reboot", "request_id": "shutdown"}))
        );

        let refused = [
            (
                "GET",
                "/nabz/shutdown",
                "198.51.100.20",
                StatusCode::FORBIDDEN,
            ),
            (
                "GET",
                "/nabz/shutdown",
                "127.0.0.1, 198.51.100.20",
                StatusCode::FORBIDDEN,
            ),
            (
                "GET",
                "/nabz/shutdown?mode=halt",
                "127.0.0.1",
                StatusCode::BAD_REQUEST,
            ),
            (
                "HEAD",
                "/nabz/shutdown",
                "127.0.0.1",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (
                "POST",
                "/nabz/shutdown",
                "127.0.0.1",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
        ];
        for (method, uri, client, status) in refused {
            let response = test.send(call(method, uri, client)?).await?;
            assert_eq!(response.status(), status, "{method} {uri} {client}");
        }
        assert!(packets.try_recv().is_err(), "nothing else sent to nabd");

        let no_nabd = TestApp::new(|_| {})?;
        let response = no_nabd.send(call("GET", "/nabz/shutdown", "::1")?).await?;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "Nabd is not running."})
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sounds_views() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        sounds_tree(test.directory.path())?;
        let response = test.get("/nabz/sounds").await?;
        let folders = body_json(response).await?;
        assert_eq!(folders["status"], "ok");
        assert_eq!(
            folders["folders"][1],
            json!({"folder": "hours", "count": 2})
        );
        let response = test.get("/nabz/sounds?folder=nabsurprised").await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sounds": ["nabsurprised/a.mp3", "nabsurprised/b.wav"]})
        );
        let response = test.get("/nabz/sounds?folder=../etc").await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "invalid folder"})
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn play_views() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        sounds_tree(test.directory.path())?;
        let play = |body: &str| -> anyhow::Result<Request> {
            Ok(test
                .request("POST", "/nabz/sounds/play")?
                .body(Body::from(body.to_owned()))?)
        };
        let response = test.send(play(r#"{"sound": "hours/2.mp3"}"#)?).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sound": "hours/2.mp3"})
        );
        let packet = packets.recv().await.unwrap_or_default();
        assert_eq!(packet["sequence"], json!([{"audio": ["hours/2.mp3"]}]));
        let expiration: jiff::Timestamp =
            packet["expiration"].as_str().unwrap_or_default().parse()?;
        assert!(expiration > jiff::Timestamp::now());

        let response = test.send(play(r#"{"folder": "nabsurprised"}"#)?).await?;
        let sound = body_json(response).await?["sound"].clone();
        assert!(
            sound == "nabsurprised/a.mp3" || sound == "nabsurprised/b.wav",
            "{sound}"
        );

        let refused = [
            (r#"{"sound": "hours/3.mp3"}"#, "unknown sound"),
            (r#"{"sound": "../hours/1.mp3"}"#, "unknown sound"),
            (r#"{}"#, "unknown sound"),
            (r#"{"folder": "missing"}"#, "invalid or empty folder"),
            (r#"{"folder": null}"#, "invalid or empty folder"),
            // As with Django: the sounds of no folder are listed as
            // "/top.mp3", and cannot be played.
            (r#"{"sound": "top.mp3"}"#, "unknown sound"),
        ];
        for (body, message) in refused {
            let response = test.send(play(body)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(body_json(response).await?["message"], message, "{body}");
        }

        // nabd plays without answering in time: the sound is playing.
        let (address, _packets) = fake_nabd("idle", None).await?;
        let silent = TestApp::with_database(|settings| settings.nabd = address).await?;
        sounds_tree(silent.directory.path())?;
        let request = silent.request("POST", "/nabz/sounds/play")?;
        let response = silent
            .send(request.body(Body::from(r#"{"sound": "hours/1.mp3"}"#))?)
            .await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sound": "hours/1.mp3"})
        );

        // The rabbit asleep: refused (409), nothing played.
        let (address, mut packets) = fake_nabd("asleep", Some(json!({"status": "ok"}))).await?;
        let asleep = TestApp::with_database(|settings| settings.nabd = address).await?;
        sounds_tree(asleep.directory.path())?;
        let request = asleep.request("POST", "/nabz/sounds/play")?;
        let response = asleep
            .send(request.body(Body::from(r#"{"sound": "hours/1.mp3"}"#))?)
            .await?;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        while let Ok(packet) = packets.try_recv() {
            assert_ne!(packet["type"], "command", "{packet}");
        }
        Ok(())
    }
}
