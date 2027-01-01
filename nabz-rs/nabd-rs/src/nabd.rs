//! The daemon (pynab: nabd/nabd.py): services connect to 127.0.0.1:10543
//! and exchange JSON packets, one per line.
//!
//! The idle worker plays the queued packets (commands, messages, sleep,
//! interactive mode, tests, tag writes) one after the other while the
//! rabbit is idle, and the info animations otherwise. A service in
//! interactive mode has the rabbit to itself: its commands play without
//! queuing, one after the other, and the events go to it only.
//!
//! Queuing never waits: the queue is under a short lock and the worker is
//! woken up. The idle lock, held by the worker while it plays queued
//! packets, serializes its state transitions with those asked by the
//! services (wakeup, end of interactive mode), which come while it does not
//! play. The network check of the transition to idle runs in a task of its
//! own.
//!
//! Voice commands (voice.rs, when nabz-kws is installed): the button held
//! while idle records until it is released (state "recording"), then the
//! command understood goes to the services as an asr_event.
//!
//! Gestures of the accelerometer (hw/accel.rs): each goes to the services
//! that asked for it as a gesture_event; one chosen on the Rabbit page of
//! nabweb-rs (table nabd_gesture, read at start and at each config-update)
//! is also done while idle: the services get the asr_event of the voice
//! command of the same word. How they are recognised (table
//! nabd_gesture_tuning) is read the same way.
//!
//! Microphone check (micro.rs, for the "Micro" page of nabweb-rs): a
//! mic_test packet records a take while idle (state "recording"), measures
//! it and answers the levels; mic_apply and mic_restore keep a setting.
//!
//! Song recognition (signature.rs, for nabz): a song_signature packet
//! records 10 s while idle (state "recording") and answers the signature
//! of the sound in Shazam's format, never the sound.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixListener};
use tokio::sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config::{Setting, Slot};
use crate::hw::accel::Gesture;
use crate::hw::{Hardware, Model, button, ears, leds};
use crate::micro::{self, MicApply, MicTest, Micro};
use crate::ndef::{self, TagData};
use crate::nfc;
use crate::perform;
use crate::resources::{self, Provenance};
use crate::tone::Tone;
use crate::voice::{self, Kws};

pub const ADDRESS: &str = "127.0.0.1:10543";
const SLEEP_EAR_POSITION: u8 = 10;
const INIT_EAR_POSITION: u8 = 0;
/// Wait after an ear moved by hand, in case it keeps moving.
const EAR_MOVEMENT_TIMEOUT: Duration = Duration::from_millis(500);
/// How long a search of the ears waits for the idle lock (the ears going
/// back to their place after a packet), less than the bots wait for the
/// answer (5 s).
const HOME_LOCK_WAIT: Duration = Duration::from_secs(2);
const DEFAULT_RFID_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest wait for the tag of a rfid_write packet (a longer timeout slot
/// is shortened to it): the nose stays red, and the writes queue meanwhile.
const MAX_RFID_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest packet line (the services send a few kilobytes at most).
const MAX_LINE: usize = 1 << 20;
/// Lines waiting to be written to a service, at most.
const OUTGOING_CAPACITY: usize = 256;
/// The `visual` frame of the observers is computed this often (and sent
/// when it changed).
const WATCH_SAMPLE: Duration = Duration::from_millis(50);
/// An unchanged frame is sent again this often: the observers know that
/// nabd is still there.
const WATCH_LIVENESS: Duration = Duration::from_secs(10);
/// Most connections watching at once (`watch` packet): beyond, refused
/// (`TooManyWatchers`). nabweb-rs keeps 4 streams at most.
const MAX_WATCHERS: usize = 8;
/// Most infos one connection may hold: a service that sends ever new
/// `info_id`s cannot fill the memory of nabd (refused: `MalformedPacket`).
const MAX_INFOS_PER_CONNECTION: usize = 64;
/// Most packets waiting in the queue of the idle worker (a few at most in
/// use, more while the rabbit sleeps): a service that sends without end
/// cannot fill the memory of nabd (refused: `QueueFull`).
const MAX_QUEUED: usize = 1000;
const CYAN: leds::Rgb = (0, 255, 255);
const ORANGE: leds::Rgb = (255, 165, 0);
const NETWORK_INTERFACE: &str = "wlan0";
/// The sound of the upside-down gesture (not installed: the gesture does
/// nothing).
const SURPRISE_SOUND: &str = "nabd/surprise.mp3";
/// It waits for the end of what plays, this long at most, then is dropped
/// (a radio may play for hours).
const SURPRISE_WAIT: Duration = Duration::from_secs(30);
const SURPRISE_POLL: Duration = Duration::from_millis(250);
/// At start, the Wi-Fi may not have its address yet (about 20 s on a Pi
/// Zero W after nabd is ready): no address is not an error until then.
const NETWORK_GRACE: Duration = Duration::from_secs(60);
/// During the grace period, the address is checked again this often.
const NETWORK_RETRY: Duration = Duration::from_secs(5);
/// At start, a setting not read yet (PostgreSQL may start after nabd-rs) is
/// read again after this…
const START_RETRY_FIRST: Duration = Duration::from_secs(1);
/// … twice as long each time, this long at most: read at most this long
/// after PostgreSQL is ready (a failed connection to its socket costs
/// next to nothing).
const START_RETRY_MAX: Duration = Duration::from_secs(10);
/// After the action of a gesture, the gestures do nothing for this long:
/// a tap repeated because nothing seems to happen yet (the answer of the
/// service takes a few seconds) is not done twice.
const GESTURE_REFRACTORY: Duration = Duration::from_secs(5);
const DNS_SERVERS: [&str; 6] = [
    "1.1.1.1",
    "208.67.222.222",
    "8.8.8.8",
    "1.0.0.1",
    "208.67.220.220",
    "8.8.4.4",
];

/// Applications of the Nabaztag tags (TAG_APPLICATIONS of pynab), shared
/// with nabz and nabweb-rs (crate nabtags).
pub const TAG_APPLICATION_NONE: u8 = nabtags::NO_APP_ID;
const TAG_APPLICATIONS: [(u8, &str); 18] = nabtags::APPLICATIONS;

pub fn app_name(app: u8) -> String {
    TAG_APPLICATIONS
        .iter()
        .find(|(id, _)| *id == app)
        .map_or_else(|| app.to_string(), |(_, name)| (*name).to_owned())
}

/// Application of a rfid_write packet: a name, or a number.
pub fn app_id(app: &Value) -> Option<u8> {
    match app {
        Value::String(name) => Some(
            TAG_APPLICATIONS
                .iter()
                .find(|(_, known)| known == name)
                .map(|(id, _)| *id)
                .or_else(|| name.trim().parse().ok())
                .unwrap_or(TAG_APPLICATION_NONE),
        ),
        Value::Number(number) => number.as_u64().and_then(|n| u8::try_from(n).ok()),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Asleep,
    Interactive,
    Playing,
    /// Listening to a voice command.
    Recording,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Asleep => "asleep",
            State::Interactive => "interactive",
            State::Playing => "playing",
            State::Recording => "recording",
        }
    }
}

type Packet = Map<String, Value>;
type ConnectionId = u64;

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

fn status(status: &str) -> Packet {
    Map::from_iter([("status".to_owned(), json!(status))])
}

fn error(class: &str, message: &str) -> Packet {
    Map::from_iter([
        ("status".to_owned(), json!("error")),
        ("class".to_owned(), json!(class)),
        ("message".to_owned(), json!(message)),
    ])
}

fn malformed(message: &str) -> Packet {
    error("MalformedPacket", message)
}

/// The rabbit cannot do it now: a StateError with its state, and why if
/// the state does not say it.
fn busy(state: State, reason: Option<&str>) -> Packet {
    let message = format!("Nabaztag is busy ({})", reason.unwrap_or(state.name()));
    let mut answer = error("StateError", &message);
    answer.insert("state".to_owned(), json!(state.name()));
    answer
}

/// A failure of the microphone check, with its causes.
fn mic_error(failure: &anyhow::Error) -> Packet {
    error("MicrophoneError", &format!("{failure:#}"))
}

/// Does an event type match the events a service asked for ("asr/*"…)?
pub fn event_matches(event_type: &str, events: &[String]) -> bool {
    events.iter().any(|event| event == event_type)
        || event_type.split_once('/').is_some_and(|(family, _)| {
            events
                .iter()
                .any(|event| event.strip_suffix("/*") == Some(family))
        })
}

/// Is an expiration date (ISO 8601) past? Unreadable dates are not.
pub fn is_past(date: &str) -> bool {
    if let Ok(timestamp) = date.parse::<jiff::Timestamp>() {
        return timestamp < jiff::Timestamp::now();
    }
    let local = jiff::Zoned::now().datetime();
    if let Ok(datetime) = date.parse::<jiff::civil::DateTime>() {
        return datetime < local;
    }
    date.parse::<jiff::civil::Date>()
        .is_ok_and(|day| day.to_datetime(jiff::civil::Time::midnight()) < local)
}

impl Shared {
    fn interactive_connection(&self) -> Option<ConnectionId> {
        self.interactive
            .as_ref()
            .map(|interactive| interactive.connection)
    }
}

/// Events asked by a "mode interactive" packet (ears and button by default).
fn interactive_events(packet: &Packet) -> Vec<String> {
    string_list(packet.get("events"))
        .unwrap_or_else(|| vec!["ears".to_owned(), "button".to_owned()])
}

/// The `request_id` of the greetings of Welcome home (nabz,
/// src/presence/greeting.rs): their packets are never logged, even at debug
/// level, as a greeting dates the return of someone.
const PRIVATE_REQUEST: &str = "nabpresenced";

/// Whether a packet may be written to the log.
fn loggable(packet: &Packet) -> bool {
    packet.get("request_id").and_then(Value::as_str) != Some(PRIVATE_REQUEST)
}

fn is_sleep(packet: &Packet) -> bool {
    packet.get("type").and_then(Value::as_str) == Some("sleep")
}

fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    value.map(|value| {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    })
}

struct Connection {
    /// Lines to write (bounded: a service that does not read is dropped).
    sender: mpsc::Sender<String>,
    /// Events asked for in idle mode.
    events: Vec<String>,
    /// Closes the connection (its outgoing lines are not read).
    closing: CancellationToken,
    /// It watches the rabbit (`watch` packet): not a service of the
    /// `connections` count of `gestalt`.
    watching: bool,
    /// Who is at the other end, known by the socket it came by: what its
    /// sounds may be.
    provenance: Provenance,
}

impl Connection {
    fn new(sender: mpsc::Sender<String>, provenance: Provenance) -> Connection {
        Connection {
            sender,
            events: Vec::new(),
            closing: CancellationToken::new(),
            watching: false,
            provenance,
        }
    }

    /// Sends a line to the service; closes the connection if it does not
    /// read them.
    fn send(&self, line: String) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.sender.try_send(line)
            && !self.closing.is_cancelled()
        {
            tracing::warn!("service not reading its packets, connection closed");
            self.closing.cancel();
        }
    }
}

/// A packet waiting for the idle worker.
struct Queued {
    packet: Packet,
    connection: ConnectionId,
    /// The parsed request of a rfid_write packet.
    write: Option<RfidWrite>,
}

impl Queued {
    fn new(packet: Packet, connection: ConnectionId) -> Queued {
        Queued {
            packet,
            connection,
            write: None,
        }
    }
}

/// A tag write asked by a rfid_write packet.
#[derive(Debug, PartialEq)]
struct RfidWrite {
    kind: u8,
    /// The UID as the service gave it (in the answer).
    uid_text: String,
    /// The UID as shown to the services (reversed for ST25TB).
    uid: Vec<u8>,
    picture: u8,
    app: u8,
    data: Option<Vec<u8>>,
    timeout: Duration,
}

impl RfidWrite {
    /// Parses the packet; Err is the answer to a bad one.
    fn parse(packet: &Packet) -> Result<RfidWrite, Packet> {
        let kind = packet
            .get("tech")
            .and_then(Value::as_str)
            .and_then(nfc::technology_kind);
        let complete = ["uid", "picture", "app"]
            .iter()
            .all(|slot| packet.contains_key(*slot));
        let (Some(kind), true) = (kind, complete) else {
            return Err(malformed("rfid_write packet with missing or invalid slots"));
        };
        let data = match packet.get("data") {
            None | Some(Value::Null) => None,
            Some(Value::String(data)) if data.len() <= ndef::DATA_LENGTH => {
                Some(data.as_bytes().to_vec())
            }
            Some(_) => {
                return Err(malformed(
                    "Invalid data slot, expected a string of 32 bytes at most",
                ));
            }
        };
        let uid_text = packet
            .get("uid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let uid = hex_bytes(&uid_text.replace(':', ""))
            .filter(|uid| nfc::valid_uid_length(kind, uid.len()));
        let picture = packet
            .get("picture")
            .and_then(Value::as_u64)
            .and_then(|p| u8::try_from(p).ok());
        let app = packet.get("app").and_then(app_id);
        let (Some(uid), Some(picture), Some(app)) = (uid, picture, app) else {
            return Err(error(
                "ValueError",
                "Unknown exception while writing NFC tag",
            ));
        };
        let timeout = packet
            .get("timeout")
            .and_then(Value::as_f64)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .map_or(DEFAULT_RFID_TIMEOUT, |timeout| {
                timeout.min(MAX_RFID_TIMEOUT)
            });
        Ok(RfidWrite {
            kind,
            uid_text,
            uid,
            picture,
            app,
            data,
            timeout,
        })
    }
}

/// The message of a `sim` packet with a gesture that is not one.
const GESTURE_EXPECTED: &str = "Invalid gesture slot, expected tilt_left, tilt_right, tilt_forward, tilt_back, tap or double_tap";

/// What a `sim` packet does: a hand on the simulated rabbit.
#[derive(Debug, PartialEq)]
enum Hand {
    /// The button pressed ("down", true) or released ("up").
    Button(bool),
    /// The button pressed, then released.
    Click,
    /// An ear moved by hand to a position.
    Ear(usize, u8),
    /// A tag put on the nose, in place of the one there: its type, its
    /// UID as shown to the services.
    Tag { kind: u8, uid: Vec<u8> },
    /// The tag taken off the nose.
    NoTag,
    /// A gesture of the accelerometer.
    Gesture(Gesture),
}

impl Hand {
    /// Err: the message of the MalformedPacket answer.
    fn parse(packet: &Packet) -> Result<Hand, &'static str> {
        let slots = (
            packet.get("button"),
            packet.get("ear"),
            packet.get("tag"),
            packet.get("gesture"),
        );
        match slots {
            (Some(button), None, None, None) => match button.as_str() {
                Some("down") => Ok(Hand::Button(true)),
                Some("up") => Ok(Hand::Button(false)),
                Some("click") => Ok(Hand::Click),
                _ => Err("Invalid button slot, expected down, up or click"),
            },
            (None, Some(ear), None, None) => {
                let ear = match ear.as_str() {
                    Some("left") => ears::LEFT,
                    Some("right") => ears::RIGHT,
                    _ => return Err("Invalid ear slot, expected left or right"),
                };
                let position = packet
                    .get("position")
                    .and_then(Value::as_u64)
                    .and_then(|position| u8::try_from(position).ok())
                    .filter(|position| *position <= ears::MAX_POSITION)
                    .ok_or("Invalid position slot, expected an int from 0 to 16")?;
                Ok(Hand::Ear(ear, position))
            }
            (None, None, Some(Value::Null), None) => Ok(Hand::NoTag),
            (None, None, Some(Value::Object(tag)), None) => Hand::tag(tag),
            (None, None, Some(_), None) => Err("Invalid tag slot, expected an object or null"),
            (None, None, None, Some(gesture)) => gesture
                .as_str()
                .and_then(Gesture::parse)
                .map(Hand::Gesture)
                .ok_or(GESTURE_EXPECTED),
            _ => Err(
                "sim packet with exactly one of the button, ear, tag and gesture slots expected",
            ),
        }
    }

    /// The tag of a `sim` packet, named as in rfid_write: its tech and
    /// UID.
    fn tag(tag: &Packet) -> Result<Hand, &'static str> {
        let kind = tag
            .get("tech")
            .and_then(Value::as_str)
            .and_then(nfc::technology_kind)
            .filter(|kind| matches!(*kind, nfc::TYPE_ST25TB | nfc::TYPE_T2T))
            .ok_or("Invalid tech slot, expected st25tb or iso14443a_t2t")?;
        let uid = tag
            .get("uid")
            .and_then(Value::as_str)
            .and_then(|uid| hex_bytes(&uid.replace(':', "")))
            .filter(|uid| nfc::valid_uid_length(kind, uid.len()))
            .ok_or("Invalid uid slot, expected 8 bytes for st25tb, 4, 7 or 10 for iso14443a_t2t")?;
        Ok(Hand::Tag { kind, uid })
    }
}

/// The frames of the observers (`watch` packet): computed by one task for
/// all of them, which runs only while some connection watches.
struct Visual {
    /// The last `visual` line, ready to send; each watching connection has
    /// a receiver.
    frames: watch::Sender<Arc<str>>,
    /// A connection started to watch: a frame at once.
    joined: Notify,
    /// The task is started (on the first watch).
    started: AtomicBool,
}

/// What a `visual` frame shows; the same again is not sent.
type Frame = (
    State,
    [leds::Display; leds::COUNT],
    [Option<ears::Motion>; 2],
);

/// The task of the frames: every [`WATCH_SAMPLE`] while a connection
/// watches, the frame when it changed, or every [`WATCH_LIVENESS`]; at
/// once when a connection starts watching. Asleep, without a timer, while
/// no connection watches. Once the daemon is gone, it ends when it next
/// wakes (a tick, or a connection that joins), and marks itself stopped
/// (`started`) so that a later watch starts another.
async fn produce_visual(nabd: Weak<Nabd>, visual: Arc<Visual>) {
    let mut tick = tokio::time::interval(WATCH_SAMPLE);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: Option<(Frame, tokio::time::Instant)> = None;
    loop {
        let joined = tokio::select! {
            _ = tick.tick(), if visual.frames.receiver_count() > 0 => false,
            () = visual.joined.notified() => true,
        };
        let Some(nabd) = nabd.upgrade() else {
            visual.started.store(false, Ordering::SeqCst);
            return;
        };
        if visual.frames.receiver_count() == 0 {
            last = None;
            continue;
        }
        let frame = nabd.visual_frame();
        let now = tokio::time::Instant::now();
        let fresh =
            last.is_some_and(|(sent, at)| sent == frame && now.duration_since(at) < WATCH_LIVENESS);
        if joined || !fresh {
            last = Some((frame, now));
            visual
                .frames
                .send_replace(Arc::from(format!("{}\r\n", nabd.visual_packet(frame))));
        }
    }
}

/// The command or message being played.
struct Playing {
    id: u64,
    request_id: Option<Value>,
    cancelable: bool,
    cancel: CancellationToken,
}

/// Whether a click on the head would stop what the rabbit plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClickStops {
    Yes,
    NothingPlaying,
    /// Not cancelable, or the button goes to an interactive service.
    No,
}

/// The service in interactive mode.
struct Interactive {
    connection: ConnectionId,
    /// Events it asked for.
    events: Vec<String>,
    /// Its commands and messages, played one after the other by a task.
    commands: mpsc::UnboundedSender<Packet>,
    /// Cancels its commands when the mode ends.
    cancel: CancellationToken,
}

/// An info animation set by a service.
#[derive(Clone)]
struct Info {
    id: String,
    /// The connection that set it last.
    owner: ConnectionId,
    animation: Value,
}

struct Shared {
    state: State,
    connections: BTreeMap<ConnectionId, Connection>,
    interactive: Option<Interactive>,
    queue: VecDeque<Queued>,
    /// Info animations by id, in arrival order, with the connection that
    /// set each one: removed when that connection closes (a service that
    /// stops takes its infos with it; one that reconnects sends them
    /// again).
    info: Vec<Info>,
    /// Ear positions in idle mode.
    ears: [Option<u8>; 2],
    playing: Option<Playing>,
    running: bool,
    ears_moved: Option<JoinHandle<()>>,
    /// A voice command is being listened to: cancelled when the button is
    /// released (even before the recording starts).
    listening: Option<CancellationToken>,
    /// The action chosen for each gesture that does something, by name
    /// (`nabclient::gestures`); none until the table is read.
    gesture_actions: BTreeMap<&'static str, &'static str>,
    /// When a gesture last did its action ([`GESTURE_REFRACTORY`]).
    gesture_acted: Option<std::time::Instant>,
}

impl Shared {
    /// Idle, the button not held for a voice command, no interactive
    /// service: the rabbit may start something.
    fn at_rest(&self) -> bool {
        self.state == State::Idle && self.listening.is_none() && self.interactive.is_none()
    }

    /// The action to do for a gesture now: the one chosen for it, at rest
    /// only (asleep, playing, recording, interactive, or the button held
    /// for a voice command: none), and not within [`GESTURE_REFRACTORY`] of
    /// the last one. Marked done.
    fn gesture_action(&mut self, gesture: &str) -> Option<&'static str> {
        let recent = self
            .gesture_acted
            .is_some_and(|acted| acted.elapsed() < GESTURE_REFRACTORY);
        if !self.at_rest() || recent {
            return None;
        }
        let action = self.gesture_actions.get(gesture).copied()?;
        self.gesture_acted = Some(std::time::Instant::now());
        Some(action)
    }
}

pub struct Nabd {
    hw: Hardware,
    nfc: Option<nfc::Reader>,
    model: Model,
    shared: Mutex<Shared>,
    /// Held by the idle worker while it plays a queued packet, and by the
    /// state transitions asked by the services (in an Arc: the search of
    /// the ears holds it in a task of its own, [`Nabd::home_ears`]).
    idle_lock: Arc<AsyncMutex<()>>,
    /// Wakes the idle worker up (a permit is kept if it is busy).
    wake: Notify,
    started: std::time::Instant,
    next_id: AtomicU64,
    /// Interface checked on the transitions to idle (None: no check).
    network_interface: Option<&'static str>,
    /// A network check is running.
    network_checking: AtomicBool,
    /// The sound of the gesture upside down is waiting or playing.
    surprising: AtomicBool,
    /// The ears are finding their position again ([`Nabd::home_ears`]).
    homing: AtomicBool,
    /// Voice commands (None: nabz-kws or its model not installed).
    kws: Option<Arc<Kws>>,
    /// Microphone check.
    micro: Micro,
    /// The frames of the observers.
    visual: Arc<Visual>,
    /// How many times each setting was read at its `config-update` (by
    /// [`Slot`], in the order of [`Slot::ALL`]): a read at start that comes
    /// later gives way ([`Nabd::read_at_start`]).
    settings_read: Mutex<[u64; Slot::ALL.len()]>,
}

impl Nabd {
    pub fn new(
        hw: Hardware,
        nfc: Option<nfc::Reader>,
        model: Model,
        kws: Option<Kws>,
        micro: Micro,
    ) -> Arc<Nabd> {
        // A simulated rabbit has no wlan0 (Docker: eth0, qemu: usb0).
        let network_interface = (!model.simulated).then_some(NETWORK_INTERFACE);
        Nabd::build(hw, nfc, model, network_interface, kws, micro)
    }

    fn build(
        hw: Hardware,
        nfc: Option<nfc::Reader>,
        model: Model,
        network_interface: Option<&'static str>,
        kws: Option<Kws>,
        micro: Micro,
    ) -> Arc<Nabd> {
        Arc::new(Nabd {
            hw,
            nfc,
            model,
            shared: Mutex::new(Shared {
                state: State::Idle,
                connections: BTreeMap::new(),
                interactive: None,
                queue: VecDeque::new(),
                info: Vec::new(),
                ears: [Some(INIT_EAR_POSITION); 2],
                playing: None,
                running: true,
                ears_moved: None,
                listening: None,
                gesture_actions: BTreeMap::new(),
                gesture_acted: None,
            }),
            idle_lock: Arc::new(AsyncMutex::new(())),
            wake: Notify::new(),
            started: std::time::Instant::now(),
            next_id: AtomicU64::new(1),
            network_interface,
            network_checking: AtomicBool::new(false),
            surprising: AtomicBool::new(false),
            homing: AtomicBool::new(false),
            kws: kws.map(Arc::new),
            micro,
            visual: Arc::new(Visual {
                frames: watch::Sender::new(Arc::from("")),
                joined: Notify::new(),
                started: AtomicBool::new(false),
            }),
            settings_read: Mutex::new([0; Slot::ALL.len()]),
        })
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn state(&self) -> State {
        self.shared().state
    }

    // ---- Writing to the services.

    fn write(&self, connection: ConnectionId, packet: &Value) {
        if let Some(target) = self.shared().connections.get(&connection) {
            target.send(format!("{packet}\r\n"));
        }
    }

    /// Response to a packet: the template, its request_id, type "response".
    fn respond(&self, original: Option<&Packet>, mut response: Packet, connection: ConnectionId) {
        if let Some(request_id) = original.and_then(|packet| packet.get("request_id")) {
            response.insert("request_id".to_owned(), request_id.clone());
        }
        response.insert("type".to_owned(), json!("response"));
        self.write(connection, &Value::Object(response));
    }

    /// An event to the services that asked for it (only to the interactive
    /// one in interactive mode).
    fn broadcast(&self, event_type: &str, event: &Value) {
        let shared = self.shared();
        let line = format!("{event}\r\n");
        match &shared.interactive {
            None => {
                for connection in shared
                    .connections
                    .values()
                    .filter(|c| event_matches(event_type, &c.events))
                {
                    connection.send(line.clone());
                }
            }
            Some(interactive) => {
                if event_matches(event_type, &interactive.events)
                    && let Some(connection) = shared.connections.get(&interactive.connection)
                {
                    connection.send(line);
                }
            }
        }
    }

    fn broadcast_state(&self) {
        let shared = self.shared();
        let line = format!(
            "{}\r\n",
            json!({"type": "state", "state": shared.state.name()})
        );
        for connection in shared.connections.values() {
            connection.send(line.clone());
        }
    }

    // ---- States.

    async fn do_transition_to_idle(self: &Arc<Self>) {
        let [left, right] = self.shared().ears;
        self.hw
            .move_ears_with_leds(
                CYAN,
                left.unwrap_or(INIT_EAR_POSITION),
                right.unwrap_or(INIT_EAR_POSITION),
            )
            .await;
        self.hw.leds.pulse(leds::BOTTOM, self.hw.heartbeat());
        self.check_network();
    }

    /// Uses a setting read. The colour of the heartbeat, idle: the bottom
    /// LED pulses with it at once, and the network is checked again, whose
    /// problem shows over it.
    fn apply(self: &Arc<Self>, setting: Setting) {
        match setting {
            Setting::Locale(locale) => {
                if let Ok(mut current) = self.hw.locale.write() {
                    *current = locale;
                }
            }
            Setting::Heartbeat(colour) => {
                if let Ok(mut current) = self.hw.heartbeat.write() {
                    *current = colour;
                }
                if self.state() == State::Idle {
                    self.hw.leds.pulse(leds::BOTTOM, colour);
                    self.check_network();
                }
            }
            Setting::Gestures(rows) => self.set_gestures(&rows),
            Setting::Climate(correction) => self.hw.climate.set_correction(correction),
            Setting::GestureTuning(tuning) => self.hw.accel.tune(tuning),
        }
    }

    fn settings_read(&self) -> MutexGuard<'_, [u64; Slot::ALL.len()]> {
        self.settings_read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Uses the setting of `slot` read at its `config-update`.
    fn updated(self: &Arc<Self>, slot: Slot, setting: Setting) {
        let mut read = self.settings_read();
        self.apply(setting);
        read[slot as usize] += 1;
    }

    /// Reads the setting of `slot` again (its `config-update`). Unread (no
    /// database yet, a database not migrated), what is known stays.
    async fn read_setting(self: &Arc<Self>, slot: Slot) {
        match crate::config::read(slot).await {
            Ok(setting) => self.updated(slot, setting),
            Err(error) => tracing::warn!(
                slot = slot.name(),
                error = format!("{error:#}"),
                "setting not read"
            ),
        }
    }

    /// Reads the setting of `slot` at start, until it is read: PostgreSQL
    /// may start after nabd-rs, or be slow to. Again after
    /// [`START_RETRY_FIRST`], twice as long each time up to
    /// [`START_RETRY_MAX`]; the default meanwhile. Given up once a
    /// `config-update` of the slot read it: what it read is newer.
    pub async fn read_at_start(self: &Arc<Self>, slot: Slot) {
        self.read_until_read(slot, || crate::config::read(slot), tokio::time::sleep)
            .await;
    }

    /// [`Nabd::read_at_start`], the read and the pause given (the tests).
    async fn read_until_read<R, P>(
        self: &Arc<Self>,
        slot: Slot,
        mut read: impl FnMut() -> R,
        mut pause: impl FnMut(Duration) -> P,
    ) where
        R: Future<Output = Result<Setting>>,
        P: Future<Output = ()>,
    {
        let started = self.settings_read()[slot as usize];
        let mut wait = START_RETRY_FIRST;
        let mut told = false;
        let mut tries = 0u32;
        loop {
            let result = read().await;
            tries += 1;
            let error = {
                // Applied under the lock: a config-update cannot come between.
                let updated = self.settings_read();
                if updated[slot as usize] != started {
                    return;
                }
                match result {
                    Ok(setting) => {
                        self.apply(setting);
                        // Said when it was waited for (PostgreSQL later
                        // than nabd-rs): the journal shows when it came.
                        if tries > 1 {
                            tracing::info!(slot = slot.name(), tries, "setting read");
                        }
                        return;
                    }
                    Err(error) => format!("{error:#}"),
                }
            };
            // Told once it waits the longest; quietly before.
            if wait < START_RETRY_MAX || told {
                tracing::debug!(slot = slot.name(), error, "setting not read yet");
            } else {
                tracing::warn!(slot = slot.name(), error, "setting not read yet");
                told = true;
            }
            pause(wait).await;
            if self.settings_read()[slot as usize] != started {
                return;
            }
            wait = (wait * 2).min(START_RETRY_MAX);
        }
    }

    /// Checks the network in the background (up to 18 s without Internet);
    /// a problem makes the bottom LED pulse red or orange if still idle.
    /// In the first minute after start, a missing address is awaited
    /// (`NETWORK_GRACE`) before it counts as a problem.
    fn check_network(self: &Arc<Self>) {
        let Some(interface) = self.network_interface else {
            return;
        };
        if self.network_checking.swap(true, Ordering::SeqCst) {
            return;
        }
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            let started = nabd.started;
            let addressed = address_within(
                NETWORK_GRACE.saturating_sub(started.elapsed()),
                NETWORK_RETRY,
                || has_address(interface),
            )
            .await;
            let problem = if !addressed {
                tracing::error!("no network connection");
                Some(perform::RED)
            } else if !internet_connection().await {
                tracing::warn!("no Internet access");
                Some(ORANGE)
            } else {
                None
            };
            nabd.network_checking.store(false, Ordering::SeqCst);
            if let Some(colour) = problem
                && nabd.state() == State::Idle
            {
                nabd.hw.leds.pulse(leds::BOTTOM, colour);
            }
        });
    }

    async fn sleep_setup(&self) {
        self.hw.leds.off();
        self.hw
            .ears
            .move_both(SLEEP_EAR_POSITION, SLEEP_EAR_POSITION)
            .await;
    }

    /// New state, from the idle worker (idle lock held).
    async fn set_state(self: &Arc<Self>, state: State) {
        if self.state() == state {
            return;
        }
        match state {
            State::Idle => self.do_transition_to_idle().await,
            State::Asleep => self.sleep_setup().await,
            _ => {}
        }
        self.shared().state = state;
        self.broadcast_state();
    }

    /// New state, from a service or the hardware.
    async fn transition_to(self: &Arc<Self>, state: State) {
        let _idle = self.idle_lock.lock().await;
        if self.state() == state {
            return;
        }
        self.shared().state = state;
        if state == State::Idle {
            self.do_transition_to_idle().await;
            self.wake.notify_one();
        }
        self.broadcast_state();
    }

    /// Ends the interactive mode: its current and queued commands are
    /// canceled.
    async fn exit_interactive(self: &Arc<Self>) {
        if let Some(interactive) = self.shared().interactive.take() {
            interactive.cancel.cancel();
        }
        self.transition_to(State::Idle).await;
    }

    /// Enters interactive mode for a connection, if it is still open
    /// (checked under the lock of the disconnection).
    fn enter_interactive(self: &Arc<Self>, packet: &Packet, connection: ConnectionId) -> bool {
        let (commands, mut queued) = mpsc::unbounded_channel::<Packet>();
        let cancel = CancellationToken::new();
        {
            let mut shared = self.shared();
            if !shared.connections.contains_key(&connection) {
                return false;
            }
            shared.interactive = Some(Interactive {
                connection,
                events: interactive_events(packet),
                commands,
                cancel: cancel.clone(),
            });
        }
        // Ends when the mode ends (sender dropped), after answering the
        // queued commands ("canceled").
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(packet) = queued.recv().await {
                nabd.perform(&packet, connection, cancel.child_token())
                    .await;
            }
        });
        true
    }

    /// Queues a packet for the idle worker (never waits); refused
    /// (`QueueFull`) when [`MAX_QUEUED`] packets already wait.
    fn enqueue(&self, item: Queued) {
        let refused = {
            let mut shared = self.shared();
            if shared.queue.len() >= MAX_QUEUED {
                Some(item)
            } else {
                shared.queue.push_back(item);
                None
            }
        };
        match refused {
            Some(Queued {
                packet, connection, ..
            }) => self.respond(
                Some(&packet),
                error(
                    "QueueFull",
                    &format!("Too many packets waiting ({MAX_QUEUED} at most)"),
                ),
                connection,
            ),
            None => self.wake.notify_one(),
        }
    }

    // ---- The idle worker.

    pub async fn idle_worker(self: Arc<Self>) {
        {
            let _idle = self.idle_lock.lock().await;
            self.do_transition_to_idle().await;
        }
        loop {
            let idle = self.idle_lock.lock().await;
            let (running, state, item, info) = {
                let mut shared = self.shared();
                let item = if shared.state == State::Idle {
                    shared.queue.pop_front()
                } else {
                    None
                };
                (shared.running, shared.state, item, shared.info.clone())
            };
            if !running {
                return;
            }
            if let Some(item) = item {
                self.process_idle_item(item).await;
                continue;
            }
            drop(idle);
            if state == State::Idle && !info.is_empty() {
                for Info { animation, .. } in &info {
                    if perform::play_info(&self.hw, animation, &self.wake).await {
                        break;
                    }
                }
            } else {
                self.wake.notified().await;
            }
        }
    }

    /// Plays queued packets until the queue is empty or the state changes.
    async fn process_idle_item(self: &Arc<Self>, mut item: Queued) {
        loop {
            let Queued {
                packet,
                connection,
                write,
            } = &item;
            let expired = packet
                .get("expiration")
                .and_then(Value::as_str)
                .is_some_and(is_past);
            // The answer would be lost; a sleep still applies.
            let orphan = !is_sleep(packet) && !self.shared().connections.contains_key(connection);
            if orphan {
                tracing::debug!(connection, "packet of a closed connection skipped");
            } else if expired {
                self.respond(Some(packet), status("expired"), *connection);
            } else {
                match packet
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                {
                    "command" | "message" => {
                        self.set_state(State::Playing).await;
                        self.perform(packet, *connection, CancellationToken::new())
                            .await;
                    }
                    "sleep" => {
                        let others = self
                            .shared()
                            .queue
                            .iter()
                            .any(|queued| !is_sleep(&queued.packet));
                        if others {
                            // Sleep after the rest.
                            self.shared().queue.push_back(item);
                        } else {
                            let sleeps: Vec<Queued> = self.shared().queue.drain(..).collect();
                            for queued in std::iter::once(&item).chain(&sleeps) {
                                self.respond(Some(&queued.packet), status("ok"), queued.connection);
                            }
                            self.set_state(State::Asleep).await;
                            return;
                        }
                    }
                    "mode" => {
                        if self.enter_interactive(packet, *connection) {
                            self.respond(Some(packet), status("ok"), *connection);
                            self.set_state(State::Interactive).await;
                            return;
                        }
                    }
                    "test" => {
                        self.set_state(State::Playing).await;
                        self.do_test(packet, *connection).await;
                    }
                    "rfid_write" => match write {
                        Some(write) => self.do_rfid_write(packet, write, *connection).await,
                        None => tracing::error!("rfid_write queued without its request"),
                    },
                    other => tracing::error!(other, "unexpected packet in the queue"),
                }
            }
            let next = self.shared().queue.pop_front();
            match next {
                Some(next) => item = next,
                None => {
                    self.set_state(State::Idle).await;
                    return;
                }
            }
        }
    }

    /// Plays a command or a message, then answers "ok", "canceled", or an
    /// error SoundError if one of its sounds was not played (not found, not
    /// decodable…, with the exit code of curl, `"curl"`, for a stream it
    /// could not open); the last two say where it stopped, once a sound
    /// started (`"position"`).
    async fn perform(&self, packet: &Packet, connection: ConnectionId, cancel: CancellationToken) {
        if cancel.is_cancelled() {
            self.respond(Some(packet), status("canceled"), connection);
            return;
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.shared().playing = Some(Playing {
            id,
            request_id: packet.get("request_id").cloned(),
            cancelable: packet
                .get("cancelable")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            cancel: cancel.clone(),
        });
        // A connection gone meanwhile: the fewest rights.
        let provenance = self
            .shared()
            .connections
            .get(&connection)
            .map_or(Provenance::Appli { sounds: None }, |connection| {
                connection.provenance.clone()
            });
        let performed = if packet.get("type") == Some(&json!("command")) {
            let sequence = packet
                .get("sequence")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            perform::play_sequence(&self.hw, sequence, &provenance, &cancel).await
        } else {
            let signature = packet
                .get("signature")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let body = packet
                .get("body")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            perform::play_message(&self.hw, &signature, body, &provenance, &cancel).await
        };
        // Another command may have replaced this one (end of the
        // interactive mode): only ours is cleared.
        self.shared().playing.take_if(|playing| playing.id == id);
        let mut response = if cancel.is_cancelled() {
            status("canceled")
        } else if performed.played {
            status("ok")
        } else {
            let mut failed = error("SoundError", "a sound could not be played");
            // A stream curl could not open: why, for the interface.
            if let Some(code) = performed.curl {
                failed.insert(nabclient::curl::FIELD.to_owned(), json!(code));
            }
            failed
        };
        if response.get("status") != Some(&json!("ok"))
            && let Some(position) = performed.position
        {
            response.insert("position".to_owned(), position.to_json());
        }
        self.respond(Some(packet), response, connection);
    }

    /// Cancels the current command (with the abort sound for the button).
    fn cancel_playing(&self, feedback: bool) {
        if let Some(playing) = &self.shared().playing {
            playing.cancel.cancel();
        }
        if feedback {
            let hw = self.hw.clone();
            tokio::spawn(async move { hw.play_resources(&["nabd/abort.wav"], None).await });
        }
    }

    async fn do_test(&self, packet: &Packet, connection: ConnectionId) {
        let name = packet
            .get("test")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let passed = perform::test(&self.hw, name).await;
        self.respond(
            Some(packet),
            status(if passed { "ok" } else { "failure" }),
            connection,
        );
    }

    async fn do_rfid_write(&self, packet: &Packet, write: &RfidWrite, connection: ConnectionId) {
        let Some(reader) = &self.nfc else {
            self.respond(
                Some(packet),
                error("NFCException", "Unknown exception while writing NFC tag"),
                connection,
            );
            return;
        };
        let uid_text = &write.uid_text;
        self.hw.leds.set(leds::NOSE, perform::RED);
        let (done, written) = oneshot::channel();
        reader.write(nfc::WriteRequest {
            kind: write.kind,
            // The identifier as the reader gives it.
            id: nfc::uid(write.kind, &write.uid),
            data: TagData::encode(write.picture, write.app, write.data.as_deref()),
            done,
        });
        let response = match tokio::time::timeout(write.timeout, written).await {
            Ok(Ok(true)) => Map::from_iter([
                ("status".to_owned(), json!("ok")),
                ("uid".to_owned(), json!(uid_text)),
            ]),
            Ok(_) => error(
                "NFCWriteError",
                &format!("NFC write failed for tag (uid={uid_text})"),
            ),
            Err(_) => Map::from_iter([
                ("status".to_owned(), json!("timeout")),
                (
                    "message".to_owned(),
                    json!("NFC write timed out (NFC tag not found?)"),
                ),
            ]),
        };
        self.respond(Some(packet), response, connection);
        self.hw.leds.off();
    }

    // ---- Packets.

    async fn process_packet(self: &Arc<Self>, packet: Packet, connection: ConnectionId) {
        if loggable(&packet) {
            tracing::debug!(?packet, "packet from service");
        }
        let kind = packet.get("type").cloned().unwrap_or_default();
        // "watch" never comes here: see serve, which keeps the frames.
        match kind.as_str().unwrap_or_default() {
            "info" => self.process_info(packet, connection),
            "ears" => self.process_ears(packet, connection).await,
            "command" => self.process_perform("sequence", packet, connection).await,
            "message" => self.process_perform("body", packet, connection).await,
            "cancel" => self.process_cancel(&packet, connection),
            "stop" => self.process_stop(&packet, connection),
            "wakeup" => {
                self.respond(Some(&packet), status("ok"), connection);
                if self.state() == State::Asleep {
                    self.transition_to(State::Idle).await;
                }
            }
            "sleep" => {
                if self.state() == State::Asleep {
                    self.respond(Some(&packet), status("ok"), connection);
                } else {
                    self.enqueue(Queued::new(packet, connection));
                }
            }
            "mode" => self.process_mode(packet, connection).await,
            "gestalt" => self.process_gestalt(&packet, connection).await,
            "sim" => self.process_sim(&packet, connection).await,
            "config-update" => self.process_config_update(&packet, connection).await,
            "test" => {
                if !packet.contains_key("test") {
                    self.respond(
                        Some(&packet),
                        malformed("Test packet with missing test slot"),
                        connection,
                    );
                } else if self.state() == State::Asleep {
                    // In a task: the connection keeps being read.
                    let nabd = Arc::clone(self);
                    tokio::spawn(async move { nabd.do_test(&packet, connection).await });
                } else {
                    self.enqueue(Queued::new(packet, connection));
                }
            }
            "rfid_write" => match RfidWrite::parse(&packet) {
                Err(answer) => self.respond(Some(&packet), answer, connection),
                Ok(write) if self.state() == State::Asleep => {
                    // In a task: the connection keeps being read.
                    let nabd = Arc::clone(self);
                    tokio::spawn(async move {
                        nabd.do_rfid_write(&packet, &write, connection).await;
                    });
                }
                Ok(write) => self.enqueue(Queued {
                    packet,
                    connection,
                    write: Some(write),
                }),
            },
            "mic_test" => match MicTest::parse(&packet) {
                Err(message) => self.respond(Some(&packet), malformed(&message), connection),
                Ok(test) => {
                    // In a task: the connection keeps being read.
                    let nabd = Arc::clone(self);
                    tokio::spawn(async move { nabd.do_mic_test(&packet, &test, connection).await });
                }
            },
            "song_signature" => {
                // In a task: the connection keeps being read.
                let nabd = Arc::clone(self);
                tokio::spawn(async move { nabd.do_song_signature(&packet, connection).await });
            }
            "mic_apply" => match MicApply::parse(&packet) {
                Err(message) => self.respond(Some(&packet), malformed(&message), connection),
                Ok(_) if self.microphone_in_use() => {
                    self.respond(Some(&packet), busy(self.state(), None), connection);
                }
                Ok(apply) => {
                    let micro = self.micro.clone();
                    self.answer_off_runtime(packet, connection, move || {
                        micro.apply(&apply)?;
                        let mut answer = status("ok");
                        let fixed = micro.channel().fixed();
                        answer.insert("channel_fixed".to_owned(), json!(fixed));
                        Ok(answer)
                    });
                }
            },
            "tone" => self.tone(packet, connection),
            nabclient::gestures::EARS_HOME_PACKET => {
                let answer = self.home_ears().await;
                self.respond(Some(&packet), answer, connection);
            }
            "mic_restore" => {
                if self.microphone_in_use() {
                    self.respond(Some(&packet), busy(self.state(), None), connection);
                } else {
                    let micro = self.micro.clone();
                    self.answer_off_runtime(packet, connection, move || {
                        let mut answer = status("ok");
                        answer.insert("restored".to_owned(), json!(micro.restore()?));
                        Ok(answer)
                    });
                }
            }
            "shutdown" => {
                self.respond(Some(&packet), status("ok"), connection);
                let reboot = packet.get("mode") == Some(&json!("reboot"));
                let nabd = Arc::clone(self);
                tokio::spawn(async move { nabd.shutdown(reboot).await });
            }
            _ => {
                let shown = kind
                    .as_str()
                    .map_or_else(|| kind.to_string(), str::to_owned);
                self.respond(
                    Some(&packet),
                    malformed(&format!("Packet of unknown type ({shown})")),
                    connection,
                );
            }
        }
    }

    fn process_info(&self, packet: Packet, connection: ConnectionId) {
        let checked = (|| {
            let id = match packet.get("info_id") {
                None => return Err("Missing required info_id slot"),
                Some(Value::String(id)) => id.clone(),
                Some(_) => return Err("Invalid info_id slot, expected a string"),
            };
            let Some(animation) = packet.get("animation") else {
                return Ok((id, None));
            };
            let Some(fields) = animation.as_object() else {
                return Err("Invalid animation slot, expected a dict");
            };
            match fields.get("tempo") {
                None => return Err("Missing required tempo slot in animation"),
                Some(tempo) if !tempo.is_number() => {
                    return Err("Invalid tempo slot in animation, expected a number");
                }
                Some(_) => {}
            }
            let Some(colors) = fields.get("colors") else {
                return Err("Missing required colors slot in animation");
            };
            nabclient::colours::check_info_colours(colors)?;
            Ok((id, Some(animation.clone())))
        })();
        match checked {
            Err(message) => self.respond(Some(&packet), malformed(message), connection),
            Ok((id, animation)) => {
                let full = {
                    let mut shared = self.shared();
                    let position = shared.info.iter().position(|info| info.id == id);
                    let held = |shared: &Shared| {
                        shared
                            .info
                            .iter()
                            .filter(|info| info.owner == connection)
                            .count()
                    };
                    match (animation, position) {
                        (Some(animation), Some(index)) => {
                            // Taken over: one more for this connection.
                            if shared.info[index].owner != connection
                                && held(&shared) >= MAX_INFOS_PER_CONNECTION
                            {
                                true
                            } else {
                                shared.info[index] = Info {
                                    id,
                                    owner: connection,
                                    animation,
                                };
                                false
                            }
                        }
                        (Some(animation), None) => {
                            if held(&shared) >= MAX_INFOS_PER_CONNECTION {
                                true
                            } else {
                                shared.info.push(Info {
                                    id,
                                    owner: connection,
                                    animation,
                                });
                                false
                            }
                        }
                        (None, Some(index)) => {
                            shared.info.remove(index);
                            false
                        }
                        (None, None) => false,
                    }
                };
                if full {
                    let message = format!(
                        "Too many infos for this connection ({MAX_INFOS_PER_CONNECTION} at most)"
                    );
                    self.respond(Some(&packet), malformed(&message), connection);
                    return;
                }
                self.respond(Some(&packet), status("ok"), connection);
                self.wake.notify_one();
            }
        }
    }

    async fn process_ears(&self, packet: Packet, connection: ConnectionId) {
        let position = |slot: &str| {
            packet
                .get(slot)
                .map(|value| value.as_u64().and_then(|p| u8::try_from(p).ok()))
        };
        let (left, right) = (position("left"), position("right"));
        let problem = if left == Some(None) {
            Some("Invalid left slot, expected an int")
        } else if right == Some(None) {
            Some("Invalid right slot, expected an int")
        } else if packet.get("request_id").is_some_and(|id| !id.is_string()) {
            Some("Invalid request_id slot, expected a string")
        } else if packet.get("event").is_some_and(|event| !event.is_boolean()) {
            Some("Invalid event slot, expected a bool")
        } else {
            None
        };
        if let Some(problem) = problem {
            self.respond(Some(&packet), malformed(problem), connection);
            return;
        }
        let ears = {
            let mut shared = self.shared();
            if let Some(left) = left {
                shared.ears[ears::LEFT] = left;
            }
            if let Some(right) = right {
                shared.ears[ears::RIGHT] = right;
            }
            shared.ears
        };
        if self.state() == State::Idle {
            if packet.get("event") == Some(&json!(true)) {
                let event = json!({"type": "ears_event", "left": ears[ears::LEFT], "right": ears[ears::RIGHT], "time": now()});
                self.broadcast("ears", &event);
            }
            if let [Some(left), Some(right)] = ears {
                self.hw.ears.move_both(left, right).await;
            }
        }
        self.respond(Some(&packet), status("ok"), connection);
    }

    async fn process_perform(
        self: &Arc<Self>,
        slot: &str,
        packet: Packet,
        connection: ConnectionId,
    ) {
        if !packet.contains_key(slot) {
            self.respond(
                Some(&packet),
                malformed(&format!("Missing required {slot} slot")),
                connection,
            );
        } else {
            let interactive = self
                .shared()
                .interactive
                .as_ref()
                .filter(|interactive| interactive.connection == connection)
                .map(|interactive| interactive.commands.clone());
            match interactive {
                // Played after its previous commands; the connection keeps
                // being read (cancel).
                Some(commands) => {
                    if let Err(mpsc::error::SendError(packet)) = commands.send(packet) {
                        self.respond(Some(&packet), status("canceled"), connection);
                    }
                }
                None => self.enqueue(Queued::new(packet, connection)),
            }
        }
    }

    fn process_cancel(&self, packet: &Packet, connection: ConnectionId) {
        let Some(request_id) = packet.get("request_id") else {
            self.respond(
                Some(packet),
                malformed("Missing required request_id slot"),
                connection,
            );
            return;
        };
        let playing = self
            .shared()
            .playing
            .as_ref()
            .map(|p| (p.request_id.clone(), p.cancelable));
        match playing {
            Some((Some(playing_id), cancelable)) if playing_id == *request_id => {
                if cancelable {
                    // The command itself answers "canceled".
                    self.cancel_playing(false);
                } else {
                    self.respond(
                        Some(packet),
                        error("NotCancelable", "Playing command is not cancelable"),
                        connection,
                    );
                }
            }
            _ => self.respond(
                Some(packet),
                error(
                    "NotPlaying",
                    "Cancel packet does not refer to running command",
                ),
                connection,
            ),
        }
    }

    async fn process_mode(self: &Arc<Self>, packet: Packet, connection: ConnectionId) {
        let mode = match packet.get("mode") {
            None => {
                self.respond(Some(&packet), malformed("Missing mode slot"), connection);
                return;
            }
            Some(mode) => mode.as_str().unwrap_or_default().to_owned(),
        };
        match mode.as_str() {
            "interactive" => {
                let interactive = {
                    let mut shared = self.shared();
                    match shared.interactive.as_mut() {
                        Some(current) if current.connection == connection => {
                            current.events = interactive_events(&packet);
                            Some(true)
                        }
                        Some(_) => Some(false),
                        None => None,
                    }
                };
                if interactive == Some(true) {
                    self.respond(Some(&packet), status("ok"), connection);
                } else if interactive.is_some() {
                    self.respond(
                        Some(&packet),
                        error(
                            "AlreadyInInteractiveMode",
                            "Nabd is already in interactive mode",
                        ),
                        connection,
                    );
                } else {
                    self.enqueue(Queued::new(packet, connection));
                }
            }
            "idle" => {
                let was_interactive = {
                    let mut shared = self.shared();
                    if let Some(target) = shared.connections.get_mut(&connection) {
                        target.events = string_list(packet.get("events")).unwrap_or_default();
                    }
                    shared.interactive_connection() == Some(connection)
                };
                if was_interactive {
                    self.exit_interactive().await;
                }
                self.respond(Some(&packet), status("ok"), connection);
            }
            _ => self.respond(
                Some(&packet),
                malformed("Mode packet with unknown mode slot"),
                connection,
            ),
        }
    }

    async fn process_gestalt(&self, packet: &Packet, connection: ConnectionId) {
        let (left, right) = self.hw.ears.positions_now().await;
        let mut hardware = json!({
            "model": self.model.name,
            "sound_card": self.model.sound_card,
            "sound_input": self.model.sound_input,
            "rfid": self.nfc.is_some(),
            "left_ear_status": self.hw.ears.status(ears::LEFT, left),
            "right_ear_status": self.hw.ears.status(ears::RIGHT, right),
            "simulated": self.model.simulated,
            "leds": self.hw.leds.state().map(leds::Shown::to_json),
        });
        hardware["accelerometer"] = self.hw.accel.to_json();
        hardware["climate"] = self.hw.climate.to_json();
        if let Some(supply) = self.hw.supply.now() {
            hardware["supply"] = supply.to_json();
        }
        let (state, connections) = {
            let shared = self.shared();
            let services = shared.connections.values().filter(|c| !c.watching);
            (shared.state.name(), services.count())
        };
        let response = Map::from_iter([
            ("state".to_owned(), json!(state)),
            ("connections".to_owned(), json!(connections)),
            ("hardware".to_owned(), hardware),
            ("uptime".to_owned(), json!(self.started.elapsed().as_secs())),
        ]);
        self.respond(Some(packet), response, connection);
    }

    /// A hand on the simulated rabbit, answered once it is done: clicks in
    /// a row on a connection make a double or triple click; a tag put on
    /// or taken off is reported by the reader on its own, before or after
    /// the answer. Refused on a real rabbit.
    async fn process_sim(&self, packet: &Packet, connection: ConnectionId) {
        let answer = if self.model.simulated {
            self.sim(packet).await
        } else {
            error(
                "NotSimulated",
                "sim packet on a rabbit that is not simulated",
            )
        };
        self.respond(Some(packet), answer, connection);
    }

    /// The answer to a `sim` packet on the simulated rabbit.
    async fn sim(&self, packet: &Packet) -> Packet {
        match Hand::parse(packet) {
            Ok(Hand::Button(pressed)) => self.press(&[pressed]).await,
            Ok(Hand::Click) => self.press(&[true, false]).await,
            Ok(Hand::Ear(ear, position)) => {
                self.hw.ears.move_by_hand(ear, position).await;
                status("ok")
            }
            // The UID of the services into the identifier the reader gives
            // (reversed for an ST25TB: nfc::uid is its own inverse).
            Ok(Hand::Tag { kind, uid }) => {
                self.on_the_nose(|reader| reader.place(kind, nfc::uid(kind, &uid)))
            }
            Ok(Hand::NoTag) => self.on_the_nose(nfc::Reader::remove),
            Ok(Hand::Gesture(gesture)) => {
                self.hw.accel.make(gesture);
                status("ok")
            }
            Err(message) => malformed(message),
        }
    }

    /// A tag put on the nose of the simulated reader, or taken off.
    fn on_the_nose(&self, hand: impl FnOnce(&nfc::Reader)) -> Packet {
        let Some(reader) = &self.nfc else {
            return error(
                "ReaderUnavailable",
                "the simulated tag reader did not start",
            );
        };
        hand(reader);
        status("ok")
    }

    /// Presses (true) or releases the simulated button, one change after
    /// the other, each for [`button::SIM_PRESS`] or [`button::SIM_RELEASE`]:
    /// its gestures come from its reading, as on a real rabbit.
    async fn press(&self, changes: &[bool]) -> Packet {
        let Some(button) = &self.hw.button else {
            return error("ButtonUnavailable", "the simulated button did not start");
        };
        for &pressed in changes {
            button.store(pressed, Ordering::SeqCst);
            let lasts = if pressed {
                button::SIM_PRESS
            } else {
                button::SIM_RELEASE
            };
            tokio::time::sleep(lasts).await;
        }
        status("ok")
    }

    async fn process_config_update(self: &Arc<Self>, packet: &Packet, connection: ConnectionId) {
        let Some(service) = packet.get("service") else {
            self.respond(
                Some(packet),
                malformed("Config update packet with missing service slot"),
                connection,
            );
            return;
        };
        // Only the slots of nabd are answered, once read again: the locale
        // (as pynab), the heartbeat (nabz 1.9.1), the actions of the
        // gestures and the correction of the room (nabz 1.12), how the
        // gestures are recognised (nabz 1.14).
        if service != "nabd" {
            return;
        }
        let Some(slot) = packet
            .get("slot")
            .and_then(Value::as_str)
            .and_then(Slot::of)
        else {
            return;
        };
        self.read_setting(slot).await;
        if slot == Slot::Locale {
            // As pynab.
            self.hw.leds.pulse(leds::BOTTOM, self.hw.heartbeat());
        }
        self.respond(Some(packet), status("ok"), connection);
    }

    // ---- Hardware events.

    /// What a click on the head does to the command playing: stops it if
    /// it is cancelable and no interactive service takes the button.
    fn click_stops(&self) -> ClickStops {
        let shared = self.shared();
        let interactive_button = shared
            .interactive
            .as_ref()
            .is_some_and(|interactive| interactive.events.iter().any(|e| e == "button"));
        match &shared.playing {
            None => ClickStops::NothingPlaying,
            Some(playing) if playing.cancelable && !interactive_button => ClickStops::Yes,
            Some(_) => ClickStops::No,
        }
    }

    /// nabz: `stop`, the Stop button of the Rabbit page. Does what a click
    /// on the head does while the rabbit plays (see [`Nabd::button_event`]),
    /// abort sound included, but nothing else: no button event for the
    /// services when nothing is stopped.
    fn process_stop(&self, packet: &Packet, connection: ConnectionId) {
        let response = match self.click_stops() {
            ClickStops::Yes => {
                self.cancel_playing(true);
                status("ok")
            }
            ClickStops::NothingPlaying => error("NotPlaying", "Nothing is playing"),
            ClickStops::No => error("NotCancelable", "Playing command is not cancelable"),
        };
        self.respond(Some(packet), response, connection);
    }

    pub fn button_event(self: &Arc<Self>, event: &str) {
        // A press shakes the head like a tap.
        self.hw.accel.button();
        if self.voice_button(event) {
            return;
        }
        if event == "triple_click" {
            let nabd = Arc::clone(self);
            tokio::spawn(async move { nabd.shutdown(false).await });
        } else if event == "click" && self.click_stops() == ClickStops::Yes {
            self.cancel_playing(true);
        } else {
            self.broadcast(
                "button",
                &json!({"type": "button_event", "event": event, "time": now()}),
            );
        }
    }

    /// A gesture of the accelerometer to the services that asked for
    /// `gesture`, unless asleep (as the button wakes nothing up, gestures
    /// do nothing then). Upside down is answered by nabd-rs itself, asleep
    /// too.
    ///
    /// The action chosen for the gesture, if any, is done while idle only
    /// (as a voice command: neither while something plays, nor while a
    /// voice command is listened to, nor for an interactive service), and
    /// not again within [`GESTURE_REFRACTORY`] of the last one: the services
    /// get the asr_event of its word (`ears_home`: none, nabd-rs does it,
    /// [`Nabd::home_ears`]). Otherwise nothing is queued; the
    /// gesture_event is sent all the same.
    pub fn gesture_event(self: &Arc<Self>, gesture: Gesture) {
        if gesture == Gesture::UpsideDown {
            return self.surprise();
        }
        let time = now();
        let action = {
            let mut shared = self.shared();
            if shared.state == State::Asleep {
                return;
            }
            shared.gesture_action(gesture.name())
        };
        self.broadcast(
            "gesture",
            &json!({"type": "gesture_event", "gesture": gesture.name(), "time": time}),
        );
        let Some(action) = action else {
            return;
        };
        tracing::info!(gesture = gesture.name(), action, "gesture");
        if action == nabclient::gestures::EARS_HOME {
            let nabd = Arc::clone(self);
            tokio::spawn(async move { nabd.home_ears().await });
            return;
        }
        let Some(nlu) = voice::nlu(action, &jiff::Zoned::now()) else {
            return;
        };
        self.broadcast(
            &voice::event_type(&nlu),
            &json!({"type": "asr_event", "nlu": nlu, "time": time}),
        );
    }

    /// The ears find their position again, as when the rabbit starts (the
    /// action `ears_home` of a gesture, the packet `ears_home`): never with
    /// a driver that does not take it, one search at a time, and at rest
    /// only, checked under the idle lock (waited for [`HOME_LOCK_WAIT`] at
    /// most: the ears going back after a packet; still held, busy), kept
    /// until the end as for a packet: a command or a sleep that comes
    /// meanwhile waits. LEDs cyan, then the ears back to their idle
    /// position, as at start; unless a service or a voice command took the
    /// rabbit meanwhile (it places the ears). Returns the answer to the
    /// packet (the gesture drops it), once the search started or was
    /// refused: "ok" never comes for a search that will not be done (but
    /// for one under way, asked twice at once).
    async fn home_ears(self: &Arc<Self>) -> Packet {
        if !self.hw.ears.can_home() {
            tracing::warn!("ears: no search with a driver before tagtagtag-ears 1.1");
            return error(
                "EarsError",
                "The ears driver cannot search their position (tagtagtag-ears 1.1 or later)",
            );
        }
        if self.homing.swap(true, Ordering::SeqCst) {
            tracing::info!("ears: already searching their position");
            return status("ok");
        }
        let idle = Arc::clone(&self.idle_lock).lock_owned();
        let refused = match tokio::time::timeout(HOME_LOCK_WAIT, idle).await {
            Err(_) => Err(self.state()),
            Ok(idle) => {
                let shared = self.shared();
                if shared.at_rest() {
                    Ok(idle)
                } else {
                    Err(shared.state)
                }
            }
        };
        let idle = match refused {
            Ok(idle) => idle,
            Err(state) => {
                tracing::info!("ears: the rabbit is busy, position not searched");
                self.homing.store(false, Ordering::SeqCst);
                return busy(state, None);
            }
        };
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            let _idle = idle;
            // Lowered before the lock is released (dropped first): a
            // search asked then waits for the lock, not answered "ok".
            let _homing = Lowered(&nabd.homing);
            tracing::info!("ears: searching their position");
            nabd.hw.leds.set_all(CYAN);
            nabd.hw.ears.home().await;
            if nabd.shared().at_rest() {
                nabd.do_transition_to_idle().await;
            }
        });
        status("ok")
    }

    /// The actions of the gestures, from the rows of the table: a gesture
    /// or an action this version does not know (written by a newer one) is
    /// left out.
    fn set_gestures(&self, rows: &[(String, String)]) {
        let actions = rows
            .iter()
            .filter_map(|(gesture, action)| {
                let known =
                    nabclient::gestures::gesture(gesture).zip(nabclient::gestures::action(action));
                if known.is_none() {
                    tracing::warn!(
                        gesture = gesture.as_str(),
                        action = action.as_str(),
                        "gesture: unknown, ignored"
                    );
                }
                known
            })
            .collect();
        self.shared().gesture_actions = actions;
    }

    /// The surprise sound, if installed, once nothing plays: the rabbit
    /// neither plays a command, records nor is interactive, and no sound
    /// plays (that of a tag); dropped after [`SURPRISE_WAIT`]. One at a
    /// time. It plays as a command does: the idle worker waits for its end,
    /// a tag does not cut it, a click stops it.
    fn surprise(self: &Arc<Self>) {
        let Some(sound) = self.hw.find("sounds", SURPRISE_SOUND) else {
            return;
        };
        if self.surprising.swap(true, Ordering::SeqCst) {
            return;
        }
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            // Lowered at the end, even after a panic.
            let _surprising = Lowered(&nabd.surprising);
            let Ok(_idle) = tokio::time::timeout(SURPRISE_WAIT, nabd.nothing_playing()).await
            else {
                return;
            };
            let id = nabd.next_id.fetch_add(1, Ordering::Relaxed);
            let cancel = CancellationToken::new();
            nabd.shared().playing = Some(Playing {
                id,
                request_id: None,
                cancelable: true,
                cancel: cancel.clone(),
            });
            let location = sound.to_string_lossy().into_owned();
            nabd.hw.sound.play_list(&[location], Some(&cancel)).await;
            nabd.shared().playing.take_if(|playing| playing.id == id);
        });
    }

    /// The idle lock, once the rabbit neither plays a command, records nor
    /// is interactive, and no sound plays: held, nothing else starts.
    async fn nothing_playing(&self) -> tokio::sync::MutexGuard<'_, ()> {
        loop {
            let idle = self.idle_lock.lock().await;
            let busy = matches!(
                self.state(),
                State::Playing | State::Recording | State::Interactive
            ) || self.hw.sound.is_playing();
            if !busy {
                return idle;
            }
            drop(idle);
            tokio::time::sleep(SURPRISE_POLL).await;
        }
    }

    /// Hold while idle starts listening, up ends it (pynab: start_asr,
    /// stop_asr); true if the event was for the voice.
    fn voice_button(self: &Arc<Self>, event: &str) -> bool {
        let Some(kws) = &self.kws else {
            return false;
        };
        let mut shared = self.shared();
        match event {
            "hold" if shared.state == State::Idle && shared.listening.is_none() => {
                let stop = CancellationToken::new();
                shared.listening = Some(stop.clone());
                drop(shared);
                let nabd = Arc::clone(self);
                let kws = Arc::clone(kws);
                tokio::spawn(async move { nabd.listen_voice(&kws, &stop).await });
                true
            }
            "up" => match &shared.listening {
                Some(stop) => {
                    stop.cancel();
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Listens to a voice command: purple nose, listen.mp3, recording until
    /// `stop` (or the limit), acquired.mp3 during the recognition; then the
    /// command to the services, or failed/*.mp3. Back to idle. The NFC
    /// reader is paused from listen.mp3 to the end of the recording.
    async fn listen_voice(self: &Arc<Self>, kws: &Kws, stop: &CancellationToken) {
        {
            // Under the idle lock: the worker may have started a packet
            // since the button was held.
            let _idle = self.idle_lock.lock().await;
            let mut shared = self.shared();
            if shared.state != State::Idle {
                shared.listening = None;
                return;
            }
            shared.state = State::Recording;
            drop(shared);
            self.broadcast_state();
        }
        // Ends the info animations (the worker waits while recording).
        self.wake.notify_one();
        let nfc_paused = self.pause_nfc();
        self.hw.leds.set_five([
            leds::MAGENTA,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
        ]);
        self.hw.play_resources(&["asr/listen.mp3"], None).await;
        let started = std::time::Instant::now();
        let recognising = kws.record(stop).await;
        drop(nfc_paused);
        let recorded = started.elapsed();
        let time = now();
        let heard = match recognising {
            Ok(recognising) => {
                let (heard, ()) = tokio::join!(
                    recognising.answer(),
                    self.hw.play_resources(&["asr/acquired.mp3"], None)
                );
                heard
            }
            Err(error) => Err(error),
        };
        let nlu = match heard {
            Ok(heard) => {
                tracing::info!(
                    class = heard.class,
                    probability = heard.probability,
                    recorded_ms = recorded.as_millis(),
                    total_ms = started.elapsed().as_millis(),
                    "voice command heard"
                );
                voice::understood(&heard, kws.threshold, &jiff::Zoned::now())
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "voice command not recognised");
                None
            }
        };
        self.shared().listening = None;
        match nlu {
            Some(nlu) => {
                self.transition_to(State::Idle).await;
                let event_type = voice::event_type(&nlu);
                self.broadcast(
                    &event_type,
                    &json!({"type": "asr_event", "nlu": nlu, "time": time}),
                );
            }
            None => {
                // Before idle: the queued packets do not cut it.
                self.hw.play_resources(&["asr/failed/*.mp3"], None).await;
                self.transition_to(State::Idle).await;
            }
        }
    }

    /// Answers a packet with blocking work (the writing of a setting, synced
    /// to the disk), in a task, off the runtime: nabd-rs keeps running
    /// meanwhile. A failure is a MicrophoneError.
    fn answer_off_runtime(
        self: &Arc<Self>,
        packet: Packet,
        connection: ConnectionId,
        work: impl FnOnce() -> anyhow::Result<Packet> + Send + 'static,
    ) {
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            let done = tokio::task::spawn_blocking(work).await;
            let answer = match done.map_err(anyhow::Error::from).and_then(|done| done) {
                Ok(answer) => answer,
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "microphone setting failed");
                    mic_error(&error)
                }
            };
            nabd.respond(Some(&packet), answer, connection);
        });
    }

    /// The `tone` packet: with `bass` and `treble`, keeps and applies them
    /// (to the sound playing too); without, says them. The answer always
    /// holds the bass and treble in force.
    fn tone(self: &Arc<Self>, packet: Packet, connection: ConnectionId) {
        let setting = self.hw.sound.tone().clone();
        let asked = !(packet.contains_key("bass") || packet.contains_key("treble"));
        let answer = |tone: Tone| {
            let mut answer = status("ok");
            answer.insert("bass".to_owned(), json!(tone.bass));
            answer.insert("treble".to_owned(), json!(tone.treble));
            answer
        };
        if asked {
            return self.respond(Some(&packet), answer(setting.get()), connection);
        }
        let Some(tone) = Tone::from_json(&Value::Object(packet.clone())) else {
            let message = format!(
                "bass and treble: whole numbers from -{0} to {0}",
                crate::tone::MAX_GAIN
            );
            return self.respond(Some(&packet), malformed(&message), connection);
        };
        let nabd = Arc::clone(self);
        tokio::spawn(async move {
            let kept = tokio::task::spawn_blocking(move || setting.apply(tone)).await;
            let reply = match kept.map_err(anyhow::Error::from).and_then(|kept| kept) {
                Ok(()) => answer(tone),
                Err(failure) => {
                    tracing::warn!(error = format!("{failure:#}"), "tone setting not kept");
                    error("ToneError", &format!("{failure:#}"))
                }
            };
            nabd.respond(Some(&packet), reply, connection);
        });
    }

    /// A take or a voice command is recording: the setting of the
    /// microphone must not change meanwhile.
    fn microphone_in_use(&self) -> bool {
        let shared = self.shared();
        shared.state == State::Recording || shared.listening.is_some()
    }

    /// The field of the tag reader off until the guard is dropped (an
    /// error included; a panic aborts nabd-rs in release, and its reader
    /// with it): it disturbs the left microphone (pynab #413). None without
    /// a reader.
    fn pause_nfc(&self) -> Option<nfc::Paused> {
        self.nfc.as_ref().map(nfc::Reader::pause)
    }

    /// A take of the microphone check, only while idle (state "recording"
    /// meanwhile, as for a voice command): purple nose, listen.mp3, the
    /// take (the tag reader paused), its levels in the answer. Back to idle before the answer, so
    /// that the next take finds the rabbit idle.
    async fn do_mic_test(
        self: &Arc<Self>,
        packet: &Packet,
        test: &MicTest,
        connection: ConnectionId,
    ) {
        let refuse = |state: State, reason: Option<&str>| {
            self.respond(Some(packet), busy(state, reason), connection);
        };
        // At once while the worker plays (it holds the idle lock).
        let state = self.state();
        if state != State::Idle {
            return refuse(state, None);
        }
        {
            // Under the idle lock: the worker may have started a packet.
            let _idle = self.idle_lock.lock().await;
            let mut shared = self.shared();
            if !shared.at_rest() {
                let state = shared.state;
                drop(shared);
                return refuse(state, None);
            }
            // Packets that came during the previous take (the clock, a
            // sleep…) go first: the worker plays them once idle.
            if !shared.queue.is_empty() {
                drop(shared);
                return refuse(State::Idle, Some("packets waiting"));
            }
            shared.state = State::Recording;
            drop(shared);
            self.broadcast_state();
        }
        // Ends the info animations (the worker waits while recording).
        self.wake.notify_one();
        let nfc_paused = self.pause_nfc();
        self.hw.leds.set_five([
            leds::MAGENTA,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
        ]);
        let signal = self.hw.play_resources(&["asr/listen.mp3"], None);
        if tokio::time::timeout(micro::SIGNAL_LIMIT, signal)
            .await
            .is_err()
        {
            tracing::warn!("start sound of the take cut");
            self.hw.sound.stop();
        }
        let measured = self.micro.test(test).await;
        drop(nfc_paused);
        self.transition_to(State::Idle).await;
        let answer = match measured {
            Ok(fields) => {
                tracing::info!(step = ?test.step, gains = ?test.gains, "microphone take");
                let mut answer = status("ok");
                answer.extend(fields);
                answer
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "microphone take failed");
                mic_error(&error)
            }
        };
        self.respond(Some(packet), answer, connection);
    }

    /// The signature of the sound around the rabbit, for the song
    /// recognition of nabz: only while idle and nothing waits (state
    /// "recording" meanwhile, as for a voice command): purple nose,
    /// listen.mp3, `SONG_SECONDS` recorded (the NFC reader paused), then
    /// acquired.mp3 while the signature is computed, off the runtime. Back
    /// to idle before the answer. The sound itself never leaves nabd-rs.
    async fn do_song_signature(self: &Arc<Self>, packet: &Packet, connection: ConnectionId) {
        let refuse = |state: State, reason: Option<&str>| {
            self.respond(Some(packet), busy(state, reason), connection);
        };
        // At once while the worker plays (it holds the idle lock).
        let state = self.state();
        if state != State::Idle {
            return refuse(state, None);
        }
        {
            // Under the idle lock: the worker may have started a packet.
            let _idle = self.idle_lock.lock().await;
            let mut shared = self.shared();
            if !shared.at_rest() {
                let state = shared.state;
                drop(shared);
                return refuse(state, None);
            }
            if !shared.queue.is_empty() {
                drop(shared);
                return refuse(State::Idle, Some("packets waiting"));
            }
            shared.state = State::Recording;
            drop(shared);
            self.broadcast_state();
        }
        // Ends the info animations (the worker waits while recording).
        self.wake.notify_one();
        let nfc_paused = self.pause_nfc();
        self.hw.leds.set_five([
            leds::MAGENTA,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
        ]);
        let signal = self.hw.play_resources(&["asr/listen.mp3"], None);
        if tokio::time::timeout(micro::SIGNAL_LIMIT, signal)
            .await
            .is_err()
        {
            tracing::warn!("start sound of the song take cut");
            self.hw.sound.stop();
        }
        let wait = std::time::Duration::from_secs(micro::SONG_SECONDS.into()) + micro::SIGNAL_LIMIT;
        let recorded = tokio::time::timeout(wait, self.micro.record_mono(micro::SONG_SECONDS))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the recording does not end")));
        drop(nfc_paused);
        let started = std::time::Instant::now();
        let computed = async {
            let samples = recorded?;
            let signature =
                tokio::task::spawn_blocking(move || crate::signature::generate(&samples)).await?;
            anyhow::Ok(signature)
        };
        let (computed, ()) = tokio::join!(
            computed,
            self.hw.play_resources(&["asr/acquired.mp3"], None)
        );
        self.transition_to(State::Idle).await;
        let answer = match computed {
            Ok(signature) => {
                tracing::info!(
                    peaks = signature.peak_count(),
                    computed_ms = started.elapsed().as_millis(),
                    "song signature"
                );
                let mut answer = status("ok");
                answer.insert("signature".to_owned(), json!(signature.uri()));
                answer.insert("samplems".to_owned(), json!(signature.milliseconds()));
                answer.insert("peaks".to_owned(), json!(signature.peak_count()));
                answer
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "song take failed");
                mic_error(&error)
            }
        };
        self.respond(Some(packet), answer, connection);
    }

    pub fn ear_moved(self: &Arc<Self>, ear: usize) {
        let mut shared = self.shared();
        if let Some(previous) = shared.ears_moved.take() {
            previous.abort();
        }
        if let Some(interactive) = &shared.interactive {
            let wanted = event_matches("ears", &interactive.events);
            let connection = interactive.connection;
            drop(shared);
            if wanted {
                let side = if ear == ears::LEFT { "left" } else { "right" };
                self.write(
                    connection,
                    &json!({"type": "ear_event", "ear": side, "time": now()}),
                );
            }
            return;
        }
        // Wait for the hand to let go, then detect the positions.
        let nabd = Arc::clone(self);
        shared.ears_moved = Some(tokio::spawn(async move {
            tokio::time::sleep(EAR_MOVEMENT_TIMEOUT).await;
            if nabd.shared().interactive.is_some() {
                return;
            }
            let (left, right) = nabd.hw.ears.detect_positions().await;
            let asleep = {
                let mut shared = nabd.shared();
                shared.ears = [left, right];
                shared.state == State::Asleep
            };
            if !asleep {
                nabd.broadcast(
                    "ears",
                    &json!({"type": "ears_event", "left": left, "right": right, "time": now()}),
                );
            }
        }));
    }

    pub fn rfid_event(self: &Arc<Self>, detection: nfc::Detection) {
        let uid = nfc::format_uid(&detection.uid);
        let mut event = Map::from_iter([
            ("type".to_owned(), json!("rfid_event")),
            (
                "tech".to_owned(),
                json!(nfc::technology_name(detection.kind)),
            ),
            ("uid".to_owned(), json!(uid)),
            ("time".to_owned(), json!(now())),
        ]);
        if detection.removed {
            event.insert("event".to_owned(), json!("removed"));
        } else {
            event.insert("event".to_owned(), json!("detected"));
            event.insert("support".to_owned(), json!(support(detection.flags)));
            if detection.flags & nfc::READONLY != 0 {
                event.insert("locked".to_owned(), json!(true));
            }
        }
        let mut event_type = "rfid/*".to_owned();
        if let Some(info) = detection.info {
            event.insert("tag_info".to_owned(), Value::Object(info));
        }
        // Remembered by the rabbit (pynab #419): wins over what the tag
        // holds, on detection and on removal (the same application).
        let remembered = remembered_tag(&self.hw.data_dir, &uid);
        let picture = match &remembered {
            Some(tag) => Some(tag.picture),
            None => detection.data.as_ref().map(|data| data.picture),
        };
        let application = match &remembered {
            Some(tag) => (tag.app != nabtags::NO_APP).then(|| (tag.app.clone(), tag.data.clone())),
            None => detection
                .data
                .as_ref()
                .filter(|data| data.app != TAG_APPLICATION_NONE)
                .map(|data| (app_name(data.app), data.text())),
        };
        if let Some(picture) = picture {
            event.insert("picture".to_owned(), json!(picture));
        }
        if remembered.is_some() {
            event.insert("remembered".to_owned(), json!(true));
        }
        if let Some((app, data)) = application {
            event_type = format!("rfid/{app}");
            event.insert("app".to_owned(), json!(app));
            event.insert("data".to_owned(), json!(data));
        }
        let feedback = {
            let shared = self.shared();
            tag_feedback(shared.state, shared.playing.is_some())
        };
        if !detection.removed && feedback {
            let hw = self.hw.clone();
            tokio::spawn(async move { perform::rfid_detected_feedback(&hw).await });
        }
        self.broadcast(&event_type, &Value::Object(event));
    }

    /// Magenta LEDs, ears down, then halt or reboot.
    pub async fn shutdown(&self, reboot: bool) {
        {
            let mut shared = self.shared();
            shared.running = false;
            if let Some(playing) = &shared.playing {
                playing.cancel.cancel();
            }
            if let Some(interactive) = &shared.interactive {
                interactive.cancel.cancel();
            }
        }
        self.wake.notify_one();
        self.hw.sound.stop();
        self.hw.leds.stopping();
        self.hw
            .ears
            .move_both(SLEEP_EAR_POSITION, SLEEP_EAR_POSITION)
            .await;
        let power = self.hw.power;
        let command = if reboot { power.reboot } else { power.halt };
        tracing::info!(command, "system command");
        if let Err(error) = tokio::process::Command::new(command).status().await {
            tracing::error!(%error, command, "system command");
        }
    }

    // ---- Connections.

    /// What the observers see now: no device query, no lock of the ears'
    /// files (see [`ears::Ears::motion`]).
    fn visual_frame(&self) -> Frame {
        (self.state(), self.hw.leds.display(), self.hw.ears.motion())
    }

    fn visual_packet(&self, (state, leds, ears): Frame) -> Value {
        json!({
            "type": "visual",
            "state": state.name(),
            "hardware": {
                "leds": leds.map(leds::Display::to_json),
                "turn_ms": self.hw.ears.turn_ms(),
                "simulated": self.model.simulated,
                "ears": ears.map(|ear| ear.map(ears::Motion::to_json))
            }
        })
    }

    /// Makes `connection` watch the rabbit: the receiver of its frames, or
    /// the answer if [`MAX_WATCHERS`] connections already watch. Starts
    /// the task of the frames on the first watch, and asks it for a frame
    /// at once.
    fn start_watching(
        self: &Arc<Self>,
        connection: ConnectionId,
    ) -> Result<watch::Receiver<Arc<str>>, Packet> {
        let frames = {
            // Under the lock of the connections: two connections cannot
            // both take the last place.
            let mut shared = self.shared();
            if self.visual.frames.receiver_count() >= MAX_WATCHERS {
                return Err(error(
                    "TooManyWatchers",
                    &format!("{MAX_WATCHERS} connections watch already"),
                ));
            }
            if let Some(watcher) = shared.connections.get_mut(&connection) {
                watcher.watching = true;
            }
            self.visual.frames.subscribe()
        };
        if !self.visual.started.swap(true, Ordering::SeqCst) {
            tokio::spawn(produce_visual(
                Arc::downgrade(self),
                Arc::clone(&self.visual),
            ));
        }
        self.visual.joined.notify_one();
        Ok(frames)
    }

    /// Sends its frames to a watching connection, for as long as it lives
    /// (this future is dropped with the connection), or until the sender of
    /// the frames is gone (it lives in `Visual`, with the daemon).
    async fn send_frames(&self, connection: ConnectionId, mut frames: watch::Receiver<Arc<str>>) {
        while frames.changed().await.is_ok() {
            let line = frames.borrow_and_update().to_string();
            if let Some(watcher) = self.shared().connections.get(&connection) {
                watcher.send(line);
            }
        }
    }

    /// Serves one connection: TCP (127.0.0.1:10543, `Provenance::Nabz`),
    /// or the Unix socket of the third-party services
    /// (`nabclient::APPLIS_SOCKET`, [`applis_provenance`]).
    pub async fn serve<S>(self: Arc<Self>, stream: S, provenance: Provenance)
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let connection = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reader, mut writer) = tokio::io::split(stream);
        let (sender, mut outgoing) = mpsc::channel::<String>(OUTGOING_CAPACITY);
        tokio::spawn(async move {
            while let Some(line) = outgoing.recv().await {
                if writer.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let state = json!({"type": "state", "state": self.state().name()});
        let greeting = Connection::new(sender, provenance);
        greeting.send(format!("{state}\r\n"));
        let closing = greeting.closing.clone();
        self.shared().connections.insert(connection, greeting);
        // Its frames once it watches (`watch` packet).
        let mut frames = None;
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        loop {
            line.clear();
            let mut limited = (&mut reader).take(MAX_LINE as u64 + 1);
            // The frames are sent while a line is awaited: polled here,
            // their future ends only with the daemon.
            let sending = async {
                match frames.as_mut() {
                    Some(sending) => Pin::as_mut(sending).await,
                    None => std::future::pending().await,
                }
            };
            let read = tokio::select! {
                read = limited.read_until(b'\n', &mut line) => read,
                () = closing.cancelled() => break,
                () = sending => break,
            };
            match read {
                Ok(0) | Err(_) => break,
                Ok(_) if line.len() > MAX_LINE => {
                    tracing::warn!(connection, "packet too long, connection closed");
                    break;
                }
                Ok(_) => {}
            }
            let Ok(text) = std::str::from_utf8(&line) else {
                self.respond(
                    None,
                    error("UnicodeDecodeError", "invalid UTF-8"),
                    connection,
                );
                continue;
            };
            let text = text.trim_end_matches(['\r', '\n']);
            if text.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(text) {
                // Here rather than in process_packet: the frames belong to
                // this loop.
                Ok(Value::Object(packet))
                    if packet.get("type").is_some_and(|kind| kind == "watch") =>
                {
                    let answer = if frames.is_some() {
                        status("ok")
                    } else {
                        match self.start_watching(connection) {
                            Ok(receiver) => {
                                frames = Some(Box::pin(self.send_frames(connection, receiver)));
                                status("ok")
                            }
                            Err(refused) => refused,
                        }
                    };
                    self.respond(Some(&packet), answer, connection);
                }
                // A watching connection only watches: nothing it sends
                // would wait for the answer, and the frames go on.
                Ok(Value::Object(packet)) if frames.is_some() => self.respond(
                    Some(&packet),
                    malformed("This connection watches: only watch packets"),
                    connection,
                ),
                Ok(Value::Object(packet)) if packet.contains_key("type") => {
                    self.process_packet(packet, connection).await
                }
                Ok(_) => self.respond(None, malformed("Missing type slot"), connection),
                Err(problem) => self.respond(
                    None,
                    error("JSONDecodeError", &problem.to_string()),
                    connection,
                ),
            }
        }
        let was_interactive = {
            let mut shared = self.shared();
            shared.connections.remove(&connection);
            // Its queued packets would be answered to nobody (a sleep still
            // applies).
            shared
                .queue
                .retain(|queued| queued.connection != connection || is_sleep(&queued.packet));
            // Its infos go with it.
            let infos = shared.info.len();
            shared.info.retain(|info| info.owner != connection);
            if shared.info.len() != infos {
                self.wake.notify_one();
            }
            shared.interactive_connection() == Some(connection)
        };
        if was_interactive {
            self.exit_interactive().await;
        }
    }
}

/// Sets a flag back to false when dropped.
struct Lowered<'a>(&'a AtomicBool);

impl Drop for Lowered<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Is the sound and choreography of a new tag played? Not asleep, and not
/// over a command, a message or a test (it would cut its sound).
fn tag_feedback(state: State, playing: bool) -> bool {
    matches!(state, State::Idle | State::Interactive) && !playing
}

/// The tag remembered for `uid` (file of nabweb-rs, see the crate nabtags),
/// read at each detection and removal: small and bounded, never through a
/// link, never blocking on a pipe (nabweb owns its folder; nabd is root, and
/// one thread for everything). Unreadable or invalid: none, logged.
fn remembered_tag(data_dir: &std::path::Path, uid: &str) -> Option<nabtags::Tag> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let path = data_dir.join(nabtags::FILE);
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK)
                .bits()
                .cast_signed(),
        )
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(%error, "remembered tags unreadable");
            return None;
        }
    };
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        tracing::warn!("remembered tags: not a file");
        return None;
    }
    let mut text = String::new();
    let read = file
        .take(nabtags::MAX_FILE_BYTES + 1)
        .read_to_string(&mut text);
    let fits = u64::try_from(text.len()).is_ok_and(|length| length <= nabtags::MAX_FILE_BYTES);
    if read.is_err() || !fits {
        tracing::warn!("remembered tags unreadable or too large");
        return None;
    }
    let Some(remembered) = nabtags::Remembered::parse(&text) else {
        tracing::warn!("remembered tags: invalid file");
        return None;
    };
    remembered.of(uid).cloned()
}

/// "formatted", "foreign-data"… of the rfid events.
pub fn support(flags: u8) -> &'static str {
    if flags & nfc::FORMATTED != 0 {
        "formatted"
    } else if flags & nfc::FOREIGN_DATA != 0 {
        "foreign-data"
    } else if flags & nfc::READONLY != 0 {
        "locked"
    } else if flags & nfc::CLEAR != 0 {
        "empty"
    } else {
        "unknown"
    }
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| {
            text.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        })
        .collect()
}

/// Has the interface an address (link-local ones aside)?
async fn has_address(interface: &str) -> bool {
    let output = tokio::process::Command::new("ip")
        .args(["-o", "-4", "addr", "show", "dev", interface])
        .output()
        .await;
    output.is_ok_and(|output| {
        String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|words| words[0] == "inet" && !words[1].starts_with("169.254."))
    })
}

/// Probes for an address until it has one or `grace` is over (probed at
/// least once, then every `retry`).
async fn address_within<F, Fut>(grace: Duration, retry: Duration, mut probe: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + grace;
    let mut told = false;
    loop {
        if probe().await {
            return true;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return false;
        }
        if !told {
            tracing::info!("no network address yet: checked again for up to a minute after start");
            told = true;
        }
        tokio::time::sleep(retry.min(deadline - now)).await;
    }
}

/// Can we reach a public DNS server?
async fn internet_connection() -> bool {
    for server in DNS_SERVERS {
        let connect = TcpStream::connect((server, 53));
        if matches!(
            tokio::time::timeout(Duration::from_secs(3), connect).await,
            Ok(Ok(_))
        ) {
            return true;
        }
    }
    false
}

/// The Unix socket of the third-party services (`nabclient::APPLIS_SOCKET`):
/// their units close the loopback to them (no other local port, SSH or
/// PostgreSQL among them), this is how they reach nabd. Open to every
/// program of the rabbit, as the TCP port is. `None` (logged) if it cannot
/// be made: nabd serves on TCP all the same.
pub fn applis_listener(path: &std::path::Path) -> Option<UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    // A socket left by a previous run, or nothing.
    let _ = std::fs::remove_file(path);
    let made = UnixListener::bind(path).and_then(|listener| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
        Ok(listener)
    });
    match made {
        Ok(listener) => Some(listener),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "socket of the third-party services");
            None
        }
    }
}

/// Who is at the other end of a connection on the Unix socket of the
/// third-party services: a third-party program, always (the socket says
/// so, whatever its credentials); with the folder of its sounds if it is a
/// third-party service recognised by them (`resources::peer_sounds`),
/// logged.
fn applis_provenance(stream: &tokio::net::UnixStream) -> Provenance {
    let sounds = stream.peer_cred().ok().and_then(|credentials| {
        resources::peer_sounds(
            Path::new("/proc"),
            Path::new(resources::SERVICES_STATE),
            credentials.pid()?,
            credentials.uid(),
        )
    });
    match &sounds {
        Some(sounds) => {
            tracing::info!(sounds = %sounds.display(), "third-party service connected");
        }
        None => tracing::info!("unknown program connected on the third-party socket"),
    }
    Provenance::Appli { sounds }
}

/// Listens to the services until SIGTERM or SIGINT: on TCP, and on the
/// Unix socket of the third-party services if there is one.
pub async fn listen(
    nabd: Arc<Nabd>,
    listener: TcpListener,
    applis: Option<UnixListener>,
) -> Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    loop {
        let from_applis = async {
            match &applis {
                Some(applis) => applis.accept().await.map(|(stream, _)| stream),
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    tokio::spawn(Arc::clone(&nabd).serve(stream, Provenance::Nabz));
                }
                Err(error) => tracing::warn!(%error, "accept"),
            },
            accepted = from_applis => match accepted {
                Ok(stream) => {
                    let nabd = Arc::clone(&nabd);
                    tokio::spawn(async move {
                        let provenance = applis_provenance(&stream);
                        nabd.serve(stream, provenance).await;
                    });
                }
                Err(error) => tracing::warn!(%error, "accept (third-party services)"),
            },
            _ = terminate.recv() => return Ok(()),
            _ = interrupt.recv() => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    use tokio::io::Lines;
    use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

    /// The address awaited in the first minute: found on a later probe;
    /// never found, given up at the end of the grace period; no grace
    /// (after the first minute), a single probe.
    #[tokio::test(start_paused = true)]
    async fn network_address_awaited_at_start_only() {
        let probes = std::cell::Cell::new(0);
        let third = || {
            probes.set(probes.get() + 1);
            std::future::ready(probes.get() >= 3)
        };
        let start = tokio::time::Instant::now();
        assert!(address_within(NETWORK_GRACE, NETWORK_RETRY, third).await);
        assert_eq!(probes.get(), 3);
        assert_eq!(start.elapsed(), 2 * NETWORK_RETRY);

        probes.set(0);
        let never = || {
            probes.set(probes.get() + 1);
            std::future::ready(false)
        };
        let start = tokio::time::Instant::now();
        assert!(!address_within(Duration::from_secs(12), NETWORK_RETRY, never).await);
        assert_eq!(start.elapsed(), Duration::from_secs(12));
        assert_eq!(probes.get(), 4, "at 0, 5, 10 and 12 s");

        probes.set(0);
        let start = tokio::time::Instant::now();
        assert!(!address_within(Duration::ZERO, NETWORK_RETRY, never).await);
        assert_eq!((probes.get(), start.elapsed()), (1, Duration::ZERO));
    }

    /// A choreography of 255 s (timescale 1 s, then a wait of 255 steps):
    /// a command that plays until canceled.
    const LONG_CHOREOGRAPHY: &str = "data:application/x-nabaztag-mtl-choreography;base64,AAFk/wA=";
    const PATIENCE: Duration = Duration::from_secs(5);

    /// A daemon without hardware nor network check, listening on a free
    /// port of 127.0.0.1.
    struct Daemon {
        nabd: Arc<Nabd>,
        address: std::net::SocketAddr,
        _base: tempfile::TempDir,
    }

    impl Daemon {
        async fn start() -> Result<Daemon> {
            Daemon::start_with(None).await
        }

        /// With voice commands (a fake recogniser, see voice::tests).
        async fn start_with(kws: Option<Kws>) -> Result<Daemon> {
            let base = tempfile::tempdir()?;
            let micro =
                crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
            Daemon::start_full(kws, micro, base, None).await
        }

        /// The sounds and choreographies in `data_dir` instead of an empty
        /// folder.
        async fn start_full(
            kws: Option<Kws>,
            micro: Micro,
            base: tempfile::TempDir,
            data_dir: Option<&std::path::Path>,
        ) -> Result<Daemon> {
            let hardware = Hardware::for_tests(data_dir.unwrap_or(base.path()));
            Daemon::start_on(hardware, Model::default(), kws, micro, base).await
        }

        /// Starts a daemon on the given `hardware` (a watched supply…).
        async fn start_on(
            hardware: Hardware,
            model: Model,
            kws: Option<Kws>,
            micro: Micro,
            base: tempfile::TempDir,
        ) -> Result<Daemon> {
            Daemon::serve(Nabd::build(hardware, None, model, None, kws, micro), base).await
        }

        /// Serves `nabd` on a port of its own.
        async fn serve(nabd: Arc<Nabd>, base: tempfile::TempDir) -> Result<Daemon> {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let address = listener.local_addr()?;
            tokio::spawn(Arc::clone(&nabd).idle_worker());
            let served = Arc::clone(&nabd);
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(Arc::clone(&served).serve(stream, Provenance::Nabz));
                }
            });
            Ok(Daemon {
                nabd,
                address,
                _base: base,
            })
        }

        fn connections(&self) -> usize {
            self.nabd.shared().connections.len()
        }

        /// Waits until the daemon has `count` connections.
        async fn wait_connections(&self, count: usize) -> Result<()> {
            let deadline = tokio::time::Instant::now() + PATIENCE;
            while self.connections() != count {
                anyhow::ensure!(
                    tokio::time::Instant::now() < deadline,
                    "still {} connections",
                    self.connections()
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok(())
        }
    }

    /// A service speaking JSON to the daemon.
    struct Service {
        lines: Lines<BufReader<OwnedReadHalf>>,
        writer: OwnedWriteHalf,
    }

    impl Service {
        async fn connect(daemon: &Daemon) -> Result<Service> {
            let count = daemon.connections();
            let (reader, writer) = TcpStream::connect(daemon.address).await?.into_split();
            let mut service = Service {
                lines: BufReader::new(reader).lines(),
                writer,
            };
            // The daemon greets with its state.
            service.wait_for(|packet| packet["type"] == "state").await?;
            daemon.wait_connections(count + 1).await?;
            Ok(service)
        }

        async fn send(&mut self, packet: Value) -> Result<()> {
            self.writer
                .write_all(format!("{packet}\r\n").as_bytes())
                .await?;
            Ok(())
        }

        /// Next packet matching `wanted` (the others are skipped).
        async fn wait_for(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value> {
            let deadline = tokio::time::Instant::now() + PATIENCE;
            loop {
                let line = tokio::time::timeout_at(deadline, self.lines.next_line())
                    .await
                    .context("no packet in time")??
                    .context("connection closed")?;
                let packet: Value = serde_json::from_str(&line)?;
                if wanted(&packet) {
                    return Ok(packet);
                }
            }
        }

        async fn response(&mut self, request_id: &str) -> Result<Value> {
            self.wait_for(|packet| {
                packet["type"] == "response" && packet["request_id"] == request_id
            })
            .await
        }

        async fn state(&mut self) -> Result<Value> {
            let packet = self.wait_for(|packet| packet["type"] == "state").await?;
            Ok(packet["state"].clone())
        }

        /// Starts a command that plays until canceled.
        async fn play_long(&mut self, request_id: &str) -> Result<()> {
            self.send(json!({
                "type": "command",
                "request_id": request_id,
                "sequence": [{"choreography": LONG_CHOREOGRAPHY}],
            }))
            .await
        }
    }

    #[tokio::test]
    async fn mode_en_file_d_une_connexion_fermee_est_ignore() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut player = Service::connect(&daemon).await?;
        player.play_long("long").await?;
        assert_eq!(player.state().await?, "playing");
        // Queued behind the command, then the service goes away.
        let mut ghost = Service::connect(&daemon).await?;
        ghost
            .send(json!({"type": "mode", "mode": "interactive", "request_id": "m"}))
            .await?;
        drop(ghost);
        daemon.wait_connections(1).await?;
        player
            .send(json!({"type": "cancel", "request_id": "long"}))
            .await?;
        assert_eq!(player.response("long").await?["status"], "canceled");
        assert_eq!(player.state().await?, "idle");
        assert_eq!(daemon.nabd.shared().interactive_connection(), None);
        // The rabbit is free for another service.
        let mut next = Service::connect(&daemon).await?;
        next.send(json!({"type": "mode", "mode": "interactive", "request_id": "m"}))
            .await?;
        assert_eq!(next.response("m").await?["status"], "ok");
        assert_eq!(next.state().await?, "interactive");
        Ok(())
    }

    /// The orphan check of the worker alone (no clean-up at disconnection).
    #[tokio::test]
    async fn paquet_orphelin_en_file_est_ignore() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut player = Service::connect(&daemon).await?;
        player.play_long("long").await?;
        assert_eq!(player.state().await?, "playing");
        let mut mode = Map::new();
        mode.insert("type".to_owned(), json!("mode"));
        mode.insert("mode".to_owned(), json!("interactive"));
        daemon.nabd.enqueue(Queued::new(mode, 999));
        player
            .send(json!({"type": "cancel", "request_id": "long"}))
            .await?;
        assert_eq!(player.state().await?, "idle");
        assert_eq!(daemon.nabd.shared().interactive_connection(), None);
        Ok(())
    }

    /// nabz: `stop` (the Stop button of the Rabbit page) stops the command
    /// playing as a click on the head does; nothing playing, or a command
    /// that a click does not stop, it says so and changes nothing.
    #[tokio::test]
    async fn stop_comme_un_clic() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "stop", "request_id": "s"}))
            .await?;
        let answer = service.response("s").await?;
        assert_eq!(answer["status"], "error", "{answer}");
        assert_eq!(answer["class"], "NotPlaying", "{answer}");
        service.play_long("radio").await?;
        assert_eq!(service.state().await?, "playing");
        service
            .send(json!({"type": "stop", "request_id": "s"}))
            .await?;
        assert_eq!(service.response("s").await?["status"], "ok");
        assert_eq!(service.response("radio").await?["status"], "canceled");
        // Not cancelable: left playing, as by a click. (The state packets,
        // idle then playing, come in any order with the answers.)
        service
            .send(json!({
                "type": "command",
                "request_id": "carillon",
                "cancelable": false,
                "sequence": [{"choreography": LONG_CHOREOGRAPHY}],
            }))
            .await?;
        service
            .wait_for(|packet| packet["type"] == "state" && packet["state"] == "playing")
            .await?;
        service
            .send(json!({"type": "stop", "request_id": "s"}))
            .await?;
        let answer = service.response("s").await?;
        assert_eq!(answer["class"], "NotCancelable", "{answer}");
        assert_eq!(daemon.nabd.state(), State::Playing);
        Ok(())
    }

    /// An interactive service that takes the button gets the click, so
    /// `stop` leaves its command alone.
    #[tokio::test]
    async fn stop_laisse_le_bouton_au_service_interactif() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "mode", "mode": "interactive", "events": ["button"], "request_id": "m"}))
            .await?;
        assert_eq!(service.response("m").await?["status"], "ok");
        service.play_long("livre").await?;
        tokio::time::sleep(Duration::from_millis(100)).await;
        service
            .send(json!({"type": "stop", "request_id": "s"}))
            .await?;
        let answer = service.response("s").await?;
        assert_eq!(answer["class"], "NotCancelable", "{answer}");
        Ok(())
    }

    #[tokio::test]
    async fn annulation_interactive_repond_canceled() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "mode", "mode": "interactive", "request_id": "m"}))
            .await?;
        assert_eq!(service.response("m").await?["status"], "ok");
        // Two commands: the second waits for the first, which stays the
        // one playing (and cancelable).
        service.play_long("first").await?;
        service.play_long("second").await?;
        tokio::time::sleep(Duration::from_millis(100)).await;
        service
            .send(json!({"type": "cancel", "request_id": "first"}))
            .await?;
        assert_eq!(service.response("first").await?["status"], "canceled");
        // Leaving the mode cancels the command playing.
        service
            .send(json!({"type": "mode", "mode": "idle", "request_id": "i"}))
            .await?;
        // Its answer and the state change come in any order.
        let (mut second, mut idle) = (None, false);
        while second.is_none() || !idle {
            let packet = service
                .wait_for(|packet| packet["request_id"] == "second" || packet["type"] == "state")
                .await?;
            if packet["type"] == "state" {
                idle = packet["state"] == "idle";
            } else {
                second = Some(packet["status"].clone());
            }
        }
        assert_eq!(second, Some(json!("canceled")));
        Ok(())
    }

    /// A sound not played answers an error, never "ok" (nabz would mark a
    /// podcast's episode as listened to); a command without sound stays
    /// "ok".
    #[tokio::test]
    async fn son_absent_ne_repond_pas_ok() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({
                "type": "command",
                "request_id": "absent",
                "sequence": [{"audio": ["nabpodcastd/episodes/absent.mp3"]}],
            }))
            .await?;
        let response = service.response("absent").await?;
        assert_eq!(response["status"], "error", "{response}");
        assert_eq!(response["class"], "SoundError", "{response}");
        service
            .send(json!({
                "type": "message",
                "request_id": "absent",
                "signature": {},
                "body": [{"audio": ["nabd/absent.mp3"]}],
            }))
            .await?;
        assert_eq!(service.response("absent").await?["status"], "error");
        service
            .send(json!({
                "type": "command",
                "request_id": "muet",
                "sequence": [{"audio": []}],
            }))
            .await?;
        assert_eq!(service.response("muet").await?["status"], "ok");
        Ok(())
    }

    /// With the sink of the simulated hardware, a command lasts at least as
    /// long as its sound (a quarter of a second) and answers "ok".
    #[tokio::test]
    async fn commande_simulee_au_rythme_du_son() -> Result<()> {
        let base = tempfile::tempdir()?;
        let sounds = base.path().join("donnees/nabtest/sounds");
        std::fs::create_dir_all(&sounds)?;
        let manifest = env!("CARGO_MANIFEST_DIR");
        std::fs::copy(
            format!("{manifest}/testdata/son.ogg"),
            sounds.join("son.ogg"),
        )?;
        let mut hardware = Hardware::for_tests(&base.path().join("donnees"));
        hardware.sound = hardware
            .sound
            .simulated_at(&crate::hw::sound::tests::nabd_rs()?);
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let mut service = Service::connect(&daemon).await?;
        let started = std::time::Instant::now();
        service
            .send(json!({
                "type": "command",
                "request_id": "son",
                "sequence": [{"audio": ["son.ogg"]}],
            }))
            .await?;
        let response = service.response("son").await?;
        let elapsed = started.elapsed();
        assert_eq!(response["status"], "ok", "{response}");
        assert!(elapsed >= Duration::from_millis(180), "{elapsed:?}");
        Ok(())
    }

    /// A command started further in, stopped: its answer says where (the
    /// rank of the sound in the sequence, a missing one counted, and the
    /// time reached); played to its end, nothing.
    #[tokio::test]
    async fn commande_arretee_dit_ou() -> Result<()> {
        let base = tempfile::tempdir()?;
        let sounds = base.path().join("donnees/nabtest/sounds");
        std::fs::create_dir_all(&sounds)?;
        let manifest = env!("CARGO_MANIFEST_DIR");
        std::fs::copy(
            format!("{manifest}/testdata/son.mp3"),
            sounds.join("son.mp3"),
        )?;
        let mut hardware = Hardware::for_tests(&base.path().join("donnees"));
        hardware.sound = hardware
            .sound
            .simulated_at(&crate::hw::sound::tests::nabd_rs()?);
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let mut service = Service::connect(&daemon).await?;
        let command = |id: &str| {
            json!({
                "type": "command",
                "request_id": id,
                "sequence": [
                    {"audio": ["son.mp3"], "start": 2.5},
                    {"audio": ["absent.mp3", "son.mp3"], "start": 1, "cache": true},
                ],
            })
        };
        service.send(command("loin")).await?;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        service
            .send(json!({"type": "cancel", "request_id": "loin"}))
            .await?;
        let response = service.response("loin").await?;
        assert_eq!(response["status"], "canceled", "{response}");
        assert_eq!(response["position"]["sound"], 2, "{response}");
        let seconds = response["position"]["seconds"].as_f64().unwrap_or(0.0);
        assert!((1.1..2.2).contains(&seconds), "{response}");
        // The missing sound: an error, at the end of the last sound.
        service.send(command("fin")).await?;
        let response = service.response("fin").await?;
        assert_eq!(response["class"], "SoundError", "{response}");
        assert_eq!(response["position"], json!({"sound": 3, "seconds": 0.0}));
        Ok(())
    }

    /// The music of a phone (the Bluetooth speaker) is a message like a
    /// radio: an alert sent meanwhile waits for its end; cancelled (the
    /// bedtime, a phone paused), the alert plays at once.
    #[tokio::test]
    async fn alerte_attend_la_musique_d_un_telephone() -> Result<()> {
        let base = tempfile::tempdir()?;
        let mut hardware = Hardware::for_tests(&base.path().join("donnees"));
        // Half a second of 44.1 kHz stereo, then the end of the PCM; or a
        // phone that sends nothing (paused) for long.
        let reader = base.path().join("lecteur");
        std::fs::write(
            &reader,
            "#!/bin/sh\nif [ -e \"$0.muet\" ]; then sleep 30; else head -c 88200 /dev/zero; fi\n",
        )?;
        std::fs::set_permissions(&reader, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        hardware.sound = hardware
            .sound
            .simulated_at(&crate::hw::sound::tests::nabd_rs()?)
            .with_phone_reader(&[&reader.to_string_lossy()]);
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let mut service = Service::connect(&daemon).await?;
        let music = |id: &str| {
            json!({
                "type": "message",
                "request_id": id,
                "body": [{"audio": ["bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source"]}],
            })
        };
        let alert = |id: &str| json!({"type": "command", "request_id": id, "sequence": [{}]});
        let started = std::time::Instant::now();
        service.send(music("musique")).await?;
        service.send(alert("alerte")).await?;
        assert_eq!(service.response("musique").await?["status"], "ok");
        assert!(started.elapsed() >= Duration::from_millis(400));
        assert_eq!(service.response("alerte").await?["status"], "ok");
        // A phone paused: cancelled, the alert follows at once.
        std::fs::write(base_reader_muted(&reader), "")?;
        service.send(music("pause")).await?;
        service.send(alert("ensuite")).await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let cancelled = std::time::Instant::now();
        service
            .send(json!({"type": "cancel", "request_id": "pause"}))
            .await?;
        assert_eq!(service.response("pause").await?["status"], "canceled");
        assert_eq!(service.response("ensuite").await?["status"], "ok");
        assert!(cancelled.elapsed() < Duration::from_secs(5));
        Ok(())
    }

    fn base_reader_muted(reader: &std::path::Path) -> std::path::PathBuf {
        let mut muted = reader.as_os_str().to_owned();
        muted.push(".muet");
        muted.into()
    }

    #[tokio::test]
    async fn info_repond_pendant_une_lecture_en_file() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service.play_long("first").await?;
        assert_eq!(service.state().await?, "playing");
        // Queued behind the first one: queuing must not wait for it.
        service.play_long("second").await?;
        service
            .send(json!({"type": "info", "request_id": "info", "info_id": "weather"}))
            .await?;
        assert_eq!(service.response("info").await?["status"], "ok");
        Ok(())
    }

    /// The infos of a connection that closes are removed (pynab kept them
    /// for ever: a service stopped left its LEDs on); those of the other
    /// connections stay, and an info taken over by another connection
    /// stays with it.
    #[tokio::test]
    async fn infos_d_une_connexion_fermee_retirees() -> Result<()> {
        let daemon = Daemon::start().await?;
        let info = |id: &str| {
            json!({
                "type": "info", "request_id": id, "info_id": id,
                "animation": {"tempo": 25, "colors": [{"left": "ff0000"}]},
            })
        };
        let ids = || -> Vec<String> {
            daemon
                .nabd
                .shared()
                .info
                .iter()
                .map(|info| info.id.clone())
                .collect()
        };
        let mut kept = Service::connect(&daemon).await?;
        kept.send(info("meteo")).await?;
        kept.response("meteo").await?;
        let mut gone = Service::connect(&daemon).await?;
        gone.send(info("clignote")).await?;
        gone.response("clignote").await?;
        // Taken over by the other connection: it stays with that one.
        gone.send(info("meteo")).await?;
        gone.response("meteo").await?;
        kept.send(info("meteo")).await?;
        kept.response("meteo").await?;
        assert_eq!(ids(), ["meteo", "clignote"]);
        drop(gone);
        daemon.wait_connections(1).await?;
        assert_eq!(ids(), ["meteo"]);
        drop(kept);
        daemon.wait_connections(0).await?;
        assert!(ids().is_empty());
        Ok(())
    }

    /// The Unix socket of the third-party services: made open to all (a
    /// socket left there replaced), served as the TCP port is.
    #[tokio::test]
    async fn socket_des_services_tiers() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let daemon = Daemon::start().await?;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("nabd-applis.sock");
        std::fs::write(&path, "")?;
        let listener = applis_listener(&path).context("listener")?;
        let mode = std::fs::metadata(&path)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o666);
        let served = Arc::clone(&daemon.nabd);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let provenance = applis_provenance(&stream);
                tokio::spawn(Arc::clone(&served).serve(stream, provenance));
            }
        });
        let (reader, mut writer) = tokio::net::UnixStream::connect(&path).await?.into_split();
        let mut lines = BufReader::new(reader).lines();
        let greeting = tokio::time::timeout(PATIENCE, lines.next_line())
            .await??
            .context("closed")?;
        assert_eq!(serde_json::from_str::<Value>(&greeting)?["type"], "state");
        writer
            .write_all(b"{\"type\":\"info\",\"request_id\":\"u\",\"info_id\":\"unix\",\"animation\":{\"tempo\":25,\"colors\":[{\"left\":\"ff0000\"}]}}\r\n")
            .await?;
        let answer = tokio::time::timeout(PATIENCE, lines.next_line())
            .await??
            .context("closed")?;
        assert_eq!(serde_json::from_str::<Value>(&answer)?["status"], "ok");
        // This program is no third-party service: on this socket, it is a
        // third-party program all the same, never the owner. No house, no
        // music of a phone, no `file:` sound.
        for (id, audio) in [
            ("maison", "http://nas.local/son.mp3"),
            ("nom-court", "http://nas/son.mp3"),
            (
                "telephone",
                "bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source",
            ),
            ("fichier", "file:son.mp3"),
        ] {
            let command =
                json!({"type": "command", "request_id": id, "sequence": [{"audio": [audio]}]});
            writer
                .write_all(format!("{command}\r\n").as_bytes())
                .await?;
            let response = loop {
                let line = tokio::time::timeout(PATIENCE, lines.next_line())
                    .await??
                    .context("closed")?;
                let received: Value = serde_json::from_str(&line)?;
                if received["type"] == "response" && received["request_id"] == id {
                    break received;
                }
            };
            assert_eq!(response["class"], "SoundError", "{audio}: {response}");
        }
        // A folder that does not exist: no socket, nabd goes on.
        assert!(applis_listener(&directory.path().join("absent/x.sock")).is_none());
        Ok(())
    }

    /// The provenance of a connection on the socket of the third-party
    /// services: a third-party program without sounds of its own when its
    /// credentials name no third-party service (this test), never nabz.
    #[tokio::test]
    async fn provenance_par_la_socket() -> Result<()> {
        let (near, _far) = tokio::net::UnixStream::pair()?;
        let provenance = applis_provenance(&near);
        assert_eq!(provenance, Provenance::Appli { sounds: None });
        assert_eq!(provenance.reach(), crate::hw::fetch::Reach::Internet);
        assert_eq!(provenance.sounds(), None);
        assert_eq!(Provenance::Nabz.reach(), crate::hw::fetch::Reach::House);
        assert_eq!(Provenance::Nabz.sounds(), None);
        let recognised = Provenance::Appli {
            sounds: Some("/var/lib/private/nabz-appli-a/sons".into()),
        };
        assert_eq!(recognised.reach(), crate::hw::fetch::Reach::Internet);
        Ok(())
    }

    /// The sounds `file:` of a third-party service: played from the folder
    /// of the service at the other end, never from another's; on TCP (no
    /// folder), not found. A sound found plays ("ok": the fake decoder
    /// reads nothing), one not found answers SoundError.
    #[tokio::test]
    async fn sons_d_un_service_tiers() -> Result<()> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let mut hardware = Hardware::for_tests(base.path());
        hardware.sound = crate::hw::sound::Sound::with_programs(&["true"], &["true"]);
        let folders = tempfile::tempdir()?;
        for name in ["a", "b"] {
            std::fs::create_dir(folders.path().join(name))?;
            std::fs::write(folders.path().join(format!("{name}/{name}.mp3")), b"")?;
        }
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let connect = |name: &str| {
            let (near, far) = tokio::io::duplex(64 * 1024);
            let sounds = folders.path().join(name);
            let provenance = Provenance::Appli {
                sounds: Some(sounds),
            };
            tokio::spawn(Arc::clone(&daemon.nabd).serve(far, provenance));
            let (reader, writer) = tokio::io::split(near);
            (BufReader::new(reader).lines(), writer)
        };
        let mut tcp = Service::connect(&daemon).await?;
        let mut a = connect("a");
        let mut b = connect("b");
        let command = |id: &str, audio: &str| json!({"type": "command", "request_id": id, "sequence": [{"audio": [audio]}]});
        async fn answer<R, W>(
            (lines, writer): &mut (Lines<BufReader<R>>, W),
            packet: Value,
        ) -> Result<Value>
        where
            R: AsyncRead + Unpin,
            W: AsyncWrite + Unpin,
        {
            writer.write_all(format!("{packet}\r\n").as_bytes()).await?;
            loop {
                let line = tokio::time::timeout(PATIENCE, lines.next_line())
                    .await??
                    .context("closed")?;
                let received: Value = serde_json::from_str(&line)?;
                if received["type"] == "response" && received["request_id"] == packet["request_id"]
                {
                    return Ok(received);
                }
            }
        }
        assert_eq!(
            answer(&mut a, command("1", "file:a.mp3")).await?["status"],
            "ok"
        );
        assert_eq!(
            answer(&mut b, command("2", "file:b.mp3")).await?["status"],
            "ok"
        );
        for (id, audio) in [
            ("3", "file:b.mp3"),
            ("4", "file:../b/b.mp3"),
            ("5", "file:absent.mp3"),
        ] {
            let response = answer(&mut a, command(id, audio)).await?;
            assert_eq!(response["class"], "SoundError", "{audio}: {response}");
        }
        tcp.send(command("6", "file:a.mp3")).await?;
        assert_eq!(tcp.response("6").await?["class"], "SoundError");
        Ok(())
    }

    /// A connection holds MAX_INFOS_PER_CONNECTION infos at most: one more
    /// is refused (`MalformedPacket`), nothing changed; one replaced or
    /// removed is still accepted, and another connection is not limited.
    #[tokio::test]
    async fn infos_bornees_par_connexion() -> Result<()> {
        let daemon = Daemon::start().await?;
        let info = |id: &str| {
            json!({
                "type": "info", "request_id": id, "info_id": id,
                "animation": {"tempo": 25, "colors": [{"left": "ff0000"}]},
            })
        };
        let mut greedy = Service::connect(&daemon).await?;
        for index in 0..MAX_INFOS_PER_CONNECTION {
            let id = format!("i{index}");
            greedy.send(info(&id)).await?;
            assert_eq!(greedy.response(&id).await?["status"], "ok", "{id}");
        }
        greedy.send(info("de-trop")).await?;
        let refused = greedy.response("de-trop").await?;
        assert_eq!(refused["status"], "error");
        assert_eq!(refused["class"], "MalformedPacket");
        assert_eq!(daemon.nabd.shared().info.len(), MAX_INFOS_PER_CONNECTION);
        // Replaced, removed then added again: accepted.
        greedy.send(info("i0")).await?;
        assert_eq!(greedy.response("i0").await?["status"], "ok");
        greedy
            .send(json!({"type": "info", "request_id": "retrait", "info_id": "i1"}))
            .await?;
        assert_eq!(greedy.response("retrait").await?["status"], "ok");
        greedy.send(info("de-trop")).await?;
        assert_eq!(greedy.response("de-trop").await?["status"], "ok");
        // Taking over the info of another connection counts too.
        let mut other = Service::connect(&daemon).await?;
        other.send(info("autre")).await?;
        assert_eq!(other.response("autre").await?["status"], "ok");
        greedy.send(info("autre")).await?;
        assert_eq!(greedy.response("autre").await?["class"], "MalformedPacket");
        Ok(())
    }

    /// The queue of the idle worker holds MAX_QUEUED packets at most: one
    /// more is refused (`QueueFull`), the queue unchanged; once it drains,
    /// a packet is accepted again.
    #[tokio::test]
    async fn file_bornee() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut player = Service::connect(&daemon).await?;
        let empty = |id: &str| json!({"type": "command", "request_id": id, "sequence": []});
        player.play_long("long").await?;
        assert_eq!(player.state().await?, "playing");
        // Packets of a closed connection: skipped when their turn comes.
        let orphan = Map::from_iter([
            ("type".to_owned(), json!("command")),
            ("sequence".to_owned(), json!([])),
        ]);
        for _ in 0..MAX_QUEUED {
            daemon.nabd.enqueue(Queued::new(orphan.clone(), 999));
        }
        player.send(empty("de-trop")).await?;
        let refused = player.response("de-trop").await?;
        assert_eq!(refused["status"], "error");
        assert_eq!(refused["class"], "QueueFull");
        assert_eq!(daemon.nabd.shared().queue.len(), MAX_QUEUED);
        player
            .send(json!({"type": "cancel", "request_id": "long"}))
            .await?;
        assert_eq!(player.state().await?, "idle");
        assert!(daemon.nabd.shared().queue.is_empty());
        player.send(empty("ensuite")).await?;
        assert_eq!(player.response("ensuite").await?["status"], "ok");
        Ok(())
    }

    /// The colours of an info: `rrggbb`, `#rrggbb`, `0xrrggbb`, or off
    /// (`null`, `""`); anything else is refused (`MalformedPacket`), not
    /// shown black.
    #[tokio::test]
    async fn couleurs_des_infos() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        let info = |id: &str, colour: Value| {
            json!({
                "type": "info", "request_id": id, "info_id": "essai",
                "animation": {"tempo": 25, "colors": [{"left": colour, "center": "00ff00"}]},
            })
        };
        for (id, colour) in [
            ("nu", json!("ff0000")),
            ("diese", json!("#ff0000")),
            ("prefixe", json!("0xff0000")),
            ("nul", Value::Null),
            ("vide", json!("")),
        ] {
            service.send(info(id, colour)).await?;
            assert_eq!(service.response(id).await?["status"], "ok", "{id}");
        }
        for (id, colour) in [
            ("palette", json!(15)),
            ("nom", json!("orange")),
            ("trop-long", json!("1000000")),
            ("court", json!("#fff")),
        ] {
            service.send(info(id, colour)).await?;
            let answer = service.response(id).await?;
            assert_eq!(answer["status"], "error", "{id}");
            assert_eq!(answer["class"], "MalformedPacket", "{id}");
        }
        Ok(())
    }

    /// A service subscribed to the voice commands and the button.
    async fn voice_listener(daemon: &Daemon) -> Result<Service> {
        let mut service = Service::connect(daemon).await?;
        service
            .send(json!({"type": "mode", "mode": "idle", "events": ["asr/*", "button"], "request_id": "idle"}))
            .await?;
        assert_eq!(service.response("idle").await?["status"], "ok");
        Ok(service)
    }

    /// The packets up to the next one matching `last`, included.
    async fn packets_until(
        service: &mut Service,
        last: impl Fn(&Value) -> bool,
    ) -> Result<Vec<Value>> {
        let mut packets = Vec::new();
        loop {
            let packet = service.wait_for(|_| true).await?;
            let done = last(&packet);
            packets.push(packet);
            if done {
                return Ok(packets);
            }
        }
    }

    #[tokio::test]
    async fn commande_vocale_comprise() -> Result<()> {
        let kws = voice::tests::fake(r#"{"class":"meteo_demain","probability":0.9}"#);
        let daemon = Daemon::start_with(Some(kws)).await?;
        let mut service = voice_listener(&daemon).await?;
        daemon.nabd.button_event("down");
        daemon.nabd.button_event("hold");
        assert_eq!(service.state().await?, "recording");
        daemon.nabd.button_event("up");
        let packets = packets_until(&mut service, |packet| packet["type"] == "asr_event").await?;
        let event = packets.last().context("no packet")?;
        assert_eq!(event["nlu"]["intent"], "nabweatherd/forecast");
        let tomorrow = jiff::Zoned::now().date().tomorrow()?.to_string();
        assert_eq!(
            event["nlu"]["date"]
                .as_str()
                .and_then(|date| date.get(..10)),
            Some(tomorrow.as_str())
        );
        assert!(event["time"].is_number());
        // Idle before the event; hold and up were for the voice only.
        assert!(
            packets
                .iter()
                .any(|packet| packet["type"] == "state" && packet["state"] == "idle")
        );
        let buttons: Vec<&Value> = packets
            .iter()
            .filter(|packet| packet["type"] == "button_event")
            .collect();
        assert!(buttons.is_empty(), "{buttons:?}");
        assert_eq!(daemon.nabd.state(), State::Idle);
        assert!(daemon.nabd.shared().listening.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn bouton_relache_pendant_le_son_d_ecoute() -> Result<()> {
        let kws = voice::tests::fake(r#"{"class":"radio","probability":0.8}"#);
        let daemon = Daemon::start_with(Some(kws)).await?;
        let mut service = voice_listener(&daemon).await?;
        // Released before the recording starts: it still ends (pynab:
        // asr_stop_requested), well before the 5 s limit.
        let started = std::time::Instant::now();
        daemon.nabd.button_event("hold");
        daemon.nabd.button_event("up");
        let event = service
            .wait_for(|packet| packet["type"] == "asr_event")
            .await?;
        assert_eq!(event["nlu"], json!({"intent": "nabradio/play"}));
        assert!(started.elapsed() < voice::MAX_RECORDING);
        Ok(())
    }

    #[tokio::test]
    async fn commande_vocale_pas_comprise() -> Result<()> {
        for answer in [
            r#"{"class":"meteo","probability":0.3}"#,
            r#"{"class":"autre","probability":0.99}"#,
            "not json",
        ] {
            let daemon = Daemon::start_with(Some(voice::tests::fake(answer))).await?;
            let mut service = voice_listener(&daemon).await?;
            daemon.nabd.button_event("hold");
            assert_eq!(service.state().await?, "recording");
            daemon.nabd.button_event("up");
            assert_eq!(service.state().await?, "idle", "{answer}");
            let event = tokio::time::timeout(
                Duration::from_millis(300),
                service.wait_for(|packet| packet["type"] == "asr_event"),
            )
            .await;
            assert!(event.is_err(), "{answer}: {event:?}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn appui_long_sans_reconnaissance_va_aux_services() -> Result<()> {
        // Not installed: hold is a button event, as before.
        let daemon = Daemon::start().await?;
        let mut service = voice_listener(&daemon).await?;
        daemon.nabd.button_event("hold");
        let event = service
            .wait_for(|packet| packet["type"] == "button_event")
            .await?;
        assert_eq!(event["event"], "hold");
        // Installed, but the rabbit is playing: the same.
        let kws = voice::tests::fake(r#"{"class":"heure","probability":0.9}"#);
        let daemon = Daemon::start_with(Some(kws)).await?;
        let mut service = voice_listener(&daemon).await?;
        service.play_long("long").await?;
        assert_eq!(service.state().await?, "playing");
        daemon.nabd.button_event("hold");
        daemon.nabd.button_event("up");
        let packets = packets_until(&mut service, |packet| packet["event"] == "up").await?;
        assert!(packets.iter().any(|packet| packet["event"] == "hold"));
        assert_eq!(daemon.nabd.state(), State::Playing);
        Ok(())
    }

    #[tokio::test]
    async fn prise_du_micro_au_repos() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut page = Service::connect(&daemon).await?;
        page.send(json!({"type": "mic_test", "request_id": "m", "step": "silence", "capture": 23, "boost": 1}))
            .await?;
        assert_eq!(page.state().await?, "recording");
        let packets = packets_until(&mut page, |packet| packet["request_id"] == "m").await?;
        let answer = packets.last().context("no answer")?;
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(answer["levels"]["channels"][0]["rms_dbfs"], -60);
        assert_eq!(
            answer["gains"],
            json!({"capture": [23, 23], "boost": [1, 1]})
        );
        // Idle again before the answer.
        assert!(
            packets
                .iter()
                .any(|packet| packet["type"] == "state" && packet["state"] == "idle")
        );
        assert_eq!(daemon.nabd.state(), State::Idle);
        assert_eq!(
            daemon.nabd.micro.gains().await?,
            crate::micro::Gains::both(39, 3)
        );
        Ok(())
    }

    #[tokio::test]
    async fn prise_du_micro_refusee_hors_repos() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut page = Service::connect(&daemon).await?;
        page.play_long("long").await?;
        assert_eq!(page.state().await?, "playing");
        page.send(json!({"type": "mic_test", "request_id": "m", "step": "speech"}))
            .await?;
        let answer = page.response("m").await?;
        assert_eq!(answer["class"], "StateError");
        assert_eq!(answer["message"], "Nabaztag is busy (playing)");
        assert_eq!(daemon.nabd.state(), State::Playing);
        page.send(json!({"type": "mic_test", "request_id": "bad", "step": "speech", "capture": 99, "boost": 1}))
            .await?;
        assert_eq!(page.response("bad").await?["class"], "MalformedPacket");
        Ok(())
    }

    #[tokio::test]
    async fn signature_du_morceau_au_repos() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "song_signature", "request_id": "s"}))
            .await?;
        assert_eq!(service.state().await?, "recording");
        let packets = packets_until(&mut service, |packet| packet["request_id"] == "s").await?;
        let answer = packets.last().context("no answer")?;
        assert_eq!(answer["status"], "ok", "{answer}");
        // The fake microphone: 64 000 bytes of silence, 16 000 frames, 1 s.
        assert_eq!(answer["samplems"], 1000);
        assert_eq!(answer["peaks"], 0);
        let uri = answer["signature"].as_str().context("no signature")?;
        assert!(uri.starts_with(crate::signature::URI_PREFIX), "{uri}");
        assert!(
            packets
                .iter()
                .any(|packet| packet["type"] == "state" && packet["state"] == "idle")
        );
        assert_eq!(daemon.nabd.state(), State::Idle);
        Ok(())
    }

    #[tokio::test]
    async fn signature_du_morceau_refusee_hors_repos() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service.play_long("long").await?;
        assert_eq!(service.state().await?, "playing");
        service
            .send(json!({"type": "song_signature", "request_id": "s"}))
            .await?;
        let answer = service.response("s").await?;
        assert_eq!(answer["class"], "StateError");
        assert_eq!(answer["state"], "playing");
        assert_eq!(daemon.nabd.state(), State::Playing);
        Ok(())
    }

    #[tokio::test]
    async fn reglage_du_micro() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut page = Service::connect(&daemon).await?;
        // Nothing applied yet: nothing to restore.
        page.send(json!({"type": "mic_restore", "request_id": "r0"}))
            .await?;
        let answer = page.response("r0").await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(answer["restored"], false);
        // No mixerd in the test: mixer.conf is written, the answer says
        // mixerd was not reloaded.
        page.send(json!({"type": "mic_apply", "request_id": "a", "capture": 31, "boost": 2, "channel": 0}))
            .await?;
        let answer = page.response("a").await?;
        assert_eq!(answer["class"], "MicrophoneError");
        assert!(
            answer["message"]
                .as_str()
                .is_some_and(|m| m.contains("mixerd")),
            "{answer}"
        );
        assert_eq!(daemon.nabd.micro.channel().get(), 0);
        page.send(json!({"type": "mic_apply", "request_id": "b", "capture": 31, "boost": 2}))
            .await?;
        assert_eq!(page.response("b").await?["class"], "MalformedPacket");
        // Restored (no mixerd to tell), then nothing more to restore.
        page.send(json!({"type": "mic_restore", "request_id": "r1"}))
            .await?;
        assert_eq!(page.response("r1").await?["class"], "MicrophoneError");
        assert_eq!(daemon.nabd.micro.channel().get(), 1);
        page.send(json!({"type": "mic_restore", "request_id": "r2"}))
            .await?;
        let answer = page.response("r2").await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(answer["restored"], false);
        Ok(())
    }

    /// Bass and treble: said, set within bounds (the test player keeps
    /// them in memory only), refused out of bounds, said again.
    #[tokio::test]
    async fn basses_et_aigus() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut page = Service::connect(&daemon).await?;
        page.send(json!({"type": "tone", "request_id": "t0"}))
            .await?;
        let answer = page.response("t0").await?;
        assert_eq!(
            (
                answer["status"].clone(),
                answer["bass"].clone(),
                answer["treble"].clone()
            ),
            (json!("ok"), json!(0), json!(0)),
            "{answer}"
        );
        page.send(json!({"type": "tone", "request_id": "t1", "bass": 4, "treble": -6}))
            .await?;
        let answer = page.response("t1").await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(
            daemon.nabd.hw.sound.tone().get(),
            Tone {
                bass: 4,
                treble: -6
            }
        );
        for (id, refused) in [
            (
                "t2",
                json!({"type": "tone", "request_id": "t2", "bass": 7, "treble": 0}),
            ),
            ("t3", json!({"type": "tone", "request_id": "t3", "bass": 1})),
            (
                "t4",
                json!({"type": "tone", "request_id": "t4", "bass": "1", "treble": 0}),
            ),
        ] {
            page.send(refused).await?;
            assert_eq!(page.response(id).await?["class"], "MalformedPacket", "{id}");
        }
        page.send(json!({"type": "tone", "request_id": "t5"}))
            .await?;
        let answer = page.response("t5").await?;
        assert_eq!(
            (answer["bass"].clone(), answer["treble"].clone()),
            (json!(4), json!(-6))
        );
        Ok(())
    }

    /// `gestalt` tells whether the hardware is simulated: then a 2022 rabbit
    /// with no microphone or supply and with its ears at 0, which never
    /// halts or reboots the machine, and no network check.
    #[tokio::test]
    async fn gestalt_tells_of_the_simulation() -> Result<()> {
        let gestalt = json!({"type": "gestalt", "request_id": "g"});
        let daemon = Daemon::start().await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        assert_eq!(answer["hardware"]["simulated"], json!(false), "{answer}");
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let crate::hw::Opened { hw, model, .. } = Hardware::simulated();
        assert_eq!((hw.power.halt, hw.power.reboot), ("true", "true"));
        let daemon = Daemon::start_on(hw, model, None, micro, base).await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        let hardware = &answer["hardware"];
        assert_eq!(
            [
                &hardware["simulated"],
                &hardware["model"],
                &hardware["sound_input"]
            ],
            [&json!(true), &json!("2022_NFC"), &json!(false)],
            "{answer}"
        );
        assert!(hardware.get("supply").is_none(), "{answer}");
        assert_eq!(
            [&hardware["left_ear_status"], &hardware["right_ear_status"]],
            [&json!("ok (position=0)"); 2],
            "{answer}"
        );
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let crate::hw::Opened { model, .. } = Hardware::simulated();
        let nabd = Nabd::new(Hardware::for_tests(base.path()), None, model, None, micro);
        assert_eq!(nabd.network_interface, None);
        Ok(())
    }

    /// A daemon on the simulated hardware, its button, ears, tag reader and
    /// accelerometer wired to it as in main.rs.
    async fn simulated_daemon() -> Result<Daemon> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let crate::hw::Opened {
            hw,
            reader,
            model,
            mut button_events,
            mut ears_moved,
            mut tags,
            mut gestures,
            ..
        } = Hardware::simulated();
        let nabd = Nabd::build(hw, reader, model, None, None, micro);
        let daemon = Daemon::serve(nabd, base).await?;
        let nabd = Arc::clone(&daemon.nabd);
        tokio::spawn(async move {
            while let Some(gesture) = gestures.recv().await {
                nabd.gesture_event(gesture);
            }
        });
        let nabd = Arc::clone(&daemon.nabd);
        tokio::spawn(async move {
            while let Some(detection) = tags.recv().await {
                nabd.rfid_event(detection);
            }
        });
        let nabd = Arc::clone(&daemon.nabd);
        tokio::spawn(async move {
            while let Some(event) = button_events.recv().await {
                nabd.button_event(event);
            }
        });
        let nabd = Arc::clone(&daemon.nabd);
        tokio::spawn(async move {
            while let Some(ear) = ears_moved.recv().await {
                nabd.ear_moved(ear);
            }
        });
        Ok(daemon)
    }

    /// The `sim` packet: refused on a rabbit, checked, then the button's
    /// gestures come from its reading (two clicks in a row: a double
    /// click), and an ear moved by hand is detected again.
    #[tokio::test]
    async fn hands_on_the_simulated_rabbit() -> Result<()> {
        let click = json!({"type": "sim", "request_id": "c", "button": "click"});
        let daemon = Daemon::start().await?;
        let answer = nabclient::request(&daemon.address.to_string(), &click, PATIENCE).await?;
        assert_eq!(answer["class"], "NotSimulated", "{answer}");

        let daemon = simulated_daemon().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "mode", "mode": "idle", "events": ["button", "ears"], "request_id": "idle"}))
            .await?;
        service.response("idle").await?;
        service
            .send(json!({"type": "sim", "request_id": "bad", "ear": "left", "position": 17}))
            .await?;
        assert_eq!(service.response("bad").await?["class"], "MalformedPacket");
        service.send(click.clone()).await?;
        service.send(click).await?;
        assert_eq!(
            button_until(&mut service, "double_click", 2).await?,
            ["down", "up", "down", "up", "double_click"]
        );
        // Down, then up once the hold came, 2 s later.
        service
            .send(json!({"type": "sim", "request_id": "d", "button": "down"}))
            .await?;
        assert_eq!(
            button_until(&mut service, "hold", 1).await?,
            ["down", "hold"]
        );
        service
            .send(json!({"type": "sim", "request_id": "u", "button": "up"}))
            .await?;
        assert_eq!(button_until(&mut service, "up", 1).await?, ["up"]);

        // From 13, a detection is quick: the gap, and back.
        service
            .send(json!({"type": "sim", "request_id": "e", "ear": "left", "position": 13}))
            .await?;
        assert_eq!(service.response("e").await?["status"], "ok");
        service
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        let answer = service.response("g").await?;
        assert_eq!(
            answer["hardware"]["left_ear_status"], "ok (position unknown)",
            "{answer}"
        );
        let event = service
            .wait_for(|packet| packet["type"] == "ears_event")
            .await?;
        assert_eq!((&event["left"], &event["right"]), (&json!(13), &json!(0)));
        Ok(())
    }

    /// The button events a service gets, in order, until `last` and
    /// `answers` answers, all "ok" (the answers and the events, which
    /// come from the reading thread, are not ordered between them).
    async fn button_until(service: &mut Service, last: &str, answers: usize) -> Result<Vec<Value>> {
        let mut events = Vec::new();
        let mut statuses = Vec::new();
        while events.last() != Some(&json!(last)) || statuses.len() < answers {
            let packet = service
                .wait_for(|packet| packet["type"] == "button_event" || packet["type"] == "response")
                .await?;
            if packet["type"] == "response" {
                statuses.push(packet["status"].clone());
            } else {
                events.push(packet["event"].clone());
            }
        }
        assert_eq!(statuses, vec![json!("ok"); answers]);
        Ok(events)
    }

    /// Without its button (its thread did not start), the simulated rabbit
    /// answers `sim button` packets with an error, and still takes hands on
    /// its ears.
    #[tokio::test]
    async fn sim_without_the_button() -> Result<()> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let crate::hw::Opened { mut hw, model, .. } = Hardware::simulated();
        hw.button = None;
        let daemon = Daemon::start_on(hw, model, None, micro, base).await?;
        let address = daemon.address.to_string();
        let click = json!({"type": "sim", "request_id": "c", "button": "click"});
        let answer = nabclient::request(&address, &click, PATIENCE).await?;
        assert_eq!(answer["class"], "ButtonUnavailable", "{answer}");
        let ear = json!({"type": "sim", "request_id": "e", "ear": "right", "position": 3});
        let answer = nabclient::request(&address, &ear, PATIENCE).await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        Ok(())
    }

    /// The gesture events a service got before the answer to `request_id`.
    async fn gestures_before(service: &mut Service, request_id: &str) -> Result<Vec<Value>> {
        let mut gestures = Vec::new();
        loop {
            let packet = service
                .wait_for(|p| p["type"] == "gesture_event" || p["request_id"] == request_id)
                .await?;
            if packet["type"] == "response" {
                return Ok(gestures);
            }
            gestures.push(packet["gesture"].clone());
        }
    }

    /// Gestures made on the simulated rabbit: to the services that asked
    /// for them only (the others, as before), checked, none while asleep;
    /// `gestalt` tells of the accelerometer.
    #[tokio::test]
    async fn gestures_on_the_simulated_rabbit() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let mut gestures = Service::connect(&daemon).await?;
        gestures
            .send(json!({"type": "mode", "mode": "idle", "events": ["gesture"], "request_id": "idle"}))
            .await?;
        gestures.response("idle").await?;
        let mut old = Service::connect(&daemon).await?;
        old.send(json!({"type": "mode", "mode": "idle", "events": ["button", "ears"], "request_id": "idle"}))
            .await?;
        old.response("idle").await?;

        gestures
            .send(json!({"type": "sim", "request_id": "l", "gesture": "tilt_left"}))
            .await?;
        assert_eq!(gestures.response("l").await?["status"], "ok");
        let event = gestures
            .wait_for(|packet| packet["type"] == "gesture_event")
            .await?;
        assert_eq!(event["gesture"], "tilt_left", "{event}");
        assert!(event["time"].is_number(), "{event}");
        old.send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(gestures_before(&mut old, "g").await?, Vec::<Value>::new());

        for (request_id, bad) in [
            (
                "hidden",
                json!({"type": "sim", "request_id": "hidden", "gesture": "upside_down"}),
            ),
            (
                "unknown",
                json!({"type": "sim", "request_id": "unknown", "gesture": "shake"}),
            ),
            (
                "number",
                json!({"type": "sim", "request_id": "number", "gesture": 1}),
            ),
            (
                "two",
                json!({"type": "sim", "request_id": "two", "gesture": "tap", "button": "click"}),
            ),
        ] {
            gestures.send(bad).await?;
            let answer = gestures.response(request_id).await?;
            assert_eq!(answer["class"], "MalformedPacket", "{answer}");
        }

        gestures
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        let answer = gestures.response("g").await?;
        assert_eq!(
            answer["hardware"]["accelerometer"],
            json!({"gravity": null}),
            "{answer}"
        );

        gestures
            .send(json!({"type": "sleep", "request_id": "s"}))
            .await?;
        assert_eq!(gestures.response("s").await?["status"], "ok");
        assert_eq!(gestures.state().await?, "asleep");
        gestures
            .send(json!({"type": "sim", "request_id": "t", "gesture": "double_tap"}))
            .await?;
        assert_eq!(
            gestures_before(&mut gestures, "t").await?,
            Vec::<Value>::new()
        );
        gestures
            .send(json!({"type": "gestalt", "request_id": "g2"}))
            .await?;
        assert_eq!(
            gestures_before(&mut gestures, "g2").await?,
            Vec::<Value>::new()
        );
        Ok(())
    }

    /// The asr_events a service got before the answer to `request_id`.
    async fn asr_before(service: &mut Service, request_id: &str) -> Result<Vec<Value>> {
        let mut asr = Vec::new();
        loop {
            let packet = service
                .wait_for(|p| p["type"] == "asr_event" || p["request_id"] == request_id)
                .await?;
            if packet["type"] == "response" {
                return Ok(asr);
            }
            asr.push(packet["nlu"].clone());
        }
    }

    /// A gesture chosen on the Rabbit page does its action: after its
    /// gesture_event, the asr_event of the voice command of the same word,
    /// to the services of that word; a gesture without action, or with an
    /// action or a name this version does not know, sends none.
    #[tokio::test]
    async fn gesture_actions_on_the_simulated_rabbit() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let rows = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(gesture, action)| ((*gesture).to_owned(), (*action).to_owned()))
                .collect()
        };
        daemon.nabd.set_gestures(&rows(&[
            ("tap", "heure"),
            ("tilt_left", "meteo_demain"),
            ("tilt_right", "temperature_de_demain"),
            ("shake", "heure"),
        ]));
        let mut clock = Service::connect(&daemon).await?;
        clock
            .send(json!({"type": "mode", "mode": "idle", "events": ["asr/nabclockd", "asr/nabweatherd"], "request_id": "idle"}))
            .await?;
        clock.response("idle").await?;
        let mut watcher = Service::connect(&daemon).await?;
        watcher
            .send(json!({"type": "mode", "mode": "idle", "events": ["gesture"], "request_id": "idle"}))
            .await?;
        watcher.response("idle").await?;

        watcher
            .send(json!({"type": "sim", "request_id": "t", "gesture": "tap"}))
            .await?;
        let event = watcher
            .wait_for(|packet| packet["type"] == "gesture_event")
            .await?;
        assert_eq!(event["gesture"], "tap");
        let asr = clock
            .wait_for(|packet| packet["type"] == "asr_event")
            .await?;
        assert_eq!(asr["nlu"], json!({"intent": "nabclockd/clock"}), "{asr}");
        assert_eq!(asr["time"], event["time"], "{asr}");
        // Tapped again at once (nothing seems to happen yet): the gesture
        // is sent, its action not done twice.
        watcher
            .send(json!({"type": "sim", "request_id": "t2", "gesture": "tap"}))
            .await?;
        let event = watcher
            .wait_for(|packet| packet["type"] == "gesture_event")
            .await?;
        assert_eq!(event["gesture"], "tap");
        clock
            .send(json!({"type": "gestalt", "request_id": "t2"}))
            .await?;
        assert_eq!(asr_before(&mut clock, "t2").await?, Vec::<Value>::new());
        // As if GESTURE_REFRACTORY had passed.
        daemon.nabd.shared().gesture_acted = None;

        watcher
            .send(json!({"type": "sim", "request_id": "l", "gesture": "tilt_left"}))
            .await?;
        let asr = clock
            .wait_for(|packet| packet["type"] == "asr_event")
            .await?;
        assert_eq!(asr["nlu"]["intent"], "nabweatherd/forecast", "{asr}");
        let tomorrow = jiff::Zoned::now().date().tomorrow()?.to_string();
        assert!(
            asr["nlu"]["date"]
                .as_str()
                .is_some_and(|date| date.starts_with(&tomorrow)),
            "{asr}"
        );
        // The watcher of the gestures asked for no asr_event.
        watcher
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(asr_before(&mut watcher, "g").await?, Vec::<Value>::new());

        // Without action (unknown, or none chosen): the gesture, nothing more.
        for gesture in ["tilt_right", "double_tap"] {
            watcher
                .send(json!({"type": "sim", "request_id": gesture, "gesture": gesture}))
                .await?;
            let event = watcher
                .wait_for(|packet| packet["type"] == "gesture_event")
                .await?;
            assert_eq!(event["gesture"], gesture);
            clock
                .send(json!({"type": "gestalt", "request_id": gesture}))
                .await?;
            assert_eq!(asr_before(&mut clock, gesture).await?, Vec::<Value>::new());
        }

        // Asleep: nothing at all.
        clock
            .send(json!({"type": "sleep", "request_id": "s"}))
            .await?;
        assert_eq!(clock.response("s").await?["status"], "ok");
        // The sleep is queued: asleep once nabd says so.
        while clock.state().await? != "asleep" {}
        watcher
            .send(json!({"type": "sim", "request_id": "z", "gesture": "tap"}))
            .await?;
        watcher.response("z").await?;
        clock
            .send(json!({"type": "gestalt", "request_id": "after"}))
            .await?;
        assert_eq!(asr_before(&mut clock, "after").await?, Vec::<Value>::new());
        Ok(())
    }

    /// A gesture does its action while idle only, as a voice command.
    #[test]
    fn gesture_action_while_idle_only() {
        let shared = |state: State| Shared {
            state,
            connections: BTreeMap::new(),
            interactive: None,
            queue: VecDeque::new(),
            info: Vec::new(),
            ears: [None; 2],
            playing: None,
            running: true,
            ears_moved: None,
            listening: None,
            gesture_actions: BTreeMap::from([("tap", "heure")]),
            gesture_acted: None,
        };
        assert_eq!(shared(State::Idle).gesture_action("tap"), Some("heure"));
        assert_eq!(shared(State::Idle).gesture_action("double_tap"), None);
        for busy in [
            State::Asleep,
            State::Playing,
            State::Recording,
            State::Interactive,
        ] {
            assert_eq!(shared(busy).gesture_action("tap"), None, "{busy:?}");
        }
        // The button held for a voice command, not recording yet.
        let mut listening = shared(State::Idle);
        listening.listening = Some(CancellationToken::new());
        assert_eq!(listening.gesture_action("tap"), None);
        // An interactive service, its state not set yet.
        let mut interactive = shared(State::Idle);
        let (commands, _) = mpsc::unbounded_channel();
        interactive.interactive = Some(Interactive {
            connection: 1,
            events: Vec::new(),
            commands,
            cancel: CancellationToken::new(),
        });
        assert_eq!(interactive.gesture_action("tap"), None);
        // Once done, not again within GESTURE_REFRACTORY.
        let mut idle = shared(State::Idle);
        assert_eq!(idle.gesture_action("tap"), Some("heure"));
        assert_eq!(idle.gesture_action("tap"), None);
        idle.gesture_acted = std::time::Instant::now().checked_sub(GESTURE_REFRACTORY);
        assert_eq!(idle.gesture_action("tap"), Some("heure"));
    }

    /// At start, a setting is read until it is: 1 s, 2, 4, 8, then every
    /// 10 s, never given up.
    #[tokio::test]
    async fn read_at_start_until_read() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let nabd = &daemon.nabd;
        let mut failures = 7;
        let mut pauses = Vec::new();
        nabd.read_until_read(
            Slot::Gestures,
            || {
                let read = if failures == 0 {
                    Ok(Setting::Gestures(vec![("tap".into(), "heure".into())]))
                } else {
                    failures -= 1;
                    Err(anyhow::anyhow!("connection to PostgreSQL"))
                };
                std::future::ready(read)
            },
            |wait| {
                pauses.push(wait.as_secs());
                std::future::ready(())
            },
        )
        .await;
        assert_eq!(pauses, [1, 2, 4, 8, 10, 10, 10]);
        assert_eq!(nabd.shared().gesture_actions.get("tap"), Some(&"heure"));
        Ok(())
    }

    /// A read at start slower than a `config-update` of the same slot does
    /// not undo it; a failing one stops once the update read it.
    #[tokio::test]
    async fn read_at_start_gives_way() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let nabd = &daemon.nabd;
        let newer = || Setting::Gestures(vec![("tap".into(), "heure".into())]);
        nabd.read_until_read(
            Slot::Gestures,
            || {
                // The page saved meanwhile.
                nabd.updated(Slot::Gestures, newer());
                std::future::ready(Ok(Setting::Gestures(Vec::new())))
            },
            |_| std::future::ready(()),
        )
        .await;
        assert_eq!(nabd.shared().gesture_actions.get("tap"), Some(&"heure"));
        let mut reads = 0;
        nabd.read_until_read(
            Slot::Climate,
            || {
                reads += 1;
                std::future::ready(Err(anyhow::anyhow!("connection to PostgreSQL")))
            },
            |_| {
                nabd.updated(Slot::Climate, Setting::Climate(Default::default()));
                std::future::ready(())
            },
        )
        .await;
        assert_eq!(reads, 1);
        for slot in Slot::ALL {
            assert_eq!(Slot::of(slot.name()), Some(slot));
        }
        assert_eq!(Slot::of("gesture_tuning"), Some(Slot::GestureTuning));
        assert_eq!(Slot::of("other"), None);
        // Applied on a rabbit without the chip: nothing to tune.
        nabd.updated(
            Slot::GestureTuning,
            Setting::GestureTuning(nabclient::gestures::Tuning::default()),
        );
        Ok(())
    }

    /// A rabbit without an accelerometer: null in `gestalt`.
    #[tokio::test]
    async fn gestalt_without_an_accelerometer() -> Result<()> {
        let daemon = Daemon::start().await?;
        let gestalt = json!({"type": "gestalt", "request_id": "g"});
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        assert_eq!(answer["hardware"]["accelerometer"], Value::Null, "{answer}");
        Ok(())
    }

    /// Upside down is no event: without its sound, nothing; with it, one
    /// sound at a time.
    #[tokio::test]
    async fn upside_down_is_kept_inside() -> Result<()> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let model = Model::default();
        let nabd = Nabd::new(Hardware::for_tests(base.path()), None, model, None, micro);
        nabd.gesture_event(Gesture::UpsideDown);
        assert!(!nabd.surprising.load(Ordering::SeqCst));

        let sounds = base.path().join("nabd/sounds/nabd");
        std::fs::create_dir_all(&sounds)?;
        std::fs::write(sounds.join("surprise.mp3"), b"")?;
        nabd.gesture_event(Gesture::UpsideDown);
        assert!(nabd.surprising.load(Ordering::SeqCst));
        // Played (and failed: no decoder in the tests), then free again.
        tokio::time::timeout(PATIENCE, async {
            while nabd.surprising.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        Ok(())
    }

    /// A daemon without connections, with the sound of the upside-down
    /// gesture, whose sounds play until stopped.
    fn surprised_nabd(base: &tempfile::TempDir) -> Result<Arc<Nabd>> {
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let mut hw = Hardware::for_tests(base.path());
        let forever = ["sh", "-c", "exec sleep 30"];
        hw.sound = crate::hw::sound::Sound::with_programs(&forever, &forever);
        let sounds = base.path().join("nabd/sounds/nabd");
        std::fs::create_dir_all(&sounds)?;
        std::fs::write(sounds.join("surprise.mp3"), b"")?;
        Ok(Nabd::new(hw, None, Model::default(), None, micro))
    }

    /// While a command plays, the sound of the upside-down gesture waits;
    /// back to idle, it plays as a command does (a click stops it).
    #[tokio::test(start_paused = true)]
    async fn the_surprise_waits_for_idle() -> Result<()> {
        let base = tempfile::tempdir()?;
        let nabd = surprised_nabd(&base)?;
        nabd.shared().state = State::Playing;
        nabd.gesture_event(Gesture::UpsideDown);
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(nabd.surprising.load(Ordering::SeqCst));
        assert!(nabd.shared().playing.is_none());
        assert!(!nabd.hw.sound.is_playing());

        nabd.shared().state = State::Idle;
        tokio::time::sleep(2 * SURPRISE_POLL).await;
        assert!(nabd.hw.sound.is_playing());
        assert_eq!(nabd.click_stops(), ClickStops::Yes);
        nabd.cancel_playing(false);
        tokio::time::sleep(SURPRISE_POLL).await;
        assert!(!nabd.surprising.load(Ordering::SeqCst));
        assert!(nabd.shared().playing.is_none());
        Ok(())
    }

    /// A command that plays on, or a sound (that of a tag): the sound of the
    /// upside-down gesture cuts nothing, and is dropped after SURPRISE_WAIT.
    #[tokio::test(start_paused = true)]
    async fn the_surprise_gives_up() -> Result<()> {
        for sound_playing in [false, true] {
            let base = tempfile::tempdir()?;
            let nabd = surprised_nabd(&base)?;
            if sound_playing {
                let other = base.path().join("other.mp3");
                std::fs::write(&other, b"")?;
                nabd.hw.sound.start(&other.to_string_lossy());
            } else {
                nabd.shared().state = State::Playing;
            }
            nabd.gesture_event(Gesture::UpsideDown);
            tokio::time::sleep(SURPRISE_WAIT - Duration::from_secs(1)).await;
            assert!(nabd.surprising.load(Ordering::SeqCst));
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!nabd.surprising.load(Ordering::SeqCst));
            assert!(nabd.shared().playing.is_none());
            assert_eq!(nabd.hw.sound.is_playing(), sound_playing);
            nabd.hw.sound.stop();
        }
        Ok(())
    }

    /// `gesture` is never a default: an interactive service that did not
    /// ask for it gets no gesture.
    #[tokio::test]
    async fn no_gesture_to_an_interactive_service_that_did_not_ask() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "mode", "mode": "interactive", "request_id": "i"}))
            .await?;
        service.response("i").await?;
        service
            .send(json!({"type": "sim", "request_id": "t", "gesture": "tap"}))
            .await?;
        assert_eq!(
            gestures_before(&mut service, "t").await?,
            Vec::<Value>::new()
        );
        service
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(
            gestures_before(&mut service, "g").await?,
            Vec::<Value>::new()
        );
        Ok(())
    }

    /// The answer to `request_id` and the rfid_event that follows the
    /// packet, in either order: the reader reports from its own thread.
    async fn answer_and_event(service: &mut Service, request_id: &str) -> Result<(Value, Value)> {
        let wanted =
            |packet: &Value| packet["type"] == "rfid_event" || packet["request_id"] == request_id;
        let first = service.wait_for(wanted).await?;
        let answered = first["type"] == "response";
        let second = service
            .wait_for(|packet| wanted(packet) && (packet["type"] == "response") != answered)
            .await?;
        Ok(if answered {
            (first, second)
        } else {
            (second, first)
        })
    }

    /// A tag on the nose of the simulated rabbit: read as by a real reader,
    /// programmed by rfid_write without being reported again, taken off,
    /// then put back with its new data; a T2T in its place.
    #[tokio::test]
    async fn a_tag_on_the_simulated_nose() -> Result<()> {
        let daemon = simulated_daemon().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(service.response("g").await?["hardware"]["rfid"], true);
        service
            .send(
                json!({"type": "mode", "mode": "idle", "events": ["rfid/*"], "request_id": "idle"}),
            )
            .await?;
        service.response("idle").await?;
        let uid = "d0:02:1b:05:04:03:02:01";
        let tag = json!({"type": "sim", "request_id": "t", "tag": {"tech": "st25tb", "uid": uid}});
        service.send(tag.clone()).await?;
        let (answer, event) = answer_and_event(&mut service, "t").await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(
            [
                &event["event"],
                &event["support"],
                &event["uid"],
                &event["tag_info"]["model"]
            ],
            [
                &json!("detected"),
                &json!("empty"),
                &json!(uid),
                &json!("SRI512")
            ],
            "{event}"
        );
        service
            .send(
                json!({"type": "rfid_write", "request_id": "w", "tech": "st25tb", "uid": uid,
                "picture": 3, "app": "nabradio", "data": "radio", "timeout": 5}),
            )
            .await?;
        assert_eq!(service.response("w").await?["status"], "ok");
        service
            .send(json!({"type": "sim", "request_id": "r", "tag": null}))
            .await?;
        // Only its removal: the written tag is not detected again.
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(event["event"], "removed", "{event}");
        service.send(tag).await?;
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(
            [
                &event["support"],
                &event["app"],
                &event["data"],
                &event["picture"]
            ],
            [
                &json!("formatted"),
                &json!("nabradio"),
                &json!("radio"),
                &json!(3)
            ],
            "{event}"
        );
        service
            .send(
                json!({"type": "sim", "request_id": "n", "tag": {"tech": "iso14443a_t2t",
                "uid": "04:01:02:03:04:05:06"}}),
            )
            .await?;
        let removed = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(
            (&removed["event"], &removed["uid"]),
            (&json!("removed"), &json!(uid))
        );
        assert_eq!(
            [&event["tech"], &event["support"], &event["tag_info"]["sak"]],
            [&json!("iso14443a_t2t"), &json!("empty"), &json!(0)],
            "{event}"
        );
        Ok(())
    }

    /// The message of a wrong gesture lists the gestures, in their order.
    #[test]
    fn gesture_expected_lists_the_gestures() {
        let names = Gesture::SENT.map(Gesture::name);
        let [others @ .., last] = names;
        assert_eq!(
            GESTURE_EXPECTED,
            format!(
                "Invalid gesture slot, expected {} or {last}",
                others.join(", ")
            )
        );
    }

    #[test]
    fn sim_packets_are_checked() {
        let parse = |packet: Value| match packet {
            Value::Object(packet) => Hand::parse(&packet),
            _ => Err("not an object"),
        };
        assert_eq!(parse(json!({"button": "down"})), Ok(Hand::Button(true)));
        assert_eq!(parse(json!({"button": "up"})), Ok(Hand::Button(false)));
        assert_eq!(parse(json!({"button": "click"})), Ok(Hand::Click));
        assert_eq!(
            parse(json!({"ear": "right", "position": 16})),
            Ok(Hand::Ear(ears::RIGHT, 16))
        );
        assert_eq!(
            parse(json!({"ear": "left", "position": 0})),
            Ok(Hand::Ear(ears::LEFT, 0))
        );
        assert_eq!(
            parse(json!({"tag": {"tech": "st25tb", "uid": "d0:02:1b:05:04:03:02:01"}})),
            Ok(Hand::Tag {
                kind: nfc::TYPE_ST25TB,
                uid: vec![0xD0, 2, 0x1B, 5, 4, 3, 2, 1]
            })
        );
        assert_eq!(
            parse(json!({"tag": {"tech": "iso14443a_t2t", "uid": "04010203"}})),
            Ok(Hand::Tag {
                kind: nfc::TYPE_T2T,
                uid: vec![4, 1, 2, 3]
            })
        );
        assert_eq!(parse(json!({"tag": null})), Ok(Hand::NoTag));
        assert_eq!(
            parse(json!({"gesture": "tilt_back"})),
            Ok(Hand::Gesture(Gesture::TiltBack))
        );
        let uid = "d0:02:1b:05:04:03:02:01";
        for refused in [
            json!({"tag": true}),
            json!({"tag": {"uid": uid}}),
            json!({"tag": {"tech": "iso14443b", "uid": "01:02:03:04"}}),
            json!({"tag": {"tech": "st25tb"}}),
            json!({"tag": {"tech": "st25tb", "uid": "é0:02:1b:05:04:03:02:01"}}),
            json!({"tag": {"tech": "iso14443a_t2t", "uid": uid}}),
            json!({"tag": null, "button": "click"}),
            json!({}),
            json!({"button": "double_click"}),
            json!({"button": true}),
            json!({"button": "click", "ear": "left", "position": 1}),
            json!({"ear": 0, "position": 1}),
            json!({"ear": "middle", "position": 1}),
            json!({"ear": "left"}),
            json!({"ear": "left", "position": 17}),
            json!({"ear": "left", "position": -1}),
            json!({"ear": "left", "position": 300}),
            json!({"ear": "left", "position": 2.5}),
            json!({"ear": "left", "position": "5"}),
            json!({"gesture": "upside_down"}),
            json!({"gesture": "shake"}),
            json!({"gesture": null}),
            json!({"gesture": "tap", "ear": "left", "position": 1}),
        ] {
            assert!(parse(refused.clone()).is_err(), "{refused}");
        }
    }

    #[tokio::test]
    async fn watch_reports_changes_without_taking_control() -> Result<()> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        // Keep the LED thread's release guard until the viewer is done.
        let opened = Hardware::simulated();
        let daemon = Daemon::start_on(opened.hw, opened.model, None, micro, base).await?;
        let mut viewer = Service::connect(&daemon).await?;
        viewer
            .send(json!({"type": "watch", "request_id": "w"}))
            .await?;
        assert_eq!(viewer.response("w").await?["status"], "ok");
        let initial = viewer.wait_for(|p| p["type"] == "visual").await?;
        assert_eq!(initial["state"], "idle");
        assert_eq!(initial["hardware"]["simulated"], true);
        assert_eq!(initial["hardware"]["turn_ms"], 4000);
        daemon.nabd.hw.leds.set(leds::NOSE, (12, 34, 56));
        let changed = viewer
            .wait_for(|p| p["hardware"]["leds"][0]["color"] == "0c2238")
            .await?;
        assert_eq!(changed["type"], "visual");
        daemon.nabd.hw.ears.go(ears::LEFT, 14, ears::BACKWARD).await;
        let turn = viewer
            .wait_for(|p| p["hardware"]["ears"][0]["target"] == 14)
            .await?;
        assert!(
            turn["hardware"]["ears"][0]["remaining_ms"]
                .as_i64()
                .is_some_and(|ms| ms < 0)
        );
        assert_eq!(turn["hardware"]["ears"][1]["target"], 0);
        drop(viewer);
        daemon.wait_connections(0).await?;
        Ok(())
    }

    /// A daemon on these ears of the driver, the rest as in the tests.
    async fn daemon_with_ears(ears: ears::Ears) -> Result<Daemon> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let mut hw = Hardware::for_tests(base.path());
        hw.ears = ears;
        Daemon::start_on(hw, Model::default(), None, micro, base).await
    }

    /// A connection that watches, past its first frame.
    async fn watcher(daemon: &Daemon) -> Result<(Service, Value)> {
        let mut watcher = Service::connect(daemon).await?;
        watcher
            .send(json!({"type": "watch", "request_id": "w"}))
            .await?;
        assert_eq!(watcher.response("w").await?["status"], "ok");
        let frame = watcher.wait_for(|p| p["type"] == "visual").await?;
        Ok((watcher, frame))
    }

    /// The packets a connection receives for a while.
    async fn received_for(service: &mut Service, time: Duration) -> Result<Vec<Value>> {
        let mut packets = Vec::new();
        let deadline = tokio::time::Instant::now() + time;
        while let Ok(line) = tokio::time::timeout_at(deadline, service.lines.next_line()).await {
            let line = line?.context("connection closed")?;
            packets.push(serde_json::from_str(&line)?);
        }
        Ok(packets)
    }

    /// Watching sends nothing to the ears and changes nothing for a service
    /// in interactive mode: it keeps the rabbit and its events, and the
    /// watcher is not counted as a service by `gestalt`.
    #[tokio::test]
    async fn watch_does_not_take_control_or_query_ears() -> Result<()> {
        let devices = [
            tempfile::NamedTempFile::new()?,
            tempfile::NamedTempFile::new()?,
        ];
        let files = [devices[0].reopen()?, devices[1].reopen()?];
        let daemon = daemon_with_ears(ears::Ears::driver_for_tests(
            files.map(Some),
            [Some(0), Some(0)],
        ))
        .await?;
        let mut player = Service::connect(&daemon).await?;
        player
            .send(json!({"type": "mode", "mode": "interactive", "events": ["ears"], "request_id": "m"}))
            .await?;
        assert_eq!(player.response("m").await?["status"], "ok");
        assert_eq!(player.state().await?, "interactive");
        let written = || -> Result<[Vec<u8>; 2]> {
            Ok([
                std::fs::read(devices[0].path())?,
                std::fs::read(devices[1].path())?,
            ])
        };
        let before = written()?;
        let (mut watcher, frame) = watcher(&daemon).await?;
        assert_eq!(frame["state"], "interactive");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(written()?, before, "nothing sent to the ears");
        assert!(daemon.nabd.shared().interactive.is_some());
        daemon.nabd.broadcast(
            "ears",
            &json!({"type": "ears_event", "left": 3, "right": 0}),
        );
        let event = player.wait_for(|p| p["type"] == "ears_event").await?;
        assert_eq!(event["left"], 3);
        let seen = received_for(&mut watcher, Duration::from_millis(200)).await?;
        assert!(seen.iter().all(|p| p["type"] != "ears_event"), "{seen:?}");
        player
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(player.response("g").await?["connections"], 1);
        Ok(())
    }

    /// The ears of a daemon on two device files, of a driver that takes
    /// "#" or not, with what was written to each device so far.
    async fn daemon_on_devices(homes: bool) -> Result<(Daemon, impl Fn() -> Result<[Vec<u8>; 2]>)> {
        let devices = [
            tempfile::NamedTempFile::new()?,
            tempfile::NamedTempFile::new()?,
        ];
        let files = [Some(devices[0].reopen()?), Some(devices[1].reopen()?)];
        let positions = [Some(0), Some(0)];
        let ears = if homes {
            ears::Ears::driver_for_tests(files, positions)
        } else {
            ears::Ears::old_driver_for_tests(files, positions)
        };
        let daemon = daemon_with_ears(ears).await?;
        let written = move || -> Result<[Vec<u8>; 2]> {
            Ok([
                std::fs::read(devices[0].path())?,
                std::fs::read(devices[1].path())?,
            ])
        };
        Ok((daemon, written))
    }

    /// Until the search of the ears is over (or it never started).
    async fn homed(nabd: &Nabd) {
        tokio::time::sleep(Duration::from_millis(50)).await;
        while nabd.homing.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// How many "#" each ear got.
    fn homes(written: &[Vec<u8>; 2]) -> [usize; 2] {
        written
            .each_ref()
            .map(|bytes| bytes.iter().filter(|&&b| b == b'#').count())
    }

    /// The gesture `ears_home` sends "#" to both ears, then they go back
    /// to their idle position (the driver answers nothing here: unknown,
    /// so they are sent there); no asr_event. Asked twice at once (the
    /// refractory time past): a single search.
    #[tokio::test]
    async fn gesture_homes_the_ears() -> Result<()> {
        let (daemon, written) = daemon_on_devices(true).await?;
        daemon
            .nabd
            .set_gestures(&[("tap".to_owned(), "ears_home".to_owned())]);
        let mut services = Service::connect(&daemon).await?;
        services
            .send(
                json!({"type": "mode", "mode": "idle", "events": ["asr/*"], "request_id": "idle"}),
            )
            .await?;
        services.response("idle").await?;
        daemon.nabd.gesture_event(Gesture::Tap);
        daemon.nabd.shared().gesture_acted = None;
        daemon.nabd.gesture_event(Gesture::Tap);
        homed(&daemon.nabd).await;
        let after = written()?;
        assert_eq!(homes(&after), [1, 1]);
        for bytes in &after {
            let search = bytes.iter().rposition(|&b| b == b'#').unwrap_or_default();
            assert_eq!(&bytes[search..], b"#?.>\0.", "{bytes:?}");
        }
        assert!(!daemon.nabd.hw.ears.is_broken(ears::LEFT));
        assert!(!daemon.nabd.hw.ears.is_broken(ears::RIGHT));
        services
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        let packets = received_for(&mut services, Duration::from_millis(200)).await?;
        assert!(
            packets.iter().all(|p| p["type"] != "asr_event"),
            "{packets:?}"
        );
        // Later, again.
        daemon.nabd.shared().gesture_acted = None;
        daemon.nabd.gesture_event(Gesture::Tap);
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [2, 2]);
        Ok(())
    }

    /// A driver before 1.1 would refuse "#" (EINVAL): it never gets it,
    /// and no ear is broken.
    #[tokio::test]
    async fn no_home_with_an_old_driver() -> Result<()> {
        let (daemon, written) = daemon_on_devices(false).await?;
        assert!(!daemon.nabd.hw.ears.can_home());
        assert_eq!(daemon.nabd.home_ears().await["class"], "EarsError");
        assert!(!daemon.nabd.homing.load(Ordering::SeqCst));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(homes(&written()?), [0, 0]);
        assert!(!daemon.nabd.hw.ears.is_broken(ears::LEFT));
        assert!(!daemon.nabd.hw.ears.is_broken(ears::RIGHT));
        Ok(())
    }

    /// The packet `ears_home` (the bots' /recaler) does what the gesture
    /// does: "ok" and a search; asleep, playing, or the idle lock held, a
    /// StateError and none; with an old driver, an EarsError and none.
    #[tokio::test]
    async fn packet_homes_the_ears() -> Result<()> {
        let (daemon, written) = daemon_on_devices(true).await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(json!({"type": "ears_home", "request_id": "h"}))
            .await?;
        assert_eq!(service.response("h").await?["status"], "ok");
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [1, 1]);
        daemon.nabd.shared().state = State::Asleep;
        service
            .send(json!({"type": "ears_home", "request_id": "a"}))
            .await?;
        let asleep = service.response("a").await?;
        assert_eq!(asleep["class"], "StateError", "{asleep}");
        assert_eq!(asleep["state"], "asleep", "{asleep}");
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [1, 1]);
        // A radio: a StateError that says so, and no search.
        daemon.nabd.shared().state = State::Playing;
        service
            .send(json!({"type": "ears_home", "request_id": "p"}))
            .await?;
        let playing = service.response("p").await?;
        assert_eq!(playing["state"], "playing", "{playing}");
        // Idle, but something holds the idle lock longer than the wait:
        // refused, never "ok" for a search that would not start.
        daemon.nabd.shared().state = State::Idle;
        let held = daemon.nabd.idle_lock.lock().await;
        service
            .send(json!({"type": "ears_home", "request_id": "l"}))
            .await?;
        let locked = service.response("l").await?;
        assert_eq!(locked["class"], "StateError", "{locked}");
        drop(held);
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [1, 1]);

        let (old, written) = daemon_on_devices(false).await?;
        let mut service = Service::connect(&old).await?;
        service
            .send(json!({"type": "ears_home", "request_id": "o"}))
            .await?;
        assert_eq!(service.response("o").await?["class"], "EarsError");
        assert_eq!(homes(&written()?), [0, 0]);
        Ok(())
    }

    /// Asked while something holds the rabbit (the idle lock, as a packet
    /// playing) that ends asleep, or playing, or for an interactive
    /// service: once the lock is free, a StateError with that state, and
    /// no search.
    #[tokio::test]
    async fn no_home_unless_at_rest() -> Result<()> {
        let (daemon, written) = daemon_on_devices(true).await?;
        for busy in [State::Asleep, State::Playing, State::Interactive] {
            let asked = {
                let _playing = daemon.nabd.idle_lock.lock().await;
                let nabd = Arc::clone(&daemon.nabd);
                let asked = tokio::spawn(async move { nabd.home_ears().await });
                tokio::time::sleep(Duration::from_millis(50)).await;
                daemon.nabd.shared().state = busy;
                asked
            };
            let answer = asked.await?;
            assert_eq!(answer["class"], "StateError", "{busy:?}");
            assert_eq!(answer["state"], busy.name(), "{busy:?}");
            homed(&daemon.nabd).await;
            assert_eq!(homes(&written()?), [0, 0], "{busy:?}");
            daemon.nabd.shared().state = State::Idle;
        }
        // The button held for a voice command.
        daemon.nabd.shared().listening = Some(CancellationToken::new());
        assert_eq!(daemon.nabd.home_ears().await["class"], "StateError");
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [0, 0]);
        daemon.nabd.shared().listening = None;
        assert_eq!(daemon.nabd.home_ears().await["status"], "ok");
        homed(&daemon.nabd).await;
        assert_eq!(homes(&written()?), [1, 1]);
        Ok(())
    }

    /// A broken ear is null in the frames; the other one is followed.
    #[tokio::test]
    async fn broken_ear_reports_null_in_visual() -> Result<()> {
        // At 0, where the start of the daemon puts it anyway.
        let daemon = daemon_with_ears(ears::Ears::driver_for_tests(
            [None, tempfile::tempfile().ok()],
            [None, Some(0)],
        ))
        .await?;
        let (mut watcher, frame) = watcher(&daemon).await?;
        assert_eq!(
            frame["hardware"]["ears"],
            json!([null, {"target": 0, "remaining_ms": 0}])
        );
        assert_eq!(frame["hardware"]["turn_ms"], 4500);
        daemon.nabd.hw.ears.go(ears::RIGHT, 8, ears::FORWARD).await;
        let moving = watcher
            .wait_for(|p| p["hardware"]["ears"][1]["target"] == 8)
            .await?;
        assert!(moving["hardware"]["ears"][0].is_null());
        assert!(
            moving["hardware"]["ears"][1]["remaining_ms"]
                .as_i64()
                .is_some_and(|ms| ms > 0)
        );
        Ok(())
    }

    /// A connection that watches sends watch packets only: another packet
    /// is refused, and the frames go on.
    #[tokio::test]
    async fn watch_refuses_other_packets() -> Result<()> {
        let daemon = Daemon::start().await?;
        let (mut watcher, _) = watcher(&daemon).await?;
        watcher
            .send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        let refused = watcher.response("g").await?;
        assert_eq!(refused["status"], "error");
        assert_eq!(refused["class"], "MalformedPacket");
        watcher
            .send(json!({"type": "watch", "request_id": "again"}))
            .await?;
        assert_eq!(watcher.response("again").await?["status"], "ok");
        daemon.nabd.hw.leds.set(leds::NOSE, (12, 34, 56));
        watcher
            .wait_for(|p| p["type"] == "visual" && p["hardware"]["leds"][0]["color"] == "0c2238")
            .await?;
        Ok(())
    }

    /// Beyond MAX_WATCHERS, `watch` is refused; a place freed is taken.
    #[tokio::test]
    async fn watch_over_the_limit_is_refused() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut watchers = Vec::new();
        for _ in 0..MAX_WATCHERS {
            watchers.push(watcher(&daemon).await?.0);
        }
        let mut late = Service::connect(&daemon).await?;
        late.send(json!({"type": "watch", "request_id": "w"}))
            .await?;
        let refused = late.response("w").await?;
        assert_eq!(refused["status"], "error");
        assert_eq!(refused["class"], "TooManyWatchers");
        // Refused, it is a connection like any other.
        late.send(json!({"type": "gestalt", "request_id": "g"}))
            .await?;
        assert_eq!(late.response("g").await?["connections"], 1);
        drop(watchers.pop());
        daemon.wait_connections(MAX_WATCHERS).await?;
        late.send(json!({"type": "watch", "request_id": "w2"}))
            .await?;
        assert_eq!(late.response("w2").await?["status"], "ok");
        Ok(())
    }

    /// The daemon of the frame tests, without connections.
    fn quiet_nabd(base: &tempfile::TempDir) -> Result<Arc<Nabd>> {
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let hw = Hardware::for_tests(base.path());
        Ok(Nabd::build(hw, None, Model::default(), None, None, micro))
    }

    /// Lets the task of the frames run.
    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    /// A frame at once, then only when something changed or every
    /// WATCH_LIVENESS.
    #[tokio::test(start_paused = true)]
    async fn watch_sends_only_changes_and_liveness() -> Result<()> {
        let base = tempfile::tempdir()?;
        let nabd = quiet_nabd(&base)?;
        let mut frames = nabd
            .start_watching(1)
            .map_err(|refused| anyhow::anyhow!("{refused:?}"))?;
        frames.changed().await?;
        let first: Value = serde_json::from_str(&frames.borrow_and_update())?;
        assert_eq!(first["type"], "visual");
        assert_eq!(first["hardware"]["ears"], json!([null, null]));
        tokio::time::advance(WATCH_LIVENESS - Duration::from_millis(100)).await;
        settle().await;
        assert!(
            !frames.has_changed()?,
            "an unchanged frame before the liveness"
        );
        tokio::time::advance(Duration::from_millis(200)).await;
        settle().await;
        assert!(frames.has_changed()?, "the liveness frame");
        frames.borrow_and_update();
        nabd.hw.leds.set(leds::NOSE, (12, 34, 56));
        // The LED thread records it in its own time.
        while nabd.hw.leds.state()[leds::NOSE] != leds::Shown::Steady((12, 34, 56)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        tokio::time::advance(WATCH_SAMPLE).await;
        settle().await;
        assert!(frames.has_changed()?, "the change");
        let changed: Value = serde_json::from_str(&frames.borrow_and_update())?;
        assert_eq!(changed["hardware"]["leds"][0]["color"], "0c2238");
        tokio::time::advance(WATCH_SAMPLE * 3).await;
        settle().await;
        assert!(!frames.has_changed()?);
        Ok(())
    }

    /// A watching connection that does not read is closed, as any service
    /// that does not read its packets: the frames never pile up.
    #[tokio::test]
    async fn watch_slow_reader_is_closed() -> Result<()> {
        let base = tempfile::tempdir()?;
        let nabd = quiet_nabd(&base)?;
        let (sender, _unread) = mpsc::channel(OUTGOING_CAPACITY);
        let watcher = Connection::new(sender, Provenance::Nabz);
        let closing = watcher.closing.clone();
        nabd.shared().connections.insert(7, watcher);
        let receiver = nabd
            .start_watching(7)
            .map_err(|refused| anyhow::anyhow!("{refused:?}"))?;
        assert!(nabd.shared().connections[&7].watching);
        let sending = Arc::clone(&nabd);
        tokio::spawn(async move { sending.send_frames(7, receiver).await });
        for frame in 0..=OUTGOING_CAPACITY {
            nabd.visual
                .frames
                .send_replace(Arc::from(format!("{{\"n\":{frame}}}\r\n")));
            settle().await;
        }
        assert!(closing.is_cancelled());
        Ok(())
    }

    /// `gestalt` tells what the five LEDs are asked to show, in their order.
    #[tokio::test]
    async fn gestalt_tells_of_the_leds() -> Result<()> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let hw = Hardware::for_tests(base.path());
        let leds = hw.leds.clone();
        let daemon = Daemon::start_on(hw, Model::default(), None, micro, base).await?;
        // Known colours, then nothing more: `close` answers once the thread
        // has read them, and later commands of nabd go nowhere.
        leds.set_five([
            (1, 2, 3),
            leds::BLACK,
            leds::BLACK,
            leds::BLACK,
            (0xff, 0x80, 0),
        ]);
        leds.pulse(leds::CENTER, (0, 0xff, 0));
        leds.close();
        let gestalt = json!({"type": "gestalt", "request_id": "g"});
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        let steady = |color: &str| json!({"color": color, "pulse": false});
        assert_eq!(
            answer["hardware"]["leds"],
            json!([
                steady("010203"),
                steady("000000"),
                {"color": "00ff00", "pulse": true},
                steady("000000"),
                steady("ff8000"),
            ]),
            "{answer}"
        );
        Ok(())
    }

    /// `gestalt` tells of the supply when it is watched, in the shape
    /// nabclient reads (System page, /etat), and nothing otherwise.
    #[tokio::test]
    async fn gestalt_tells_of_the_supply() -> Result<()> {
        use nabclient::supply::Supply;
        let gestalt = json!({"type": "gestalt", "request_id": "etat"});
        let daemon = Daemon::start().await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        assert!(answer["hardware"].is_object(), "{answer}");
        assert_eq!(Supply::of_gestalt(&answer), None);
        // Small ages: an Instant cannot go back before the machine started.
        let supply = Supply {
            low_now: false,
            drops: 2,
            last_drop_ago_s: Some(20),
            watched_for_s: 30,
        };
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let hardware = Hardware {
            supply: crate::hw::supply::SupplyWatch::knowing(supply),
            ..Hardware::for_tests(base.path())
        };
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        let told = Supply::of_gestalt(&answer).context("no supply in gestalt")?;
        assert_eq!((told.low_now, told.drops), (false, 2));
        // The ages go on while the test runs.
        let near = |ago: u64, start: u64| (start..start + 5).contains(&ago);
        assert!(
            told.last_drop_ago_s.is_some_and(|ago| near(ago, 20)) && near(told.watched_for_s, 30),
            "{told:?}"
        );
        Ok(())
    }

    /// `gestalt` tells of the room: null without a sensor (the recent
    /// boards), the reading in the shape nabclient reads with one, the
    /// correction of the config-update applied.
    #[tokio::test]
    async fn gestalt_tells_of_the_room() -> Result<()> {
        use nabclient::climate::{Board, Climate};
        let gestalt = json!({"type": "gestalt", "request_id": "pièce"});
        let daemon = Daemon::start().await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        assert_eq!(answer["hardware"]["climate"], Value::Null, "{answer}");
        assert_eq!(Climate::of_gestalt(&answer), Climate::NoSensor);
        let board = Board::new(30.0, 40.0);
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let hardware = Hardware {
            climate: crate::hw::climate::ClimateSensor::measured(board, std::time::Instant::now()),
            ..Hardware::for_tests(base.path())
        };
        let sensor = hardware.climate.clone();
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        let reading = *Climate::of_gestalt(&answer)
            .reading()
            .context("no reading in gestalt")?;
        assert_eq!(reading.board, board);
        assert!((reading.room.temperature - 22.3).abs() < 1e-9, "{answer}");
        sensor.set_correction(nabclient::climate::Correction {
            temperature_offset: -10.0,
            humidity_offset: 0.0,
        });
        let answer = nabclient::request(&daemon.address.to_string(), &gestalt, PATIENCE).await?;
        assert_eq!(
            answer["hardware"]["climate"]["reading"]["temperature"],
            20.0
        );
        Ok(())
    }

    /// The correction unread (no database here, or one not migrated: a
    /// return to 1.11): the config-update is answered, the default
    /// correction stays.
    #[tokio::test]
    async fn no_table_default_offset() -> Result<()> {
        use nabclient::climate::{Board, Climate, DEFAULT_TEMPERATURE_OFFSET};
        let board = Board::new(30.0, 40.0);
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
        let hardware = Hardware {
            climate: crate::hw::climate::ClimateSensor::measured(board, std::time::Instant::now()),
            ..Hardware::for_tests(base.path())
        };
        let daemon = Daemon::start_on(hardware, Model::default(), None, micro, base).await?;
        let address = daemon.address.to_string();
        let update = json!({"type": "config-update", "service": "nabd", "slot": "climate", "request_id": "c"});
        let answer = nabclient::request(&address, &update, PATIENCE).await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        let gestalt = json!({"type": "gestalt", "request_id": "g"});
        let answer = nabclient::request(&address, &gestalt, PATIENCE).await?;
        let reading = *Climate::of_gestalt(&answer)
            .reading()
            .context("no reading in gestalt")?;
        assert_eq!(
            reading.correction.temperature_offset, DEFAULT_TEMPERATURE_OFFSET,
            "{answer}"
        );
        Ok(())
    }

    /// A daemon whose takes last `delay` (seconds, for sh's sleep).
    async fn slow_takes(delay: &str) -> Result<Daemon> {
        let base = tempfile::tempdir()?;
        let micro = crate::micro::tests::fake_slow(base.path(), delay)?;
        Daemon::start_full(None, micro, base, None).await
    }

    #[tokio::test]
    async fn reglage_du_micro_refuse_pendant_une_prise() -> Result<()> {
        let daemon = slow_takes("1").await?;
        let mut page = Service::connect(&daemon).await?;
        page.send(json!({"type": "mic_test", "request_id": "m", "step": "silence"}))
            .await?;
        assert_eq!(page.state().await?, "recording");
        page.send(json!({"type": "mic_apply", "request_id": "a", "capture": 31, "boost": 2, "channel": 0}))
            .await?;
        let answer = page.response("a").await?;
        assert_eq!(answer["class"], "StateError", "{answer}");
        assert_eq!(answer["state"], "recording");
        page.send(json!({"type": "mic_restore", "request_id": "r"}))
            .await?;
        assert_eq!(page.response("r").await?["class"], "StateError");
        assert_eq!(page.response("m").await?["status"], "ok");
        // Nothing written.
        assert_eq!(daemon.nabd.micro.channel().get(), 1);
        Ok(())
    }

    /// The packets that come during a take are played after it: the next
    /// take is refused meanwhile (the page waits and tries again), and
    /// while the rabbit sleeps.
    #[tokio::test]
    async fn prise_du_micro_apres_les_paquets_en_attente() -> Result<()> {
        let daemon = slow_takes("0.5").await?;
        let mut page = Service::connect(&daemon).await?;
        page.send(json!({"type": "mic_test", "request_id": "m1", "step": "silence"}))
            .await?;
        assert_eq!(page.state().await?, "recording");
        let mut other = Service::connect(&daemon).await?;
        other
            .send(json!({"type": "sleep", "request_id": "s"}))
            .await?;
        assert_eq!(page.response("m1").await?["status"], "ok");
        page.send(json!({"type": "mic_test", "request_id": "m2", "step": "speech"}))
            .await?;
        let answer = page.response("m2").await?;
        assert_eq!(answer["class"], "StateError", "{answer}");
        assert!(
            answer["message"]
                .as_str()
                .is_some_and(|message| message.starts_with("Nabaztag is busy (")),
            "{answer}"
        );
        assert_eq!(other.response("s").await?["status"], "ok");
        page.send(json!({"type": "mic_test", "request_id": "m3", "step": "speech"}))
            .await?;
        let answer = page.response("m3").await?;
        assert_eq!(answer["class"], "StateError", "{answer}");
        assert_eq!(answer["state"], "asleep");
        Ok(())
    }

    #[test]
    fn event_masks() {
        let events = vec![
            "button".to_owned(),
            "rfid/*".to_owned(),
            "asr/nabweatherd".to_owned(),
        ];
        assert!(event_matches("button", &events));
        assert!(event_matches("rfid/nabradio", &events));
        assert!(event_matches("rfid/*", &events));
        assert!(event_matches("asr/nabweatherd", &events));
        assert!(!event_matches("asr/nabclockd", &events));
        assert!(!event_matches("ears", &events));
    }

    #[test]
    fn expirations() {
        assert!(is_past("2020-01-01T00:00:00+01:00"));
        assert!(is_past("2020-01-01T00:00:00"));
        assert!(is_past("2020-01-01"));
        assert!(!is_past("2999-01-01T00:00:00Z"));
        assert!(!is_past("not a date"));
    }

    /// pynab #419: a tag remembered by the rabbit is reported with the
    /// application, picture and data of the file, whatever it holds.
    #[tokio::test]
    async fn tags_retenus_par_le_lapin() -> Result<()> {
        let daemon = Daemon::start().await?;
        let mut service = Service::connect(&daemon).await?;
        service
            .send(
                json!({"type": "mode", "mode": "idle", "events": ["rfid/*"], "request_id": "idle"}),
            )
            .await?;
        service.response("idle").await?;
        let file = daemon._base.path().join(nabtags::FILE);
        std::fs::create_dir_all(file.parent().context("folder")?)?;
        std::fs::write(
            &file,
            r#"{"tags": {"d0:02": {"app": "nabshutdown", "picture": 3, "data": "reboot"}}}"#,
        )?;
        // A locked tag without Nabaztag data (ST25TB: uid shown reversed).
        let locked = |id: Vec<u8>| nfc::Detection {
            kind: 17,
            uid: id,
            removed: false,
            flags: nfc::CLEAR | nfc::READONLY,
            data: None,
            info: None,
        };
        daemon.nabd.rfid_event(locked(vec![0xd0, 0x02]));
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(
            (
                &event["app"],
                &event["data"],
                &event["picture"],
                &event["remembered"]
            ),
            (
                &json!("nabshutdown"),
                &json!("reboot"),
                &json!(3),
                &json!(true)
            )
        );
        assert_eq!(event["support"], "locked");
        // Removed: the same application (the services see it go).
        let mut lifted = locked(vec![0xd0, 0x02]);
        lifted.removed = true;
        daemon.nabd.rfid_event(lifted);
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(
            (&event["event"], &event["app"]),
            (&json!("removed"), &json!("nabshutdown"))
        );
        // Another tag: as it is.
        daemon.nabd.rfid_event(locked(vec![0xd0, 0x03]));
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!((event.get("app"), event.get("remembered")), (None, None));
        // An invalid file, or a link: nothing remembered.
        std::fs::write(
            &file,
            r#"{"tags": {"d0:02": {"app": "../x", "picture": 3}}}"#,
        )?;
        daemon.nabd.rfid_event(locked(vec![0xd0, 0x02]));
        let event = service
            .wait_for(|packet| packet["type"] == "rfid_event")
            .await?;
        assert_eq!(event.get("remembered"), None);
        let elsewhere = daemon._base.path().join("ailleurs.json");
        std::fs::write(
            &elsewhere,
            r#"{"tags": {"d0:02": {"app": "nabradio", "picture": 3}}}"#,
        )?;
        std::fs::remove_file(&file)?;
        std::os::unix::fs::symlink(&elsewhere, &file)?;
        assert_eq!(remembered_tag(daemon._base.path(), "d0:02"), None);
        // A pipe (nabweb could put one): refused at once, never waited on.
        std::fs::remove_file(&file)?;
        let made = std::process::Command::new("mkfifo").arg(&file).status()?;
        anyhow::ensure!(made.success(), "mkfifo");
        let base = daemon._base.path().to_owned();
        let read = tokio::time::timeout(
            Duration::from_secs(2),
            tokio::task::spawn_blocking(move || remembered_tag(&base, "d0:02")),
        )
        .await;
        assert!(matches!(read, Ok(Ok(None))), "{read:?}");
        std::fs::remove_file(&file)?;
        std::fs::copy(&elsewhere, &file)?;
        assert_eq!(
            remembered_tag(daemon._base.path(), "d0:02").map(|tag| tag.app),
            Some("nabradio".to_owned())
        );
        Ok(())
    }

    #[test]
    fn applications() {
        assert_eq!(app_id(&json!("nabradio")), Some(12));
        assert_eq!(app_id(&json!("nabchor")), Some(14));
        assert_eq!(app_name(14), "nabchor");
        assert_eq!(app_id(&json!("nabshutdown")), Some(15));
        assert_eq!(app_id(&json!("nabpodcastd")), Some(16));
        assert_eq!(app_name(16), "nabpodcastd");
        assert_eq!(app_id(&json!("42")), Some(42));
        assert_eq!(app_id(&json!("whatever")), Some(TAG_APPLICATION_NONE));
        assert_eq!(app_id(&json!(300)), None);
        assert_eq!(app_name(11), "nabairqualityd");
        assert_eq!(app_name(42), "42");
    }

    #[test]
    fn supports() {
        assert_eq!(support(nfc::FORMATTED | nfc::READONLY), "formatted");
        assert_eq!(support(nfc::CLEAR | nfc::READONLY), "locked");
        assert_eq!(support(nfc::CLEAR), "empty");
        assert_eq!(support(nfc::UNKNOWN_PICC), "unknown");
    }

    fn rfid_write(packet: Value) -> Result<RfidWrite, Packet> {
        match packet {
            Value::Object(mut packet) => {
                packet.insert("type".to_owned(), json!("rfid_write"));
                RfidWrite::parse(&packet)
            }
            _ => Err(Packet::new()),
        }
    }

    #[test]
    fn rfid_write_packets() {
        let st25tb = rfid_write(json!({
            "tech": "st25tb", "uid": "d0:02:1b:05:04:03:02:01",
            "picture": 3, "app": "nabradio", "data": "radio", "timeout": 5,
        }));
        assert_eq!(
            st25tb,
            Ok(RfidWrite {
                kind: nfc::TYPE_ST25TB,
                uid_text: "d0:02:1b:05:04:03:02:01".to_owned(),
                uid: vec![0xD0, 2, 0x1B, 5, 4, 3, 2, 1],
                picture: 3,
                app: 12,
                data: Some(b"radio".to_vec()),
                timeout: Duration::from_secs(5),
            })
        );
        let class = |write: Result<RfidWrite, Packet>| {
            write.err().and_then(|answer| answer.get("class").cloned())
        };
        let t2t = json!({"tech": "iso14443a_t2t", "uid": "04:01:02:03:04:05:06", "picture": 1, "app": 12});
        assert_eq!(
            rfid_write(t2t.clone()).map(|write| write.timeout),
            Ok(DEFAULT_RFID_TIMEOUT)
        );
        let mut patient = t2t.clone();
        patient["timeout"] = json!(3600);
        assert_eq!(
            rfid_write(patient).map(|write| write.timeout),
            Ok(MAX_RFID_TIMEOUT)
        );
        let mut long = t2t.clone();
        long["data"] = json!("x".repeat(33));
        assert_eq!(class(rfid_write(long)), Some(json!("MalformedPacket")));
        let mut too_long_uid = t2t.clone();
        too_long_uid["uid"] = json!("04".repeat(300));
        assert_eq!(class(rfid_write(too_long_uid)), Some(json!("ValueError")));
        let mut no_app = t2t;
        no_app.as_object_mut().map(|packet| packet.remove("app"));
        assert_eq!(class(rfid_write(no_app)), Some(json!("MalformedPacket")));
    }

    #[test]
    fn service_qui_ne_lit_pas_est_deconnecte() {
        let (sender, _outgoing) = mpsc::channel(OUTGOING_CAPACITY);
        let connection = Connection::new(sender, Provenance::Nabz);
        for _ in 0..OUTGOING_CAPACITY {
            connection.send("{}\r\n".to_owned());
        }
        assert!(!connection.closing.is_cancelled());
        connection.send("{}\r\n".to_owned());
        assert!(connection.closing.is_cancelled());
    }

    #[tokio::test]
    async fn fermeture_demandee_deconnecte_le_service() -> Result<()> {
        let daemon = Daemon::start().await?;
        let _silent = Service::connect(&daemon).await?;
        let closing = daemon
            .nabd
            .shared()
            .connections
            .values()
            .next()
            .map(|connection| connection.closing.clone())
            .context("no connection")?;
        closing.cancel();
        daemon.wait_connections(0).await
    }

    /// The packet files of pynab_cli (`nabaztag -c`, copied in
    /// nabzctl/tests/pynab_cli), played as `nabzctl send` plays them, with
    /// the sounds and choreographies of the repository: every sound and
    /// choreography they name exists; every packet is answered; every
    /// answer is `ok`, but the commands, whose sounds the test hardware
    /// cannot play (SoundError: the packet was accepted, the sound not
    /// played), and gestalt, answered with the state. The shutdown of reboot.json and shutdown.json runs `true`
    /// (see `Hardware::for_tests`). Then the effect of ears.json, and of
    /// the sleep and wakeup of nabzctl.
    #[tokio::test]
    async fn fichiers_de_pynab_cli() -> Result<()> {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let folder = manifest.join("../nabzctl/tests/pynab_cli");
        let data_dir = manifest.join("../../donnees");
        let mut files: Vec<_> = std::fs::read_dir(&folder)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<_>>()?;
        files.retain(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        });
        files.sort();
        assert_eq!(files.len(), 22, "{}", folder.display());
        let start = || async {
            let base = tempfile::tempdir()?;
            let micro =
                crate::micro::tests::fake(base.path(), 64_000, crate::micro::tests::MEASURE)?;
            Daemon::start_full(None, micro, base, Some(&data_dir)).await
        };
        for file in &files {
            let name = file.display();
            let script = nabclient::script::parse(&std::fs::read_to_string(file)?)?;
            for packet in script.iter().filter(|packet| packet["type"] == "command") {
                for item in packet["sequence"].as_array().into_iter().flatten() {
                    let audio: Vec<&str> = match &item["audio"] {
                        Value::String(audio) => vec![audio],
                        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
                        _ => Vec::new(),
                    };
                    for audio in audio {
                        let found = crate::resources::find(
                            &data_dir,
                            "sounds",
                            crate::config::DEFAULT_LOCALE,
                            audio,
                        );
                        assert!(found.is_some(), "{name}: sound {audio} not found");
                    }
                    if let Some(chor) = item["choreography"].as_str()
                        && !chor.starts_with("urn:x-chor:")
                        && !chor.starts_with("data:")
                    {
                        let found = crate::resources::find(
                            &data_dir,
                            "choreographies",
                            crate::config::DEFAULT_LOCALE,
                            chor,
                        );
                        assert!(found.is_some(), "{name}: choreography {chor} not found");
                    }
                }
            }
            // A rabbit of its own for each file: reboot.json stops it.
            let daemon = start().await?;
            let mut packets = nabclient::Packets::connect(&daemon.address.to_string()).await?;
            if file.ends_with("ears.json") {
                // Away from where ears.json ends, to see it move them.
                packets
                    .send(&json!({"type": "ears", "left": 7, "right": 9}))
                    .await?;
            }
            let outcome = tokio::time::timeout(
                Duration::from_secs(120),
                nabclient::script::play(&mut packets, &script, None, |_| {}),
            )
            .await??;
            assert!(
                outcome.unanswered.is_empty(),
                "{name}: {:?}",
                outcome.unanswered
            );
            assert_eq!(outcome.responses.len(), script.len(), "{name}");
            // Answers come in their order of execution, a request_id
            // may be shared by several packets: each answer is judged
            // alone. With a status: ok, or a sound not played (only a
            // command plays sounds); without: the state (gestalt).
            for response in &outcome.responses {
                match response.get("status") {
                    Some(status) => assert!(
                        status == "ok" || response["class"] == "SoundError",
                        "{name}: refused: {response}"
                    ),
                    None => assert!(response["state"].is_string(), "{name}: {response}"),
                }
            }
            if file.ends_with("ears.json") {
                assert_eq!(daemon.nabd.shared().ears, [Some(0), Some(0)], "{name}");
            }
        }
        // nabzctl sleep and wakeup.
        let daemon = start().await?;
        let mut packets = nabclient::Packets::connect(&daemon.address.to_string()).await?;
        for (packet, state) in [("sleep", State::Asleep), ("wakeup", State::Idle)] {
            let script = vec![json!({"type": packet, "request_id": packet})];
            let outcome =
                nabclient::script::play(&mut packets, &script, Some(PATIENCE), |_| {}).await?;
            assert_eq!(outcome.responses.len(), 1, "{packet}");
            assert_eq!(outcome.responses[0]["status"], "ok", "{packet}");
            // nabd answers, then changes its state.
            let deadline = tokio::time::Instant::now() + PATIENCE;
            while daemon.nabd.state() != state && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(daemon.nabd.state(), state, "{packet}");
        }
        Ok(())
    }

    #[test]
    fn retour_des_tags_sans_couper_le_son() {
        assert!(tag_feedback(State::Idle, false));
        assert!(tag_feedback(State::Interactive, false));
        assert!(!tag_feedback(State::Interactive, true));
        assert!(!tag_feedback(State::Playing, true));
        assert!(!tag_feedback(State::Playing, false));
        assert!(!tag_feedback(State::Asleep, false));
    }

    #[test]
    fn uids() {
        assert_eq!(hex_bytes("0476aB"), Some(vec![0x04, 0x76, 0xAB]));
        assert_eq!(hex_bytes("047"), None);
        assert_eq!(hex_bytes("zz"), None);
    }

    #[test]
    fn greetings_of_the_welcome_are_not_logged() {
        let packet = |request: &str| {
            json!({"type": "command", "request_id": request, "sequence": []})
                .as_object()
                .cloned()
                .unwrap_or_default()
        };
        assert!(!loggable(&packet("nabpresenced")));
        assert!(loggable(&packet("nabclockd")));
        assert!(loggable(&Packet::new()));
    }
}
