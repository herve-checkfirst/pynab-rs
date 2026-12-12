//! What the rabbit says of itself on Nostr, so that the application of a
//! person it allows finds it and shows its name: its profile (kind 0: name,
//! a short neutral text, no picture), the relays it reads and writes (kind
//! 10002, NIP-65) and those where it reads its private messages (kind
//! 10050, NIP-17). Nothing private: never a member of its family, never a
//! relay of the house (`ws://`, a private address, a name of the local
//! network). Its service publishes them only while somebody is allowed,
//! and takes them back ([`withdrawn`]) when nobody is any more.

use nostr::prelude::*;
use serde_json::json;

use super::RelayUrl;

pub const KIND_PROFILE: u16 = 0;
pub const KIND_RELAYS: u16 = 10002;
pub const KIND_MESSAGE_RELAYS: u16 = 10050;
/// The name shown when the row gives none.
const NO_NAME: &str = "Nabaztag";
/// The text of the profile: what it is, nothing of its owner.
const ABOUT: &str = "Nabaztag (nabz)";

/// The address of a public relay as applications write it; None for a
/// relay of the house.
fn public_address(url: &RelayUrl) -> Option<String> {
    (!url.of_the_house()).then(|| url.to_string())
}

/// The profile and the two lists of relays of the rabbit `keys`, named
/// `name`, on `relays`, signed at `at` (s).
pub fn events(keys: &Keys, name: &str, relays: &[RelayUrl], at: u64) -> Vec<Event> {
    let name = if name.is_empty() { NO_NAME } else { name };
    let profile = json!({"name": name, "display_name": name, "about": ABOUT}).to_string();
    let public: Vec<String> = relays.iter().filter_map(public_address).collect();
    sign(keys, profile, &public, at)
}

/// The profile and the lists taken back (empty), signed at `at` (s): they
/// replace those published before.
pub fn withdrawn(keys: &Keys, at: u64) -> Vec<Event> {
    sign(keys, "{}".to_owned(), &[], at)
}

fn sign(keys: &Keys, profile: String, public: &[String], at: u64) -> Vec<Event> {
    let tags = |label: &str| -> Vec<Tag> {
        public
            .iter()
            .map(|url| Tag::parse([label, url.as_str()]))
            .filter_map(Result::ok)
            .collect()
    };
    [
        (KIND_PROFILE, profile, Vec::new()),
        (KIND_RELAYS, String::new(), tags("r")),
        (KIND_MESSAGE_RELAYS, String::new(), tags("relay")),
    ]
    .into_iter()
    .filter_map(|(kind, content, tags)| {
        EventBuilder::new(Kind::from(kind), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .ok()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> RelayUrl {
        RelayUrl::parse(text).unwrap_or_else(|| unreachable!("{text}"))
    }

    #[test]
    fn profile_and_relays_without_anything_private() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let relays = [
            url("wss://nos.lol"),
            url("wss://relay.example.org:7777/nostr"),
            url("ws://relais-de-la-maison:7777"),
            url(&format!("ws://{}.{}.0.9:7777", 10, 41)),
            url(&format!("wss://{}.{}.0.9", 10, 41)),
            url("wss://relais.lan"),
            url("wss://relais.local:7777"),
            url("wss://relais"),
        ];
        let events = events(&keys, "Anis", &relays, 1_800_000_000);
        assert_eq!(events.len(), 3);
        for event in &events {
            event.verify()?;
            assert_eq!(event.pubkey, keys.public_key());
            assert_eq!(event.created_at.as_secs(), 1_800_000_000);
            let json = event.as_json();
            assert!(!json.contains("ws://"), "{json}");
            assert!(
                !json.contains("maison") && !json.contains("10.41") && !json.contains("relais"),
                "{json}"
            );
        }
        let profile: serde_json::Value = serde_json::from_str(&events[0].content)?;
        assert_eq!(events[0].kind, Kind::from(KIND_PROFILE));
        assert_eq!(
            profile,
            json!({"name": "Anis", "display_name": "Anis", "about": ABOUT})
        );
        assert!(events[0].tags.is_empty());
        let tags = |event: &Event| -> Vec<Vec<String>> {
            event
                .tags
                .iter()
                .map(|tag| tag.as_slice().to_vec())
                .collect()
        };
        assert_eq!(events[1].kind, Kind::from(KIND_RELAYS));
        assert_eq!(
            tags(&events[1]),
            [
                ["r", "wss://nos.lol"],
                ["r", "wss://relay.example.org:7777/nostr"]
            ]
        );
        assert_eq!(events[2].kind, Kind::from(KIND_MESSAGE_RELAYS));
        assert_eq!(
            tags(&events[2]),
            [
                ["relay", "wss://nos.lol"],
                ["relay", "wss://relay.example.org:7777/nostr"]
            ]
        );
        Ok(())
    }

    #[test]
    fn a_rabbit_without_a_name_is_a_nabaztag() -> anyhow::Result<()> {
        let events = events(&Keys::generate(), "", &[], 1_800_000_000);
        let profile: serde_json::Value = serde_json::from_str(&events[0].content)?;
        assert_eq!(profile["name"], NO_NAME);
        assert!(events[1].tags.is_empty() && events[2].tags.is_empty());
        Ok(())
    }

    /// Nobody allowed any more: an empty profile, no relay named.
    #[test]
    fn withdrawn_says_nothing() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let events = withdrawn(&keys, 1_800_000_000);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].content, "{}");
        for event in &events {
            event.verify()?;
            assert!(event.tags.is_empty());
        }
        Ok(())
    }
}
