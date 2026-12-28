//! The warren (« Garenne »: nabz, `src/warren`; its row in nabweb-rs): its
//! bounds, the address of a Nostr relay, and what a rabbit offers another
//! one to put on a tag ([`Offer`], 1.16), read alike by both (one
//! function, one result).

use std::fmt;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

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

/// The most offers waiting on a rabbit (table `nabwarrend_offer`), all
/// members together: beyond, the oldest goes.
pub const MAX_OFFERS: usize = MAX_MEMBERS;
/// The longest title of an audio book offered (shown only: the rabbit that
/// accepts takes the book from its own catalogue).
pub const MAX_BOOK_TITLE: usize = 200;
/// The longest language of an audio book offered, as LibriVox names it.
pub const MAX_BOOK_LANGUAGE: usize = 40;
/// The largest number of a book at LibriVox (`nabtags::librivox_book`).
const MAX_BOOK: i32 = 999_999_999;

/// What a rabbit offers the others of its family (1.16), for a person
/// there to put it on one of their tags. A reference of the sender's own
/// lists never travels (the number of a radio, of a feed, the name of the
/// file of a choreography): only what has a meaning elsewhere. Never a
/// webhook, an IFTTT event, the shut-down of the rabbit nor a local file.
/// A data of another rabbit: checked ([`Offer::valid`]) before it is kept,
/// and again before it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Offer {
    /// A radio: its name and the address of its stream.
    Radio { name: String, url: String },
    /// A podcast: its name and the address of its feed.
    Podcast { name: String, url: String },
    /// An audio book of LibriVox: its number there; its title and its
    /// language, shown until it is taken from the catalogue of the rabbit.
    Book {
        id: i32,
        title: String,
        language: String,
    },
    /// A choreography: its title and its model (lights, ears, tempo: no
    /// sound, no path).
    Choreography {
        title: String,
        choreography: nabchor::Choreography,
    },
}

impl Offer {
    /// The names of its kinds, as the `type` of the wire.
    pub const KINDS: [&str; 4] = ["radio", "podcast", "book", "choreography"];

    /// Its kind, as the `type` of the wire.
    pub fn kind(&self) -> &'static str {
        match self {
            Offer::Radio { .. } => "radio",
            Offer::Podcast { .. } => "podcast",
            Offer::Book { .. } => "book",
            Offer::Choreography { .. } => "choreography",
        }
    }

    /// Its name or its title, as shown.
    pub fn title(&self) -> &str {
        match self {
            Offer::Radio { name, .. } | Offer::Podcast { name, .. } => name,
            Offer::Book { title, .. } | Offer::Choreography { title, .. } => title,
        }
    }

    /// The address it leads to (a radio, a podcast), to check against the
    /// local network by the rabbit that receives it.
    pub fn url(&self) -> Option<&str> {
        match self {
            Offer::Radio { url, .. } | Offer::Podcast { url, .. } => Some(url),
            Offer::Book { .. } | Offer::Choreography { .. } => None,
        }
    }

    /// Within its bounds: names and titles of one line, visible
    /// (`nabtags::valid_label`), addresses on the web (`nabtags::valid_url`)
    /// without a user nor a password, a number of LibriVox, a choreography
    /// as the page composes them.
    pub fn valid(&self) -> bool {
        match self {
            Offer::Radio { name, url } => {
                nabtags::valid_label(name, nabtags::MAX_RADIO_NAME) && shareable_url(url)
            }
            Offer::Podcast { name, url } => {
                nabtags::valid_label(name, nabtags::MAX_PODCAST_NAME) && shareable_url(url)
            }
            Offer::Book {
                id,
                title,
                language,
            } => {
                (1..=MAX_BOOK).contains(id)
                    && nabtags::valid_label(title, MAX_BOOK_TITLE)
                    && nabtags::valid_label(language, MAX_BOOK_LANGUAGE)
            }
            Offer::Choreography {
                title,
                choreography,
            } => nabchor::valid_title(title) && choreography.check().is_ok(),
        }
    }
}

/// An address that may travel: on the web (`nabtags::valid_url`), without
/// a user nor a password.
fn shareable_url(url: &str) -> bool {
    nabtags::valid_url(url) && !has_credentials(url)
}

/// Whether an address on the web holds a user or a password
/// (`https://user:secret@host/`): its authority, before the first `/`, `?`
/// or `#` after the scheme, has an `@`.
pub fn has_credentials(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .is_some_and(|authority| authority.contains('@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn little_dance() -> nabchor::Choreography {
        nabchor::Choreography {
            tempo_ms: 100,
            steps: vec![nabchor::chor::Step {
                ticks: 3,
                leds: Default::default(),
                ears: Default::default(),
            }],
        }
    }

    #[test]
    fn offers_on_the_wire() -> Result<(), serde_json::Error> {
        let radio = Offer::Radio {
            name: "FIP".to_owned(),
            url: "https://radio.example.org/fip.mp3".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&radio)?,
            r#"{"type":"radio","name":"FIP","url":"https://radio.example.org/fip.mp3"}"#
        );
        let book: Offer = serde_json::from_str(
            r#"{"type":"book","id":47,"title":"Les Misérables","language":"French"}"#,
        )?;
        assert_eq!(book.kind(), "book");
        assert_eq!(book.title(), "Les Misérables");
        assert!(book.valid() && book.url().is_none());
        // A kind unknown (a later version), a field missing: refused.
        for refused in [
            r#"{"type":"webhook","url":"https://example.org/"}"#,
            r#"{"type":"radio","url":"https://radio.example.org/"}"#,
            r#"{"type":"book","id":"47","title":"x","language":"French"}"#,
            r#"{"type":"choreography","title":"x","choreography":{"steps":[]}}"#,
        ] {
            assert!(serde_json::from_str::<Offer>(refused).is_err(), "{refused}");
        }
        for kind in Offer::KINDS {
            assert!(
                [radio.kind(), "podcast", book.kind(), "choreography"].contains(&kind),
                "{kind}"
            );
        }
        Ok(())
    }

    #[test]
    fn offers_checked() {
        let radio = |name: &str, url: &str| Offer::Radio {
            name: name.to_owned(),
            url: url.to_owned(),
        };
        let podcast = |url: &str| Offer::Podcast {
            name: "Pompon".to_owned(),
            url: url.to_owned(),
        };
        let podcast_named = |name: &str| Offer::Podcast {
            name: name.to_owned(),
            url: "https://podcast.example.org/rss".to_owned(),
        };
        let book = |id: i32, title: &str| Offer::Book {
            id,
            title: title.to_owned(),
            language: "French".to_owned(),
        };
        let dance = |title: &str| Offer::Choreography {
            title: title.to_owned(),
            choreography: little_dance(),
        };
        // Each kind has the bound of its own list.
        let longest = "é".repeat(nabtags::MAX_RADIO_NAME);
        let longest_podcast = "é".repeat(nabtags::MAX_PODCAST_NAME);
        for valid in [
            radio("FIP", "https://radio.example.org/fip.mp3"),
            radio(&longest, "http://radio.example.org/a?b=1"),
            podcast_named(&longest_podcast),
            podcast("https://podcast.example.org/rss?token=abc"),
            book(1, "Les Misérables"),
            book(999_999_999, &"é".repeat(MAX_BOOK_TITLE)),
            dance("Fête des lapins"),
        ] {
            assert!(valid.valid(), "{valid:?}");
        }
        for refused in [
            radio("", "https://radio.example.org/"),
            radio(&format!("{longest}é"), "https://radio.example.org/"),
            podcast_named(&format!("{longest_podcast}é")),
            podcast_named("Pom\u{202E}pon"),
            radio("F\u{202E}IP", "https://radio.example.org/"),
            radio("F\u{200B}IP", "https://radio.example.org/"),
            radio("FIP\n", "https://radio.example.org/"),
            radio("FIP", "ftp://radio.example.org/"),
            radio("FIP", "javascript:alert(1)"),
            radio("FIP", "https://radio.example.org/a b"),
            radio("FIP", &format!("https://{}", "a".repeat(nabtags::MAX_URL))),
            radio("FIP", "https://user:secret@radio.example.org/"),
            podcast("https://moi@podcast.example.org/rss"),
            book(0, "Les Misérables"),
            book(-4, "Les Misérables"),
            book(1_000_000_000, "Les Misérables"),
            book(47, ""),
            book(47, &"é".repeat(MAX_BOOK_TITLE + 1)),
            dance(""),
            dance("a\u{2066}b"),
        ] {
            assert!(!refused.valid(), "{refused:?}");
        }
    }

    #[test]
    fn credentials_in_addresses() {
        assert!(has_credentials("https://user:secret@example.org/"));
        assert!(has_credentials("https://user@example.org"));
        assert!(!has_credentials("https://example.org/a@b"));
        assert!(!has_credentials("https://example.org/?mail=a@b"));
        assert!(!has_credentials("https://example.org#a@b"));
    }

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
