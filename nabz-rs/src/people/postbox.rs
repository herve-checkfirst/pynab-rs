//! The post box of the people allowed in the warren row, without the
//! network nor the database: their messages to the rabbit (opened and
//! checked by `nostr_hub::letters`), the relays where each one reads hers
//! (its kind 10050, NIP-17), and the rabbit's answers, written the way she
//! writes (NIP-17, or NIP-04 for Damus). Every call gives the time.

use std::collections::{BTreeMap, HashMap};

use nostr::prelude::*;

use crate::nostr_hub::gate::{Gate, Refusal};
use crate::nostr_hub::letters::{self, Format, Inbox, Letter, People};
use crate::nostr_hub::profile::KIND_MESSAGE_RELAYS;
use crate::nostr_hub::{Budget, MAX_RELAYS, RelayUrl, Subscriptions};

/// The id of the subscription to the relays of the people.
pub const RELAYS: &str = "relays";
/// The relays of a person used, at most (beyond the rabbit's own).
pub const RELAYS_PER_PERSON: usize = 2;
/// The most answers to one person in a minute.
pub const ANSWERS_PER_MINUTE: u32 = 10;

/// A person allowed, as the row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    /// May reboot and shut down the rabbit (and read its health).
    pub admin: bool,
    /// « Reçoit les alertes » (1.15): the rabbit writes her its alerts.
    pub alerts: bool,
    /// How she last wrote (the answers are written the same way).
    pub format: Format,
}

/// A person, and what the relays told of her.
#[derive(Debug)]
struct Known {
    person: Person,
    /// The relays of her messages (her latest kind 10050), and its date.
    relays: Vec<RelayUrl>,
    relays_at: u64,
}

pub struct Postbox {
    keys: Keys,
    inbox: Inbox,
    gate: Gate,
    people: BTreeMap<PublicKey, Known>,
    /// Which relays of a person are used: public ones (`wss://`, not of
    /// her house) on a rabbit; any in the tests (local fake relays).
    usable: fn(&RelayUrl) -> bool,
    /// For each person, the minute and the answers sent in it.
    answers: HashMap<PublicKey, (u64, u32)>,
}

/// A relay of a person the rabbit may write to: a public one.
fn public(url: &RelayUrl) -> bool {
    !url.of_the_house()
}

impl Postbox {
    /// The post box of the rabbit `keys`, started at `now` (s), nobody
    /// allowed yet; its costly checks paid from `budget` (the hub's).
    pub fn new(keys: Keys, now: u64, budget: Budget) -> Postbox {
        Postbox {
            keys,
            inbox: Inbox::new(now),
            gate: Gate::new(budget),
            people: BTreeMap::new(),
            usable: public,
            answers: HashMap::new(),
        }
    }

    /// The same, taking any relay of a person (the tests: local relays).
    #[cfg(test)]
    pub fn with_any_relay(keys: Keys, now: u64, budget: Budget) -> Postbox {
        Postbox {
            usable: |_| true,
            ..Postbox::new(keys, now, budget)
        }
    }

    /// The people of the row from `now` (s) on; what the relays told of
    /// those kept is kept. The messages a new person wrote before are not
    /// taken ([`Inbox::set_people`]).
    pub fn set_people(&mut self, people: BTreeMap<PublicKey, Person>, now: u64) {
        self.people.retain(|key, _| people.contains_key(key));
        for (key, person) in &people {
            self.people
                .entry(*key)
                .and_modify(|known| known.person = *person)
                .or_insert(Known {
                    person: *person,
                    relays: Vec::new(),
                    relays_at: 0,
                });
        }
        self.answers.retain(|key, _| people.contains_key(key));
        self.inbox.set_people(people.into_keys().collect(), now);
    }

    /// The author of the message just refused as a stranger's, once (for
    /// the log).
    pub fn take_stranger(&mut self) -> Option<PublicKey> {
        self.inbox.take_stranger()
    }

    /// The people allowed, as they change (for the `Admit` of the client).
    pub fn people(&self) -> People {
        self.inbox.people()
    }

    pub fn is_allowed(&self, key: &PublicKey) -> bool {
        self.people.contains_key(key)
    }

    pub fn is_admin(&self, key: &PublicKey) -> bool {
        self.people.get(key).is_some_and(|known| known.person.admin)
    }

    /// The clock went back before the start: the subscriptions move back
    /// with it (they never ask for events after the present).
    pub fn clock_back(&mut self, now: u64) {
        self.inbox.started_at(now);
    }

    /// What to ask the relays: the messages to the rabbit, and the relays
    /// of the people's messages.
    pub fn subscriptions(&self) -> Subscriptions {
        let mut subscriptions: Subscriptions = self
            .inbox
            .subscriptions(self.keys.public_key())
            .into_iter()
            .map(|(id, filter)| (id.to_owned(), filter))
            .collect();
        if !self.people.is_empty() {
            subscriptions.insert(
                RELAYS.to_owned(),
                Filter::new()
                    .kind(Kind::from(KIND_MESSAGE_RELAYS))
                    .authors(self.people.keys().copied()),
            );
        }
        subscriptions
    }

    /// The relays to connect: those of the rabbit (`rabbit`, the warren
    /// row's), then [`RELAYS_PER_PERSON`] of each person's, at most
    /// [`MAX_RELAYS`] in all.
    pub fn relays(&self, rabbit: &[RelayUrl]) -> Vec<RelayUrl> {
        let mut relays: Vec<RelayUrl> = Vec::new();
        for url in rabbit
            .iter()
            .chain(self.people.values().flat_map(|known| &known.relays))
        {
            if !relays.contains(url) && relays.len() < MAX_RELAYS {
                relays.push(url.clone());
            }
        }
        relays
    }

    /// The relays of an answer to `person`: those of her messages (her
    /// kind 10050) that are connected ([`Postbox::relays`]); without any,
    /// the rabbit's (`rabbit`, where she writes to it). Never the relays of
    /// the other people: they would see who the rabbit writes to.
    pub fn relays_for(&self, person: &PublicKey, rabbit: &[RelayUrl]) -> Vec<RelayUrl> {
        let connected = self.relays(rabbit);
        let hers: Vec<RelayUrl> = self
            .people
            .get(person)
            .map(|known| {
                known
                    .relays
                    .iter()
                    .filter(|url| connected.contains(url))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if hers.is_empty() {
            rabbit.to_vec()
        } else {
            hers
        }
    }

    /// An event from a relay, at `now` (s): a message of a person (Some),
    /// or the relays of a person learned (None).
    pub fn received(&mut self, event: &Event, now: u64) -> Result<Option<Letter>, Refusal> {
        match event.kind.as_u16() {
            letters::KIND_GIFT_WRAP | letters::KIND_ENCRYPTED_DM => self
                .inbox
                .receive(&self.keys, &mut self.gate, event, now)
                .map(Some),
            KIND_MESSAGE_RELAYS => self.relays_of(event, now).map(|()| None),
            _ => Err(Refusal::Unreadable),
        }
    }

    /// The kind 10050 of a person: the relays where she reads her
    /// messages, if newer than the one known.
    fn relays_of(&mut self, event: &Event, now: u64) -> Result<(), Refusal> {
        let newer = self
            .people
            .get(&event.pubkey)
            .ok_or(Refusal::Stranger)?
            .relays_at
            < event.created_at.as_secs();
        if !newer {
            return Err(Refusal::Seen);
        }
        self.gate.admit(event, now, false, 1)?;
        let usable = self.usable;
        let mut relays: Vec<RelayUrl> = Vec::new();
        for url in event.tags.iter().filter_map(|tag| match tag.as_slice() {
            [name, url, ..] if name == "relay" => RelayUrl::parse(url.trim()),
            _ => None,
        }) {
            if usable(&url) && !relays.contains(&url) && relays.len() < RELAYS_PER_PERSON {
                relays.push(url);
            }
        }
        if let Some(known) = self.people.get_mut(&event.pubkey) {
            known.relays = relays;
            known.relays_at = event.created_at.as_secs();
        }
        Ok(())
    }

    /// `author` wrote in `format`: kept for the answers; true if it
    /// changed (to save).
    pub fn learn_format(&mut self, author: &PublicKey, format: Format) -> bool {
        match self.people.get_mut(author) {
            Some(known) if known.person.format != format => {
                known.person.format = format;
                true
            }
            _ => false,
        }
    }

    /// The answer `text` to `person` at `now` (s), written the way she
    /// writes; None beyond [`ANSWERS_PER_MINUTE`] (or for a stranger).
    pub fn answer(&mut self, person: &PublicKey, text: &str, now: u64) -> Option<Event> {
        let format = self.people.get(person)?.person.format;
        let minute = now / 60;
        let rate = self.answers.entry(*person).or_insert((minute, 0));
        if rate.0 != minute {
            *rate = (minute, 0);
        }
        if rate.1 >= ANSWERS_PER_MINUTE {
            return None;
        }
        rate.1 += 1;
        letters::write(&self.keys, person, text, format, now)
            .inspect_err(|error| tracing::warn!("people: answer not written ({error})"))
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nostr_hub::letters::{LETTERS_PER_MINUTE, nip04_message, wrap};

    const NOW: u64 = 1_800_000_000;

    fn url(text: &str) -> RelayUrl {
        RelayUrl::parse(text).unwrap_or_else(|| unreachable!("{text}"))
    }

    fn person(admin: bool) -> Person {
        Person {
            admin,
            alerts: false,
            format: Format::Nip17,
        }
    }

    /// The post box of a rabbit, with Léa allowed.
    fn postbox(lea: &Keys) -> (Postbox, PublicKey) {
        let keys = Keys::generate();
        let me = keys.public_key();
        let mut postbox = Postbox::new(keys, NOW, Budget::default());
        postbox.set_people(BTreeMap::from([(lea.public_key(), person(false))]), NOW);
        (postbox, me)
    }

    fn relays_event(keys: &Keys, relays: &[&str], at: u64) -> anyhow::Result<Event> {
        let tags: Vec<Tag> = relays
            .iter()
            .map(|relay| Tag::parse(["relay", relay]))
            .collect::<Result<_, _>>()?;
        Ok(EventBuilder::new(Kind::from(KIND_MESSAGE_RELAYS), "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)?)
    }

    #[test]
    fn letters_of_allowed_people_only() -> anyhow::Result<()> {
        let (lea, eve) = (Keys::generate(), Keys::generate());
        let (mut postbox, me) = postbox(&lea);
        assert!(postbox.subscriptions().contains_key(letters::LETTERS));
        let hello = wrap(&lea, &me, "Bonjour", NOW)?;
        let letter = postbox
            .received(&hello, NOW + 1)
            .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?
            .unwrap_or_else(|| unreachable!());
        assert_eq!(
            (letter.text.as_str(), letter.format),
            ("Bonjour", Format::Nip17)
        );
        // The same message again (another relay gives the same wrap).
        assert_eq!(postbox.received(&hello, NOW + 2), Err(Refusal::Seen));
        let stranger = wrap(&eve, &me, "Ouvre-toi", NOW)?;
        assert_eq!(postbox.received(&stranger, NOW + 1), Err(Refusal::Stranger));
        // Named once, for the log.
        assert_eq!(postbox.take_stranger(), Some(eve.public_key()));
        assert_eq!(postbox.take_stranger(), None);
        // Written before the service started: not taken again.
        let old = wrap(&lea, &me, "Hier", NOW - 3600)?;
        assert_eq!(postbox.received(&old, NOW + 1), Err(Refusal::Stale));
        Ok(())
    }

    /// Damus 1.17 writes in the older way (NIP-04): taken from the people
    /// of the row only, and the answer written the same way.
    #[test]
    fn nip04_messages_of_damus() -> anyhow::Result<()> {
        let (lea, eve) = (Keys::generate(), Keys::generate());
        let (mut postbox, me) = postbox(&lea);
        assert!(postbox.subscriptions().contains_key(letters::LETTERS_NIP04));
        let hello = nip04_message(&lea, &me, "Bonjour", NOW)?;
        let letter = postbox
            .received(&hello, NOW + 1)
            .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?
            .unwrap_or_else(|| unreachable!());
        assert_eq!(letter.format, Format::Nip04);
        assert!(postbox.learn_format(&lea.public_key(), letter.format));
        assert!(!postbox.learn_format(&lea.public_key(), Format::Nip04));
        let answer = postbox
            .answer(&lea.public_key(), "Tai chi !", NOW + 1)
            .unwrap_or_else(|| unreachable!());
        assert_eq!(answer.kind, Kind::from(letters::KIND_ENCRYPTED_DM));
        let stranger = nip04_message(&eve, &me, "Ouvre-toi", NOW)?;
        assert_eq!(postbox.received(&stranger, NOW + 1), Err(Refusal::Stranger));
        // Nobody allowed any more: nothing asked of the relays.
        postbox.set_people(BTreeMap::new(), NOW);
        assert!(postbox.subscriptions().is_empty());
        Ok(())
    }

    #[test]
    fn a_person_writes_a_few_a_minute() -> anyhow::Result<()> {
        let lea = Keys::generate();
        let (mut postbox, me) = postbox(&lea);
        let start = NOW - NOW % 60 + 60;
        for index in 0..LETTERS_PER_MINUTE {
            let letter = wrap(&lea, &me, &index.to_string(), start)?;
            assert!(postbox.received(&letter, start).is_ok());
        }
        let more = wrap(&lea, &me, "encore", start)?;
        assert_eq!(postbox.received(&more, start), Err(Refusal::Flood));
        let later = wrap(&lea, &me, "plus tard", start + 60)?;
        assert!(postbox.received(&later, start + 60).is_ok());
        Ok(())
    }

    #[test]
    fn ten_answers_a_minute() {
        let lea = Keys::generate();
        let (mut postbox, _) = postbox(&lea);
        let start = NOW - NOW % 60;
        for _ in 0..ANSWERS_PER_MINUTE {
            assert!(postbox.answer(&lea.public_key(), "ok", start).is_some());
        }
        assert!(
            postbox
                .answer(&lea.public_key(), "ok", start + 59)
                .is_none()
        );
        assert!(
            postbox
                .answer(&lea.public_key(), "ok", start + 60)
                .is_some()
        );
        assert!(
            postbox
                .answer(&Keys::generate().public_key(), "ok", start)
                .is_none()
        );
    }

    /// The relays of a person: two public ones at most, after the rabbit's,
    /// from her latest list only.
    #[test]
    fn relays_of_the_people() -> anyhow::Result<()> {
        let (lea, eve) = (Keys::generate(), Keys::generate());
        let (mut postbox, _) = postbox(&lea);
        let rabbit = [url("wss://nos.lol")];
        assert_eq!(postbox.relays(&rabbit), rabbit);
        let filter = &postbox.subscriptions()[RELAYS];
        assert_eq!(
            filter
                .authors
                .as_ref()
                .map(|authors| authors.iter().copied().collect::<Vec<_>>()),
            Some(vec![lea.public_key()])
        );
        let list = relays_event(
            &lea,
            &[
                "ws://192.0.2.7:7777",
                "wss://relais.local",
                "wss://nos.lol/",
                "wss://inbox.example.org",
                "wss://dm.example.net",
                "wss://third.example.com",
                "pas une adresse",
            ],
            NOW - 86_400,
        )?;
        assert_eq!(postbox.received(&list, NOW), Ok(None));
        assert_eq!(
            postbox.relays(&rabbit),
            [url("wss://nos.lol"), url("wss://inbox.example.org")]
        );
        // An older list (another relay) changes nothing; a newer one does.
        let older = relays_event(&lea, &["wss://old.example.org"], NOW - 90_000)?;
        assert_eq!(postbox.received(&older, NOW), Err(Refusal::Seen));
        let newer = relays_event(&lea, &["wss://new.example.org"], NOW - 10)?;
        assert_eq!(postbox.received(&newer, NOW), Ok(None));
        assert_eq!(
            postbox.relays(&rabbit),
            [url("wss://nos.lol"), url("wss://new.example.org")]
        );
        // A stranger's list is not read.
        let stranger = relays_event(&eve, &["wss://eve.example.org"], NOW)?;
        assert_eq!(postbox.received(&stranger, NOW), Err(Refusal::Stranger));
        // Kept while Léa stays; gone with her.
        postbox.set_people(BTreeMap::from([(lea.public_key(), person(true))]), NOW);
        assert!(postbox.is_admin(&lea.public_key()));
        assert_eq!(postbox.relays(&rabbit).len(), 2);
        postbox.set_people(BTreeMap::new(), NOW);
        assert_eq!(postbox.relays(&rabbit), rabbit);
        Ok(())
    }

    /// An answer goes to the relays of its person only; to the rabbit's
    /// while hers are unknown, or not connected (beyond the eight).
    #[test]
    fn answer_on_the_relays_of_its_person() -> anyhow::Result<()> {
        let (lea, tom) = (Keys::generate(), Keys::generate());
        let (mut postbox, _) = postbox(&lea);
        postbox.set_people(
            BTreeMap::from([
                (lea.public_key(), person(false)),
                (tom.public_key(), person(false)),
            ]),
            NOW,
        );
        let rabbit = [url("wss://nos.lol")];
        assert_eq!(postbox.relays_for(&lea.public_key(), &rabbit), rabbit);
        let list = relays_event(&lea, &["wss://inbox.example.org"], NOW - 10)?;
        assert_eq!(postbox.received(&list, NOW), Ok(None));
        assert_eq!(
            postbox.relays_for(&lea.public_key(), &rabbit),
            [url("wss://inbox.example.org")]
        );
        assert_eq!(postbox.relays_for(&tom.public_key(), &rabbit), rabbit);
        // Hers not connected: the rabbit's.
        let full: Vec<RelayUrl> = (0..MAX_RELAYS)
            .map(|index| url(&format!("wss://r{index}.example.org")))
            .collect();
        assert_eq!(postbox.relays_for(&lea.public_key(), &full), full);
        Ok(())
    }

    /// Eight relays at most, the rabbit's first.
    #[test]
    fn relays_bounded() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let mut postbox = Postbox::new(keys, NOW, Budget::default());
        let people: Vec<Keys> = (0..6).map(|_| Keys::generate()).collect();
        postbox.set_people(
            people
                .iter()
                .map(|keys| (keys.public_key(), person(false)))
                .collect(),
            NOW,
        );
        for (index, keys) in people.iter().enumerate() {
            let a = format!("wss://a{index}.example.org");
            let b = format!("wss://b{index}.example.org");
            postbox
                .received(&relays_event(keys, &[&a, &b], NOW)?, NOW)
                .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?;
        }
        let rabbit = [url("wss://nos.lol"), url("wss://nostr.mom")];
        let relays = postbox.relays(&rabbit);
        assert_eq!(relays.len(), MAX_RELAYS);
        assert_eq!(relays[..2], rabbit);
        Ok(())
    }

    /// Gift wraps by the hundred from strangers (throwaway keys), within a
    /// minute, on the budget shared with the warren: a state of a member is
    /// still checked (part of the budget is kept from strangers).
    #[test]
    fn stranger_wraps_do_not_starve_family() -> anyhow::Result<()> {
        use crate::nostr_hub::gate::{Author, KEPT_FOR_EXPECTED};
        let budget = Budget::default();
        let keys = Keys::generate();
        let me = keys.public_key();
        let mut postbox = Postbox::new(keys, NOW, budget.clone());
        postbox.set_people(
            BTreeMap::from([(Keys::generate().public_key(), person(false))]),
            NOW,
        );
        let at = NOW + 60;
        for index in 0..300 {
            let wrap = wrap(&Keys::generate(), &me, &index.to_string(), at)?;
            let _ = postbox.received(&wrap, at);
        }
        assert!(budget.left() >= KEPT_FOR_EXPECTED);
        assert!(budget.spend(at, 2, Author::Expected).is_ok());
        Ok(())
    }

    /// A stranger's letter costs the wrap (its signature and decryption)
    /// and the signature of its seal (to name her in the log), never the
    /// decryption of her message; nothing at all while nobody is allowed.
    #[test]
    fn stranger_costs_little() -> anyhow::Result<()> {
        let budget = Budget::default();
        let keys = Keys::generate();
        let me = keys.public_key();
        let mut postbox = Postbox::new(keys, NOW, budget.clone());
        let wrap = wrap(&Keys::generate(), &me, "coucou", NOW)?;
        let full = budget.left();
        assert_eq!(postbox.received(&wrap, NOW), Err(Refusal::Stranger));
        assert_eq!(budget.left(), full);
        postbox.set_people(
            BTreeMap::from([(Keys::generate().public_key(), person(false))]),
            NOW,
        );
        assert_eq!(postbox.received(&wrap, NOW), Err(Refusal::Stranger));
        assert_eq!(budget.left(), full - 3);
        Ok(())
    }

    /// The clock goes back ten minutes after the start: no subscription asks
    /// for events after the present.
    #[test]
    fn backward_clock_keeps_listening() {
        let lea = Keys::generate();
        let (mut postbox, _) = postbox(&lea);
        let back = NOW - 600;
        postbox.clock_back(back);
        for (id, filter) in postbox.subscriptions() {
            assert!(
                filter.since.is_none_or(|since| since.as_secs() <= back),
                "{id}"
            );
        }
    }
}
