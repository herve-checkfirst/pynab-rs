//! The warren (« Garenne »: nabz, `src/warren`; its row in nabweb-rs): its
//! bounds and the address of a Nostr relay, read alike by both (one
//! function, one result).

use std::fmt;
use std::net::Ipv4Addr;

/// The most rabbits in a family.
pub const MAX_MEMBERS: usize = 8;
/// The most relays (table `nabwarrend_relay`).
pub const MAX_RELAYS: usize = 8;
/// The longest relay address (column `url`).
pub const MAX_URL: usize = 200;

/// A relay address, checked: `wss://`, or `ws://` for a relay of the house
/// only (unencrypted: a name without a dot, `localhost`, a name in
/// `.local`, `.lan`, `.home.arpa` or `.internal`, a private or loopback
/// IPv4 address); a host name or an IPv4 address, maybe a port and a path;
/// nothing else (no user, no query, no IPv6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayUrl {
    pub secure: bool,
    /// In lower case.
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl RelayUrl {
    pub fn parse(text: &str) -> Option<RelayUrl> {
        if text.len() > MAX_URL {
            return None;
        }
        let (secure, rest) = match text.get(..6) {
            Some(scheme) if scheme.eq_ignore_ascii_case("wss://") => (true, &text[6..]),
            _ if text
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("ws://")) =>
            {
                (false, &text[5..])
            }
            _ => return None,
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().ok().filter(|p| *p > 0)?),
            None => (authority, if secure { 443 } else { 80 }),
        };
        let host = host.to_ascii_lowercase();
        let host_ok = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        let path = if path.is_empty() { "/" } else { path };
        let path_ok = path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._~".contains(&b));
        (host_ok && path_ok && (secure || of_the_house(&host))).then(|| RelayUrl {
            secure,
            host,
            port,
            path: path.to_owned(),
        })
    }
}

impl RelayUrl {
    /// Is it a relay of the house (`ws://`, or a host of the local network
    /// even in `wss://`)? Never named beyond the house.
    pub fn of_the_house(&self) -> bool {
        !self.secure || of_the_house(&self.host)
    }
}

/// Is `host` (checked, lower case) on the local network?
fn of_the_house(host: &str) -> bool {
    if let Ok(address) = host.parse::<Ipv4Addr>() {
        return address.is_private() || address.is_loopback() || address.is_link_local();
    }
    !host.contains('.')
        || [".local", ".lan", ".home.arpa", ".internal"]
            .iter()
            .any(|end| host.ends_with(end))
}

/// The address as it is kept: the scheme and the host in lower case, the
/// port only if not the usual one, the path only if not `/`.
impl fmt::Display for RelayUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.secure { "wss" } else { "ws" };
        write!(f, "{scheme}://{}", self.host)?;
        if self.port != if self.secure { 443 } else { 80 } {
            write!(f, ":{}", self.port)?;
        }
        if self.path != "/" {
            f.write_str(&self.path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_addresses() {
        let url = RelayUrl::parse("wss://Relay.Example.org");
        assert_eq!(
            url,
            Some(RelayUrl {
                secure: true,
                host: "relay.example.org".to_owned(),
                port: 443,
                path: "/".to_owned()
            })
        );
        assert_eq!(
            url.map(|url| url.to_string()).as_deref(),
            Some("wss://relay.example.org")
        );
        for (typed, kept) in [
            ("ws://relais:7777/nostr", "ws://relais:7777/nostr"),
            ("WS://relais.local/Nostr", "ws://relais.local/Nostr"),
            ("ws://10.41.0.20:80/", "ws://10.41.0.20"),
            ("ws://127.0.0.1:7000", "ws://127.0.0.1:7000"),
            ("wss://relay.example.org:443/", "wss://relay.example.org"),
            (
                "wss://relay.example.org:8443/a",
                "wss://relay.example.org:8443/a",
            ),
        ] {
            let url = RelayUrl::parse(typed).map(|url| url.to_string());
            assert_eq!(url.as_deref(), Some(kept), "{typed}");
            // What is kept reads the same.
            assert_eq!(
                RelayUrl::parse(kept).map(|url| url.to_string()).as_deref(),
                Some(kept)
            );
        }
        let local = RelayUrl::parse("ws://relais:7777/nostr").unwrap_or_else(|| unreachable!());
        assert_eq!((local.secure, local.port), (false, 7777));
        for refused in [
            "",
            "https://relay.example.org",
            "wss://",
            "wss://user@relay.example.org",
            "wss://relay.example.org:0",
            "wss://relay.example.org:99999",
            "wss://relay.example.org/?x=1",
            "wss://relay..example.org",
            "wss://-relay.example.org",
            "wss://relay.example.org/a b",
            "wss://[::1]",
            "wss://relay.example.org\n",
            // Unencrypted to the Internet.
            "ws://relay.example.org",
            "ws://8.8.8.8",
        ] {
            assert_eq!(RelayUrl::parse(refused), None, "{refused:?}");
        }
        assert_eq!(
            RelayUrl::parse(&format!("wss://{}.org", "a".repeat(MAX_URL))),
            None
        );
    }
}
