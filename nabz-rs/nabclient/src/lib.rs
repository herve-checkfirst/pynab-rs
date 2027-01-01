//! Client of the protocol of nabd (nabd-rs, or pynab's nabd), the daemon
//! that drives the rabbit: JSON packets, one per line, on 127.0.0.1:10543
//! ([`ADDRESS`]), or on the Unix socket of the third-party services
//! ([`APPLIS_SOCKET`], nabd-rs only) (PROTOCOL.md at the root of the
//! repository).
//!
//! Shared by nabz and the third-party applications
//! (docs/applications-tierces.md):
//! - [`Nabd`] and [`Reader`]: one connection, which ends when nabd goes
//!   away (nabz lets systemd restart it);
//! - [`Link`]: a connection kept open, connected again after nabd stops or
//!   restarts, for the applications whose web page must keep working
//!   without the rabbit;
//! - [`Packets`]: the packets themselves, over any byte stream (a TCP
//!   connection, or the standard input and output of `ssh -W`), for the
//!   tools that show what nabd answers (nabzctl), and [`script`]: a file of
//!   packets played to nabd;
//! - [`request`]: one question on a connection of its own, [`gestalt`]
//!   the most asked, [`play`]: a sound on one kept until answered, and [`supply::Supply`]: the supply voltage in its
//!   answer;
//! - [`gestures`]: the gestures of the accelerometer and their actions;
//! - [`chime`]: the announcement of the hour, as nabz and nabweb-rs send it;
//! - [`curl`]: why a stream could not be opened, as nabd-rs answers it and
//!   nabweb-rs says it;
//! - [`climate`]: the temperature and the humidity of the room, in it too;
//! - [`phone`]: the music of a phone (the Bluetooth speaker), as nabz
//!   writes it and nabd-rs plays it.

pub mod chime;
pub mod climate;
pub mod colours;
pub mod curl;
pub mod gestures;
pub mod phone;
pub mod supply;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::net::{TcpStream, UnixStream};
use tokio::sync::{Mutex, broadcast, mpsc, watch};

/// Address of nabd, on the rabbit itself.
pub const ADDRESS: &str = "127.0.0.1:10543";
/// The Unix socket of nabd-rs for the third-party services installed from
/// an address (docs/applications-tierces.md): their units close the
/// loopback to them, this is how they reach nabd. Give it as the address:
/// an address starting with `/` is a Unix socket.
pub const APPLIS_SOCKET: &str = "/run/nabd-applis.sock";
/// The folder of a third-party service's sounds, in its `STATE_DIRECTORY`.
/// Over [`APPLIS_SOCKET`], nabd-rs plays [`SERVICE_SOUND`] followed by a
/// path relative to this folder, and only from it (PROTOCOL.md, "Les
/// sons d'un service tiers").
pub const SERVICE_SOUNDS: &str = "sons";
/// The prefix of a sound of [`SERVICE_SOUNDS`] in the `audio` of a packet.
pub const SERVICE_SOUND: &str = "file:";
/// The longest name of a third-party application: a first letter and 30
/// more characters.
const MAX_APPLI_NAME: usize = 31;
/// Events kept for a service slow to read (the oldest are lost beyond).
const EVENTS_CAPACITY: usize = 64;
/// Between two tries of [`Nabd::connect_within`].
const CONNECT_RETRY: Duration = Duration::from_millis(250);
/// Packets of a [`Link`] waiting to be written.
const OUTGOING_CAPACITY: usize = 16;
/// A longer line from nabd ends the connection (nabd-rs answers in a few
/// hundred bytes; a line without end would grow without bound).
pub const MAX_LINE: usize = 64 * 1024;

/// Whether `name` is the name of a third-party application:
/// `[a-z][a-z0-9-]{0,30}`. Its folder, its units (`nabz-appli-<name>`),
/// the address of its page; the same rule as nginx's location and the tool
/// `nabweb-appli`, and how nabd-rs knows the service at the other end of
/// [`APPLIS_SOCKET`].
pub fn is_appli_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && name.len() <= MAX_APPLI_NAME
}

pub mod script;

/// What nabd tells the services.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// State of the rabbit: idle, asleep, playing…
    State(String),
    /// Voice command understood by nabd: intent (`nabclockd/clock`) and,
    /// for some intents, a date (ISO 8601).
    Asr {
        intent: String,
        date: Option<String>,
    },
    /// A tag was put on the rabbit's nose, written for the tag
    /// application `app` (empty for a tag without application).
    Rfid {
        app: String,
        uid: String,
        data: Option<String>,
    },
    /// Head button: click, click_and_hold, up, double_click…
    Button(String),
    /// Ears moved by hand (idle mode): positions 0-16.
    Ears { left: i64, right: i64 },
    /// One ear moved by hand (interactive mode): "left" or "right".
    Ear(String),
    /// A gesture of the accelerometer (nabd-rs): `tilt_left`, `tap`…
    /// ([`gestures::GESTURES`]).
    Gesture(String),
    /// Answer of nabd to a packet with a request_id; for a command stopped
    /// or whose sound failed, where it was (nabd-rs).
    Response {
        request_id: String,
        status: String,
        position: Option<Position>,
    },
}

/// Where a command stopped (slot `"position"` of its response, nabd-rs:
/// PROTOCOL.md): the rank of its sound playing then, from 0 in the order of
/// its sequence (the number of its sounds once all played), and the time
/// reached in that sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub sound: usize,
    pub at: Duration,
}

impl Position {
    /// The slot of a response: the time in seconds, to the millisecond.
    pub fn to_json(self) -> Value {
        json!({"sound": self.sound, "seconds": self.at.as_millis() as f64 / 1000.0})
    }

    /// The slot of a response; None if it is not one.
    pub fn parse(value: &Value) -> Option<Position> {
        let sound = usize::try_from(value.get("sound")?.as_u64()?).ok()?;
        let at = Duration::try_from_secs_f64(value.get("seconds")?.as_f64()?).ok()?;
        Some(Position { sound, at })
    }
}

impl Event {
    /// The event of a packet from nabd; `None` for the packets no service
    /// waits for (answers without request_id, tags removed, unknown types).
    pub fn parse(packet: &Value) -> Option<Event> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        match packet["type"].as_str()? {
            "state" => Some(Event::State(text(&packet["state"])?)),
            "asr_event" => Some(Event::Asr {
                intent: text(&packet["nlu"]["intent"])?,
                date: text(&packet["nlu"]["date"]),
            }),
            "rfid_event" if packet["event"] == "detected" => Some(Event::Rfid {
                // A tag without application: "" (published on MQTT).
                app: text(&packet["app"]).unwrap_or_default(),
                uid: text(&packet["uid"]).unwrap_or_default(),
                data: text(&packet["data"]),
            }),
            "button_event" => Some(Event::Button(text(&packet["event"])?)),
            "ears_event" => Some(Event::Ears {
                left: packet["left"].as_i64()?,
                right: packet["right"].as_i64()?,
            }),
            "ear_event" => Some(Event::Ear(text(&packet["ear"])?)),
            "gesture_event" => Some(Event::Gesture(text(&packet["gesture"])?)),
            "response" => Some(Event::Response {
                request_id: text(&packet["request_id"])?,
                status: text(&packet["status"]).unwrap_or_default(),
                position: Position::parse(&packet["position"]),
            }),
            _ => None,
        }
    }
}

/// The state of the rabbit, as nabd last told it on a connection (`None`
/// until it does, and while nabd is away for a [`Link`]).
pub type RabbitState = watch::Receiver<Option<String>>;

/// Sending side of the connection, shared by the services.
pub struct Nabd {
    writer: Mutex<AnyWriter>,
    events: broadcast::Sender<Event>,
}

impl Nabd {
    /// Connects and subscribes to `subscriptions` (e.g. `asr/nabclockd`).
    /// Returns the sender, the state of the rabbit (sent by nabd on
    /// connection and on every change) and the reading side.
    pub async fn connect(
        address: &str,
        subscriptions: &[&str],
    ) -> Result<(Nabd, RabbitState, Reader)> {
        let (events, _) = broadcast::channel(EVENTS_CAPACITY);
        let (state_sender, state) = watch::channel(None);
        let (nabd, reader) = Nabd::connect_to(address, subscriptions, events, state_sender).await?;
        Ok((nabd, state, reader))
    }

    /// As `connect`, tried again every `CONNECT_RETRY` for `patience` at
    /// most: a nabd restarted just before (an upgrade) opens the hardware
    /// before it listens.
    pub async fn connect_within(
        address: &str,
        subscriptions: &[&str],
        patience: Duration,
    ) -> Result<(Nabd, RabbitState, Reader)> {
        let deadline = tokio::time::Instant::now() + patience;
        loop {
            match Nabd::connect(address, subscriptions).await {
                Err(_) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(CONNECT_RETRY).await;
                }
                connected => return connected,
            }
        }
    }

    /// As `connect`, the events and the state going to channels kept by a
    /// [`Link`] from one connection to the next.
    async fn connect_to(
        address: &str,
        subscriptions: &[&str],
        events: broadcast::Sender<Event>,
        state: watch::Sender<Option<String>>,
    ) -> Result<(Nabd, Reader)> {
        let (reader, writer) = open(address)
            .await
            .with_context(|| format!("connection to nabd ({address})"))?;
        let nabd = Nabd {
            writer: Mutex::new(writer),
            events: events.clone(),
        };
        if !subscriptions.is_empty() {
            nabd.send(&json!({"type": "mode", "mode": "idle", "events": subscriptions}))
                .await?;
        }
        Ok((
            nabd,
            Reader {
                reader,
                state,
                events,
            },
        ))
    }

    /// Changes the events received on this connection (idle mode); nabd
    /// answers with a `response` carrying `request_id`.
    pub async fn set_events(&self, subscriptions: &[&str], request_id: &str) -> Result<()> {
        self.send(&json!({"type": "mode", "mode": "idle", "events": subscriptions, "request_id": request_id}))
            .await
    }

    /// A receiver of the events of this connection, from now on.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Hands an event made by the program itself to its services, as if
    /// nabd had sent it (Telegram /meteo: the voice command of the
    /// weather). No service listening is not an error.
    pub fn inject(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Writes a packet (one line); an error once nabd is gone.
    pub async fn send(&self, packet: &Value) -> Result<()> {
        let mut line = serde_json::to_vec(packet)?;
        line.extend_from_slice(b"\r\n");
        let mut writer = self.writer.lock().await;
        writer.write_all(&line).await.context("writing to nabd")?;
        writer.flush().await.context("writing to nabd")?;
        Ok(())
    }
}

/// Reading side: hands the events to the services until nabd goes away.
pub struct Reader {
    reader: AnyReader,
    state: watch::Sender<Option<String>>,
    events: broadcast::Sender<Event>,
}

impl Reader {
    /// Runs until nabd closes the connection, or sends a line longer than
    /// [`MAX_LINE`] (then an error).
    pub async fn run(self) -> Result<()> {
        let mut reader = BufReader::new(self.reader);
        let mut line = Vec::new();
        loop {
            if !read_line(&mut reader, &mut line).await? {
                bail!("nabd closed the connection");
            }
            let packet = serde_json::from_slice::<Value>(&line);
            line.clear();
            let Ok(packet) = packet else {
                tracing::warn!("invalid packet from nabd");
                continue;
            };
            let Some(event) = Event::parse(&packet) else {
                continue;
            };
            if let Event::State(state) = &event {
                self.state.send_replace(Some(state.clone()));
            }
            // No receiver yet is not an error.
            let _ = self.events.send(event);
        }
    }
}

/// Reads the rest of a line from nabd into `line`, its end of line
/// included: `Ok(false)` when the stream ends first, an error beyond
/// [`MAX_LINE`] bytes, or when the stream ends in the middle of a line. What was read stays in `line` if the future is
/// dropped: calling again goes on with the same line (cancel safe), and the
/// caller clears `line` once it is used.
async fn read_line<R: AsyncBufRead + Unpin>(reader: &mut R, line: &mut Vec<u8>) -> Result<bool> {
    loop {
        if line.len() > MAX_LINE {
            bail!("line from nabd longer than {MAX_LINE} bytes");
        }
        if line.ends_with(b"\n") {
            return Ok(true);
        }
        let room = u64::try_from(MAX_LINE + 1 - line.len()).unwrap_or(u64::MAX);
        let read = (&mut *reader)
            .take(room)
            .read_until(b'\n', line)
            .await
            .context("reading from nabd")?;
        if read == 0 {
            if !line.is_empty() {
                line.clear();
                bail!("nabd closed the connection in the middle of a packet");
            }
            return Ok(false);
        }
    }
}

/// The packets exchanged with nabd, as they are: for the tools that show
/// what nabd answers, over a TCP connection ([`Packets::connect`]) or any
/// other byte stream (the standard input and output of `ssh -W`).
pub struct Packets<R, W> {
    reader: BufReader<R>,
    writer: W,
    /// The line being read (see `read_line`).
    line: Vec<u8>,
}

/// Any byte stream read, or written.
pub type AnyReader = Box<dyn AsyncRead + Unpin + Send>;
pub type AnyWriter = Box<dyn AsyncWrite + Unpin + Send>;

impl Packets<AnyReader, AnyWriter> {
    /// Connects to nabd at `address` (nabd greets with a `state` packet).
    pub async fn connect(address: &str) -> Result<Self> {
        let (reader, writer) = open(address)
            .await
            .with_context(|| format!("connection to nabd ({address}): is nabd-rs running?"))?;
        Ok(Packets::new(reader, writer))
    }
}

/// A connection to nabd: a Unix socket if `address` is a path (starting
/// with `/`, as [`APPLIS_SOCKET`]), else TCP (`host:port`, as [`ADDRESS`]).
async fn open(address: &str) -> std::io::Result<(AnyReader, AnyWriter)> {
    if address.starts_with('/') {
        let (reader, writer) = UnixStream::connect(address).await?.into_split();
        Ok((Box::new(reader), Box::new(writer)))
    } else {
        let (reader, writer) = TcpStream::connect(address).await?.into_split();
        Ok((Box::new(reader), Box::new(writer)))
    }
}

/// Writes a packet (one line).
async fn send_on<W: AsyncWrite + Unpin>(writer: &mut W, packet: &Value) -> Result<()> {
    let mut line = serde_json::to_vec(packet)?;
    line.extend_from_slice(b"\r\n");
    writer.write_all(&line).await.context("writing to nabd")?;
    writer.flush().await.context("writing to nabd")?;
    Ok(())
}

/// The next packet from nabd (see [`Packets::receive`]).
async fn receive_on<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
) -> Result<Option<Value>> {
    loop {
        if !read_line(reader, line).await? {
            return Ok(None);
        }
        let text = std::mem::take(line);
        if text.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return serde_json::from_slice(&text)
            .context("invalid packet from nabd")
            .map(Some);
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Packets<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Packets {
            reader: BufReader::new(reader),
            writer,
            line: Vec::new(),
        }
    }

    /// Writes a packet (one line).
    pub async fn send(&mut self, packet: &Value) -> Result<()> {
        send_on(&mut self.writer, packet).await
    }

    /// The next packet from nabd, `None` once nabd closed the connection;
    /// an error for a line that is not JSON or longer than [`MAX_LINE`],
    /// or cut by the end of the connection. Cancel safe: a packet half read
    /// when the future is dropped is read whole by the next call.
    pub async fn receive(&mut self) -> Result<Option<Value>> {
        receive_on(&mut self.reader, &mut self.line).await
    }

    /// Sends `packet` and returns nabd's `response` to it: the packet that
    /// carries the same `request_id`. What comes before is skipped: the
    /// greeting (`state`), events, other answers, and lines that are not
    /// JSON. An error if `packet` has no `request_id`, if the connection fails
    /// or closes first, or after `timeout`. A `response` may say
    /// `"status": "error"`: the caller looks.
    ///
    /// A timeout does not take the packet back: nabd may still carry it out.
    /// Send it again only if doing it twice does no harm (`gestalt`, yes; a
    /// `command`, no).
    pub async fn exchange(&mut self, packet: &Value, timeout: Duration) -> Result<Value> {
        let Some(request_id) = packet["request_id"].as_str() else {
            bail!("a request to nabd needs a request_id");
        };
        let answer = async {
            self.send(packet).await?;
            self.response(request_id).await
        };
        tokio::time::timeout(timeout, answer)
            .await
            .with_context(|| format!("nabd did not answer within {} ms", timeout.as_millis()))?
    }

    /// nabd's `response` to the packet sent with `request_id`, however
    /// long it takes; what comes before is skipped ([`Packets::exchange`]).
    async fn response(&mut self, request_id: &str) -> Result<Value> {
        loop {
            match self.receive().await {
                Ok(Some(answer)) => {
                    if answer["type"] == "response" && answer["request_id"] == request_id {
                        return Ok(answer);
                    }
                }
                Ok(None) => bail!("nabd closed the connection before answering"),
                // A line that is not JSON is skipped, as a packet for
                // someone else: the line is read whole, the next one is
                // whole too.
                Err(error) if error.downcast_ref::<serde_json::Error>().is_some() => {
                    tracing::debug!("skipped from nabd: {error:#}");
                }
                Err(error) => return Err(error),
            }
        }
    }
}

/// How long nabd may take to accept a connection and greet it ([`play`]).
const GREETING_WAIT: Duration = Duration::from_secs(2);

/// What became of a packet that plays, sent by [`play`].
#[derive(Debug, Clone, PartialEq)]
pub enum Played {
    /// nabd answered within the wait: the sound ended, was stopped, or
    /// was refused (the caller looks: [`curl::radio_outcome`]).
    Answered(Value),
    /// No answer within the wait: it plays (a radio never ends).
    Playing,
    /// The rabbit was busy (its state on connection not `idle`): the
    /// packet waits for its turn, after what plays.
    Waiting,
}

/// Has the rabbit play `packet` (a `command` or a `message` with a
/// `request_id`) on a connection of its own to nabd at `address`, and
/// waits `wait` at most for its answer, if the rabbit was idle. The
/// connection stays open in a task of its own until nabd answers: nabd
/// drops the packets of a closed connection that still wait for their
/// turn. An error: nabd not reached (nothing sent), or the connection
/// lost before an answer.
pub async fn play(address: &str, packet: &Value, wait: Duration) -> Result<Played> {
    let Some(request_id) = packet["request_id"].as_str().map(str::to_owned) else {
        bail!("a request to nabd needs a request_id");
    };
    let greeted = async {
        let mut packets = Packets::connect(address).await?;
        let greeting = packets.receive().await?;
        anyhow::Ok((packets, greeting))
    };
    let (mut packets, greeting) = tokio::time::timeout(GREETING_WAIT, greeted)
        .await
        .context("nabd did not greet in time")??;
    let idle = greeting.is_some_and(|state| state["type"] == "state" && state["state"] == "idle");
    packets.send(packet).await?;
    if idle && let Ok(answer) = tokio::time::timeout(wait, packets.response(&request_id)).await {
        return answer.map(Played::Answered);
    }
    tokio::spawn(async move {
        if let Err(error) = packets.response(&request_id).await {
            tracing::debug!("a packet that plays, not answered: {error:#}");
        }
    });
    Ok(if idle {
        Played::Playing
    } else {
        Played::Waiting
    })
}

/// One question to nabd at `address` (a Unix socket if it starts with `/`,
/// else TCP), on a connection of its own: [`Packets::exchange`], `timeout`
/// counting the connection too. The connection closes once answered.
///
/// The error is an [`anyhow::Error`] for now: the error kinds nabweb-rs tells
/// apart (nabd not running, busy, too slow) come when its own connection
/// moves here. A timeout can already be told apart:
/// `error.downcast_ref::<tokio::time::error::Elapsed>()`.
pub async fn request(address: &str, packet: &Value, timeout: Duration) -> Result<Value> {
    if packet["request_id"].as_str().is_none() {
        bail!("a request to nabd needs a request_id");
    }
    let started = tokio::time::Instant::now();
    let connect = Packets::connect(address);
    let mut packets = tokio::time::timeout(timeout, connect)
        .await
        .with_context(|| format!("nabd did not answer within {} ms", timeout.as_millis()))??;
    packets
        .exchange(packet, timeout.saturating_sub(started.elapsed()))
        .await
}

/// The packet of nabd that says `audio` (resources of sounds), by
/// `expiration` at the latest (an RFC 3339 instant).
pub fn command(audio: Vec<String>, expiration: &str) -> Value {
    json!({
        "type": "command",
        "sequence": [{"audio": audio}],
        "expiration": expiration,
    })
}

/// How long the system runs (`/proc/uptime`), if it can be read: the
/// warm-up of the board of the room counts from it
/// ([`climate::WARMUP_S`]), the System page shows it.
pub fn system_uptime() -> Option<Duration> {
    parse_uptime(&std::fs::read_to_string("/proc/uptime").ok()?)
}

fn parse_uptime(text: &str) -> Option<Duration> {
    let seconds: f64 = text.split_whitespace().next()?.parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

/// nabd answers `gestalt` within this.
pub const GESTALT_WAIT: Duration = Duration::from_secs(2);

/// What nabd at `address` knows of the rabbit (`gestalt`: its state, its
/// hardware, [`supply`], [`climate`]…), on a connection of its own,
/// [`GESTALT_WAIT`] at most.
pub async fn gestalt(address: &str) -> Result<Value> {
    let packet = json!({"type": "gestalt", "request_id": "gestalt"});
    request(address, &packet, GESTALT_WAIT).await
}

/// Next event for a service; `None` when the reader is gone. A service too
/// slow to read loses the oldest events (logged), never blocks the others.
pub async fn next_event(events: &mut broadcast::Receiver<Event>) -> Option<Event> {
    loop {
        match events.recv().await {
            Ok(event) => return Some(event),
            Err(broadcast::error::RecvError::Lagged(lost)) => {
                tracing::warn!(lost, "events from nabd lost");
            }
            Err(broadcast::error::RecvError::Closed) => return None,
        }
    }
}

/// A connection to nabd kept open by a task of its own: subscribed to its
/// events at each connection, connected again `retry_delay` after a
/// failure or a disconnection, for as long as the program runs. Packets
/// sent while nabd is away are dropped: what an application asks of the
/// rabbit is meant for now. An application sends again what must last (its
/// info) each time [`Link::connected`] becomes true.
pub struct Link {
    outgoing: mpsc::Sender<Value>,
    connected: watch::Receiver<bool>,
    state: RabbitState,
    events: broadcast::Sender<Event>,
}

impl Link {
    /// Starts the task (within a tokio runtime). The events are received
    /// by the receivers of [`Link::events`]; take the first one before
    /// awaiting anything, not to miss the first events.
    pub fn spawn(address: &str, subscriptions: &[&str], retry_delay: Duration) -> Link {
        let (outgoing, outgoing_receiver) = mpsc::channel(OUTGOING_CAPACITY);
        let (connected_sender, connected) = watch::channel(false);
        let (state_sender, state) = watch::channel(None);
        let (events, _) = broadcast::channel(EVENTS_CAPACITY);
        let task = Connector {
            address: address.to_owned(),
            subscriptions: subscriptions.iter().map(|&s| s.to_owned()).collect(),
            retry_delay,
            outgoing: outgoing_receiver,
            connected: connected_sender,
            state: state_sender,
            events: events.clone(),
        };
        tokio::spawn(task.run());
        Link {
            outgoing,
            connected,
            state,
            events,
        }
    }

    /// Sends a packet if nabd is connected; drops it otherwise (nabd away,
    /// or too many packets waiting).
    pub fn send(&self, packet: Value) {
        if *self.connected.borrow() {
            let _ = self.outgoing.try_send(packet);
        }
    }

    /// Whether nabd is connected, and its changes.
    pub fn connected(&self) -> watch::Receiver<bool> {
        self.connected.clone()
    }

    /// The state of the rabbit ("idle", "asleep"…), `None` while nabd is
    /// away.
    pub fn state(&self) -> RabbitState {
        self.state.clone()
    }

    /// A receiver of the events of every connection, from now on.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

/// The task of a [`Link`].
struct Connector {
    address: String,
    subscriptions: Vec<String>,
    retry_delay: Duration,
    outgoing: mpsc::Receiver<Value>,
    connected: watch::Sender<bool>,
    state: watch::Sender<Option<String>>,
    events: broadcast::Sender<Event>,
}

impl Connector {
    async fn run(mut self) {
        loop {
            let subscriptions: Vec<&str> = self.subscriptions.iter().map(String::as_str).collect();
            let connection = Nabd::connect_to(
                &self.address,
                &subscriptions,
                self.events.clone(),
                self.state.clone(),
            )
            .await;
            match connection {
                Ok((nabd, reader)) => {
                    // Packets left from the previous connection are stale.
                    while self.outgoing.try_recv().is_ok() {}
                    self.connected.send_replace(true);
                    tracing::info!("connected to nabd");
                    let outgoing = &mut self.outgoing;
                    let writer = async {
                        while let Some(packet) = outgoing.recv().await {
                            nabd.send(&packet).await?;
                        }
                        // The Link is gone: nothing more to send.
                        Ok(())
                    };
                    let ended = tokio::select! {
                        result = reader.run() => result,
                        result = writer => result,
                    };
                    self.connected.send_replace(false);
                    self.state.send_replace(None);
                    match ended {
                        Ok(()) => return,
                        Err(error) => tracing::warn!("nabd: {error:#}"),
                    }
                }
                Err(error) => tracing::debug!("nabd: {error:#}"),
            }
            if self.outgoing.is_closed() {
                return;
            }
            tokio::time::sleep(self.retry_delay).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn uptime_of_the_system() {
        assert_eq!(
            parse_uptime("604800.52 2210011.40\n"),
            Some(Duration::from_secs_f64(604800.52))
        );
        assert_eq!(parse_uptime(""), None);
        assert_eq!(parse_uptime("-3 1"), None);
    }

    #[test]
    fn events() {
        assert_eq!(
            Event::parse(&json!({"type": "state", "state": "asleep"})),
            Some(Event::State("asleep".to_owned()))
        );
        assert_eq!(
            Event::parse(
                &json!({"type": "asr_event", "nlu": {"intent": "nabweatherd/forecast", "date": "2026-11-29T00:00:00"}})
            ),
            Some(Event::Asr {
                intent: "nabweatherd/forecast".to_owned(),
                date: Some("2026-11-29T00:00:00".to_owned())
            })
        );
        assert_eq!(
            Event::parse(
                &json!({"type": "rfid_event", "event": "detected", "app": "nabradio", "uid": "d0:02"})
            ),
            Some(Event::Rfid {
                app: "nabradio".to_owned(),
                uid: "d0:02".to_owned(),
                data: None
            })
        );
        assert_eq!(
            Event::parse(&json!({"type": "rfid_event", "event": "removed", "app": "nabradio"})),
            None
        );
        assert_eq!(
            Event::parse(&json!({"type": "button_event", "event": "click"})),
            Some(Event::Button("click".to_owned()))
        );
        assert_eq!(
            Event::parse(&json!({"type": "ears_event", "left": 3, "right": 10})),
            Some(Event::Ears { left: 3, right: 10 })
        );
        assert_eq!(
            Event::parse(&json!({"type": "response", "request_id": "intro", "status": "ok"})),
            Some(Event::Response {
                request_id: "intro".to_owned(),
                status: "ok".to_owned(),
                position: None,
            })
        );
        // Where a command stopped (nabd-rs); a slot that is not one is
        // left out.
        let stopped = |position: Value| {
            Event::parse(&json!({
                "type": "response", "request_id": "reading", "status": "canceled",
                "position": position,
            }))
        };
        assert_eq!(
            stopped(json!({"sound": 1, "seconds": 754.25})),
            Some(Event::Response {
                request_id: "reading".to_owned(),
                status: "canceled".to_owned(),
                position: Some(Position {
                    sound: 1,
                    at: Duration::from_millis(754_250)
                }),
            })
        );
        for wrong in [
            json!({"sound": -1, "seconds": 3}),
            json!({"sound": 0, "seconds": -3}),
            json!({"sound": 0}),
            json!("3"),
        ] {
            assert!(
                matches!(
                    stopped(wrong.clone()),
                    Some(Event::Response { position: None, .. })
                ),
                "{wrong}"
            );
        }
        let position = Position {
            sound: 2,
            at: Duration::from_micros(61_500_400),
        };
        assert_eq!(position.to_json(), json!({"sound": 2, "seconds": 61.5}));
        assert_eq!(
            Event::parse(&json!({"type": "gesture_event", "gesture": "tilt_left", "time": 1.5})),
            Some(Event::Gesture("tilt_left".to_owned()))
        );
        // Answers without request_id concern nobody.
        assert_eq!(
            Event::parse(&json!({"type": "response", "status": "ok"})),
            None
        );
    }

    /// A line of the fake nabd, as JSON.
    async fn read_packet(
        lines: &mut tokio::io::Lines<BufReader<tokio::net::TcpStream>>,
    ) -> Result<Value> {
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .context("no packet")??
            .context("connection closed")?;
        Ok(serde_json::from_str(&line)?)
    }

    /// A fake nabd for one connection: greets, reads one request, then sends
    /// `answers` (raw lines; `"ID"` becomes the request's id), then keeps
    /// the connection open (`hold`) or closes it.
    async fn answering(answers: Vec<String>, hold: bool) -> Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        tokio::spawn(async move {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (reader, mut writer) = stream.into_split();
            let mut lines = BufReader::new(reader).lines();
            let greeting = json!({"type": "state", "state": "idle"});
            if send_on(&mut writer, &greeting).await.is_err() {
                return;
            }
            let Ok(Some(line)) = lines.next_line().await else {
                return;
            };
            let request: Value = serde_json::from_str(&line).unwrap_or_default();
            let id = request["request_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            for answer in answers {
                let line = format!("{}\r\n", answer.replace("\"ID\"", &format!("\"{id}\"")));
                if writer.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
            if hold {
                // The timeout must end the request.
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });
        Ok(address)
    }

    fn gestalt() -> Value {
        json!({"type": "gestalt", "request_id": "etat"})
    }

    /// The answer is the response with the request's id: not the greeting,
    /// not an event, not another client's response, and a line that is not
    /// JSON does not end it.
    #[tokio::test]
    async fn a_request_waits_for_its_response() -> Result<()> {
        let address = answering(
            vec![
                r#"{"type": "ears_event", "left": 3, "right": 4}"#.to_owned(),
                "pas du JSON".to_owned(),
                r#"{"type": "response", "request_id": "other", "status": "ok"}"#.to_owned(),
                r#"{"type": "response", "request_id": "ID", "status": "ok", "hardware": {}}"#
                    .to_owned(),
            ],
            true,
        )
        .await?;
        let answer = request(&address, &gestalt(), Duration::from_secs(5)).await?;
        assert_eq!(answer["request_id"], "etat");
        assert_eq!(answer["hardware"], json!({}));
        Ok(())
    }

    #[tokio::test]
    async fn a_request_ends_on_a_timeout() -> Result<()> {
        let address = answering(vec![], true).await?;
        let error = request(&address, &gestalt(), Duration::from_millis(200))
            .await
            .err()
            .context("request succeeded although nabd never answered")?;
        assert!(
            error
                .downcast_ref::<tokio::time::error::Elapsed>()
                .is_some(),
            "{error:#}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_request_ends_when_nabd_closes() -> Result<()> {
        let address = answering(vec![], false).await?;
        let error = request(&address, &gestalt(), Duration::from_secs(5))
            .await
            .err()
            .context("request succeeded although nabd closed")?;
        assert!(error.to_string().contains("closed"), "{error:#}");
        Ok(())
    }

    /// A sound sent while the rabbit plays waits for its turn: told at
    /// once, its connection kept open until nabd answers (nabd drops the
    /// packets of a closed connection); the rabbit idle, the same after
    /// the wait.
    #[tokio::test]
    async fn a_sound_kept_until_answered() -> Result<()> {
        let radio = json!({"type": "message", "request_id": "radio"});
        for (state, expected) in [("playing", Played::Waiting), ("idle", Played::Playing)] {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let address = listener.local_addr()?.to_string();
            let nabd = async {
                let (stream, _) = listener.accept().await?;
                let (reader, mut writer) = stream.into_split();
                send_on(&mut writer, &json!({"type": "state", "state": state})).await?;
                let mut lines = BufReader::new(reader).lines();
                let line = lines.next_line().await?.context("closed")?;
                anyhow::Ok((lines, writer, serde_json::from_str::<Value>(&line)?))
            };
            let started = tokio::time::Instant::now();
            let (played, nabd) =
                tokio::join!(play(&address, &radio, Duration::from_millis(300)), nabd);
            assert_eq!(played?, expected, "{state}");
            let waited = started.elapsed() >= Duration::from_millis(300);
            assert_eq!(waited, state == "idle", "{state}");
            let (mut lines, mut writer, received) = nabd?;
            assert_eq!(received, radio);
            let still_open = tokio::time::timeout(Duration::from_millis(300), lines.next_line());
            assert!(still_open.await.is_err(), "{state}: connection closed");
            let answer = json!({"type": "response", "request_id": "radio", "status": "canceled"});
            send_on(&mut writer, &answer).await?;
            let closed = tokio::time::timeout(Duration::from_secs(5), lines.next_line());
            assert_eq!(closed.await??, None, "{state}: connection kept");
        }
        Ok(())
    }

    /// The answer within the wait is given; nabd not reached, an error
    /// (nothing sent: not taken for a sound that plays).
    #[tokio::test]
    async fn a_sound_answered_or_not_sent() -> Result<()> {
        let refused = r#"{"type": "response", "request_id": "ID", "status": "error", "curl": 6}"#;
        let address = answering(vec![refused.to_owned()], true).await?;
        let radio = json!({"type": "message", "request_id": "radio"});
        let played = play(&address, &radio, Duration::from_secs(5)).await?;
        let Played::Answered(answer) = played else {
            bail!("not answered: {played:?}");
        };
        assert_eq!(answer["curl"], 6);
        let free = TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?
            .to_string();
        assert!(play(&free, &radio, Duration::from_secs(5)).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_request_needs_nabd_and_an_id() -> Result<()> {
        // A port nobody listens on (bound, then freed).
        let free = TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?
            .to_string();
        let error = request(&free, &gestalt(), Duration::from_secs(5))
            .await
            .err()
            .context("request succeeded without nabd")?;
        assert!(
            error.to_string().contains("connection to nabd"),
            "{error:#}"
        );
        // Without an id, no answer could be told apart: refused at once.
        let error = request(&free, &json!({"type": "gestalt"}), Duration::from_secs(5))
            .await
            .err()
            .context("request without request_id succeeded")?;
        assert!(error.to_string().contains("request_id"), "{error:#}");
        Ok(())
    }

    async fn until(connected: &mut watch::Receiver<bool>, wanted: bool) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(5), connected.wait_for(|c| *c == wanted))
            .await
            .context("connection state not reached")??;
        Ok(())
    }

    /// The link subscribes at each connection, hands the events over,
    /// connects again after nabd goes away, and drops the packets sent
    /// meanwhile.
    /// A nabd that listens a moment later is waited for; one that never
    /// listens is given up after the patience.
    #[tokio::test]
    async fn connect_waits_for_nabd() -> Result<()> {
        // A free address: bound, then let go.
        let address = TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?
            .to_string();
        let late = {
            let address = address.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                let listener = TcpListener::bind(&address).await?;
                let (stream, _) = listener.accept().await?;
                let mut lines = BufReader::new(stream).lines();
                read_packet(&mut lines).await
            })
        };
        Nabd::connect_within(&address, &["button"], Duration::from_secs(10)).await?;
        assert_eq!(
            late.await??,
            json!({"type": "mode", "mode": "idle", "events": ["button"]})
        );

        let started = tokio::time::Instant::now();
        let refused = Nabd::connect_within(&address, &[], Duration::from_millis(500)).await;
        assert!(refused.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        Ok(())
    }

    #[tokio::test]
    async fn link_connects_again() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let link = Link::spawn(&address, &["button"], Duration::from_millis(50));
        let mut connected = link.connected();
        let mut state = link.state();
        let mut events = link.events();

        let (stream, _) = listener.accept().await?;
        let mut lines = BufReader::new(stream).lines();
        assert_eq!(
            read_packet(&mut lines).await?,
            json!({"type": "mode", "mode": "idle", "events": ["button"]})
        );
        until(&mut connected, true).await?;
        link.send(json!({"type": "info", "info_id": "essai"}));
        assert_eq!(read_packet(&mut lines).await?["info_id"], "essai");
        let mut stream = lines.into_inner().into_inner();
        stream
            .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\r\n")
            .await?;
        stream
            .write_all(b"{\"type\":\"button_event\",\"event\":\"click\"}\r\n")
            .await?;
        assert_eq!(
            next_event(&mut events).await,
            Some(Event::State("idle".to_owned()))
        );
        assert_eq!(
            next_event(&mut events).await,
            Some(Event::Button("click".to_owned()))
        );
        assert_eq!(state.borrow_and_update().as_deref(), Some("idle"));

        // nabd goes away: no state any more, and nothing is sent meanwhile.
        drop(stream);
        until(&mut connected, false).await?;
        assert_eq!(*state.borrow_and_update(), None);
        link.send(json!({"type": "info", "info_id": "perdu"}));

        // nabd is back: subscribed again, same events channel.
        let (stream, _) = listener.accept().await?;
        let mut lines = BufReader::new(stream).lines();
        assert_eq!(read_packet(&mut lines).await?["type"], "mode");
        until(&mut connected, true).await?;
        link.send(json!({"type": "info", "info_id": "retour"}));
        // Not "perdu": the first packet after the subscription.
        assert_eq!(read_packet(&mut lines).await?["info_id"], "retour");
        let mut stream = lines.into_inner().into_inner();
        stream
            .write_all(b"{\"type\":\"button_event\",\"event\":\"double_click\"}\r\n")
            .await?;
        assert_eq!(
            next_event(&mut events).await,
            Some(Event::Button("double_click".to_owned()))
        );
        Ok(())
    }

    /// An address starting with `/` is a Unix socket (that of the
    /// third-party services, APPLIS_SOCKET): the link and the packets
    /// go through it as through TCP.
    #[tokio::test]
    async fn socket_unix() -> Result<()> {
        assert!(APPLIS_SOCKET.starts_with('/'));
        let directory = std::env::temp_dir().join(format!("nabclient-unix-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("nabd.sock");
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path)?;
        let address = path.to_string_lossy().into_owned();
        let link = Link::spawn(&address, &["button"], Duration::from_millis(50));
        let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await??;
        let mut lines = BufReader::new(stream).lines();
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await??
            .context("closed")?;
        assert_eq!(
            serde_json::from_str::<Value>(&line)?,
            json!({"type": "mode", "mode": "idle", "events": ["button"]})
        );
        until(&mut link.connected(), true).await?;
        let (packets, accepted) = tokio::join!(Packets::connect(&address), listener.accept());
        packets?;
        accepted?;
        let missing = directory.join("absent.sock");
        assert!(Packets::connect(&missing.to_string_lossy()).await.is_err());
        std::fs::remove_dir_all(&directory)?;
        Ok(())
    }

    /// No nabd at all: the link keeps trying, and sends nothing.
    #[tokio::test]
    async fn link_without_nabd() -> Result<()> {
        // A port that was free a moment ago: nobody listens on it.
        let address = TcpListener::bind("127.0.0.1:0").await?.local_addr()?;
        let link = Link::spawn(&address.to_string(), &[], Duration::from_millis(20));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!*link.connected().borrow());
        assert_eq!(*link.state().borrow(), None);
        link.send(json!({"type": "info", "info_id": "x"}));
        // It connects once nabd listens there, and the packet sent before
        // is gone.
        let listener = TcpListener::bind(address).await?;
        let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await??;
        until(&mut link.connected(), true).await?;
        link.send(json!({"type": "info", "info_id": "y"}));
        let mut lines = BufReader::new(stream).lines();
        assert_eq!(read_packet(&mut lines).await?["info_id"], "y");
        Ok(())
    }

    /// A line longer than MAX_LINE ends the connection, a shorter one is
    /// read whole.
    #[tokio::test]
    async fn lines_too_long() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (connected, accepted) = tokio::join!(Nabd::connect(&address, &[]), listener.accept());
        let (nabd, _state, reader) = connected?;
        let mut events = nabd.events();
        let (mut stream, _) = accepted?;
        let reading = tokio::spawn(reader.run());
        // Just below the limit (with its \r\n): read.
        let state = "x".repeat(MAX_LINE - 32);
        let packet = format!("{{\"type\":\"state\",\"state\":\"{state}\"}}\r\n");
        assert!(packet.len() <= MAX_LINE);
        stream.write_all(packet.as_bytes()).await?;
        assert_eq!(next_event(&mut events).await, Some(Event::State(state)));
        // Beyond, without end of line: the reader stops with an error.
        stream.write_all(&vec![b' '; MAX_LINE + 10]).await?;
        let ended = tokio::time::timeout(Duration::from_secs(5), reading).await??;
        assert!(ended.is_err_and(|error| error.to_string().contains("longer than")));
        Ok(())
    }
}
