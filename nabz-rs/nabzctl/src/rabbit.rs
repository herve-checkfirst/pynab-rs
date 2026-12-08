//! The commands that talk to nabd (PROTOCOL.md): on the rabbit itself
//! (127.0.0.1:10543), or from another computer through SSH (`--host`).

use std::time::Duration;

use anyhow::{Context, Result, bail};
use nabclient::script::{self, Outcome};
use nabclient::{AnyReader, AnyWriter, Packets};
use serde_json::{Map, Value, json};
use tokio::process::Child;

use crate::host::Host;

/// The highest position of an ear (0 to 16, as nabd).
pub const EAR_MAX: u8 = 16;

/// The events shown by `monitor` (those of pynab_cli's `nabaztag -m`).
pub const MONITORED: [&str; 4] = ["asr/*", "button", "ears", "rfid/*"];

/// The request_id of the subscription of `monitor`.
const MONITOR_REQUEST: &str = "nabzctl-monitor";

/// A connection to nabd.
pub struct Rabbit {
    packets: Packets<AnyReader, AnyWriter>,
    /// ssh, for a rabbit reached with `--host`: killed with the connection.
    _ssh: Option<Child>,
    /// How long an answer is awaited, from the request to its answer.
    timeout: Duration,
    /// Number of the next request_id.
    next_request: u32,
}

impl Rabbit {
    /// Connects to nabd: here, or on `host` through SSH.
    pub async fn connect(host: Option<&Host>, timeout: Duration) -> Result<Rabbit> {
        let Some(host) = host else {
            let packets = Packets::connect(nabclient::ADDRESS).await?;
            return Ok(Rabbit::over(packets, None, timeout));
        };
        let mut ssh = host
            .ssh()
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("starting ssh")?;
        let (Some(writer), Some(reader)) = (ssh.stdin.take(), ssh.stdout.take()) else {
            bail!("ssh without standard input or output");
        };
        let packets = Packets::new(Box::new(reader) as AnyReader, Box::new(writer) as AnyWriter);
        Ok(Rabbit::over(packets, Some(ssh), timeout))
    }

    /// A connection over any byte stream (tests: a fake nabd).
    pub fn over(
        packets: Packets<AnyReader, AnyWriter>,
        ssh: Option<Child>,
        timeout: Duration,
    ) -> Rabbit {
        Rabbit {
            packets,
            _ssh: ssh,
            timeout,
            next_request: 1,
        }
    }

    /// The next packet from nabd, an error once nabd is gone.
    async fn receive(&mut self) -> Result<Value> {
        self.packets
            .receive()
            .await?
            .context("nabd closed the connection (over ssh: see above)")
    }

    /// The state nabd greets each connection with.
    pub async fn greeting(&mut self) -> Result<String> {
        let timeout = self.timeout;
        let packet = tokio::time::timeout(timeout, self.receive())
            .await
            .map_err(|_| no_answer(timeout))??;
        match (packet["type"].as_str(), packet["state"].as_str()) {
            (Some("state"), Some(state)) => Ok(state.to_owned()),
            _ => bail!("nabd greeted with {packet} instead of its state"),
        }
    }

    /// Sends `packet` with a request_id of its own and returns the answer
    /// (the other packets received meanwhile are skipped), within the
    /// timeout from the request to the answer.
    pub async fn request(&mut self, mut packet: Value) -> Result<Value> {
        let request_id = format!("nabzctl-{}", self.next_request);
        self.next_request += 1;
        packet["request_id"] = json!(request_id);
        let timeout = self.timeout;
        let exchange = async {
            self.packets.send(&packet).await?;
            loop {
                let received = self.receive().await?;
                if received["type"] == "response" && received["request_id"] == request_id.as_str() {
                    return Ok(received);
                }
            }
        };
        tokio::time::timeout(timeout, exchange)
            .await
            .map_err(|_| no_answer(timeout))?
    }

    /// As [`Rabbit::request`], an error if nabd reports a failure.
    pub async fn order(&mut self, packet: Value) -> Result<Value> {
        let response = self.request(packet).await?;
        if script::failed(&response) {
            bail!("refused by nabd: {}", compact(&response));
        }
        Ok(response)
    }

    /// Plays the packets of a file (see [`nabclient::script`]), waiting for
    /// their answers at most `timeout` after the last one is sent (or until
    /// all are answered); every packet received goes to `received`.
    pub async fn play(
        &mut self,
        packets: &[Value],
        timeout: Option<Duration>,
        received: impl FnMut(&Value),
    ) -> Result<Outcome> {
        script::play(&mut self.packets, packets, timeout, received).await
    }

    /// Subscribes to the events of [`MONITORED`] (idle mode): an error if
    /// nabd refuses.
    pub async fn subscribe(&mut self) -> Result<()> {
        self.packets
            .send(&json!({"type": "mode", "mode": "idle", "events": MONITORED, "request_id": MONITOR_REQUEST}))
            .await?;
        let timeout = self.timeout;
        let answer = async {
            loop {
                let received = self.receive().await?;
                if received["type"] == "response" && received["request_id"] == MONITOR_REQUEST {
                    return anyhow::Ok(received);
                }
            }
        };
        let answer: Value = tokio::time::timeout(timeout, answer)
            .await
            .map_err(|_| no_answer(timeout))??;
        if answer["status"] != "ok" {
            bail!("nabd refused the events: {}", compact(&answer));
        }
        Ok(())
    }

    /// Hands every packet received to `received` until nabd closes the
    /// connection (`Ok`), or an error.
    pub async fn monitor(&mut self, mut received: impl FnMut(&Value)) -> Result<()> {
        while let Some(packet) = self.packets.receive().await? {
            received(&packet);
        }
        Ok(())
    }
}

fn no_answer(timeout: Duration) -> anyhow::Error {
    anyhow::anyhow!(
        "no answer from nabd within {} s (--timeout)",
        timeout.as_secs()
    )
}

/// The packet of `nabzctl ears`: positions checked (0 to [`EAR_MAX`]).
pub fn ears_packet(left: u8, right: u8) -> Result<Value> {
    if left > EAR_MAX || right > EAR_MAX {
        bail!("ear positions: 0 to {EAR_MAX}");
    }
    Ok(json!({"type": "ears", "left": left, "right": right}))
}

/// Random positions, as `nabaztag -r` of pynab_cli.
pub fn random_ears() -> (u8, u8) {
    (fastrand::u8(0..=EAR_MAX), fastrand::u8(0..=EAR_MAX))
}

/// A packet on one line, without its type and request_id when it is an
/// answer.
pub fn compact(packet: &Value) -> String {
    match packet {
        Value::Object(fields) if packet["type"] == "response" => {
            let shown: Map<String, Value> = fields
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "type" | "request_id"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            Value::Object(shown).to_string()
        }
        _ => packet.to_string(),
    }
}

/// The lines of `nabzctl state`: the fields of the gestalt answer (state,
/// connections, uptime…, then `hardware.model`…), one per line.
pub fn state_lines(gestalt: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let mut add = |prefix: &str, fields: &Map<String, Value>| {
        for (key, value) in fields {
            if prefix.is_empty() && matches!(key.as_str(), "type" | "request_id" | "hardware") {
                continue;
            }
            let shown = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            lines.push(format!("{prefix}{key}: {shown}"));
        }
    };
    if let Some(fields) = gestalt.as_object() {
        add("", fields);
    }
    if let Some(hardware) = gestalt["hardware"].as_object() {
        add("hardware.", hardware);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    /// A rabbit whose nabd is `answer`: it greets with idle, then answers
    /// each packet read with what `answer` gives, each after `delay`.
    fn fake_with(
        delay: Duration,
        answer: impl Fn(&Value) -> Vec<Value> + Send + 'static,
    ) -> Rabbit {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(ours);
        tokio::spawn(async move {
            let (their_reader, mut their_writer) = tokio::io::split(theirs);
            let _ = their_writer
                .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\r\n")
                .await;
            let mut lines = BufReader::new(their_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(packet) = serde_json::from_str::<Value>(&line) else {
                    return;
                };
                for reply in answer(&packet) {
                    tokio::time::sleep(delay).await;
                    let _ = their_writer
                        .write_all(format!("{reply}\r\n").as_bytes())
                        .await;
                }
            }
        });
        Rabbit::over(
            Packets::new(Box::new(reader) as AnyReader, Box::new(writer) as AnyWriter),
            None,
            Duration::from_secs(5),
        )
    }

    fn fake(answer: impl Fn(&Value) -> Vec<Value> + Send + 'static) -> Rabbit {
        fake_with(Duration::ZERO, answer)
    }

    fn response(packet: &Value, fields: Value) -> Value {
        let mut response = fields;
        response["type"] = json!("response");
        response["request_id"] = packet["request_id"].clone();
        response
    }

    #[tokio::test]
    async fn etat_et_gestalt() -> Result<()> {
        let mut rabbit = fake(|packet| {
            vec![
                json!({"type": "ears_event", "left": 1, "right": 2}),
                response(
                    packet,
                    json!({"state": "idle", "connections": 2, "hardware": {"model": "2019_TAGTAG", "rfid": true}}),
                ),
            ]
        });
        assert_eq!(rabbit.greeting().await?, "idle");
        let gestalt = rabbit.request(json!({"type": "gestalt"})).await?;
        assert_eq!(
            state_lines(&gestalt),
            [
                "connections: 2",
                "state: idle",
                "hardware.model: 2019_TAGTAG",
                "hardware.rfid: true"
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn ordre_refuse() -> Result<()> {
        let mut rabbit = fake(|packet| {
            vec![response(
                packet,
                json!({"status": "error", "class": "StateError", "message": "Nabaztag is busy"}),
            )]
        });
        rabbit.greeting().await?;
        let error = rabbit
            .order(json!({"type": "test", "test": "ears"}))
            .await
            .err()
            .map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "refused by nabd: {\"class\":\"StateError\",\"message\":\"Nabaztag is busy\",\"status\":\"error\"}"
            )
        );
        Ok(())
    }

    #[tokio::test]
    async fn sans_reponse() -> Result<()> {
        let mut rabbit = fake(|_| Vec::new());
        rabbit.timeout = Duration::from_millis(100);
        rabbit.greeting().await?;
        let error = rabbit.request(json!({"type": "sleep"})).await;
        assert!(error.is_err_and(|error| error.to_string().contains("no answer")));
        Ok(())
    }

    /// The time of a request runs from the request to its answer: events
    /// coming meanwhile do not push it back.
    #[tokio::test]
    async fn delai_de_la_requete() -> Result<()> {
        let mut rabbit = fake_with(Duration::from_millis(50), |_| {
            vec![json!({"type": "ears_event", "left": 1, "right": 2}); 20]
        });
        rabbit.timeout = Duration::from_millis(300);
        rabbit.greeting().await?;
        let started = std::time::Instant::now();
        let error = rabbit.request(json!({"type": "sleep"})).await;
        assert!(error.is_err_and(|error| error.to_string().contains("no answer")));
        assert!(started.elapsed() < Duration::from_millis(900));
        Ok(())
    }

    /// monitor subscribes to the events of pynab_cli, checks the answer,
    /// then shows everything, until nabd goes away.
    #[tokio::test]
    async fn surveillance() -> Result<()> {
        let mut rabbit = fake(|packet| {
            vec![
                response(packet, json!({"status": "ok"})),
                json!({"type": "button_event", "event": "click"}),
            ]
        });
        assert_eq!(rabbit.greeting().await?, "idle");
        rabbit.subscribe().await?;
        let mut seen = Vec::new();
        let watched = tokio::time::timeout(
            Duration::from_millis(300),
            rabbit.monitor(|packet| seen.push(packet["type"].clone())),
        )
        .await;
        assert!(watched.is_err(), "still watching");
        assert_eq!(seen, ["button_event"]);

        let mut refused = fake(|packet| {
            vec![response(
                packet,
                json!({"status": "error", "class": "MalformedPacket"}),
            )]
        });
        refused.greeting().await?;
        let error = refused.subscribe().await.err().map(|e| e.to_string());
        assert!(error.is_some_and(|error| error.contains("nabd refused the events")));
        Ok(())
    }

    #[test]
    fn oreilles() -> Result<()> {
        assert_eq!(
            ears_packet(0, 16)?,
            json!({"type": "ears", "left": 0, "right": 16})
        );
        assert!(ears_packet(17, 0).is_err());
        assert!(ears_packet(3, 200).is_err());
        for _ in 0..100 {
            let (left, right) = random_ears();
            assert!(left <= EAR_MAX && right <= EAR_MAX);
        }
        Ok(())
    }

    #[test]
    fn affichage_compact() {
        assert_eq!(
            compact(&json!({"type": "response", "request_id": "x", "status": "ok"})),
            "{\"status\":\"ok\"}"
        );
        assert_eq!(
            compact(&json!({"type": "button_event", "event": "click"})),
            "{\"event\":\"click\",\"type\":\"button_event\"}"
        );
    }
}
