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
/// Replaceable (1.17): the family record of a member ([`Record`]), signed
/// again every week and at each change; a rabbit of 1.16 never asks for it.
pub const KIND_RECORD: u16 = 10935;

/// Version of the clear contents.
pub const VERSION: u8 = 1;
/// The most rabbits in a family.
pub use nabpresence::warren::MAX_MEMBERS;
use nabpresence::warren::{MAX_CHILDREN, MAX_KITS, MAX_RECORD};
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
/// The most readers of a record (1.17): the family, the parents beyond the
/// burrow, the burrow left lately.
pub const MAX_RECORD_READERS: usize = MAX_WIRE;
const MAX_RECORD_ENVELOPE: usize = MAX_RECORD_READERS * (MAX_CIPHERTEXT + 80);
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
/// A rabbit plays one greeting of the Rabbit Day (1.20) this often at most
/// (s), whoever of the family sends it: eight rabbits greeting at once make
/// each one dance once.
pub const RABBIT_DAY_EVERY_SECS: u64 = 20 * 3600;
/// Departures kept in the members (so that a late message of the one who
/// left does not bring them back), then forgotten.
pub const TOMBSTONE_SECS: u64 = 30 * 24 * 3600;

/// Is `now` less than `every` after `last` (s)? A clock gone back does not
/// hold the next one: `now` before `last` is not.
pub fn too_soon(last: Option<u64>, every: u64, now: u64) -> bool {
    last.is_some_and(|last| (last..last.saturating_add(every)).contains(&now))
}

/// A Nostr kind of ours.
pub fn kind(number: u16) -> Kind {
    Kind::from(number)
}

/// Is `event` worth the warren's time: one of its kinds, not larger than
/// the warren reads it (checked as it arrives, before it waits in line).
pub fn worth_reading(event: &Event) -> bool {
    let largest = match event.kind.as_u16() {
        KIND_SIGNAL | KIND_STATE => MAX_ENVELOPE,
        KIND_RECORD => MAX_RECORD_ENVELOPE,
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

/// A key written in hexadecimal (a record, a request of the row); None if
/// it is not one.
pub fn key_of(hex: &str) -> Option<PublicKey> {
    PublicKey::from_hex(hex).ok()
}

/// For serde: a flag sent only when it is up.
fn is_false(flag: &bool) -> bool {
    !flag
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
/// drops an offer the same way, a rabbit before 1.20 the greeting of the
/// Rabbit Day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Signal {
    /// The head was pressed (to every other member).
    Wink,
    /// « Je pense à toi » (1.15): a little animation and a sound.
    Thinking,
    /// A choreography of the sender, to play (1.15).
    Dance { choreography: nabchor::Choreography },
    /// The meeting of the evening, to a crush only (1.17): its ear
    /// quivers.
    Meadow,
    /// A crush let pass (1.17), to that crush only: the tie passes.
    Adieu,
    /// The greeting of the International Rabbit Day (1.20), to every
    /// other member, once on that day: no text.
    #[serde(rename = "rabbit_day")]
    RabbitDay,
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
/// [`KIND_PAIRING`], signed and encrypted with the key of the code). The
/// fields added in 1.17 are optional (a rabbit of 1.16 sends none, and
/// ignores them), the messages added in 1.17 unknown to a rabbit of 1.16
/// (dropped): never `deny_unknown_fields` here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Pairing {
    /// A free rabbit that accepts gives its key and name; since 1.17, its
    /// status ([`Status::Free`] or [`Status::Grown`]; none: a rabbit of
    /// 1.16, free) and whether it has [`nabpresence::warren::MAX_CRUSHES`]
    /// crushes (sent only then: never their number).
    Join {
        key: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<Status>,
        #[serde(default, skip_serializing_if = "is_false")]
        crushes_full: bool,
    },
    /// The rabbit that proposed answers with the family, for `to` only;
    /// since 1.17, the tie made ([`Tie::Spouse`], [`Tie::Kit`]), the family
    /// name and, for a birth, the keys of the parents and the names of the
    /// grandparents (no tie: the proposer is a rabbit of 1.16, a simple
    /// family).
    Welcome {
        to: String,
        from: String,
        members: Vec<WireMember>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tie: Option<Tie>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        family: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parents: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        grandparents: Vec<String>,
    },
    /// … or says its family is full.
    Full { to: String },
    /// A rabbit that is not free accepts (1.17): its key, name, status, and
    /// whether its crushes are full (as in `join`). A rabbit of 1.16 ignores
    /// it (the code expires), so that it never takes it into its family.
    Knock {
        key: String,
        name: String,
        status: Status,
        #[serde(default, skip_serializing_if = "is_false")]
        crushes_full: bool,
    },
    /// The proposer answers a crush (1.17), for `to` only: its name and its
    /// family name (empty: none).
    Crush {
        to: String,
        from: String,
        name: String,
        #[serde(default)]
        family: String,
    },
    /// The proposer refuses (1.17), for `to` only, and why.
    No { to: String, why: Why },
}

/// The situation of a rabbit that accepts a code (1.17), fields `status` of
/// [`Pairing::Join`] and [`Pairing::Knock`]. A word unknown (a later
/// version) reads [`Status::Unknown`]: refused as a busy rabbit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum Status {
    /// `free`: free, without parents (`join`).
    Free,
    /// `grown`: free, a former kit that left the burrow of its parents
    /// (`join`): it has parents, so no birth elsewhere.
    Grown,
    /// `nest`: a kit in the burrow of its parents (`knock`).
    Nest,
    /// `founder`: it founded its burrow: in a couple of the warren, or a
    /// single parent (`knock`).
    Founder,
    /// `mastodon`: married on Mastodon, or being married there (`knock`).
    Mastodon,
    /// `simple`: a member of a simple family (« une famille d'avant »:
    /// before 1.17, or with a rabbit of 1.16; `knock`).
    Simple,
    Unknown,
}

/// The tie a welcome makes (1.17, field `tie` of [`Pairing::Welcome`]): the
/// rabbit that accepted becomes the spouse of the proposer, or its kit (a
/// birth). A word unknown reads [`Tie::Unknown`]: a simple family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum Tie {
    Spouse,
    Kit,
    Unknown,
}

/// Why a proposer refuses (1.17, field `why` of [`Pairing::No`]): the
/// same words as the column `pairing_state`. A word unknown reads
/// [`Why::Unknown`]: a refusal without a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum Why {
    /// It has parents already: no birth elsewhere.
    Adoption,
    /// Married already (in the warren or on Mastodon).
    Married,
    /// In a simple family.
    Busy,
    /// Of the same family.
    Kin,
    /// One of the two has [`nabpresence::warren::MAX_CRUSHES`] crushes.
    Crushes,
    /// A rabbit of 1.16 asked a crush.
    Old,
    Unknown,
}

/// The words of a wire enum: `ALL` (every known word), `as_str`, and the
/// conversions serde uses (an unknown word becomes `Unknown`).
macro_rules! wire_words {
    ($name:ident { $($variant:ident => $word:literal),+ $(,)? }) => {
        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            /// Its word on the wire (`"unknown"` for `Unknown`, never sent).
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $word,)+
                    $name::Unknown => "unknown",
                }
            }
        }

        impl From<String> for $name {
            fn from(word: String) -> $name {
                $name::ALL
                    .iter()
                    .copied()
                    .find(|known| known.as_str() == word)
                    .unwrap_or($name::Unknown)
            }
        }

        impl From<$name> for &'static str {
            fn from(word: $name) -> &'static str {
                word.as_str()
            }
        }
    };
}

wire_words!(Status {
    Free => "free",
    Grown => "grown",
    Nest => "nest",
    Founder => "founder",
    Mastodon => "mastodon",
    Simple => "simple",
});
wire_words!(Tie {
    Spouse => "spouse",
    Kit => "kit",
});
wire_words!(Why {
    Adoption => "adoption",
    Married => "married",
    Busy => "busy",
    Kin => "kin",
    Crushes => "crushes",
    Old => "old",
});

/// The family record of a member (kind [`KIND_RECORD`], 1.17), clear
/// content `{"v":1,"family":{…},"lineage":{…}}` ([`to_json`],
/// [`from_json`]), [`MAX_RECORD`] bytes at most. `family` is sealed for
/// the members of the family only; the parents beyond the burrow get the
/// same event, their part holding only `lineage` (names, no key). Version 1
/// forever: fields are only added, optional; unknown ones are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<RecordFamily>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<Lineage>,
    /// What the author keeps for itself (its own row of
    /// `nabwarrend_record`): never sealed, dropped from a record received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Own>,
}

/// The part of its own record a rabbit keeps for itself (keys).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Own {
    /// Every kit it welcomed, or its spouse did ([`MAX_CHILDREN`] at most,
    /// the latest): those in the burrow are attested (`kits`), those that
    /// left are followed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OwnChild>,
    /// The family it left last (keys), told of its departure (`left_at`)
    /// for [`TOMBSTONE_SECS`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_behind: Vec<String>,
    /// The members it stopped waiting for (« Ne plus l'attendre »): back if
    /// they write again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forgotten: Vec<String>,
}

/// A kit of a rabbit, as it keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnChild {
    pub key: String,
    pub name: String,
    /// Its birth (ms).
    pub at: u64,
}

/// At most two parents.
pub const MAX_PARENTS: usize = 2;
/// At most four grandparents.
pub const MAX_GRANDPARENTS: usize = 4;

impl Record {
    /// A record received, checked: its own part dropped, at most
    /// [`MAX_KITS`] kits, [`MAX_PARENTS`] parents, [`MAX_CHILDREN`]
    /// children, keys that are keys; a name refused becomes no name
    /// ([`kept_name`]), a family name refused no family name.
    pub fn received(mut self) -> Option<Record> {
        self.own = None;
        if let Some(family) = &mut self.family {
            let keys_ok = |keys: &[String]| keys.iter().all(|key| PublicKey::from_hex(key).is_ok());
            if family.kits.len() > MAX_KITS
                || family.parents.len() > MAX_PARENTS
                || !keys_ok(&family.kits)
                || !keys_ok(&family.parents)
                || family
                    .spouse
                    .as_ref()
                    .is_some_and(|spouse| PublicKey::from_hex(spouse).is_err())
            {
                return None;
            }
            if family
                .name
                .as_ref()
                .is_some_and(|name| !nabpresence::settings::valid_name(&name.text))
            {
                family.name = None;
            }
        }
        if let Some(lineage) = &mut self.lineage {
            if lineage.children.len() > MAX_CHILDREN {
                return None;
            }
            lineage.spouse = kept_name(&lineage.spouse);
            lineage.family = kept_name(&lineage.family);
            for child in &mut lineage.children {
                child.name = kept_name(&child.name);
            }
            if let Some(born) = &mut lineage.born {
                if born.parents.len() > MAX_PARENTS || born.grandparents.len() > MAX_GRANDPARENTS {
                    return None;
                }
                born.family = kept_name(&born.family);
                for name in born.parents.iter_mut().chain(&mut born.grandparents) {
                    *name = kept_name(name);
                }
            }
        }
        Some(self)
    }

    /// Its clear content for the family (its own part left out), if not
    /// longer than [`MAX_RECORD`].
    pub fn for_family(&self) -> Option<String> {
        let sealed = Record {
            own: None,
            ..self.clone()
        };
        to_json(&sealed)
            .ok()
            .filter(|clear| clear.len() <= MAX_RECORD)
    }

    /// … for a rabbit beyond the family: its lineage only (names).
    pub fn for_lineage(&self) -> Option<String> {
        let sealed = Record {
            lineage: self.lineage.clone(),
            ..Record::default()
        };
        to_json(&sealed)
            .ok()
            .filter(|clear| clear.len() <= MAX_RECORD)
    }
}

/// The part of a record for the family: keys (hexadecimal).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordFamily {
    /// The spouse this rabbit names (a couple needs both records to agree,
    /// or a spouse of 1.16 without a record).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spouse: Option<String>,
    /// The wedding (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wed_at: Option<u64>,
    /// The family name, last writer wins between the spouses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<FamilyName>,
    /// The kits this rabbit welcomed ([`MAX_KITS`] at most): the
    /// attestation of their births.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kits: Vec<String>,
    /// Its parents (two at most), copied at its birth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
}

/// A family name and when it was written (ms, Lamport): the later wins, at
/// the same time the greater text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyName {
    pub text: String,
    pub at: u64,
}

/// The part of a record for the lineage: names only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lineage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub born: Option<Birth>,
    /// When the author left the burrow of its parents (ms): a member of its
    /// family applies the departure, as from its state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_at: Option<u64>,
    /// The name of its spouse (empty: none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spouse: String,
    /// Its family name (empty: none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub family: String,
    /// Its children ([`MAX_CHILDREN`] at most, the latest).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Child>,
}

/// The birth of the author: names of its parents, of its family, of its
/// grandparents (frozen).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Birth {
    #[serde(default)]
    pub parents: Vec<String>,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub grandparents: Vec<String>,
}

/// A child of the author: its name, its birth (ms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    pub name: String,
    pub at: u64,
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
    seal_for(keys, recipients, |_| clear)
}

/// The envelope with a content of its own for each recipient (1.17: the
/// record, whole for the family, its lineage only for the others).
pub fn seal_for<'a>(
    keys: &Keys,
    recipients: &[PublicKey],
    clear: impl Fn(&PublicKey) -> &'a str,
) -> Result<(String, Vec<Tag>), nostr::error::Error> {
    let mut envelope = BTreeMap::new();
    for recipient in recipients {
        let secret = nip44::encrypt(
            keys.secret_key(),
            recipient,
            clear(recipient),
            nip44::Version::V2,
        )?;
        envelope.insert(recipient.to_hex(), secret);
    }
    let tags = recipients.iter().map(|key| Tag::public_key(*key)).collect();
    // A map of strings always serializes.
    Ok((serde_json::to_string(&envelope).unwrap_or_default(), tags))
}

/// The part of the envelope of `event` for `keys`, decrypted (None: not
/// for us, too large, or not decrypted).
pub fn open(keys: &Keys, event: &Event) -> Option<String> {
    let largest = if event.kind.as_u16() == KIND_RECORD {
        MAX_RECORD_ENVELOPE
    } else {
        MAX_ENVELOPE
    };
    if event.content.len() > largest {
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

    /// The greeting of the Rabbit Day on the wire (no text), and as a
    /// rabbit of 1.17 to 1.19 reads it: unknown, dropped (`from_json`
    /// fails: counted unreadable, nothing done, nothing answered).
    #[test]
    fn rabbit_day_on_the_wire_and_for_1_19() {
        #[derive(Debug, Deserialize)]
        #[serde(tag = "type", rename_all = "lowercase")]
        #[allow(dead_code, reason = "read by serde only")]
        enum Signal119 {
            Wink,
            Thinking,
            Dance {
                choreography: nabchor::Choreography,
            },
            Meadow,
            Adieu,
            #[serde(untagged)]
            Offer(Offer),
        }
        let wire = Signal::RabbitDay.clear().unwrap_or_default();
        assert_eq!(wire, r#"{"v":1,"type":"rabbit_day"}"#);
        assert_eq!(from_json::<Signal>(&wire), Some(Signal::RabbitDay));
        assert!(from_json::<Signal119>(&wire).is_none());
        assert!(from_json::<Signal119>(r#"{"v":1,"type":"meadow"}"#).is_some());
        // Not the name serde would make of it.
        assert_eq!(from_json::<Signal>(r#"{"v":1,"type":"rabbitday"}"#), None);
    }

    /// One each `every` seconds: from `last` on, a clock gone back does
    /// not hold the next one.
    #[test]
    fn too_soon_after_the_last() {
        assert!(!too_soon(None, 60, 1000));
        assert!(too_soon(Some(1000), 60, 1000));
        assert!(too_soon(Some(1000), 60, 1059));
        assert!(!too_soon(Some(1000), 60, 1060));
        assert!(!too_soon(Some(1000), 60, 999));
        assert!(too_soon(Some(u64::MAX - 1), 60, u64::MAX - 1));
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

    /// The words of the pairing of 1.17: each read back; an unknown one
    /// is `Unknown`, not an error (a later version), and a `join` of 1.16
    /// is read with no status.
    #[test]
    fn words_of_the_pairing() -> anyhow::Result<()> {
        for status in Status::ALL {
            assert_eq!(Status::from(status.as_str().to_owned()), *status);
        }
        for tie in Tie::ALL {
            assert_eq!(Tie::from(tie.as_str().to_owned()), *tie);
        }
        for why in Why::ALL {
            assert_eq!(Why::from(why.as_str().to_owned()), *why);
        }
        let no: Pairing = from_json(r#"{"v":1,"type":"no","to":"ab","why":"divorce"}"#)
            .ok_or_else(|| anyhow::anyhow!("no"))?;
        assert_eq!(
            no,
            Pairing::No {
                to: "ab".to_owned(),
                why: Why::Unknown
            }
        );
        let join: Pairing = from_json(r#"{"v":1,"type":"join","key":"ab","name":"Pompon"}"#)
            .ok_or_else(|| anyhow::anyhow!("join"))?;
        assert!(matches!(
            join,
            Pairing::Join {
                status: None,
                crushes_full: false,
                ..
            }
        ));
        let knock = Pairing::Knock {
            key: "ab".to_owned(),
            name: "Pompon".to_owned(),
            status: Status::Nest,
            crushes_full: false,
        };
        let clear = to_json(&knock)?;
        assert!(clear.contains(r#""status":"nest""#), "{clear}");
        // Never the number of crushes, nor the flag while it is down.
        assert!(!clear.contains("crushes"), "{clear}");
        assert_eq!(from_json::<Pairing>(&clear), Some(knock));
        let full = Pairing::Knock {
            key: "ab".to_owned(),
            name: "Pompon".to_owned(),
            status: Status::Mastodon,
            crushes_full: true,
        };
        let clear = to_json(&full)?;
        assert!(
            clear.contains(r#""status":"mastodon""#) && clear.contains(r#""crushes_full":true"#),
            "{clear}"
        );
        assert_eq!(from_json::<Pairing>(&clear), Some(full));
        // The words of 1.17, each once.
        let words: Vec<&str> = Status::ALL.iter().map(|status| status.as_str()).collect();
        assert_eq!(
            words,
            ["free", "grown", "nest", "founder", "mastodon", "simple"]
        );
        Ok(())
    }
}
