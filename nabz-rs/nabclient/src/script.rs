//! A file of packets played to nabd, one JSON packet per line, as the
//! files of pynab_cli (`nabaztag -c`) and the examples of PROTOCOL.md:
//! every line is checked before anything is sent, then the packets are
//! sent one after the other while the answers of those with a `request_id`
//! are read (nabd stops reading a client that does not read its answers).

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Result, bail};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::{Packets, receive_on, send_on};

/// The longest line nabd reads (nabd-rs closes the connection beyond).
pub const MAX_PACKET: usize = 1 << 20;

/// The packets of a file, in their order: every line is checked before
/// anything is sent. A blank line is skipped; any other must be a JSON
/// object of at most [`MAX_PACKET`] bytes, with a string `type`, and a
/// `request_id` that is a string if there is one. An error names the first
/// line that is not, or says that there is no packet at all.
pub fn parse(text: &str) -> Result<Vec<Value>> {
    let mut packets = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.len() > MAX_PACKET {
            bail!("line {number}: longer than {MAX_PACKET} bytes");
        }
        let packet: Value = match serde_json::from_str(line) {
            Ok(packet) => packet,
            Err(error) => bail!("line {number}: not JSON ({error})"),
        };
        if !packet.is_object() {
            bail!("line {number}: not a JSON object");
        }
        if !packet["type"].is_string() {
            bail!("line {number}: no \"type\"");
        }
        if packet
            .get("request_id")
            .is_some_and(|request_id| !request_id.is_string())
        {
            bail!("line {number}: \"request_id\" is not a string");
        }
        packets.push(packet);
    }
    if packets.is_empty() {
        bail!("no packet");
    }
    Ok(packets)
}

/// What nabd answered to a played file.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The answers to the packets with a `request_id`, in their order of
    /// arrival.
    pub responses: Vec<Value>,
    /// The `request_id` still waiting for an answer when the time ran out,
    /// or when nabd closed the connection (once per packet).
    pub unanswered: Vec<String>,
}

impl Outcome {
    /// The answers that report a failure: `"status": "error"` (refused, or
    /// not done: a sound that could not be played…) or `"failure"` (a test
    /// that failed).
    pub fn failures(&self) -> impl Iterator<Item = &Value> {
        self.responses.iter().filter(|response| failed(response))
    }
}

/// Does this answer of nabd report a failure (see [`Outcome::failures`])?
pub fn failed(response: &Value) -> bool {
    matches!(response["status"].as_str(), Some("error" | "failure"))
}

/// Sends `script` while reading what nabd sends, until every packet that
/// has a `request_id` is answered (as many answers as packets for a
/// `request_id` used several times), nabd closes the connection, or
/// `timeout` has passed since the last packet was sent (never, without
/// it: events do not count). Every packet received (answers, events,
/// states) goes to `received`.
pub async fn play<R, W>(
    packets: &mut Packets<R, W>,
    script: &[Value],
    timeout: Option<Duration>,
    mut received: impl FnMut(&Value),
) -> Result<Outcome>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut waiting: HashMap<String, usize> = HashMap::new();
    for packet in script {
        if let Some(request_id) = packet["request_id"].as_str() {
            *waiting.entry(request_id.to_owned()).or_default() += 1;
        }
    }
    let mut outcome = Outcome::default();
    let Packets {
        reader,
        writer,
        line,
    } = packets;
    // The deadline, known once everything is sent.
    let (deadline, mut expiry) = watch::channel(None::<Instant>);
    let sending = async {
        for packet in script {
            send_on(writer, packet).await?;
        }
        deadline.send_replace(timeout.map(|timeout| Instant::now() + timeout));
        anyhow::Ok(())
    };
    let receiving = async {
        let expired = async {
            loop {
                if let Some(at) = *expiry.borrow_and_update() {
                    tokio::time::sleep_until(at).await;
                    return;
                }
                if expiry.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        };
        tokio::pin!(expired);
        while waiting.values().any(|count| *count > 0) {
            let packet = tokio::select! {
                biased;
                packet = receive_on(reader, line) => packet?,
                () = &mut expired => break,
            };
            let Some(packet) = packet else {
                break;
            };
            received(&packet);
            if packet["type"] != "response" {
                continue;
            }
            let Some(count) = packet["request_id"]
                .as_str()
                .and_then(|request_id| waiting.get_mut(request_id))
                .filter(|count| **count > 0)
            else {
                continue;
            };
            *count -= 1;
            outcome.responses.push(packet);
        }
        anyhow::Ok(())
    };
    tokio::try_join!(sending, receiving)?;
    let mut unanswered: Vec<String> = waiting
        .into_iter()
        .flat_map(|(request_id, count)| std::iter::repeat_n(request_id, count))
        .collect();
    unanswered.sort();
    outcome.unanswered = unanswered;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    #[test]
    fn lines_read() -> Result<()> {
        let packets = parse(
            "{\"type\": \"gestalt\", \"request_id\": \"g\"}\r\n\n   \n{\"type\":\"ears\",\"left\":3}",
        )?;
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[1], json!({"type": "ears", "left": 3}));
        Ok(())
    }

    #[test]
    fn lines_refused() {
        let refused = |text: &str| parse(text).err().map(|error| error.to_string());
        assert_eq!(
            refused("{\"type\": \"gestalt\"}\n{\"type\": \"ears\""),
            Some("line 2: not JSON (EOF while parsing an object at line 1 column 15)".to_owned())
        );
        assert_eq!(
            refused("[1, 2]"),
            Some("line 1: not a JSON object".to_owned())
        );
        assert_eq!(
            refused("{\"left\": 3}"),
            Some("line 1: no \"type\"".to_owned())
        );
        assert_eq!(
            refused("{\"type\": 3}"),
            Some("line 1: no \"type\"".to_owned())
        );
        assert_eq!(
            refused("{\"type\": \"ears\", \"request_id\": 4}"),
            Some("line 1: \"request_id\" is not a string".to_owned())
        );
        assert_eq!(refused("\n \n"), Some("no packet".to_owned()));
        let long = format!("{{\"type\": \"{}\"}}", "x".repeat(MAX_PACKET));
        assert!(refused(&long).is_some_and(|error| error.contains("longer than")));
    }

    #[test]
    fn failures() {
        assert!(failed(&json!({"type": "response", "status": "error"})));
        assert!(failed(&json!({"type": "response", "status": "failure"})));
        assert!(!failed(&json!({"type": "response", "status": "ok"})));
        assert!(!failed(&json!({"type": "response", "state": "idle"})));
    }

    /// A fake nabd: answers each packet read with what `answer` gives
    /// (nothing for `None`), then closes the connection after `limit`
    /// packets.
    async fn fake_nabd(
        limit: usize,
        answer: impl Fn(&Value) -> Option<Value> + Send + 'static,
    ) -> Result<std::net::SocketAddr> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        tokio::spawn(async move {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (reader, mut writer) = stream.into_split();
            let _ = writer
                .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\r\n")
                .await;
            let mut lines = BufReader::new(reader).lines();
            for _ in 0..limit {
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let Ok(packet) = serde_json::from_str::<Value>(&line) else {
                    return;
                };
                if let Some(reply) = answer(&packet) {
                    let _ = writer.write_all(format!("{reply}\r\n").as_bytes()).await;
                }
            }
        });
        Ok(address)
    }

    /// Every packet with a request_id is answered, even a request_id used
    /// several times; the other packets are only seen.
    #[tokio::test]
    async fn answers_awaited() -> Result<()> {
        let address = fake_nabd(10, |packet| {
            let status = if packet["type"] == "ears" {
                "ok"
            } else {
                "error"
            };
            Some(json!({"type": "response", "request_id": packet["request_id"], "status": status}))
        })
        .await?;
        let mut packets = Packets::connect(&address.to_string()).await?;
        let script = parse(
            "{\"type\":\"ears\",\"request_id\":\"e\"}\n{\"type\":\"ears\",\"request_id\":\"e\"}\n{\"type\":\"bogus\",\"request_id\":\"b\"}\n{\"type\":\"ears\"}",
        )?;
        let mut seen = Vec::new();
        let outcome = play(
            &mut packets,
            &script,
            Some(Duration::from_secs(5)),
            |packet| {
                seen.push(packet["type"].clone());
            },
        )
        .await?;
        assert_eq!(outcome.responses.len(), 3);
        assert!(outcome.unanswered.is_empty());
        assert_eq!(outcome.failures().count(), 1);
        // The greeting, the three answers, and the answer to the packet
        // without request_id may come before the end.
        assert_eq!(seen.first(), Some(&json!("state")));
        Ok(())
    }

    /// No answer: the patience runs out, the request_id is named once per
    /// packet; nabd that goes away ends the wait too.
    #[tokio::test]
    async fn without_answer() -> Result<()> {
        let address = fake_nabd(10, |_| None).await?;
        let mut packets = Packets::connect(&address.to_string()).await?;
        let script = parse(
            "{\"type\":\"sleep\",\"request_id\":\"s\"}\n{\"type\":\"sleep\",\"request_id\":\"s\"}",
        )?;
        let outcome = play(
            &mut packets,
            &script,
            Some(Duration::from_millis(200)),
            |_| {},
        )
        .await?;
        assert_eq!(outcome.unanswered, ["s", "s"]);

        let address = fake_nabd(1, |_| None).await?;
        let mut packets = Packets::connect(&address.to_string()).await?;
        let started = std::time::Instant::now();
        let outcome = play(&mut packets, &script, None, |_| {}).await?;
        assert_eq!(outcome.unanswered.len(), 2);
        assert!(started.elapsed() < Duration::from_secs(10));
        Ok(())
    }

    /// A packet that is not JSON from nabd is an error; a packet read
    /// across a cancelled receive is read whole.
    #[tokio::test]
    async fn packets_received() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (connected, accepted) = tokio::join!(Packets::connect(&address), listener.accept());
        let mut packets = connected?;
        let (mut stream, _) = accepted?;
        stream.write_all(b"{\"type\":\"st").await?;
        let cut = tokio::time::timeout(Duration::from_millis(100), packets.receive()).await;
        assert!(cut.is_err(), "half a packet is not a packet");
        stream
            .write_all(b"ate\",\"state\":\"asleep\"}\r\n\r\nnot json\r\n")
            .await?;
        assert_eq!(
            packets.receive().await?,
            Some(json!({"type": "state", "state": "asleep"}))
        );
        assert!(packets.receive().await.is_err());
        stream.write_all(b"{\"type\":\"state\"").await?;
        drop(stream);
        let cut = packets.receive().await.err().map(|error| error.to_string());
        assert_eq!(
            cut.as_deref(),
            Some("nabd closed the connection in the middle of a packet")
        );
        assert_eq!(packets.receive().await?, None);
        Ok(())
    }

    /// The time counts from the last packet sent: events do not push it
    /// back.
    #[tokio::test]
    async fn timeout_from_the_last_packet() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            loop {
                let event = b"{\"type\":\"ears_event\",\"left\":1,\"right\":2}\r\n";
                if stream.write_all(event).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let mut packets = Packets::connect(&address).await?;
        let script = parse("{\"type\":\"sleep\",\"request_id\":\"s\"}")?;
        let started = std::time::Instant::now();
        let mut events = 0;
        let outcome = play(
            &mut packets,
            &script,
            Some(Duration::from_millis(300)),
            |_| {
                events += 1;
            },
        )
        .await?;
        assert_eq!(outcome.unanswered, ["s"]);
        assert!(events > 3, "{events} events");
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    /// A long file: its answers are read while it is sent (a nabd that
    /// answers before reading the next packet would wait forever
    /// otherwise).
    #[tokio::test]
    async fn long_file() -> Result<()> {
        let big = "x".repeat(4096);
        let address = fake_nabd(usize::MAX, move |packet| {
            Some(json!({"type": "response", "request_id": packet["request_id"], "status": "ok", "remplissage": big.as_str()}))
        })
        .await?;
        let mut packets = Packets::connect(&address.to_string()).await?;
        let text: String = (0..3000)
            .map(|n| format!("{{\"type\":\"gestalt\",\"request_id\":\"g{n}\"}}\n"))
            .collect();
        let script = parse(&text)?;
        let outcome = tokio::time::timeout(
            Duration::from_secs(30),
            play(&mut packets, &script, None, |_| {}),
        )
        .await??;
        assert_eq!(outcome.responses.len(), 3000);
        assert!(outcome.unanswered.is_empty());
        Ok(())
    }
}
