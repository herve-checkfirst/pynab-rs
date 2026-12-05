//! Connection to nabd-rs (or pynab's nabd), the daemon that drives the
//! rabbit: JSON packets, one per line, on 127.0.0.1:10543.
//!
//! The main connection serves most services of nabz: it subscribes to
//! their events (voice commands `asr/<service>`, tags `rfid/<service>`,
//! button) and hands them to each service through a broadcast channel. The interactive services and
//! Mastodon change the mode of their connection: they have their own
//! (`on_own_connection`).

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex, broadcast, watch};

pub const ADDRESS: &str = "127.0.0.1:10543";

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
    /// A tag of this application was put on the rabbit's nose.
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
    ) -> Result<(Nabd, watch::Receiver<Option<String>>, Reader)> {
        let stream = TcpStream::connect(address)
            .await
            .with_context(|| format!("connection to nabd ({address})"))?;
        let (reader, writer) = stream.into_split();
        let (state_sender, state) = watch::channel(None);
        let (events, _) = broadcast::channel(64);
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
            state,
            Reader {
                reader,
                state: state_sender,
                events,
            },
        ))
    }

    /// Changes the events received on this connection (idle mode).
    pub async fn listen(&self, subscriptions: &[&str], request_id: &str) -> Result<()> {
        self.send(&json!({"type": "mode", "mode": "idle", "events": subscriptions, "request_id": request_id}))
            .await
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Hands an event made by nabz itself to the services, as if nabd had
    /// sent it (Telegram /meteo: the voice command of the weather). No
    /// service listening is not an error.
    pub fn inject(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub async fn send(&self, packet: &Value) -> Result<()> {
        let mut line = serde_json::to_vec(packet)?;
        line.extend_from_slice(b"\r\n");
        let mut writer = self.writer.lock().await;
        writer.write_all(&line).await.context("writing to nabd")?;
        writer.flush().await.context("writing to nabd")?;
        Ok(())
    }
}

/// Runs `service` on a connection of its own (subscribed to
/// `subscriptions`) until nabd goes away: for the services that change the
/// mode of their connection (interactive services, Mastodon's ears).
pub async fn on_own_connection<F, Fut>(subscriptions: &[&str], service: F) -> Result<()>
where
    F: FnOnce(std::sync::Arc<Nabd>, broadcast::Receiver<Event>) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let (nabd, _state, reader) = Nabd::connect(ADDRESS, subscriptions).await?;
    let nabd = std::sync::Arc::new(nabd);
    let events = nabd.subscribe();
    tokio::select! {
        result = reader.run() => result,
        result = service(nabd, events) => result,
    }
}

/// Reading side: hands the events to the services until nabd goes away.
pub struct Reader {
    reader: OwnedReadHalf,
    state: watch::Sender<Option<String>>,
    events: broadcast::Sender<Event>,
}

impl Reader {
    /// Runs until nabd closes the connection (then an error: systemd restarts us).
    pub async fn run(self) -> Result<()> {
        let mut lines = BufReader::new(self.reader).lines();
        while let Some(line) = lines.next_line().await.context("reading from nabd")? {
            let Ok(packet) = serde_json::from_str::<Value>(&line) else {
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
        bail!("nabd closed the connection")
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
