//! Client of the protocol of nabd (nabd-rs, or pynab's nabd), the daemon
//! that drives the rabbit: JSON packets, one per line, on 127.0.0.1:10543
//! (PROTOCOL.md at the root of the repository).
//!
//! Shared by nabz and the third-party applications
//! (docs/applications-tierces.md):
//! - [`Nabd`] and [`Reader`]: one connection, which ends when nabd goes
//!   away (nabz lets systemd restart it);
//! - [`Link`]: a connection kept open, connected again after nabd stops or
//!   restarts, for the applications whose web page must keep working
//!   without the rabbit.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex, broadcast, mpsc, watch};

/// Address of nabd, on the rabbit itself.
pub const ADDRESS: &str = "127.0.0.1:10543";
/// Events kept for a service slow to read (the oldest are lost beyond).
const EVENTS_CAPACITY: usize = 64;
/// Packets of a [`Link`] waiting to be written.
const OUTGOING_CAPACITY: usize = 16;
/// A longer line from nabd ends the connection (nabd-rs answers in a few
/// hundred bytes; a line without end would grow without bound).
pub const MAX_LINE: usize = 64 * 1024;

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
    /// Answer of nabd to a packet with a request_id.
    Response { request_id: String, status: String },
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
            "response" => Some(Event::Response {
                request_id: text(&packet["request_id"])?,
                status: text(&packet["status"]).unwrap_or_default(),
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
    writer: Mutex<OwnedWriteHalf>,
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

    /// As `connect`, the events and the state going to channels kept by a
    /// [`Link`] from one connection to the next.
    async fn connect_to(
        address: &str,
        subscriptions: &[&str],
        events: broadcast::Sender<Event>,
        state: watch::Sender<Option<String>>,
    ) -> Result<(Nabd, Reader)> {
        let stream = TcpStream::connect(address)
            .await
            .with_context(|| format!("connection to nabd ({address})"))?;
        let (reader, writer) = stream.into_split();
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
    reader: OwnedReadHalf,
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
            line.clear();
            let limit = u64::try_from(MAX_LINE + 1).unwrap_or(u64::MAX);
            let read = (&mut reader)
                .take(limit)
                .read_until(b'\n', &mut line)
                .await
                .context("reading from nabd")?;
            if read == 0 {
                bail!("nabd closed the connection");
            }
            if line.len() > MAX_LINE {
                bail!("line from nabd longer than {MAX_LINE} bytes");
            }
            let Ok(packet) = serde_json::from_slice::<Value>(&line) else {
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
                status: "ok".to_owned()
            })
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

    async fn until(connected: &mut watch::Receiver<bool>, wanted: bool) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(5), connected.wait_for(|c| *c == wanted))
            .await
            .context("connection state not reached")??;
        Ok(())
    }

    /// The link subscribes at each connection, hands the events over,
    /// connects again after nabd goes away, and drops the packets sent
    /// meanwhile.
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
    async fn lignes_trop_longues() -> Result<()> {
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
