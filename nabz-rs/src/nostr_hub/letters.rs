//! The private messages between people and the rabbit, from and to a Nostr
//! application: NIP-17 (a rumor, sealed and signed by its author, in a gift
//! wrap signed by a throwaway key; NIP-59), or NIP-04 (kind 4, signed by
//! its author, its text encrypted; Damus 1.17 still sends them: the relays
//! see who writes to whom and when). Only the people a service allows
//! count; the text is never logged nor stored.
//!
//! [`Inbox`] is the state of one service: the people it allows, the
//! messages already taken, the rate of each person; each check in order,
//! the cheap ones first (the author of a NIP-04 message, the date, the
//! messages already opened), the author of the seal before its signature.
//! [`write`] makes the rabbit's answer, in the format of the person.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, PoisonError, RwLock};

use nostr::nips::{nip04, nip44};
use nostr::prelude::*;
use serde::Deserialize;

use super::gate::{Author, Gate, Refusal, WINDOW_FUTURE_SECS};

/// A message of a person (NIP-17 in a NIP-59 gift wrap), its seal and its
/// rumor.
pub const KIND_GIFT_WRAP: u16 = 1059;
pub const KIND_SEAL: u16 = 13;
pub const KIND_PRIVATE_MESSAGE: u16 = 14;
/// A message of a person in the older way (NIP-04): signed by the person.
pub const KIND_ENCRYPTED_DM: u16 = 4;
/// The largest message opened (the content of a gift wrap or of a NIP-04
/// message).
pub const MAX_WRAP: usize = 24 * 1024;
/// A person's message is taken if written at most this long ago…
const LETTER_SECS: u64 = 600;
/// … and not before the start of the service, nor before its author was
/// allowed (minus this, the margin of the clocks): a restart does not say
/// again what was said, a message written before its author was allowed is
/// not taken (a relay sends it again with the new subscriptions).
const CLOCK_MARGIN_SECS: u64 = 60;
/// The most messages taken from one person in a minute.
pub const LETTERS_PER_MINUTE: u32 = 6;
/// Gift wraps are dated up to two days back (NIP-59).
pub const WRAP_BACK_SECS: u64 = 2 * 24 * 3600;
/// The most stored messages (gift wraps, NIP-04) asked of a relay.
const STORED_LIMIT: usize = 50;
/// The most gift wraps remembered as opened (a relay sends them again at
/// each connection): beyond, the oldest goes.
const MAX_OPENED: usize = 512;
/// The ids of the subscriptions of the messages.
pub const LETTERS: &str = "letters";
pub const LETTERS_NIP04: &str = "letters-nip04";

/// How a private message is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// NIP-17: a gift wrap (the recent applications).
    Nip17,
    /// NIP-04: the older way (Damus).
    Nip04,
}

impl Format {
    /// Its name in the database (`nabwarrend_human.dm_format`).
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Nip17 => "nip17",
            Format::Nip04 => "nip04",
        }
    }

    pub fn from_name(name: &str) -> Option<Format> {
        [Format::Nip17, Format::Nip04]
            .into_iter()
            .find(|format| format.as_str() == name)
    }
}

/// A private message: its author (the signer of the seal, or of a NIP-04
/// message), its id (the rumor's, or the NIP-04 message's) and date, how
/// it was written, its text (never in the logs: not shown by Debug).
#[derive(Clone, PartialEq, Eq)]
pub struct Letter {
    pub author: PublicKey,
    pub id: String,
    pub created_at: u64,
    pub format: Format,
    pub text: String,
}

impl std::fmt::Debug for Letter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Letter")
            .field("author", &self.author)
            .field("id", &self.id)
            .field("created_at", &self.created_at)
            .field("format", &self.format)
            .field("text", &"…")
            .finish()
    }
}

/// The people a service allows, shared with what reads the relays (a
/// stranger's NIP-04 message is dropped as it arrives, see
/// [`super::Admit`]).
#[derive(Debug, Clone, Default)]
pub struct People(Arc<RwLock<BTreeSet<PublicKey>>>);

impl People {
    pub fn contains(&self, key: &PublicKey) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
    }

    fn is_empty(&self) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    fn set(&self, people: BTreeSet<PublicKey>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = people;
    }
}

#[derive(Deserialize)]
struct Rumor {
    #[serde(default)]
    id: String,
    pubkey: String,
    created_at: u64,
    kind: u16,
    content: String,
}

/// Opens the gift wrap `wrap` for `keys` (one decryption): its seal, not
/// checked yet. The caller looks at the author of the seal before paying
/// for [`open_seal`].
fn open_wrap(keys: &Keys, wrap: &Event) -> Option<Event> {
    if wrap.kind != Kind::from(KIND_GIFT_WRAP) || wrap.content.len() > MAX_WRAP {
        return None;
    }
    let seal = nip44::decrypt(keys.secret_key(), &wrap.pubkey, &wrap.content).ok()?;
    let seal = Event::from_json(seal).ok()?;
    (seal.kind == Kind::from(KIND_SEAL) && seal.content.len() <= MAX_WRAP).then_some(seal)
}

/// Opens the seal of a gift wrap (its signature, one decryption): the
/// rumor must be written by the signer of the seal. None for anything else.
fn open_seal(keys: &Keys, seal: &Event) -> Option<Letter> {
    seal.verify().ok()?;
    let rumor = nip44::decrypt(keys.secret_key(), &seal.pubkey, &seal.content).ok()?;
    let rumor: Rumor = serde_json::from_str(&rumor).ok()?;
    let author = PublicKey::from_hex(&rumor.pubkey).ok()?;
    if author != seal.pubkey || rumor.kind != KIND_PRIVATE_MESSAGE {
        return None;
    }
    // Without an id (some applications), the seal's stands for it.
    let id = if rumor.id.is_empty() {
        seal.id.to_hex()
    } else {
        rumor.id
    };
    Some(Letter {
        author,
        id,
        created_at: rumor.created_at,
        format: Format::Nip17,
        text: rumor.content,
    })
}

/// The messages of the people a service allows.
#[derive(Debug)]
pub struct Inbox {
    people: People,
    /// For each person allowed, since when (s): the time of the first
    /// [`Inbox::set_people`] that named her.
    allowed_since: HashMap<PublicKey, u64>,
    /// The author of the message just refused as a stranger's (its seal,
    /// or a NIP-04 message), until taken or the next one (for the log).
    stranger: Option<PublicKey>,
    /// Start of the service (s).
    started: u64,
    /// The messages already taken: id, date (s).
    taken: HashMap<String, u64>,
    /// The gift wraps already opened (whatever they held): id, date of
    /// the wrap (s).
    opened: HashMap<EventId, u64>,
    /// For each person, the minute and the messages taken in it.
    rates: HashMap<PublicKey, (u64, u32)>,
}

impl Inbox {
    /// The inbox of a service started at `started` (s), nobody allowed yet.
    pub fn new(started: u64) -> Inbox {
        Inbox {
            people: People::default(),
            allowed_since: HashMap::new(),
            stranger: None,
            started,
            taken: HashMap::new(),
            opened: HashMap::new(),
            rates: HashMap::new(),
        }
    }

    /// The clock went back before the start: the start moves back too, and
    /// so do the dates the people were allowed.
    pub fn started_at(&mut self, started: u64) {
        self.started = self.started.min(started);
        for since in self.allowed_since.values_mut() {
            *since = (*since).min(started);
        }
    }

    /// The people allowed from `now` (s) on: those already allowed keep
    /// their date, the others are allowed since `now`.
    pub fn set_people(&mut self, people: BTreeSet<PublicKey>, now: u64) {
        self.rates.retain(|person, _| people.contains(person));
        self.allowed_since
            .retain(|person, _| people.contains(person));
        for person in &people {
            self.allowed_since.entry(*person).or_insert(now);
        }
        self.people.set(people);
    }

    /// The author of the latest message refused as a stranger's
    /// ([`Refusal::Stranger`]), once: what the log shows of her.
    pub fn take_stranger(&mut self) -> Option<PublicKey> {
        self.stranger.take()
    }

    /// The people allowed, as they change (for the [`super::Admit`] of the
    /// service).
    pub fn people(&self) -> People {
        self.people.clone()
    }

    /// Is anybody allowed (a message may be for us)?
    pub fn is_open(&self) -> bool {
        !self.people.is_empty()
    }

    /// What to ask the relays for `me`, if anybody is allowed: the gift
    /// wraps since the start (they are dated back), and the NIP-04
    /// messages since the start (to the rabbit: the relays are not told
    /// who is allowed; a stranger's are dropped as they arrive).
    pub fn subscriptions(&self, me: PublicKey) -> Vec<(&'static str, Filter)> {
        if !self.is_open() {
            return Vec::new();
        }
        let since = |back| Timestamp::from_secs(self.started.saturating_sub(back));
        vec![
            (
                LETTERS,
                Filter::new()
                    .kind(Kind::from(KIND_GIFT_WRAP))
                    .pubkey(me)
                    .since(since(WRAP_BACK_SECS))
                    .limit(STORED_LIMIT),
            ),
            (
                LETTERS_NIP04,
                Filter::new()
                    .kind(Kind::from(KIND_ENCRYPTED_DM))
                    .pubkey(me)
                    .since(since(CLOCK_MARGIN_SECS))
                    .limit(STORED_LIMIT),
            ),
        ]
    }

    /// The message `event` (a gift wrap or a NIP-04 message) for `keys`,
    /// received at `now` (s): the message of an allowed person, new,
    /// recent, within the rate of its author. Costly checks are paid to
    /// `gate`; a stranger's seal or message is never checked, an old one
    /// costs nothing.
    pub fn receive(
        &mut self,
        keys: &Keys,
        gate: &mut Gate,
        event: &Event,
        now: u64,
    ) -> Result<Letter, Refusal> {
        self.stranger = None;
        let letter = match event.kind.as_u16() {
            KIND_GIFT_WRAP => self.open_gift_wrap(keys, gate, event, now)?,
            KIND_ENCRYPTED_DM => self.open_nip04(keys, gate, event, now)?,
            _ => return Err(Refusal::Unreadable),
        };
        self.take(letter, now)
    }

    /// The earliest date of a message taken at `now`.
    fn earliest(&self, now: u64) -> u64 {
        self.started
            .saturating_sub(CLOCK_MARGIN_SECS)
            .max(now.saturating_sub(LETTER_SECS))
    }

    /// Is a message of `author` dated `created_at` too old, from before
    /// she was allowed, or from the future?
    fn stale(&self, author: &PublicKey, created_at: u64, now: u64) -> bool {
        // Every person allowed has her date (set_people); none: refused.
        let allowed = self
            .allowed_since
            .get(author)
            .map_or(u64::MAX, |since| since.saturating_sub(CLOCK_MARGIN_SECS));
        created_at < self.earliest(now).max(allowed)
            || created_at > now.saturating_add(WINDOW_FUTURE_SECS)
    }

    fn open_gift_wrap(
        &mut self,
        keys: &Keys,
        gate: &mut Gate,
        wrap: &Event,
        now: u64,
    ) -> Result<Letter, Refusal> {
        // Signed by a throwaway key: the person is known once opened.
        if !self.is_open() {
            return Err(Refusal::Stranger);
        }
        if self.opened.contains_key(&wrap.id) {
            return Err(Refusal::Seen);
        }
        // Its rumor is at most two days later than the wrap.
        let dated = wrap.created_at.as_secs();
        if dated.saturating_add(WRAP_BACK_SECS) < self.earliest(now) {
            return Err(Refusal::Stale);
        }
        // Anyone's: its signature and its decryption, paid at once.
        gate.admit_wrap(wrap, now, 2)?;
        let result = self.open_seal_of(keys, gate, wrap, now);
        if result != Err(Refusal::Flood) {
            self.remember_opened(wrap.id, dated, now);
        } else {
            // Not read: a copy from another relay may be.
            gate.forget(&wrap.id);
        }
        result
    }

    /// The seal of `wrap`: only a seal of an allowed person is checked
    /// and opened (its signature and its decryption, paid at once).
    fn open_seal_of(
        &mut self,
        keys: &Keys,
        gate: &mut Gate,
        wrap: &Event,
        now: u64,
    ) -> Result<Letter, Refusal> {
        let seal = open_wrap(keys, wrap).ok_or(Refusal::Unreadable)?;
        if !self.people.contains(&seal.pubkey) {
            // Named for the log only once its signature is checked (one
            // check, paid as anyone's): an unsigned seal could claim the
            // key of somebody else.
            if gate.spend(now, 1, Author::Anyone).is_ok() && seal.verify().is_ok() {
                self.stranger = Some(seal.pubkey);
            }
            return Err(Refusal::Stranger);
        }
        gate.spend(now, 2, Author::Expected)?;
        open_seal(keys, &seal).ok_or(Refusal::Unreadable)
    }

    fn remember_opened(&mut self, id: EventId, dated: u64, now: u64) {
        let earliest = self.earliest(now);
        self.opened
            .retain(|_, dated| dated.saturating_add(WRAP_BACK_SECS) >= earliest);
        if self.opened.len() >= MAX_OPENED
            && let Some(oldest) = self
                .opened
                .iter()
                .min_by_key(|(_, dated)| **dated)
                .map(|(id, _)| *id)
        {
            self.opened.remove(&oldest);
        }
        self.opened.insert(id, dated);
    }

    /// A NIP-04 message: its author must be allowed, it must be for
    /// `keys`, recent and new before anything is checked or decrypted.
    fn open_nip04(
        &mut self,
        keys: &Keys,
        gate: &mut Gate,
        event: &Event,
        now: u64,
    ) -> Result<Letter, Refusal> {
        if !self.people.contains(&event.pubkey) {
            // Never named: its signature is not checked (the service drops
            // a stranger's NIP-04 message as it arrives, see `admit`).
            return Err(Refusal::Stranger);
        }
        let me = keys.public_key();
        if event.content.len() > MAX_WRAP || !event.tags.public_keys().any(|key| key == me) {
            return Err(Refusal::Unreadable);
        }
        let created_at = event.created_at.as_secs();
        if self.stale(&event.pubkey, created_at, now) {
            return Err(Refusal::Stale);
        }
        let id = event.id.to_hex();
        if self.taken.contains_key(&id) {
            return Err(Refusal::Seen);
        }
        // Its signature and its decryption, paid at once.
        gate.admit(event, now, false, 2)?;
        let text = nip04::decrypt(keys.secret_key(), &event.pubkey, &event.content)
            .map_err(|_| Refusal::Unreadable)?;
        Ok(Letter {
            author: event.pubkey,
            id,
            created_at,
            format: Format::Nip04,
            text,
        })
    }

    /// The checks of every message, once opened: its date (not before its
    /// author was allowed), never twice,
    /// a few a minute from one person.
    fn take(&mut self, letter: Letter, now: u64) -> Result<Letter, Refusal> {
        if self.stale(&letter.author, letter.created_at, now) {
            return Err(Refusal::Stale);
        }
        self.taken
            .retain(|_, created| *created + LETTER_SECS + CLOCK_MARGIN_SECS > now);
        if self.taken.contains_key(&letter.id) {
            return Err(Refusal::Seen);
        }
        // A person (one of the list: at most its length here) writes a few
        // a minute; beyond, nothing is done nor said.
        let minute = now / 60;
        let rate = self.rates.entry(letter.author).or_insert((minute, 0));
        if rate.0 != minute {
            *rate = (minute, 0);
        }
        if rate.1 >= LETTERS_PER_MINUTE {
            return Err(Refusal::Flood);
        }
        rate.1 += 1;
        self.taken.insert(letter.id.clone(), letter.created_at);
        Ok(letter)
    }
}

/// The rumor `rumor` (its JSON) of `sender`, sealed for `recipient` and
/// wrapped by a throwaway key: the seal dated `sealed_at`, the wrap
/// `wrapped_at` (s).
fn gift_wrap(
    sender: &Keys,
    recipient: &PublicKey,
    rumor: String,
    sealed_at: u64,
    wrapped_at: u64,
) -> anyhow::Result<Event> {
    let sealed = nip44::encrypt(sender.secret_key(), recipient, rumor, nip44::Version::V2)?;
    let seal = EventBuilder::new(Kind::from(KIND_SEAL), sealed)
        .custom_created_at(Timestamp::from_secs(sealed_at))
        .finalize(sender)?;
    let throwaway = Keys::generate();
    let wrapped = nip44::encrypt(
        throwaway.secret_key(),
        recipient,
        seal.as_json(),
        nip44::Version::V2,
    )?;
    Ok(EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped)
        .tag(Tag::public_key(*recipient))
        .custom_created_at(Timestamp::from_secs(wrapped_at))
        .finalize(&throwaway)?)
}

/// A date drawn up to two days before `now` (NIP-59): the relays cannot
/// tell when a wrap was written. Drawn from the system (a generator that
/// can be guessed would give the true date back); the modulo bias, under
/// 2⁻⁴⁶, tells nothing.
fn moved_back(now: u64) -> anyhow::Result<u64> {
    let drawn = getrandom::u64().map_err(|error| anyhow::anyhow!("random date: {error}"))?;
    Ok(now.saturating_sub(drawn % (WRAP_BACK_SECS + 1)))
}

/// The private message `text` from `keys` to `recipient`, written at `now`
/// (s) in `format`: NIP-17, the rumor dated `now`, its seal and its wrap
/// dated back at random (up to two days); or NIP-04, dated `now`.
pub fn write(
    keys: &Keys,
    recipient: &PublicKey,
    text: &str,
    format: Format,
    now: u64,
) -> anyhow::Result<Event> {
    let tags = [Tag::public_key(*recipient)];
    match format {
        Format::Nip17 => {
            let mut rumor = UnsignedEvent::new(
                keys.public_key(),
                Timestamp::from_secs(now),
                Kind::from(KIND_PRIVATE_MESSAGE),
                tags,
                text,
            );
            rumor.ensure_id();
            let rumor = serde_json::to_string(&rumor)?;
            gift_wrap(keys, recipient, rumor, moved_back(now)?, moved_back(now)?)
        }
        Format::Nip04 => {
            let content = nip04::encrypt(keys.secret_key(), recipient, text)?;
            Ok(EventBuilder::new(Kind::from(KIND_ENCRYPTED_DM), content)
                .tags(tags)
                .custom_created_at(Timestamp::from_secs(now))
                .finalize(keys)?)
        }
    }
}

/// A gift wrap as an application makes it, the wrap an hour back, a
/// random id for its rumor (tests of the services).
#[cfg(test)]
pub fn wrap(
    sender: &Keys,
    recipient: &PublicKey,
    text: &str,
    created_at: u64,
) -> anyhow::Result<Event> {
    let rumor = serde_json::json!({
        "id": format!("{:064x}", fastrand::u128(..)),
        "pubkey": sender.public_key().to_hex(),
        "created_at": created_at,
        "kind": KIND_PRIVATE_MESSAGE,
        "tags": [["p", recipient.to_hex()]],
        "content": text,
    });
    gift_wrap(
        sender,
        recipient,
        rumor.to_string(),
        created_at,
        created_at.saturating_sub(3600),
    )
}

/// A NIP-04 message as Damus makes it (tests of the services).
#[cfg(test)]
pub fn nip04_message(
    sender: &Keys,
    recipient: &PublicKey,
    text: &str,
    created_at: u64,
) -> anyhow::Result<Event> {
    write(sender, recipient, text, Format::Nip04, created_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    /// Both steps of the opening.
    fn unwrap(keys: &Keys, wrap: &Event) -> Option<Letter> {
        open_seal(keys, &open_wrap(keys, wrap)?)
    }

    #[test]
    fn opens_a_private_message() -> anyhow::Result<()> {
        let (lea, lapin, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let wrapped = wrap(&lea, &lapin.public_key(), "Bonne nuit !", 1_800_000_000)?;
        let letter = unwrap(&lapin, &wrapped).ok_or_else(|| anyhow::anyhow!("not opened"))?;
        assert_eq!(letter.author, lea.public_key());
        assert_eq!(letter.text, "Bonne nuit !");
        assert_eq!(letter.created_at, 1_800_000_000);
        // Not for Eve.
        assert_eq!(unwrap(&eve, &wrapped), None);
        Ok(())
    }

    #[test]
    fn refuses_a_rumor_of_another_author() -> anyhow::Result<()> {
        let (lea, lapin, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        // Eve seals a rumor that claims to be Léa's.
        let rumor = serde_json::json!({
            "pubkey": lea.public_key().to_hex(),
            "created_at": 1, "kind": 14, "tags": [], "content": "je suis Léa",
        });
        let sealed = nip44::encrypt(
            eve.secret_key(),
            &lapin.public_key(),
            rumor.to_string(),
            nip44::Version::V2,
        )?;
        let seal = EventBuilder::new(Kind::from(KIND_SEAL), sealed).finalize(&eve)?;
        let throwaway = Keys::generate();
        let wrapped = nip44::encrypt(
            throwaway.secret_key(),
            &lapin.public_key(),
            seal.as_json(),
            nip44::Version::V2,
        )?;
        let wrapped =
            EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped).finalize(&throwaway)?;
        assert_eq!(unwrap(&lapin, &wrapped), None);
        // A seal whose signature is broken.
        let mut broken = seal.clone();
        broken.content = nip44::encrypt(
            lea.secret_key(),
            &lapin.public_key(),
            rumor.to_string(),
            nip44::Version::V2,
        )?;
        let wrapped = nip44::encrypt(
            throwaway.secret_key(),
            &lapin.public_key(),
            broken.as_json(),
            nip44::Version::V2,
        )?;
        let wrapped =
            EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped).finalize(&throwaway)?;
        assert_eq!(unwrap(&lapin, &wrapped), None);
        Ok(())
    }

    /// An inbox of `keys`'s rabbit allowing `people`, started at NOW.
    fn inbox(people: &[&Keys]) -> Inbox {
        let mut inbox = Inbox::new(NOW);
        inbox.set_people(people.iter().map(|keys| keys.public_key()).collect(), NOW);
        inbox
    }

    #[test]
    fn letters_of_allowed_people_only() -> anyhow::Result<()> {
        let (lapin, lea, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        // Nobody allowed: no subscription, nothing opened.
        let mut closed = Inbox::new(NOW);
        assert!(closed.subscriptions(lapin.public_key()).is_empty());
        let hello = wrap(&lea, &lapin.public_key(), "Bonjour", NOW)?;
        assert_eq!(
            closed.receive(&lapin, &mut gate, &hello, NOW),
            Err(Refusal::Stranger)
        );
        let mut inbox = inbox(&[&lea]);
        assert_eq!(inbox.subscriptions(lapin.public_key()).len(), 2);
        let letter = inbox
            .receive(&lapin, &mut gate, &hello, NOW)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert_eq!(
            (letter.author, letter.text.as_str()),
            (lea.public_key(), "Bonjour")
        );
        // The same again (another relay): refused.
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &hello, NOW),
            Err(Refusal::Seen)
        );
        let stranger = wrap(&eve, &lapin.public_key(), "Ouvre-toi", NOW)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &stranger, NOW),
            Err(Refusal::Stranger)
        );
        let old = wrap(&lea, &lapin.public_key(), "Hier", NOW - 3600)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &old, NOW),
            Err(Refusal::Stale)
        );
        let future = wrap(&lea, &lapin.public_key(), "Demain", NOW + 3600)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &future, NOW),
            Err(Refusal::Stale)
        );
        Ok(())
    }

    /// A message of the same rumor in another gift wrap (a resent copy):
    /// taken once.
    #[test]
    fn same_rumor_in_two_wraps_is_taken_once() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let first = wrap(&lea, &lapin.public_key(), "Coucou", NOW)?;
        let letter = inbox
            .receive(&lapin, &mut gate, &first, NOW)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        let seal = open_wrap(&lapin, &first).ok_or_else(|| anyhow::anyhow!("seal"))?;
        let throwaway = Keys::generate();
        let again = EventBuilder::new(
            Kind::from(KIND_GIFT_WRAP),
            nip44::encrypt(
                throwaway.secret_key(),
                &lapin.public_key(),
                seal.as_json(),
                nip44::Version::V2,
            )?,
        )
        .tag(Tag::public_key(lapin.public_key()))
        .custom_created_at(Timestamp::from_secs(NOW - 3600))
        .finalize(&throwaway)?;
        assert_ne!(again.id, first.id);
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &again, NOW),
            Err(Refusal::Seen),
            "{letter:?}"
        );
        Ok(())
    }

    #[test]
    fn a_person_writes_a_few_a_minute() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let start = NOW - NOW % 60;
        for index in 0..LETTERS_PER_MINUTE {
            let letter = wrap(&lea, &lapin.public_key(), &index.to_string(), start)?;
            inbox
                .receive(&lapin, &mut gate, &letter, start)
                .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        }
        let more = wrap(&lea, &lapin.public_key(), "encore", start)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &more, start),
            Err(Refusal::Flood)
        );
        let later = wrap(&lea, &lapin.public_key(), "plus tard", start + 60)?;
        assert!(inbox.receive(&lapin, &mut gate, &later, start + 60).is_ok());
        Ok(())
    }

    #[test]
    fn nip04_of_allowed_people_only() -> anyhow::Result<()> {
        let (lapin, lea, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let hello = nip04_message(&lea, &lapin.public_key(), "Bonjour", NOW)?;
        let letter = inbox
            .receive(&lapin, &mut gate, &hello, NOW)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert_eq!(
            (letter.author, letter.text.as_str(), letter.created_at),
            (lea.public_key(), "Bonjour", NOW)
        );
        // The same again (another relay, a replay): refused.
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &hello, NOW + 5),
            Err(Refusal::Seen)
        );
        // A stranger: refused before its signature or its text cost anything.
        let budget = gate.budget();
        let stranger = nip04_message(&eve, &lapin.public_key(), "Ouvre-toi", NOW)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &stranger, NOW),
            Err(Refusal::Stranger)
        );
        assert_eq!(gate.budget(), budget);
        // Léa's message to someone else, and an old one.
        let other = nip04_message(&lea, &eve.public_key(), "Pour Ève", NOW)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &other, NOW),
            Err(Refusal::Unreadable)
        );
        let old = nip04_message(&lea, &lapin.public_key(), "Hier", NOW - 3600)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &old, NOW),
            Err(Refusal::Stale)
        );
        // Its text changed after the signature.
        let mut forged = nip04_message(&lea, &lapin.public_key(), "Vrai", NOW)?;
        forged.content = nip04::encrypt(lea.secret_key(), &lapin.public_key(), "Faux")?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &forged, NOW),
            Err(Refusal::Forged)
        );
        // Encrypted for another key: not readable.
        let mut garbled = nip04_message(&lea, &lapin.public_key(), "x", NOW + 1)?;
        garbled = EventBuilder::new(
            Kind::from(KIND_ENCRYPTED_DM),
            nip04::encrypt(lea.secret_key(), &eve.public_key(), "x")?,
        )
        .tags(garbled.tags.clone())
        .custom_created_at(Timestamp::from_secs(NOW + 1))
        .finalize(&lea)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &garbled, NOW + 1),
            Err(Refusal::Unreadable)
        );
        Ok(())
    }

    #[test]
    fn nip04_and_nip17_share_the_rate_of_a_person() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let start = NOW - NOW % 60;
        for index in 0..LETTERS_PER_MINUTE {
            let text = index.to_string();
            let message = if index % 2 == 0 {
                nip04_message(&lea, &lapin.public_key(), &text, start)?
            } else {
                wrap(&lea, &lapin.public_key(), &text, start)?
            };
            inbox
                .receive(&lapin, &mut gate, &message, start)
                .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        }
        let more = nip04_message(&lea, &lapin.public_key(), "encore", start)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &more, start),
            Err(Refusal::Flood)
        );
        Ok(())
    }

    /// The NIP-04 subscription never names the people allowed (only the
    /// rabbit, as the recipient), and a stranger's message is dropped as
    /// it arrives.
    #[test]
    fn nip04_filter_names_nobody() -> anyhow::Result<()> {
        let (lapin, lea, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        assert!(Inbox::new(NOW).subscriptions(lapin.public_key()).is_empty());
        let inbox = inbox(&[&lea]);
        let subscriptions = inbox.subscriptions(lapin.public_key());
        let (id, filter) = subscriptions
            .iter()
            .find(|(id, _)| *id == LETTERS_NIP04)
            .ok_or_else(|| anyhow::anyhow!("no filter"))?;
        assert_eq!(*id, LETTERS_NIP04);
        let json: serde_json::Value = serde_json::from_str(&filter.as_json())?;
        assert_eq!(
            json,
            serde_json::json!({
                "kinds": [4],
                "#p": [lapin.public_key().to_hex()],
                "since": NOW - CLOCK_MARGIN_SECS,
                "limit": STORED_LIMIT,
            })
        );
        let people = inbox.people();
        assert!(people.contains(&lea.public_key()) && !people.contains(&eve.public_key()));
        Ok(())
    }

    /// The budget spent once the signature of a NIP-04 message is checked:
    /// refused, but not remembered: the copy of another relay is read.
    #[test]
    fn nip04_message_survives_spent_budget() -> anyhow::Result<()> {
        use crate::nostr_hub::gate::COSTLY_BURST;
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let hello = nip04_message(&lea, &lapin.public_key(), "Bonjour", NOW)?;
        // Enough for its signature, not for its text.
        for _ in 1..COSTLY_BURST {
            gate.spend(NOW, 1, Author::Expected)
                .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        }
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &hello, NOW),
            Err(Refusal::Flood)
        );
        let letter = inbox
            .receive(&lapin, &mut gate, &hello, NOW + 1)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert_eq!(letter.text, "Bonjour");
        Ok(())
    }

    /// An old message costs nothing: a NIP-04 one by its date (signed), a
    /// gift wrap by its own date, or because it was opened already (a
    /// relay sends it again at each connection).
    #[test]
    fn stale_letter_costs_nothing() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let budget = gate.budget();
        let old = nip04_message(&lea, &lapin.public_key(), "Hier", NOW - 3600)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &old, NOW),
            Err(Refusal::Stale)
        );
        assert_eq!(gate.budget(), budget);
        // A gift wrap dated (wrap() moves it back an hour) more than two
        // days before the earliest message taken.
        let ancient = wrap(&lea, &lapin.public_key(), "Avant-hier", NOW - 3 * 24 * 3600)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &ancient, NOW),
            Err(Refusal::Stale)
        );
        assert_eq!(gate.budget(), budget);
        // A gift wrap opened once, sent again after the gate forgot it.
        let hello = wrap(&lea, &lapin.public_key(), "Bonjour", NOW)?;
        inbox
            .receive(&lapin, &mut gate, &hello, NOW)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        let later = NOW + 3600;
        let budget = gate.budget_at(later);
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &hello, later),
            Err(Refusal::Seen)
        );
        assert_eq!(gate.budget_at(later), budget);
        Ok(())
    }

    /// A stranger's gift wrap costs its signature, one decryption and the
    /// signature of its seal (to name her in the log), never the
    /// decryption of her message.
    #[test]
    fn stranger_costs_one_seal_check() -> anyhow::Result<()> {
        let (lapin, lea, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&lea]);
        let budget = gate.budget();
        let stranger = wrap(&eve, &lapin.public_key(), "coucou", NOW)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &stranger, NOW),
            Err(Refusal::Stranger)
        );
        assert_eq!(gate.budget(), budget - 3);
        assert_eq!(inbox.take_stranger(), Some(eve.public_key()));
        Ok(())
    }

    /// A seal that claims the key of somebody (Léa's, public) without her
    /// signature: refused, and nobody named in the log.
    #[test]
    fn unsigned_seal_names_nobody() -> anyhow::Result<()> {
        let (lapin, tom, lea, eve) = (
            Keys::generate(),
            Keys::generate(),
            Keys::generate(),
            Keys::generate(),
        );
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&tom]);
        let me = lapin.public_key();
        // Eve seals, then writes Léa's key in her seal.
        let sealed = nip44::encrypt(eve.secret_key(), &me, "{}", nip44::Version::V2)?;
        let seal = EventBuilder::new(Kind::from(KIND_SEAL), sealed)
            .custom_created_at(Timestamp::from_secs(NOW))
            .finalize(&eve)?;
        let mut forged: serde_json::Value = serde_json::from_str(&seal.as_json())?;
        forged["pubkey"] = serde_json::Value::String(lea.public_key().to_hex());
        let throwaway = Keys::generate();
        let wrapped = nip44::encrypt(
            throwaway.secret_key(),
            &me,
            forged.to_string(),
            nip44::Version::V2,
        )?;
        let wrap = EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped)
            .tag(Tag::public_key(me))
            .custom_created_at(Timestamp::from_secs(NOW))
            .finalize(&throwaway)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &wrap, NOW),
            Err(Refusal::Stranger)
        );
        assert_eq!(inbox.take_stranger(), None);
        Ok(())
    }

    /// Léa is allowed while the service runs (Tom already was): what she
    /// wrote before is not taken, NIP-17 or NIP-04, even if a relay sends
    /// it again with the new subscriptions; within the margin of the clocks
    /// (a minute), it is. Her date stays while she does, and moves back
    /// with the clock.
    #[test]
    fn letter_before_authorization_is_ignored() -> anyhow::Result<()> {
        let (lapin, lea, tom) = (Keys::generate(), Keys::generate(), Keys::generate());
        let me = lapin.public_key();
        let mut gate = Gate::default();
        let mut inbox = inbox(&[&tom]);
        let allowed = NOW + 600;
        let before_17 = wrap(&lea, &me, "Avant", allowed - 300)?;
        let before_04 = nip04_message(&lea, &me, "Avant", allowed - 300)?;
        let just_before = nip04_message(&lea, &me, "Juste avant", allowed - 30)?;
        // Not allowed yet: a stranger, named for the log.
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &before_17, allowed - 300),
            Err(Refusal::Stranger)
        );
        assert_eq!(inbox.take_stranger(), Some(lea.public_key()));
        assert_eq!(inbox.take_stranger(), None);
        inbox.set_people(
            BTreeSet::from([tom.public_key(), lea.public_key()]),
            allowed,
        );
        // The wrap opened before: seen; opened again (forgotten among
        // 512): from before she was allowed.
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &before_17, allowed + 1),
            Err(Refusal::Seen)
        );
        let again = wrap(&lea, &me, "Avant", allowed - 300)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &again, allowed + 1),
            Err(Refusal::Stale)
        );
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &before_04, allowed + 1),
            Err(Refusal::Stale)
        );
        assert!(
            inbox
                .receive(&lapin, &mut gate, &just_before, allowed + 1)
                .is_ok()
        );
        // Tom, allowed since the start, keeps his date.
        let tom_before = nip04_message(&tom, &me, "Avant", allowed - 300)?;
        assert!(
            inbox
                .receive(&lapin, &mut gate, &tom_before, allowed + 1)
                .is_ok()
        );
        // The list saved again: Léa keeps her date; removed and allowed
        // again, a new one.
        inbox.set_people(
            BTreeSet::from([tom.public_key(), lea.public_key()]),
            allowed + 60,
        );
        let after = nip04_message(&lea, &me, "Après", allowed + 10)?;
        assert!(
            inbox
                .receive(&lapin, &mut gate, &after, allowed + 61)
                .is_ok()
        );
        inbox.set_people(BTreeSet::from([tom.public_key()]), allowed + 100);
        inbox.set_people(
            BTreeSet::from([tom.public_key(), lea.public_key()]),
            allowed + 200,
        );
        let between = nip04_message(&lea, &me, "Entre", allowed + 120)?;
        assert_eq!(
            inbox.receive(&lapin, &mut gate, &between, allowed + 201),
            Err(Refusal::Stale)
        );
        // The clock goes back before her date: her messages are taken.
        inbox.started_at(allowed + 100);
        let back = nip04_message(&lea, &me, "Heure reculée", allowed + 110)?;
        assert!(
            inbox
                .receive(&lapin, &mut gate, &back, allowed + 110)
                .is_ok()
        );
        Ok(())
    }

    /// The rabbit's answers, read by the application of the person as by
    /// any inbox: NIP-17 and NIP-04.
    #[test]
    fn answers_read_by_the_person() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        for format in [Format::Nip17, Format::Nip04] {
            let mut inbox = Inbox::new(NOW);
            inbox.set_people(BTreeSet::from([lapin.public_key()]), NOW);
            let answer = write(&lapin, &lea.public_key(), "Tai chi ! 🥋", format, NOW)?;
            let letter = inbox
                .receive(&lea, &mut Gate::default(), &answer, NOW + 1)
                .map_err(|refusal| anyhow::anyhow!("{format:?}: {refusal:?}"))?;
            assert_eq!(
                (letter.author, letter.text.as_str(), letter.format),
                (lapin.public_key(), "Tai chi ! 🥋", format)
            );
            assert_eq!(letter.created_at, NOW);
            // Not for Eve.
            let mut eve = Inbox::new(NOW);
            eve.set_people(BTreeSet::from([lapin.public_key()]), NOW);
            assert!(
                eve.receive(&Keys::generate(), &mut Gate::default(), &answer, NOW + 1)
                    .is_err()
            );
        }
        Ok(())
    }

    /// NIP-17: the wrap and the seal dated back at random within two days,
    /// by a throwaway key, to the person only; the rumor right (unsigned,
    /// its id its own, dated now, from the rabbit, to the person).
    #[test]
    fn wrap_dated_back_rumor_right() -> anyhow::Result<()> {
        let (lapin, lea) = (Keys::generate(), Keys::generate());
        let mut dates = BTreeSet::new();
        for _ in 0..20 {
            let wrap = write(&lapin, &lea.public_key(), "Coucou", Format::Nip17, NOW)?;
            wrap.verify()?;
            assert_eq!(wrap.kind, Kind::from(KIND_GIFT_WRAP));
            assert_ne!(wrap.pubkey, lapin.public_key());
            assert_eq!(
                wrap.tags.public_keys().collect::<Vec<_>>(),
                [lea.public_key()]
            );
            let dated = wrap.created_at.as_secs();
            assert!((NOW - WRAP_BACK_SECS..=NOW).contains(&dated), "{dated}");
            dates.insert(dated);
            let seal = open_wrap(&lea, &wrap).ok_or_else(|| anyhow::anyhow!("no seal"))?;
            assert_eq!(seal.pubkey, lapin.public_key());
            assert!(seal.created_at.as_secs() <= NOW);
            let rumor = nip44::decrypt(lea.secret_key(), &seal.pubkey, &seal.content)?;
            let rumor: serde_json::Value = serde_json::from_str(&rumor)?;
            assert_eq!(rumor["kind"], KIND_PRIVATE_MESSAGE);
            assert_eq!(rumor["created_at"], NOW);
            assert_eq!(rumor["pubkey"], lapin.public_key().to_hex());
            assert_eq!(
                rumor["tags"],
                serde_json::json!([["p", lea.public_key().to_hex()]])
            );
            assert!(rumor.get("sig").is_none());
            let unsigned = UnsignedEvent::from_json(rumor.to_string())?;
            unsigned.verify_id()?;
        }
        assert!(dates.len() > 1, "dated back at random");
        Ok(())
    }

    #[test]
    fn formats_named() {
        for format in [Format::Nip17, Format::Nip04] {
            assert_eq!(Format::from_name(format.as_str()), Some(format));
        }
        assert_eq!(Format::from_name("nip44"), None);
    }
}
