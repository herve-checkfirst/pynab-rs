//! The client of nabd (PROTOCOL.md): one `command` packet, a choreography,
//! as `comitup-callback.sh` sent with `nc`; one `shutdown` packet, at the
//! end of `nabz-wifi hand-over`.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Address of nabd.
pub const ADDRESS: &str = "127.0.0.1:10543";
/// Longest wait for nabd to play a command.
const WAIT: Duration = Duration::from_secs(30);
/// The request id of our packets.
const REQUEST_ID: &str = "nabz-wifi";

/// The `command` packet of a choreography. The request id makes nabd answer
/// once played: the connection stays open until then (nabd skips the
/// commands of closed connections).
pub fn command_packet(choreography: &str) -> String {
    serde_json::json!({
        "type": "command",
        "request_id": REQUEST_ID,
        "sequence": [{ "choreography": choreography }],
    })
    .to_string()
}

/// The `shutdown` packet: nabd turns the LEDs magenta, lowers the ears (the
/// rabbit can be carried), then powers the rabbit off. It answers first.
pub fn shutdown_packet() -> String {
    serde_json::json!({
        "type": "shutdown",
        "request_id": REQUEST_ID,
        "mode": "shutdown",
    })
    .to_string()
}

/// Plays `choreography` on nabd at `address`, waiting for its answer.
pub async fn play(address: &str, choreography: &str) -> Result<()> {
    send(address, &command_packet(choreography)).await
}

/// Asks nabd at `address` to shut the rabbit down, waiting for its answer.
pub async fn shutdown(address: &str) -> Result<()> {
    send(address, &shutdown_packet()).await
}

/// Sends `packet` to nabd at `address`, waiting for its answer.
async fn send(address: &str, packet: &str) -> Result<()> {
    let exchange = async {
        let stream = TcpStream::connect(address)
            .await
            .with_context(|| format!("connecting to nabd ({address})"))?;
        let (reader, mut writer) = stream.into_split();
        writer
            .write_all(format!("{packet}\r\n").as_bytes())
            .await
            .context("writing to nabd")?;
        let mut lines = BufReader::new(reader).lines();
        while let Some(line) = lines.next_line().await.context("reading nabd")? {
            let packet: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            if packet["type"] == "response" && packet["request_id"] == REQUEST_ID {
                return Ok(());
            }
        }
        bail!("nabd closed the connection")
    };
    timeout(WAIT, exchange)
        .await
        .context("no answer of nabd in time")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn a_command_packet() -> Result<()> {
        let packet: serde_json::Value = serde_json::from_str(&command_packet("nabd/vert.chor"))?;
        assert_eq!(packet["type"], "command");
        assert_eq!(
            packet["sequence"],
            serde_json::json!([{ "choreography": "nabd/vert.chor" }])
        );
        assert_eq!(packet["request_id"], "nabz-wifi");
        Ok(())
    }

    #[tokio::test]
    async fn the_command_waits_for_the_answer_of_nabd() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let nabd = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let (reader, mut writer) = stream.into_split();
            writer
                .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\r\n")
                .await?;
            let mut lines = BufReader::new(reader).lines();
            let line = lines.next_line().await?.unwrap_or_default();
            writer
                .write_all(
                    b"{\"type\":\"response\",\"request_id\":\"nabz-wifi\",\"status\":\"ok\"}\r\n",
                )
                .await?;
            anyhow::Ok(line)
        });
        play(&address, "nabd/vert.chor").await?;
        let line = nabd.await??;
        let packet: serde_json::Value = serde_json::from_str(&line)?;
        assert_eq!(packet["sequence"][0]["choreography"], "nabd/vert.chor");
        Ok(())
    }

    #[test]
    fn a_shutdown_packet() -> Result<()> {
        let packet: serde_json::Value = serde_json::from_str(&shutdown_packet())?;
        assert_eq!(packet["type"], "shutdown");
        assert_eq!(packet["mode"], "shutdown");
        assert_eq!(packet["request_id"], "nabz-wifi");
        Ok(())
    }

    #[tokio::test]
    async fn nabd_absent_is_an_error_not_a_hang() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        drop(listener);
        assert!(play(&address, "nabd/rouge.chor").await.is_err());
        Ok(())
    }
}
