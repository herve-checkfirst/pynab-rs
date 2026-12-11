//! The messages of the warren on Nostr (`docs/protocole-garenne.md`): their
//! kinds, their clear contents (JSON, version 1), the envelope that encrypts
//! one content for every member at once (NIP-44 v2, one ciphertext per
//! recipient), the members as a last-writer-wins set, and the gate every
//! received event goes through (signature, age, replay, rate).
//!
//! Nothing here touches the network, the database or nabd: pure functions
//! and small states, the time given.

use std::collections::{BTreeMap, HashMap};

use nostr::nips::nip44;
use nostr::prelude::*;
use serde::{Deserialize, Serialize};

/// Ephemeral (relays forward it, never store it): the wink, the only
/// message that is not a state.
pub const KIND_SIGNAL: u16 = 20934;
/// Replaceable (relays keep the last one of each author): the state of a
/// member, its ears and the members it knows, published at each change
/// (its ears sound if they moved lately) and read back online.
pub const KIND_STATE: u16 = 10934;
/// Ephemeral, signed by the key of the code: the pairing.
pub const KIND_PAIRING: u16 = 20935;
/// A message of a person (NIP-17 in a NIP-59 gift wrap), its seal and its
/// rumor.
pub const KIND_GIFT_WRAP: u16 = 1059;
pub const KIND_SEAL: u16 = 13;
pub const KIND_PRIVATE_MESSAGE: u16 = 14;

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
/// The largest gift wrap opened (its content, base64).
pub const MAX_WRAP: usize = 24 * 1024;
/// An ephemeral event is taken if made at most this long ago…
pub const WINDOW_PAST_SECS: u64 = 120;
/// … or this far in the future (clocks a little apart).
pub const WINDOW_FUTURE_SECS: u64 = 30;
/// The most events taken from one author in a minute.
pub const MAX_PER_MINUTE: u32 = 30;
/// The most authors counted in a minute (each gift wrap has its own
/// throwaway key): beyond, a new author waits for the next minute.
const MAX_AUTHORS: usize = 256;
/// The most costly checks (a signature, a NIP-44 decryption) at once…
pub const COSTLY_BURST: u32 = 120;
/// … and in a second beyond them (a few milliseconds each on a Pi Zero).
pub const COSTLY_PER_SECOND: u32 = 20;
/// Ids of the events seen, kept this long (beyond the window: replays are
/// refused by their age).
const SEEN_SECS: u64 = 600;
/// The most ids kept: beyond, the oldest go first.
const MAX_SEEN: usize = 2048;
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
        KIND_GIFT_WRAP => MAX_WRAP,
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

    /// The members of a message, checked: valid keys and names, at most
    /// [`MAX_WIRE`] entries, no key twice.
    pub fn from_wire(wire: &[WireMember]) -> Option<Vec<(PublicKey, Entry)>> {
        if wire.len() > MAX_WIRE {
            return None;
        }
        let mut members: Vec<(PublicKey, Entry)> = Vec::with_capacity(wire.len());
        for member in wire {
            let key = PublicKey::from_hex(&member.key).ok()?;
            if !valid_name(&member.name) || members.iter().any(|(known, _)| *known == key) {
                return None;
            }
            members.push((
                key,
                Entry {
                    name: member.name.clone(),
                    present: member.present,
                    at: member.at,
                },
            ));
        }
        Some(members)
    }
}

/// A live message between the members (kind [`KIND_SIGNAL`]): only the
/// wink; the ears and the members travel in the state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Signal {
    /// The head was pressed.
    Wink,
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

/// Why an event was not taken (counted, never logged with its content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Its id or signature is wrong.
    Forged,
    /// Already seen (another relay, or a replay).
    Seen,
    /// Made too long ago, or in the future.
    Stale,
    /// Its author sent too many this minute.
    Flood,
    /// Its author is not of the family (nor an allowed person).
    Stranger,
    /// Not readable: not for us, another version, invalid values.
    Unreadable,
}

/// The gate of the received events: replay, age, rate, then signature.
/// Its caller checks the author first (a member, the key of the code):
/// a stranger costs no signature check.
#[derive(Debug)]
pub struct Gate {
    /// Id of each event taken, and when it was taken (s).
    seen: HashMap<EventId, u64>,
    /// The minute counted in `rates` (s / 60).
    minute: u64,
    /// The events taken from each author this minute.
    rates: HashMap<PublicKey, u32>,
    /// The costly checks left (signatures, decryptions)…
    budget: u32,
    /// … counted at this second.
    budget_at: u64,
}

impl Default for Gate {
    fn default() -> Gate {
        Gate {
            seen: HashMap::new(),
            minute: 0,
            rates: HashMap::new(),
            budget: COSTLY_BURST,
            budget_at: 0,
        }
    }
}

impl Gate {
    /// Checks `event` received at `now` (s); `ephemeral`: its age counts
    /// (a state, whatever its age, must not come from the future either).
    /// An event let through is remembered: the same id never again.
    pub fn admit(&mut self, event: &Event, now: u64, ephemeral: bool) -> Result<(), Refusal> {
        self.roll(now);
        if self.seen.contains_key(&event.id) {
            return Err(Refusal::Seen);
        }
        let made = event.created_at.as_secs();
        if made > now.saturating_add(WINDOW_FUTURE_SECS)
            || (ephemeral && made.saturating_add(WINDOW_PAST_SECS) < now)
        {
            return Err(Refusal::Stale);
        }
        let count = self.rates.get(&event.pubkey).copied().unwrap_or(0);
        if count >= MAX_PER_MINUTE || (count == 0 && self.rates.len() >= MAX_AUTHORS) {
            return Err(Refusal::Flood);
        }
        // Last: the costly check, once the cheap ones passed.
        self.spend(now)?;
        event.verify().map_err(|_| Refusal::Forged)?;
        self.rates.insert(event.pubkey, count + 1);
        self.remember(event.id, now);
        Ok(())
    }

    /// One costly check (a signature, a decryption) at `now`: refused
    /// beyond [`COSTLY_BURST`] at once and [`COSTLY_PER_SECOND`] after.
    pub fn spend(&mut self, now: u64) -> Result<(), Refusal> {
        let elapsed = now.saturating_sub(self.budget_at);
        if elapsed > 0 {
            let refill = u32::try_from(elapsed)
                .unwrap_or(u32::MAX)
                .saturating_mul(COSTLY_PER_SECOND);
            self.budget = self.budget.saturating_add(refill).min(COSTLY_BURST);
            self.budget_at = now;
        }
        self.budget = self.budget.checked_sub(1).ok_or(Refusal::Flood)?;
        Ok(())
    }

    /// A new minute: the counts start again, the old ids go.
    fn roll(&mut self, now: u64) {
        let minute = now / 60;
        if minute != self.minute {
            self.minute = minute;
            self.rates.clear();
            self.seen
                .retain(|_, taken| taken.saturating_add(SEEN_SECS) > now);
        }
    }

    fn remember(&mut self, id: EventId, now: u64) {
        if self.seen.len() >= MAX_SEEN {
            // All recent (a flood of valid events): the oldest half goes.
            let mut times: Vec<u64> = self.seen.values().copied().collect();
            times.sort_unstable();
            let median = times[times.len() / 2];
            self.seen.retain(|_, taken| *taken > median);
            if self.seen.len() >= MAX_SEEN {
                // All taken in the same second.
                self.seen.clear();
            }
        }
        self.seen.insert(id, now);
    }

    #[cfg(test)]
    pub fn budget(&self) -> u32 {
        self.budget
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(keys: &Keys, kind_number: u16, content: &str, created: u64) -> Event {
        EventBuilder::new(kind(kind_number), content)
            .custom_created_at(Timestamp::from_secs(created))
            .finalize(keys)
            .unwrap_or_else(|error| unreachable!("{error}"))
    }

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
            message.len() < super::super::relay::MAX_MESSAGE,
            "{}",
            message.len()
        );
        Ok(())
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

    #[test]
    fn gate_refuses_forged_stale_replayed_and_floods() -> anyhow::Result<()> {
        let alice = Keys::generate();
        let now = 1_800_000_000;
        let mut gate = Gate::default();
        let fresh = event(&alice, KIND_SIGNAL, "a", now - 5);
        assert_eq!(gate.admit(&fresh, now, true), Ok(()));
        // The same from a second relay, or replayed later.
        assert_eq!(gate.admit(&fresh, now, true), Err(Refusal::Seen));
        assert_eq!(gate.admit(&fresh, now + 60, true), Err(Refusal::Seen));
        let old = event(&alice, KIND_SIGNAL, "b", now - WINDOW_PAST_SECS - 1);
        assert_eq!(gate.admit(&old, now, true), Err(Refusal::Stale));
        let future = event(&alice, KIND_SIGNAL, "c", now + WINDOW_FUTURE_SECS + 1);
        assert_eq!(gate.admit(&future, now, true), Err(Refusal::Stale));
        // A state is taken whatever its age.
        let state = event(&alice, KIND_STATE, "d", now - 86_400);
        assert_eq!(gate.admit(&state, now, false), Ok(()));
        // Content changed after the signature: refused.
        let mut forged = event(&alice, KIND_SIGNAL, "e", now);
        forged.content = "changé".to_owned();
        assert_eq!(gate.admit(&forged, now, true), Err(Refusal::Forged));
        // Signature of another event.
        let mut swapped = event(&alice, KIND_SIGNAL, "f", now);
        swapped.sig = fresh.sig;
        assert_eq!(gate.admit(&swapped, now, true), Err(Refusal::Forged));
        // Flood: at most MAX_PER_MINUTE a minute for one author.
        let bob = Keys::generate();
        let start = now - now % 60;
        for index in 0..MAX_PER_MINUTE {
            let sent = event(&bob, KIND_SIGNAL, &index.to_string(), start);
            assert_eq!(gate.admit(&sent, start, true), Ok(()));
        }
        let more = event(&bob, KIND_SIGNAL, "encore", start);
        assert_eq!(gate.admit(&more, start, true), Err(Refusal::Flood));
        // The next minute: taken again.
        assert_eq!(gate.admit(&more, start + 60, true), Ok(()));
        Ok(())
    }

    #[test]
    fn gate_budget_of_costly_checks() {
        let mut gate = Gate::default();
        let now = 1_800_000_000;
        for _ in 0..COSTLY_BURST {
            assert_eq!(gate.spend(now), Ok(()));
        }
        assert_eq!(gate.spend(now), Err(Refusal::Flood));
        assert_eq!(gate.spend(now + 1), Ok(()));
        assert_eq!(gate.budget(), COSTLY_PER_SECOND - 1);
        // A clock that goes back gives nothing.
        assert_eq!(gate.spend(now - 100), Ok(()));
        assert_eq!(gate.budget(), COSTLY_PER_SECOND - 2);
    }

    /// Ten thousand authors, half of their signatures forged, over a few
    /// minutes: the memory of the gate stays bounded.
    #[test]
    fn rates_memory_is_bounded() -> anyhow::Result<()> {
        let mut gate = Gate::default();
        let start = 1_800_000_000;
        let mut taken = 0;
        for index in 0..10_000u64 {
            let now = start + index / 30;
            let keys = Keys::generate();
            let mut sent = event(&keys, KIND_SIGNAL, "x", now);
            if index % 2 == 1 {
                sent.content = "changé".to_owned();
            }
            if gate.admit(&sent, now, true).is_ok() {
                taken += 1;
            }
            assert!(gate.rates.len() <= MAX_AUTHORS);
            assert!(gate.seen.len() <= MAX_SEEN);
        }
        // The budget let some through, never the forged ones.
        assert!(taken > 0 && taken <= 5_000, "{taken}");
        Ok(())
    }

    #[test]
    fn gate_memory_is_bounded() -> anyhow::Result<()> {
        let mut gate = Gate::default();
        let authors: Vec<Keys> = (0..200).map(|_| Keys::generate()).collect();
        let start = 1_800_000_000;
        for index in 0..(MAX_SEEN + 10) {
            // Valid events at the pace the rates and the budget allow.
            let now = start + index as u64 / COSTLY_PER_SECOND as u64;
            let keys = &authors[index % authors.len()];
            let sent = event(keys, KIND_SIGNAL, &index.to_string(), now);
            gate.admit(&sent, now, true)
                .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        }
        assert!(gate.seen.len() <= MAX_SEEN);
        Ok(())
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
        assert!(Members::from_wire(&[member(&key, "B\nao", true)]).is_none());
        assert!(
            Members::from_wire(&[member(
                &key,
                &"x".repeat(nabpresence::settings::MAX_NAME + 1),
                true
            )])
            .is_none()
        );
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
