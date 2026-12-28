//! The messages of the warren on Nostr (`docs/protocole-garenne.md`): their
//! kinds, their clear contents (JSON, version 1), the envelope that encrypts
//! one content for every member at once (NIP-44 v2, one ciphertext per
//! recipient), the members as a last-writer-wins set. The gate every
//! received event goes through is the Nostr hub's (`nostr_hub::gate`).
//!
//! Nothing here touches the network, the database or nabd: pure functions
//! and small states, the time given.

use std::collections::{BTreeMap, HashMap};

pub use nabpresence::warren::Offer;
use nostr::nips::nip44;
use nostr::prelude::*;
use serde::{Deserialize, Serialize};

/// Ephemeral (relays forward it, never store it): the wink, since 1.15 the
/// gifts of a family (« je pense à toi », a choreography), since 1.16 what
/// a member offers to put on a tag ([`Offer`]): the only messages that are
/// not a state. A rabbit away misses them; asleep, it plays no gift, but
/// keeps an offer.
pub const KIND_SIGNAL: u16 = 20934;
/// Replaceable (relays keep the last one of each author): the state of a
/// member, its ears and the members it knows, published at each change
/// (its ears sound if they moved lately) and read back online.
pub const KIND_STATE: u16 = 10934;
/// Ephemeral, signed by the key of the code: the pairing.
pub const KIND_PAIRING: u16 = 20935;

/// Version of the clear contents.
pub const VERSION: u8 = 1;
/// The most rabbits in a family.
pub use nabpresence::warren::MAX_MEMBERS;
/// The most members in a message (the present ones, then the latest
/// departures): its encrypted copy stays under [`MAX_CIPHERTEXT`].
pub const MAX_WIRE: usize = 2 * MAX_MEMBERS;
/// The most entries kept (members and departures).
const MAX_KNOWN: usize = 4 * MAX_MEMBERS;
/// Ears: positions 0 to 16, as nabd.
pub const MAX_EAR: u8 = 16;
/// The longest encrypted content opened (base64 of one ciphertext); the
/// envelope of a family holds at most [`MAX_MEMBERS`] of them.
pub const MAX_CIPHERTEXT: usize = 8 * 1024;
const MAX_ENVELOPE: usize = MAX_MEMBERS * (MAX_CIPHERTEXT + 80);
/// The longest clear content of a signal sent (a choreography): once
/// padded and encrypted (NIP-44), it stays under [`MAX_CIPHERTEXT`], the
/// most a rabbit opens (test `largest_gift_opened`).
pub const MAX_SIGNAL: usize = 5000;
/// The longest choreography given to a member (1.15): a gift dances one
/// minute at most, the time its command lives for nabd.
pub const GIFT_MAX_MS: u64 = 60 * 1000;
/// A rabbit plays one gift (« Je pense à toi » or a choreography) of each
/// member this often at most (s); the wink is free, as in 1.14.
pub const GIFT_EVERY_SECS: u64 = 60;
/// Departures kept in the members (so that a late message of the one who
/// left does not bring them back), then forgotten.
pub const TOMBSTONE_SECS: u64 = 30 * 24 * 3600;

/// A Nostr kind of ours.
pub fn kind(number: u16) -> Kind {
    Kind::from(number)
}

/// Is `event` worth the warren's time: one of its kinds, not larger than
/// the warren reads it (checked as it arrives, before it waits in line).
pub fn worth_reading(event: &Event) -> bool {
    let largest = match event.kind.as_u16() {
        KIND_SIGNAL | KIND_STATE => MAX_ENVELOPE,
        KIND_PAIRING => MAX_CIPHERTEXT,
        // The messages of the people (gift wraps, NIP-04) are read by
        // `crate::people` since 1.7.
        _ => return false,
    };
    event.content.len() <= largest && event.tags.len() <= MAX_WIRE
}

/// Is `name` a name of a rabbit: empty, or a name as the rows take them
/// (1 to 40 characters, no control nor invisible character that
/// could hide or turn the text around).
pub fn valid_name(name: &str) -> bool {
    name.is_empty() || nabpresence::settings::valid_name(name)
}

/// The name of a member as it is kept: a name refused (a rabbit of 1.15
/// took U+2028 in a name, which 1.16 refuses) becomes no name (« A rabbit
/// without a name »), rather than the whole family being dropped.
pub fn kept_name(name: &str) -> String {
    if valid_name(name) {
        name.to_owned()
    } else {
        String::new()
    }
}

/// What a rabbit knows of a member: its name, whether it is in the family
/// (false: it left), and when that was written (milliseconds, the clock of
/// the writer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub present: bool,
    pub at: u64,
}

impl Entry {
    /// Does `self` win over `other` (last writer wins; at the same time, a
    /// departure wins, then the greater name: the same choice everywhere)?
    fn wins_over(&self, other: &Entry) -> bool {
        (self.at, !self.present, &self.name) > (other.at, !other.present, &other.name)
    }
}

/// A member on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireMember {
    /// Public key, hexadecimal.
    pub key: String,
    pub name: String,
    pub present: bool,
    pub at: u64,
}

/// The members of the family, the rabbit itself among them: a
/// last-writer-wins set, the same whatever the order of the messages. The
/// family is the first [`MAX_MEMBERS`] present entries by (`at`, key):
/// two invitations at once may make nine, and every rabbit leaves out the
/// same one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Members(BTreeMap<PublicKey, Entry>);

impl Members {
    pub fn new() -> Members {
        Members::default()
    }

    pub fn get(&self, key: &PublicKey) -> Option<&Entry> {
        self.0.get(key)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&PublicKey, &Entry)> {
        self.0.iter()
    }

    /// The rabbits in the family, the first arrived first.
    pub fn admitted(&self) -> Vec<PublicKey> {
        let mut present: Vec<(u64, PublicKey)> = self
            .0
            .iter()
            .filter(|(_, entry)| entry.present)
            .map(|(key, entry)| (entry.at, *key))
            .collect();
        present.sort_unstable();
        present.truncate(MAX_MEMBERS);
        present.into_iter().map(|(_, key)| key).collect()
    }

    pub fn is_present(&self, key: &PublicKey) -> bool {
        self.admitted().contains(key)
    }

    /// The members in the family, `me` excepted.
    pub fn others(&self, me: &PublicKey) -> Vec<PublicKey> {
        let mut others = self.admitted();
        others.retain(|key| key != me);
        others.sort_unstable();
        others
    }

    /// The present entries, `me` excepted: the family first, then those
    /// beyond it (two invitations at once), [`MAX_MEMBERS`] at most.
    pub fn present_others(&self, me: &PublicKey) -> Vec<PublicKey> {
        let mut present: Vec<(u64, PublicKey)> = self
            .0
            .iter()
            .filter(|(key, entry)| entry.present && *key != me)
            .map(|(key, entry)| (entry.at, *key))
            .collect();
        present.sort_unstable();
        present
            .into_iter()
            .map(|(_, key)| key)
            .take(MAX_MEMBERS)
            .collect()
    }

    pub fn present_count(&self) -> usize {
        self.admitted().len()
    }

    /// Writes `entry` for `key` if it wins over what is known; true if
    /// written. A new key beyond [`MAX_KNOWN`] entries takes the place of
    /// the oldest departure, or is not kept.
    pub fn merge(&mut self, key: PublicKey, entry: Entry) -> bool {
        match self.0.get(&key) {
            Some(known) if !entry.wins_over(known) => return false,
            Some(_) => {}
            None if self.0.len() >= MAX_KNOWN => {
                let oldest = self
                    .0
                    .iter()
                    .filter(|(_, entry)| !entry.present)
                    .min_by_key(|(_, entry)| entry.at)
                    .map(|(key, _)| *key);
                let Some(oldest) = oldest else {
                    return false;
                };
                self.0.remove(&oldest);
            }
            None => {}
        }
        self.0.insert(key, entry);
        true
    }

    /// Sets the entry of `key` whatever is known (the rabbit's own).
    pub fn set(&mut self, key: PublicKey, entry: Entry) {
        self.0.insert(key, entry);
    }

    /// Forgets the departures older than [`TOMBSTONE_SECS`].
    pub fn forget_old(&mut self, now_ms: u64) {
        let limit = now_ms.saturating_sub(TOMBSTONE_SECS * 1000);
        self.0.retain(|_, entry| entry.present || entry.at >= limit);
    }

    /// The members to send: the present ones, then the latest departures,
    /// [`MAX_WIRE`] entries at most.
    pub fn to_wire(&self) -> Vec<WireMember> {
        let mut entries: Vec<(&PublicKey, &Entry)> = self.0.iter().collect();
        entries.sort_by_key(|(_, entry)| (!entry.present, std::cmp::Reverse(entry.at)));
        entries
            .into_iter()
            .take(MAX_WIRE)
            .map(|(key, entry)| WireMember {
                key: key.to_hex(),
                name: entry.name.clone(),
                present: entry.present,
                at: entry.at,
            })
            .collect()
    }

    /// The members of a message, checked: valid keys, at most
    /// [`MAX_WIRE`] entries, no key twice; a name refused becomes no name
    /// ([`kept_name`]).
    pub fn from_wire(wire: &[WireMember]) -> Option<Vec<(PublicKey, Entry)>> {
        if wire.len() > MAX_WIRE {
            return None;
        }
        let mut members: Vec<(PublicKey, Entry)> = Vec::with_capacity(wire.len());
        for member in wire {
            let key = PublicKey::from_hex(&member.key).ok()?;
            if members.iter().any(|(known, _)| *known == key) {
                return None;
            }
            members.push((
                key,
                Entry {
                    name: kept_name(&member.name),
                    present: member.present,
                    at: member.at,
                },
            ));
        }
        Some(members)
    }
}

/// A live message between the members (kind [`KIND_SIGNAL`]); the ears and
/// the members travel in the state. A rabbit before 1.15 knows the wink
/// only: it opens a gift, cannot read it, and drops it; a rabbit of 1.15
/// drops an offer the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Signal {
    /// The head was pressed (to every other member).
    Wink,
    /// « Je pense à toi » (1.15): a little animation and a sound.
    Thinking,
    /// A choreography of the sender, to play (1.15).
    Dance { choreography: nabchor::Choreography },
    /// Something to put on a tag (1.16): its own `type` (`radio`,
    /// `podcast`, `book`, `choreography`), read after the others.
    #[serde(untagged)]
    Offer(Offer),
}

impl Signal {
    /// Its clear content, if it is not longer than [`MAX_SIGNAL`] (a
    /// choreography of hundreds of steps is not sent), nor a dance longer
    /// than [`GIFT_MAX_MS`] (refused by the rabbits of 1.15).
    pub fn clear(&self) -> Option<String> {
        if self.too_long() {
            return None;
        }
        to_json(self).ok().filter(|clear| clear.len() <= MAX_SIGNAL)
    }

    /// A dance longer than [`GIFT_MAX_MS`].
    pub fn too_long(&self) -> bool {
        matches!(self, Signal::Dance { choreography } if choreography.duration_ms() > GIFT_MAX_MS)
    }
}

/// The state of a member (kind [`KIND_STATE`]), published again at each
/// change of its ears or of the members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub v: u8,
    /// Last ears known by this member, and when they were moved (ms).
    pub ears: Option<[u8; 2]>,
    pub ears_at: u64,
    pub members: Vec<WireMember>,
}

/// The pairing, between the two rabbits that share a code (kind
/// [`KIND_PAIRING`], signed and encrypted with the key of the code).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Pairing {
    /// The rabbit that accepts gives its key and name.
    Join { key: String, name: String },
    /// The rabbit that proposed answers with the family, for `to` only.
    Welcome {
        to: String,
        from: String,
        members: Vec<WireMember>,
    },
    /// … or says its family is full.
    Full { to: String },
}

/// A content with its version.
#[derive(Debug, Serialize, Deserialize)]
struct Versioned<T> {
    v: u8,
    #[serde(flatten)]
    body: T,
}

/// JSON of `body`, with the version.
pub fn to_json<T: Serialize>(body: T) -> Result<String, serde_json::Error> {
    serde_json::to_string(&Versioned { v: VERSION, body })
}

/// An offer as the rabbit keeps it (`nabwarrend_offer.payload`, whose
/// CHECK is MAX_SIGNAL), if it is not longer than a signal sent: written
/// again, a compact offer of another implementation grows (`{"ticks":1}`
/// becomes a step with its `leds` and `ears`).
pub fn offer_payload(offer: &Offer) -> Option<String> {
    serde_json::to_string(offer)
        .ok()
        .filter(|payload| payload.len() <= MAX_SIGNAL)
}

/// `body` of a JSON with our version (another version: None).
pub fn from_json<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    let versioned: Versioned<T> = serde_json::from_str(text).ok()?;
    (versioned.v == VERSION).then_some(versioned.body)
}

/// The envelope: one content encrypted from `keys` to each recipient,
/// `{"<hex key>": "<NIP-44>", …}`, and a `p` tag for each (the relays
/// route by them).
pub fn seal(
    keys: &Keys,
    recipients: &[PublicKey],
    clear: &str,
) -> Result<(String, Vec<Tag>), nostr::error::Error> {
    let mut envelope = BTreeMap::new();
    for recipient in recipients {
        let secret = nip44::encrypt(keys.secret_key(), recipient, clear, nip44::Version::V2)?;
        envelope.insert(recipient.to_hex(), secret);
    }
    let tags = recipients.iter().map(|key| Tag::public_key(*key)).collect();
    // A map of strings always serializes.
    Ok((serde_json::to_string(&envelope).unwrap_or_default(), tags))
}

/// The part of the envelope of `event` for `keys`, decrypted (None: not
/// for us, too large, or not decrypted).
pub fn open(keys: &Keys, event: &Event) -> Option<String> {
    if event.content.len() > MAX_ENVELOPE {
        return None;
    }
    let envelope: HashMap<String, String> = serde_json::from_str(&event.content).ok()?;
    let secret = envelope.get(&keys.public_key().to_hex())?;
    if secret.len() > MAX_CIPHERTEXT {
        return None;
    }
    nip44::decrypt(keys.secret_key(), &event.pubkey, secret).ok()
}

/// Content encrypted from `keys` to itself (the pairing: both rabbits hold
/// the key of the code).
pub fn seal_to_self(keys: &Keys, clear: &str) -> Result<String, nostr::error::Error> {
    nip44::encrypt(
        keys.secret_key(),
        &keys.public_key(),
        clear,
        nip44::Version::V2,
    )
}

pub fn open_from_self(keys: &Keys, content: &str) -> Option<String> {
    if content.len() > MAX_CIPHERTEXT {
        return None;
    }
    nip44::decrypt(keys.secret_key(), &keys.public_key(), content).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_for_each_member_only() -> anyhow::Result<()> {
        let (alice, bob, carol, eve) = (
            Keys::generate(),
            Keys::generate(),
            Keys::generate(),
            Keys::generate(),
        );
        let (content, tags) = seal(&alice, &[bob.public_key(), carol.public_key()], "coucou")?;
        assert_eq!(tags.len(), 2);
        let sent = EventBuilder::new(kind(KIND_SIGNAL), content)
            .tags(tags)
            .finalize(&alice)?;
        assert_eq!(open(&bob, &sent).as_deref(), Some("coucou"));
        assert_eq!(open(&carol, &sent).as_deref(), Some("coucou"));
        assert_eq!(open(&eve, &sent), None);
        // Bob's part, re-signed by Eve: decrypted with Eve's key, it fails.
        let forged = EventBuilder::new(kind(KIND_SIGNAL), sent.content.clone()).finalize(&eve)?;
        assert_eq!(open(&bob, &forged), None);
        Ok(())
    }

    /// The largest state: the most members on the wire, the longest names
    /// (40 characters of 4 bytes), encrypted for the most readers. Each
    /// copy is opened, the event fits a WebSocket message of the relays.
    #[test]
    fn full_state_fits() -> anyhow::Result<()> {
        let author = Keys::generate();
        let readers: Vec<Keys> = (0..MAX_MEMBERS).map(|_| Keys::generate()).collect();
        let name = "🐇".repeat(nabpresence::settings::MAX_NAME);
        assert!(valid_name(&name));
        let members: Vec<WireMember> = (0..MAX_WIRE)
            .map(|index| WireMember {
                key: Keys::generate().public_key().to_hex(),
                name: name.clone(),
                present: index < MAX_MEMBERS,
                at: u64::MAX,
            })
            .collect();
        let state = State {
            v: VERSION,
            ears: Some([MAX_EAR, MAX_EAR]),
            ears_at: u64::MAX,
            members,
        };
        let recipients: Vec<PublicKey> = readers.iter().map(Keys::public_key).collect();
        let (content, tags) = seal(&author, &recipients, &serde_json::to_string(&state)?)?;
        let sent = EventBuilder::new(kind(KIND_STATE), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(u64::from(u32::MAX)))
            .finalize(&author)?;
        assert!(worth_reading(&sent));
        for reader in &readers {
            let clear = open(reader, &sent).ok_or_else(|| anyhow::anyhow!("not opened"))?;
            assert_eq!(serde_json::from_str::<State>(&clear)?, state);
        }
        let message = format!(r#"["EVENT","states",{}]"#, sent.as_json());
        assert!(
            message.len() < crate::nostr_hub::MAX_MESSAGE,
            "{}",
            message.len()
        );
        Ok(())
    }

    /// The longest signal sent ([`MAX_SIGNAL`], of characters that take
    /// the most of the padding) is opened by every member: its ciphertext
    /// stays under [`MAX_CIPHERTEXT`].
    #[test]
    fn largest_gift_opened() -> anyhow::Result<()> {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let clear = "é".repeat(MAX_SIGNAL / 2);
        assert_eq!(clear.len(), MAX_SIGNAL);
        let (content, tags) = seal(&alice, &[bob.public_key()], &clear)?;
        let sent = EventBuilder::new(kind(KIND_SIGNAL), content)
            .tags(tags)
            .finalize(&alice)?;
        assert!(worth_reading(&sent));
        assert_eq!(open(&bob, &sent).as_deref(), Some(clear.as_str()));
        Ok(())
    }

    #[test]
    fn gifts_on_the_wire() {
        assert_eq!(
            to_json(Signal::Thinking).unwrap_or_default(),
            r#"{"v":1,"type":"thinking"}"#
        );
        let dance =
            r#"{"v":1,"type":"dance","choreography":{"tempo_ms":100,"steps":[{"ticks":3}]}}"#;
        let read = from_json::<Signal>(dance);
        assert!(
            matches!(read, Some(Signal::Dance { ref choreography }) if choreography.steps.len() == 1)
        );
        // A choreography that is not one: refused.
        assert_eq!(
            from_json::<Signal>(r#"{"v":1,"type":"dance","choreography":{"steps":[]}}"#),
            None
        );
    }

    /// The offers of 1.16 on the wire, and as a rabbit of 1.15 reads them:
    /// it knows the wink, « je pense à toi » and the dance only, and drops
    /// the rest (`from_json` fails: counted unreadable, nothing done).
    #[test]
    fn offers_on_the_wire_and_for_1_15() {
        #[derive(Debug, Deserialize)]
        #[serde(tag = "type", rename_all = "lowercase")]
        #[allow(dead_code)] // the fields are read by serde only
        enum Signal115 {
            Wink,
            Thinking,
            Dance { choreography: nabchor::Choreography },
        }
        let radio = Signal::Offer(Offer::Radio {
            name: "FIP".to_owned(),
            url: "https://radio.example.org/fip.mp3".to_owned(),
        });
        let wire = to_json(&radio).unwrap_or_default();
        assert_eq!(
            wire,
            r#"{"v":1,"type":"radio","name":"FIP","url":"https://radio.example.org/fip.mp3"}"#
        );
        assert_eq!(from_json::<Signal>(&wire), Some(radio));
        let dance = r#"{"v":1,"type":"choreography","title":"Fête","choreography":{"tempo_ms":100,"steps":[{"ticks":3}]}}"#;
        assert!(matches!(
            from_json::<Signal>(dance),
            Some(Signal::Offer(Offer::Choreography { .. }))
        ));
        for offer in [wire.as_str(), dance] {
            assert!(from_json::<Signal115>(offer).is_none(), "{offer}");
        }
        assert!(from_json::<Signal115>(r#"{"v":1,"type":"thinking"}"#).is_some());
        // The gifts of 1.15 are read as before, not as offers.
        assert_eq!(
            from_json::<Signal>(r#"{"v":1,"type":"thinking"}"#),
            Some(Signal::Thinking)
        );
        // A type of a later version: dropped by 1.16 too.
        assert_eq!(
            from_json::<Signal>(r#"{"v":1,"type":"sticker","url":"https://example.org/"}"#),
            None
        );
    }

    /// The largest offer that can be made (a choreography of the most steps
    /// that fit) stays under MAX_SIGNAL, or is not sent.
    #[test]
    fn offers_bounded_as_gifts() {
        let step = nabchor::chor::Step {
            ticks: 1,
            leds: Default::default(),
            ears: Default::default(),
        };
        let long = Signal::Offer(Offer::Choreography {
            title: "Longue".to_owned(),
            choreography: nabchor::Choreography {
                tempo_ms: 100,
                steps: vec![step; nabchor::chor::MAX_STEPS],
            },
        });
        assert!(long.clear().is_none());
        assert!(!long.too_long());
    }

    #[test]
    fn envelope_too_large_or_invalid() -> anyhow::Result<()> {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let huge = format!(
            "{{\"{}\": \"{}\"}}",
            bob.public_key().to_hex(),
            "A".repeat(MAX_CIPHERTEXT + 1)
        );
        let sent = EventBuilder::new(kind(KIND_SIGNAL), huge).finalize(&alice)?;
        assert_eq!(open(&bob, &sent), None);
        let sent = EventBuilder::new(kind(KIND_SIGNAL), "pas du JSON").finalize(&alice)?;
        assert_eq!(open(&bob, &sent), None);
        Ok(())
    }

    #[test]
    fn versions_and_payloads() {
        let json = to_json(Signal::Wink).unwrap_or_default();
        assert_eq!(json, r#"{"v":1,"type":"wink"}"#);
        assert_eq!(from_json::<Signal>(&json), Some(Signal::Wink));
        assert_eq!(from_json::<Signal>(r#"{"v":2,"type":"wink"}"#), None);
        assert_eq!(from_json::<Signal>(r#"{"type":"wink"}"#), None);
        assert_eq!(from_json::<Signal>(r#"{"v":1,"type":"dance"}"#), None);
        // The ears are no signal any more.
        assert_eq!(
            from_json::<Signal>(r#"{"v":1,"type":"ears","left":3,"right":0,"at":1}"#),
            None
        );
        let state = State {
            v: VERSION,
            ears: Some([4, 12]),
            ears_at: 7,
            members: Vec::new(),
        };
        let json = serde_json::to_string(&state).unwrap_or_default();
        assert_eq!(json, r#"{"v":1,"ears":[4,12],"ears_at":7,"members":[]}"#);
        // A name of the state (the old format) or an ear beyond u8: refused.
        for refused in [
            r#"{"v":1,"name":"Anis","ears":null,"ears_at":0,"members":[]}"#,
            r#"{"v":1,"ears":[300,0],"ears_at":0,"members":[]}"#,
        ] {
            assert!(serde_json::from_str::<State>(refused).is_err(), "{refused}");
        }
    }

    fn entry(name: &str, present: bool, at: u64) -> Entry {
        Entry {
            name: name.to_owned(),
            present,
            at,
        }
    }

    #[test]
    fn members_converge_whatever_the_order() {
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        let writes = [
            (a, entry("Anis", true, 10)),
            (b, entry("Bao", true, 20)),
            (b, entry("Bao", false, 30)),
            (b, entry("Bao", true, 40)),
            (a, entry("Anis", false, 40)),
            (a, entry("Anis", true, 40)),
        ];
        let mut forward = Members::new();
        let mut backward = Members::new();
        for (key, write) in writes.iter().cloned() {
            forward.merge(key, write);
        }
        for (key, write) in writes.iter().rev().cloned() {
            backward.merge(key, write);
        }
        assert_eq!(forward, backward);
        // Bao came back after leaving; at the same time, the departure wins.
        assert!(forward.is_present(&b));
        assert!(!forward.is_present(&a));
    }

    #[test]
    fn merge_writes_only_what_wins() {
        let b = Keys::generate().public_key();
        let mut members = Members::new();
        assert!(members.merge(b, entry("Bao", true, 1)));
        assert!(!members.merge(b, entry("Bao", true, 1)));
        assert!(members.merge(b, entry("Bao", false, 2)));
        assert!(!members.is_present(&b));
        // An older write changes nothing.
        assert!(!members.merge(b, entry("Bao", true, 1)));
        // Departures forgotten after TOMBSTONE_SECS.
        members.forget_old(2 + TOMBSTONE_SECS * 1000 + 1);
        assert!(members.get(&b).is_none());
    }

    #[test]
    fn nine_present_make_a_family_of_eight() {
        let mut members = Members::new();
        let keys: Vec<PublicKey> = (0..=MAX_MEMBERS)
            .map(|_| Keys::generate().public_key())
            .collect();
        for (index, key) in keys.iter().enumerate() {
            members.merge(*key, entry("x", true, index as u64));
        }
        // The last arrived is left out, the same for every rabbit.
        assert_eq!(members.present_count(), MAX_MEMBERS);
        assert!(!members.is_present(&keys[MAX_MEMBERS]));
        // One leaves: the ninth is in.
        members.merge(keys[0], entry("x", false, 100));
        assert!(members.is_present(&keys[MAX_MEMBERS]));
    }

    #[test]
    fn members_kept_and_sent_are_bounded() {
        let mut members = Members::new();
        for at in 0..(10 * MAX_KNOWN as u64) {
            members.merge(Keys::generate().public_key(), entry("parti", false, at));
        }
        assert_eq!(members.entries().count(), MAX_KNOWN);
        let present = Keys::generate().public_key();
        members.merge(present, entry("Bao", true, 1));
        let wire = members.to_wire();
        assert_eq!(wire.len(), MAX_WIRE);
        // The present first, then the latest departures.
        assert_eq!(wire[0].key, present.to_hex());
        assert!(wire[1].at > wire[2].at);
        assert!(Members::from_wire(&wire).is_some());
    }

    #[test]
    fn members_from_the_wire_are_checked() {
        let key = Keys::generate().public_key().to_hex();
        let member = |key: &str, name: &str, present: bool| WireMember {
            key: key.to_owned(),
            name: name.to_owned(),
            present,
            at: 1,
        };
        assert!(Members::from_wire(&[member(&key, "Bao", true)]).is_some());
        assert!(Members::from_wire(&[member("zz", "Bao", true)]).is_none());
        // A name refused (a rabbit of 1.15 took more): that member without
        // a name, the others as they are.
        let other = Keys::generate().public_key();
        let long = "x".repeat(nabpresence::settings::MAX_NAME + 1);
        for refused in ["B\nao", "Léa\u{2028}B", long.as_str()] {
            let read = Members::from_wire(&[
                member(&key, refused, true),
                member(&other.to_hex(), "Carol", true),
            ]);
            let names: Option<Vec<(String, String)>> = read.map(|members| {
                members
                    .into_iter()
                    .map(|(key, entry)| (key.to_hex(), entry.name))
                    .collect()
            });
            assert_eq!(
                names,
                Some(vec![
                    (key.clone(), String::new()),
                    (other.to_hex(), "Carol".to_owned())
                ]),
                "{refused:?}"
            );
        }
        assert!(
            Members::from_wire(&[member(&key, "Bao", true), member(&key, "Bao", false)]).is_none()
        );
        // Nine present: read (the family leaves one out); too many: not.
        let nine: Vec<WireMember> = (0..=MAX_MEMBERS)
            .map(|_| member(&Keys::generate().public_key().to_hex(), "x", true))
            .collect();
        assert!(Members::from_wire(&nine).is_some());
        let many: Vec<WireMember> = (0..=MAX_WIRE)
            .map(|_| member(&Keys::generate().public_key().to_hex(), "x", false))
            .collect();
        assert!(Members::from_wire(&many).is_none());
    }

    #[test]
    fn names() {
        assert!(valid_name("Lapin de Léa"));
        assert!(valid_name(""));
        assert!(!valid_name("a\u{7}b"));
        assert!(!valid_name("Bao\u{202E}"));
        assert!(!valid_name(
            &"é".repeat(nabpresence::settings::MAX_NAME + 1)
        ));
    }
}
