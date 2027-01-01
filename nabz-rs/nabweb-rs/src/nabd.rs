//! Requests to nabd (PROTOCOL.md): one JSON packet per line on TCP, as
//! Django did (pynab: nabcommon/services.py). Error messages are the same:
//! the pages show them.

use std::fmt;
use std::time::Duration;

use nabclient::Played;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// nabd sends its state as soon as a client connects.
const STATE_TIMEOUT: Duration = Duration::from_secs(1);
/// nabd-rs answers a `config-update` once the setting is read again.
const CONFIG_UPDATE_WAIT: Duration = Duration::from_secs(2);
/// nabd-rs sends a `visual` packet at least every 10 s to the connections
/// that watch (PROTOCOL.md): silent longer, it is gone.
const VISUAL_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest packet read, as nabd-rs (`MAX_LINE` of its nabd.rs).
const MAX_LINE: u64 = 1 << 20;

#[derive(Debug, PartialEq)]
pub enum NabdError {
    NotRunning,
    /// No connection or no state in time.
    Unresponsive,
    Closed,
    InvalidPacket,
    ExpectedState,
    Busy(String),
    /// No answer to a request in time (`NabdTimeout` in Python).
    Timeout(String),
}

impl fmt::Display for NabdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NabdError::NotRunning => write!(f, "Nabd is not running."),
            NabdError::Unresponsive => write!(f, "Communication with Nabd timed out."),
            NabdError::Closed => write!(f, "Nabd closed the connection."),
            NabdError::InvalidPacket => write!(f, "Nabd sent an invalid packet."),
            NabdError::ExpectedState => write!(f, "Expected state packet"),
            NabdError::Busy(state) => write!(f, "Nabaztag is busy ({state})"),
            NabdError::Timeout(kind) => write!(f, "Communication with Nabd timed out ({kind})."),
        }
    }
}

impl std::error::Error for NabdError {}

/// Address of nabd.
#[derive(Debug, Clone)]
pub struct Nabd {
    address: String,
}

impl Nabd {
    pub fn new(address: &str) -> Nabd {
        Nabd {
            address: address.to_owned(),
        }
    }

    /// Sends `packet` (a JSON object) and returns the answer of nabd to it,
    /// waiting at most `wait`. With `idle`, the rabbit must be idle.
    pub async fn request(
        &self,
        packet: Value,
        wait: Duration,
        idle: bool,
    ) -> Result<Value, NabdError> {
        let mut connection = Connection::open(&self.address).await?;
        if idle {
            connection.expect_idle().await?;
        }
        connection.exchange(packet, wait).await
    }

    /// Has the rabbit play `packet` (a `command` or a `message`), as
    /// `nabclient::play` does for nabz: the answer waited for `wait` at
    /// most if the rabbit was idle (its state on connection), the
    /// connection kept open in a task of its own until nabd answers (nabd
    /// drops the packets of a closed connection that still wait for their
    /// turn).
    pub async fn play(&self, packet: Value, wait: Duration) -> Result<Played, NabdError> {
        let mut connection = Connection::open(&self.address).await?;
        let idle = connection.state().await? == "idle";
        let request_id = connection.send_request(packet).await?;
        if idle && let Ok(answer) = timeout(wait, connection.response(&request_id)).await {
            return answer.map(Played::Answered);
        }
        tokio::spawn(async move {
            if let Err(error) = connection.response(&request_id).await {
                tracing::debug!(%error, "a packet that plays, not answered");
            }
        });
        Ok(if idle {
            Played::Playing
        } else {
            Played::Waiting
        })
    }

    /// Tells nabd that a setting of `slot` changed in the database
    /// (`config-update`, PROTOCOL.md: `"locale"`, `"heartbeat"`,
    /// `"gestures"`, `"climate"`): nabd-rs reads it again, then answers.
    /// Not told (nabd stopped, or slow): logged, nabd reads it at its start.
    pub async fn config_update(&self, slot: &str) {
        let packet = json!({"type": "config-update", "service": "nabd", "slot": slot});
        if let Err(error) = self.request(packet, CONFIG_UPDATE_WAIT, false).await {
            tracing::info!(%error, slot, "setting not sent to nabd");
        }
    }

    /// The state of the rabbit (`idle`, `asleep`, `playing`…), as nabd sends
    /// it on connection.
    pub async fn state(&self) -> Result<String, NabdError> {
        Connection::open(&self.address).await?.state().await
    }

    /// A connection that watches the rabbit (`watch`, nabd-rs only): it then
    /// receives `visual` packets and the gestures of the accelerometer
    /// (`Connection::watched`), asked for before (PROTOCOL.md), and sends
    /// nothing else. pynab's nabd, or nabd-rs with too many watchers: an
    /// error.
    pub async fn watch(&self) -> Result<Connection, NabdError> {
        let mut connection = Connection::open(&self.address).await?;
        // No answer awaited: nabd takes the packets of a connection in
        // order, so the gestures are asked for before the watching starts.
        let mode = json!({"type": "mode", "mode": "idle", "events": ["gesture"]});
        connection.send(&mode).await?;
        let answer = connection
            .exchange(json!({"type": "watch"}), STATE_TIMEOUT)
            .await?;
        if answer["status"] != "ok" {
            return Err(NabdError::InvalidPacket);
        }
        Ok(connection)
    }

    /// Reads a tag (`/rfid/read`): the rabbit must be idle; it goes into
    /// interactive mode for the tags (no service gets them meanwhile), shows
    /// a red nose, and the first tag put on it is returned (None after
    /// `wait`). Closing the connection ends the interactive mode.
    pub async fn read_tag(&self, wait: Duration) -> Result<Option<Value>, NabdError> {
        let mut connection = Connection::open(&self.address).await?;
        connection.expect_idle().await?;
        let mode = json!({"type": "mode", "mode": "interactive", "events": ["rfid/*"]});
        connection.exchange(mode, MODE_TIMEOUT).await?;
        let nose = json!({"type": "command", "sequence": [{"choreography": RED_NOSE}]});
        connection.send(&nose).await?;
        let tag = async {
            loop {
                let packet = connection.next_packet().await?;
                if packet["type"] == "rfid_event" && packet["event"] != "removed" {
                    return Ok(packet);
                }
            }
        };
        match timeout(wait, tag).await {
            Ok(result) => result.map(Some),
            Err(_) => Ok(None),
        }
    }
}

const MODE_TIMEOUT: Duration = Duration::from_secs(1);
/// A red nose (MTL choreography: bytes 0, 7, 4, 255, 0, 0, 0, 0): a tag is
/// expected.
const RED_NOSE: &str = "data:application/x-nabaztag-mtl-choreography;base64,AAcE/wAAAAA=";

/// What a connection that watches receives.
#[derive(Debug, PartialEq)]
pub enum Watched {
    /// A `visual` packet.
    Visual(Value),
    /// A gesture of the accelerometer, by its name in `gesture_event`.
    Gesture(&'static str),
}

/// A connection to nabd.
pub struct Connection {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
}

impl Connection {
    async fn open(address: &str) -> Result<Connection, NabdError> {
        let stream = match timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await {
            Err(_) => return Err(NabdError::Unresponsive),
            Ok(Err(_)) => return Err(NabdError::NotRunning),
            Ok(Ok(stream)) => stream,
        };
        let (reader, writer) = stream.into_split();
        Ok(Connection {
            reader: BufReader::new(reader),
            writer,
        })
    }

    /// The state nabd sends on connection.
    async fn state(&mut self) -> Result<String, NabdError> {
        let state = timeout(STATE_TIMEOUT, self.next_packet())
            .await
            .map_err(|_| NabdError::Unresponsive)??;
        match (state["type"].as_str(), state["state"].as_str()) {
            (Some("state"), Some(state)) => Ok(state.to_owned()),
            _ => Err(NabdError::ExpectedState),
        }
    }

    /// The state nabd sends on connection must be `idle`.
    async fn expect_idle(&mut self) -> Result<(), NabdError> {
        let state = self.state().await?;
        if state == "idle" {
            Ok(())
        } else {
            Err(NabdError::Busy(state))
        }
    }

    async fn send(&mut self, packet: &Value) -> Result<(), NabdError> {
        let line = format!("{packet}\r\n");
        self.writer
            .write_all(line.as_bytes())
            .await
            .map_err(|_| NabdError::Closed)
    }

    /// Sends a packet and returns the answer to it (same `request_id`, by
    /// default the type of the packet); other packets are skipped.
    async fn exchange(&mut self, packet: Value, wait: Duration) -> Result<Value, NabdError> {
        let kind = packet["type"].as_str().unwrap_or_default().to_owned();
        let request_id = self.send_request(packet).await?;
        timeout(wait, self.response(&request_id))
            .await
            .map_err(|_| NabdError::Timeout(kind))?
    }

    /// Sends a packet with its `request_id`, by default the type of the
    /// packet, and returns it.
    async fn send_request(&mut self, mut packet: Value) -> Result<String, NabdError> {
        let request_id = match packet.get("request_id").and_then(Value::as_str) {
            Some(id) => id.to_owned(),
            None => packet["type"].as_str().unwrap_or_default().to_owned(),
        };
        if let Some(object) = packet.as_object_mut() {
            object.insert("request_id".into(), Value::String(request_id.clone()));
        }
        self.send(&packet).await?;
        Ok(request_id)
    }

    /// The answer to the packet sent with `request_id`, however long it
    /// takes; other packets are skipped.
    async fn response(&mut self, request_id: &str) -> Result<Value, NabdError> {
        loop {
            let answer = self.next_packet().await?;
            if answer["type"] == "response" && answer["request_id"] == request_id {
                return Ok(answer);
            }
        }
    }

    /// The next `visual` packet or gesture of a connection that watches
    /// (other packets, `state` among them, are skipped, as a gesture this
    /// version does not know). None within `VISUAL_TIMEOUT`:
    /// `Unresponsive`.
    pub async fn watched(&mut self) -> Result<Watched, NabdError> {
        timeout(VISUAL_TIMEOUT, async {
            loop {
                let packet = self.next_packet().await?;
                if packet["type"] == "visual" {
                    return Ok(Watched::Visual(packet));
                }
                if packet["type"] == "gesture_event"
                    && let Some(gesture) = packet["gesture"]
                        .as_str()
                        .and_then(nabclient::gestures::gesture)
                {
                    return Ok(Watched::Gesture(gesture));
                }
            }
        })
        .await
        .map_err(|_| NabdError::Unresponsive)?
    }

    /// The next packet: one line of JSON, at most `MAX_LINE` bytes (longer:
    /// `InvalidPacket`, the rest of the line not read).
    async fn next_packet(&mut self) -> Result<Value, NabdError> {
        let mut line = String::new();
        match (&mut self.reader).take(MAX_LINE).read_line(&mut line).await {
            Ok(0) | Err(_) => Err(NabdError::Closed),
            Ok(_) if !line.ends_with('\n') && line.len() as u64 >= MAX_LINE => {
                Err(NabdError::InvalidPacket)
            }
            Ok(_) => serde_json::from_str(&line).map_err(|_| NabdError::InvalidPacket),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use tokio::net::TcpListener;

    /// A fake nabd on a free port: sends `state` on connection, then
    /// answers every packet with `answer` (None: never), and hands the
    /// packets received to the test.
    pub async fn fake_nabd(
        state: &'static str,
        answer: Option<Value>,
    ) -> std::io::Result<(String, tokio::sync::mpsc::UnboundedReceiver<Value>)> {
        scripted_nabd(state, move |packet| {
            answer
                .iter()
                .map(|answer| {
                    let mut answer = answer.clone();
                    answer["request_id"] = packet["request_id"].clone();
                    answer
                })
                .collect()
        })
        .await
    }

    /// A fake nabd that sends `state` on connection, then the packets that
    /// `respond` gives for each packet received.
    pub async fn scripted_nabd(
        state: &'static str,
        respond: impl Fn(&Value) -> Vec<Value> + Send + Sync + 'static,
    ) -> std::io::Result<(String, tokio::sync::mpsc::UnboundedReceiver<Value>)> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        let respond = std::sync::Arc::new(respond);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (reader, mut writer) = stream.into_split();
                let state = format!("{}\r\n", json!({"type": "state", "state": state}));
                if writer.write_all(state.as_bytes()).await.is_err() {
                    continue;
                }
                let mut lines = BufReader::new(reader).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(packet) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    let answers = respond(&packet);
                    let _ = sender.send(packet);
                    for answer in answers {
                        let line = format!("{answer}\r\n");
                        if writer.write_all(line.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Ok((address, receiver))
    }

    /// A free port with nobody listening.
    /// An address where nothing listens: the socket stays bound (without
    /// listening) while the test holds it, so that no other test running
    /// at the same time takes the port, and a connection is refused.
    pub fn closed_port() -> std::io::Result<(String, tokio::net::TcpSocket)> {
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.bind("127.0.0.1:0".parse().map_err(std::io::Error::other)?)?;
        Ok((socket.local_addr()?.to_string(), socket))
    }

    /// A sound while the rabbit plays waits for its turn, told at once;
    /// idle, it plays after the wait, or nabd's answer is given; nabd not
    /// reached, an error, not a sound that plays.
    #[tokio::test]
    async fn play_busy_idle_answered() -> anyhow::Result<()> {
        let sound = json!({"type": "command", "sequence": [], "request_id": "son"});
        let wait = Duration::from_millis(200);
        let (busy, mut packets) = fake_nabd("playing", None).await?;
        let started = std::time::Instant::now();
        let played = Nabd::new(&busy)
            .play(sound.clone(), Duration::from_secs(5))
            .await?;
        assert_eq!(played, Played::Waiting);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(packets.recv().await, Some(sound.clone()));
        let (idle, _packets) = fake_nabd("idle", None).await?;
        assert_eq!(
            Nabd::new(&idle).play(sound.clone(), wait).await?,
            Played::Playing
        );
        let ok = json!({"type": "response", "status": "ok"});
        let (answering, _packets) = fake_nabd("idle", Some(ok)).await?;
        let played = Nabd::new(&answering).play(sound.clone(), wait).await?;
        assert_eq!(
            played,
            Played::Answered(json!({"type": "response", "status": "ok", "request_id": "son"}))
        );
        let (closed, _socket) = closed_port()?;
        assert_eq!(
            Nabd::new(&closed).play(sound, wait).await,
            Err(NabdError::NotRunning)
        );
        Ok(())
    }

    #[tokio::test]
    async fn request_and_response() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let answer = Nabd::new(&address)
            .request(json!({"type": "gestalt"}), Duration::from_secs(1), true)
            .await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["request_id"], "gestalt");
        let sent = packets.recv().await;
        assert_eq!(
            sent,
            Some(json!({"type": "gestalt", "request_id": "gestalt"}))
        );
        Ok(())
    }

    #[tokio::test]
    async fn reading_a_tag() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mode") => vec![json!({"type": "response", "request_id": "mode", "status": "ok"})],
            Some("command") => vec![
                json!({"type": "rfid_event", "event": "removed", "uid": "00"}),
                json!({"type": "ears_event", "left": 1, "right": 2}),
                json!({"type": "rfid_event", "event": "detected", "uid": "d0:02", "tech": "st25tb"}),
            ],
            _ => Vec::new(),
        })
        .await?;
        let tag = Nabd::new(&address).read_tag(Duration::from_secs(2)).await?;
        assert_eq!(tag.map(|tag| tag["uid"].clone()), Some(json!("d0:02")));
        let mode = packets.recv().await;
        assert_eq!(
            mode,
            Some(
                json!({"type": "mode", "mode": "interactive", "events": ["rfid/*"], "request_id": "mode"})
            )
        );
        let nose = packets.recv().await.unwrap_or_default();
        assert_eq!(nose["sequence"][0]["choreography"], RED_NOSE);

        // No tag in time; a busy rabbit.
        let (quiet, _packets) =
            fake_nabd("idle", Some(json!({"type": "response", "status": "ok"}))).await?;
        assert_eq!(
            Nabd::new(&quiet)
                .read_tag(Duration::from_millis(100))
                .await?,
            None
        );
        let (asleep, _packets) = fake_nabd("asleep", None).await?;
        let busy = Nabd::new(&asleep)
            .read_tag(Duration::from_millis(100))
            .await;
        assert_eq!(busy, Err(NabdError::Busy("asleep".into())));
        Ok(())
    }

    #[tokio::test]
    async fn errors_of_python() -> anyhow::Result<()> {
        let (address, _bound) = closed_port()?;
        let closed = Nabd::new(&address);
        let error = closed
            .request(json!({"type": "test"}), Duration::from_secs(1), false)
            .await;
        assert_eq!(
            error.map_err(|e| e.to_string()),
            Err("Nabd is not running.".into())
        );

        let (address, _packets) = fake_nabd("asleep", None).await?;
        let busy = Nabd::new(&address)
            .request(json!({"type": "rfid_write"}), Duration::from_secs(1), true)
            .await;
        assert_eq!(
            busy.map_err(|e| e.to_string()),
            Err("Nabaztag is busy (asleep)".into())
        );

        let late = Nabd::new(&address)
            .request(json!({"type": "test"}), Duration::from_millis(50), false)
            .await;
        assert_eq!(late, Err(NabdError::Timeout("test".into())));
        assert_eq!(
            NabdError::Timeout("test".into()).to_string(),
            "Communication with Nabd timed out (test)."
        );
        Ok(())
    }
}
