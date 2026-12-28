//! Bounded reading of HTTP answers (crate nabhttp): a server of the Internet
//! must not fill the rabbit's memory (Pi Zero W: 512 MB for everything).
//! A client for addresses given by a third party, which reaches the
//! Internet only; and one for the webhooks given by the owner, which never
//! reach the rabbit itself.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

// The same rules as nabweb-rs, for the addresses given by a third party
// and for those of the rabbit itself.
use nabweb_settings::address::{is_public, is_rabbit_host, is_the_rabbit};

// The bounded reading, shared with nabweb-rs and meteofrance.
pub use nabhttp::{BodyError, json_limited, read_limited, read_prefix};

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

/// Whether the host of a URL is the rabbit itself: none, `localhost`, or
/// one of its addresses (the rule of the card, `is_rabbit_host`; another
/// name goes through GuardedResolver instead).
pub fn is_rabbit_literal(url: &reqwest::Url) -> bool {
    is_rabbit_host(url.host_str().unwrap_or_default())
}

/// Resolves names to the addresses `allowed` only: a name with any other
/// address is refused (whatever order the server gives them in).
struct GuardedResolver {
    allowed: fn(IpAddr) -> bool,
}

impl reqwest::dns::Resolve for GuardedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allowed = self.allowed;
        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addresses.iter().any(|address| !allowed(address.ip())) {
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
        .dns_resolver(Arc::new(GuardedResolver { allowed: is_public }))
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

/// A client for the webhooks given by the owner (a tag, the automations):
/// the local network is allowed (Home Assistant, n8n at home), the rabbit
/// itself never (its loopback, its link-local addresses, its address on
/// the local network: `is_the_rabbit`, the rule of nabweb-rs too), by name
/// or by address (the caller checks a literal one with is_rabbit_literal);
/// no redirection, which could lead there too.
/// Each request ends within `timeout`.
pub fn to_the_owner(timeout: std::time::Duration) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .dns_resolver(Arc::new(GuardedResolver {
            allowed: |address| !is_the_rabbit(address),
        }))
        .redirect(reqwest::redirect::Policy::none())
        .build()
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

    /// The client of the webhooks refuses the rabbit itself, by name or by
    /// address.
    #[tokio::test]
    async fn the_owner_never_reaches_the_rabbit() -> anyhow::Result<()> {
        let client = to_the_owner(std::time::Duration::from_secs(5))?;
        let refused = client.get("http://localhost:9/").send().await;
        assert!(
            refused.as_ref().is_err_and(|error| is_local_address(error)),
            "{refused:?}"
        );
        for (url, rabbit) in [
            ("http://127.0.0.1/api/command", true),
            ("http://[::1]:8080/", true),
            ("http://0.0.0.0/", true),
            ("http://localhost:1880/", true),
            // Every writing of the loopback (normalised by Url), its link.
            ("http://[::ffff:127.0.0.1]/", true),
            ("http://127.1/", true),
            ("http://0x7f.0.0.1/", true),
            ("http://2130706433/", true),
            ("http://[::ffff:0:7f00:1]/", true),
            ("http://169.254.1.1/", true),
            ("http://[fe80::1]/", true),
            ("http://192.0.2.10:5678/webhook/x", false),
            ("https://n8n.example.org/webhook/x", false),
        ] {
            assert_eq!(
                is_rabbit_literal(&reqwest::Url::parse(url)?),
                rabbit,
                "{url}"
            );
        }
        Ok(())
    }
}
