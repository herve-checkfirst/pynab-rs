//! Bounded reading of HTTP answers: a server of the Internet must not fill
//! the rabbit's memory (Pi Zero W: 512 MB for everything). And a client for
//! addresses given by a third party, which reaches the Internet only.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

// The same rule as nabweb-rs, for the addresses given by a third party.
use nabweb_settings::address::is_public;

use serde::de::DeserializeOwned;

/// Largest JSON answer accepted.
pub const MAX_JSON_BYTES: usize = 256 * 1024;

/// The address of the project, for those who see its traffic (LibriVox)
/// or its devices (Home Assistant).
pub const PROJECT_URL: &str = "https://github.com/herve-checkfirst/pynab-rs";

/// The user agent of nabz where a service asks clients to say who they are
/// (LibriVox): nabz, its version and the address of the project, as
/// nabweb-rs names itself (`nabweb-rs/<version>`); nothing about the rabbit
/// nor its owner.
pub const USER_AGENT: &str = concat!(
    "nabz/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/herve-checkfirst/pynab-rs)"
);

#[derive(Debug, thiserror::Error)]
pub enum BodyError {
    #[error("answer too large")]
    TooLarge,
    /// The URL is left out of the error: it may hold a secret.
    #[error("download interrupted")]
    Interrupted,
    #[error("unexpected answer")]
    Invalid,
}

/// Reads the whole body, at most `max` bytes.
pub async fn read_limited(
    response: &mut reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|length| usize::try_from(length).map_or(true, |length| length > max))
    {
        return Err(BodyError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Interrupted)? {
        if body.len() + chunk.len() > max {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The start of the body, at most `max` bytes; the rest is not read (the
/// latest episode of a long feed is at its start).
pub async fn read_prefix(
    response: &mut reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    let mut body = Vec::new();
    while body.len() < max {
        let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Interrupted)? else {
            break;
        };
        let room = max - body.len();
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
    Ok(body)
}

/// An address of the rabbit's own network (or of the rabbit itself), which
/// an address given by a third party must not reach.
#[derive(Debug, thiserror::Error)]
#[error("address of the local network")]
pub struct LocalAddress;

/// Whether an error (or one of its causes) is a refused LocalAddress.
pub fn is_local_address(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.is::<LocalAddress>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// Whether the host of a URL is an IP address that is not public (a name
/// goes through PublicResolver instead).
pub fn is_local_literal(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    // An IPv6 address is written between brackets in a URL.
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>().is_ok_and(|ip| !is_public(ip))
}

/// Resolves names to public addresses only: a name with any address of the
/// local network is refused (whatever order the server gives them in).
struct PublicResolver;

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addresses.iter().any(|address| !is_public(address.ip())) {
                return Err(Box::new(LocalAddress) as Box<dyn std::error::Error + Send + Sync>);
            }
            let addresses: reqwest::dns::Addrs = Box::new(addresses.into_iter());
            Ok(addresses)
        })
    }
}

/// Most redirections followed.
const MAX_REDIRECTIONS: usize = 5;

/// A client for addresses given by a third party (the episodes of a
/// podcast): it reaches the Internet only, never the rabbit's network, by
/// name or through a redirection (the first URL is checked by the caller
/// with is_local_literal: a literal address is not resolved).
pub fn internet_only() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(PublicResolver))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTIONS {
                attempt.error("too many redirections")
            } else if is_local_literal(attempt.url()) {
                attempt.error(LocalAddress)
            } else {
                attempt.follow()
            }
        }))
        .build()
}

/// Reads a JSON answer of at most MAX_JSON_BYTES.
pub async fn json_limited<T: DeserializeOwned>(
    mut response: reqwest::Response,
) -> Result<T, BodyError> {
    let body = read_limited(&mut response, MAX_JSON_BYTES).await?;
    serde_json::from_slice(&body).map_err(|_| BodyError::Invalid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Serves one answer with this body (chunked, so without a length when
    /// `chunked`), and returns its URL (whatever the path asked).
    pub(crate) async fn serve(body: Vec<u8>, chunked: bool) -> anyhow::Result<String> {
        let mut answer = Vec::new();
        if chunked {
            answer.extend_from_slice(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
            for part in body.chunks(16 * 1024) {
                answer.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
                answer.extend_from_slice(part);
                answer.extend_from_slice(b"\r\n");
            }
            answer.extend_from_slice(b"0\r\n\r\n");
        } else {
            answer.extend_from_slice(
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(),
            );
            answer.extend_from_slice(&body);
        }
        serve_answer(answer).await
    }

    /// Serves one answer, written as it is (status, headers and body), and
    /// returns its URL (whatever the path asked).
    pub(crate) async fn serve_answer(answer: Vec<u8>) -> anyhow::Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", listener.local_addr()?);
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            // Read the whole request first: closing a socket with unread
            // data resets the connection.
            let mut request = Vec::new();
            let mut byte = [0; 1];
            while !request.ends_with(b"\r\n\r\n") {
                match socket.read(&mut byte).await {
                    Ok(1) => request.push(byte[0]),
                    _ => return,
                }
            }
            let _ = socket.write_all(&answer).await;
            // Let the client read before the socket closes.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut byte))
                .await;
        });
        Ok(url)
    }

    async fn get(url: &str) -> anyhow::Result<reqwest::Response> {
        Ok(reqwest::Client::new().get(url).send().await?)
    }

    #[tokio::test]
    async fn small_answers_are_read() -> anyhow::Result<()> {
        let url = serve(br#"{"id": 3}"#.to_vec(), false).await?;
        let answer: serde_json::Value = json_limited(get(&url).await?).await?;
        assert_eq!(answer["id"], 3);
        Ok(())
    }

    /// The start of a long answer, without error.
    #[tokio::test]
    async fn prefixes_are_read() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let url = serve(vec![b'x'; 100_000], chunked).await?;
            let mut response = get(&url).await?;
            assert_eq!(read_prefix(&mut response, 1000).await?.len(), 1000);
        }
        let url = serve(b"court".to_vec(), false).await?;
        assert_eq!(read_prefix(&mut get(&url).await?, 1000).await?, b"court");
        Ok(())
    }

    #[test]
    fn the_user_agent_names_the_project() {
        assert!(USER_AGENT.starts_with(concat!("nabz/", env!("CARGO_PKG_VERSION"), " ")));
        assert!(USER_AGENT.ends_with(&format!("(+{PROJECT_URL})")));
    }

    #[test]
    fn local_literals() -> anyhow::Result<()> {
        for (url, local) in [
            ("http://10.41.0.1/reboot", true),
            ("http://[::1]:8080/", true),
            ("https://podcasts.example.org/1.mp3", false),
            ("https://93.184.215.14/1.mp3", false),
            // A local address behind NAT64 or 6to4, benchmarking, reserved.
            ("http://[64:ff9b::c0a8:114]/1.mp3", true),
            ("http://[2002:c0a8:114::1]/1.mp3", true),
            ("http://198.18.0.1/1.mp3", true),
            ("http://240.0.0.1/1.mp3", true),
        ] {
            assert_eq!(is_local_literal(&reqwest::Url::parse(url)?), local, "{url}");
        }
        Ok(())
    }

    /// The client for third-party addresses refuses a name of the local
    /// network (its redirections go through is_local_literal, tested
    /// above, and the same resolver).
    #[tokio::test]
    async fn internet_only_refuses_the_local_network() -> anyhow::Result<()> {
        let client = internet_only()?;
        let refused = client.get("http://localhost:9/").send().await;
        assert!(
            refused.as_ref().is_err_and(|error| is_local_address(error)),
            "{refused:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn large_answers_are_refused() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let url = serve(vec![b' '; MAX_JSON_BYTES + 1], chunked).await?;
            let mut response = get(&url).await?;
            let result = read_limited(&mut response, MAX_JSON_BYTES).await;
            assert!(
                matches!(result, Err(BodyError::TooLarge)),
                "chunked: {chunked}, {result:?}"
            );
        }
        Ok(())
    }
}
