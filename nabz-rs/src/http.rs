//! Bounded reading of HTTP answers (crate nabhttp): a server of the Internet
//! must not fill the rabbit's memory (Pi Zero W: 512 MB for everything).
//! One family of guarded clients, each with its rule: the addresses given
//! by a third party reach the Internet only (`internet_only`); those chosen
//! by the owner never reach the rabbit itself (`never_the_rabbit`, and
//! `to_the_owner` for the webhooks, without redirection).

use std::sync::Arc;

// The same rules as nabweb-rs, for the addresses given by a third party
// and for those of the rabbit itself.
use nabweb_settings::address::{is_local_host, is_public, is_rabbit_host, is_the_rabbit};

// The bounded reading, shared with nabweb-rs and meteofrance; the guarded
// resolver and its refusal, shared with nabweb-rs.
use nabhttp::MAX_REDIRECTIONS;
pub use nabhttp::{BodyError, GuardedResolver, Refused, json_limited, read_limited, read_prefix};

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

/// Whether an error (or one of its causes) is a refused address of the
/// rabbit's own network, or of the rabbit itself ([`Refused`]).
pub fn is_local_address(error: &(dyn std::error::Error + 'static)) -> bool {
    nabhttp::refusal(error).is_some()
}

/// Whether the host of a URL is none, `localhost`, or an IP address that
/// is not public (`is_local_host`, the rule of the warren; another name
/// goes through GuardedResolver instead).
pub fn is_local_literal(url: &reqwest::Url) -> bool {
    is_local_host(url.host_str().unwrap_or_default())
}

/// Whether the host of a URL is the rabbit itself: none, `localhost`, or
/// one of its addresses (the rule of the card, `is_rabbit_host`; another
/// name goes through GuardedResolver instead).
pub fn is_rabbit_literal(url: &reqwest::Url) -> bool {
    is_rabbit_host(url.host_str().unwrap_or_default())
}

/// A client builder whose names resolve to addresses `allowed` only (an
/// address written as such is not resolved: the caller checks it).
fn resolving_to(allowed: fn(std::net::IpAddr) -> bool) -> reqwest::ClientBuilder {
    reqwest::Client::builder().dns_resolver(Arc::new(GuardedResolver::new(allowed)))
}

/// The same, whose redirections (MAX_REDIRECTIONS at most) never lead to a
/// URL `refused`.
fn guarded(
    allowed: fn(std::net::IpAddr) -> bool,
    refused: fn(&reqwest::Url) -> bool,
) -> reqwest::ClientBuilder {
    resolving_to(allowed).redirect(reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTIONS {
            attempt.error("too many redirections")
        } else if refused(attempt.url()) {
            let host = attempt.url().host_str().unwrap_or_default().to_owned();
            attempt.error(Refused(host))
        } else {
            attempt.follow()
        }
    }))
}

/// A client for addresses given by a third party (the episodes of a
/// podcast, the feed of a podcast sent by the family): it reaches the
/// Internet only, never the rabbit's network, by name or through a
/// redirection (the first URL is checked by the caller with
/// is_local_literal: a literal address is not resolved).
pub fn internet_only() -> reqwest::Result<reqwest::Client> {
    internet_only_builder().build()
}

/// The builder of [`internet_only`], for a client that adds its own
/// settings (the directory of radios: its user agent, its timeout).
pub fn internet_only_builder() -> reqwest::ClientBuilder {
    guarded(is_public, is_local_literal)
}

/// A client for the files nabz downloads from the addresses of its code
/// (the Piper models): HTTPS only, at every redirection too
/// (MAX_REDIRECTIONS at most), to the Internet only. A large file on a
/// slow Wi-Fi: no limit on the whole download, only on each wait.
pub fn https_downloads() -> reqwest::Result<reqwest::Client> {
    guarded(is_public, not_https_or_local)
        .https_only(true)
        .user_agent(USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
}

/// A URL [`https_downloads`] refuses: not HTTPS, or a literal address of
/// the local network.
fn not_https_or_local(url: &reqwest::Url) -> bool {
    url.scheme() != "https" || is_local_literal(url)
}

/// A client for the addresses chosen by the owner that may redirect (the
/// feed of a podcast typed on the card): the local network is allowed, the
/// rabbit itself never (`is_the_rabbit`), by name or through a redirection
/// (the caller checks the first URL with is_rabbit_literal).
pub fn never_the_rabbit() -> reqwest::Result<reqwest::Client> {
    guarded(|address| !is_the_rabbit(address), is_rabbit_literal).build()
}

/// A client for the webhooks given by the owner (a tag, the automations):
/// the local network is allowed (Home Assistant, n8n at home), the rabbit
/// itself never (its loopback, its link-local addresses, its address on
/// the local network: `is_the_rabbit`, the rule of nabweb-rs too), by name
/// or by address (the caller checks a literal one with is_rabbit_literal);
/// no redirection, which could lead there too.
/// Each request ends within `timeout`.
pub fn to_the_owner(timeout: std::time::Duration) -> reqwest::Result<reqwest::Client> {
    resolving_to(|address| !is_the_rabbit(address))
        .timeout(timeout)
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

    /// The client of the Piper models: HTTPS only, from the first
    /// address to the last redirection, never the local network.
    #[tokio::test]
    async fn downloads_in_https_only() -> anyhow::Result<()> {
        for (url, refused) in [
            ("http://huggingface.co/voix.onnx", true),
            ("https://93.184.215.14/voix.onnx", false),
            ("https://10.0.2.2/voix.onnx", true),
            ("https://localhost/voix.onnx", true),
            ("https://huggingface.co/voix.onnx", false),
        ] {
            assert_eq!(
                not_https_or_local(&reqwest::Url::parse(url)?),
                refused,
                "{url}"
            );
        }
        let plain = https_downloads()?.get("http://192.0.2.1/").send().await;
        assert!(plain.is_err(), "{plain:?}");
        // A redirection to HTTP: refused, the same rule (here on a client
        // that lets the first, local, address through).
        let redirect = serve_answer(
            b"HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/voix.onnx\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        )
        .await?;
        let client = guarded(|_| true, not_https_or_local).build()?;
        let followed = client.get(&redirect).send().await;
        assert!(
            followed.as_ref().is_err_and(|error| error.is_redirect()),
            "{followed:?}"
        );
        Ok(())
    }
}
