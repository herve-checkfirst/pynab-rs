//! The warren of one rabbit, without the network, the database nor nabd:
//! what it does with each event received, each gesture of its own (ears
//! moved by hand, head pressed), the pairing and the departure, and since
//! 1.17 the marriage: the records of the family, the couple, the kits, the
//! lineage and the crushes. Every call gives the time and returns the
//! [`Output`]: events to publish, effects on the rabbit, what to save. The
//! service (`mod.rs`) and the integration test run it the same way.

use std::collections::BTreeMap;

use nabpresence::warren::{
    DAY_SECS, FamilyRole, Intent, MAX_CHILDREN, MAX_FOLLOWED, MAX_KITS, MAX_RECORD, MAX_RECORDS,
    RECORD_EVERY_DAYS, SILENT_DAYS,
};
use nostr::prelude::*;

use super::crush::{Crush, Crushes};
use super::kin::{self, Asker, Decision, KinRow, Proposer, Received, View};
use super::protocol::{
    self, Birth, Entry, FamilyName, KIND_PAIRING, KIND_RECORD, KIND_SIGNAL, KIND_STATE,
    MAX_GRANDPARENTS, MAX_MEMBERS, MAX_PARENTS, Members, Offer, OwnChild, Pairing, Record, Signal,
    State, Status, Tie, Why, key_of,
};
use crate::nostr_hub::gate::{Gate, Refusal, WINDOW_FUTURE_SECS, WINDOW_PAST_SECS};
use crate::nostr_hub::{Budget, Subscriptions};

/// The id of the subscription to the pairing (its end of stored events
/// lets the request go).
pub const PAIRING: &str = "pairing";
/// A code lives this long (the row writes its end; the rabbit checks it).
pub const CODE_SECS: u64 = 600;
/// The rabbit that accepts sends its request again this often…
const JOIN_EVERY_SECS: u64 = 20;
/// … the first time once a relay has its subscription to the answer (end
/// of its stored events), or after this long without it.
const READY_WAIT_SECS: u64 = 5;
/// A rabbit that arrives in a family where records are written waits this
/// long for the record that says why (a birth: the lullaby), then gets
/// the ceremony.
const ARRIVAL_WAIT_SECS: u64 = 10;

/// The side of a pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Gave the code (« Demander en mariage », « Accueillir un lapereau »,
    /// « Donner un code de béguin »).
    Propose,
    /// Typed the code of another rabbit (« Accepter »).
    Accept,
}

/// How a pairing ended, for the row (column `pairing_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingEnd {
    /// A marriage (or, in a simple family, a new member).
    Done,
    Expired,
    /// The family is full.
    Full,
    /// This rabbit, or the other, is in a simple family (or cannot give
    /// this code).
    Busy,
    /// The code could not be made a key (never seen: about 2^-128), or an
    /// answer this rabbit could not apply.
    Failed,
    /// A birth into the family (1.17): this rabbit welcomed a kit, or was
    /// born.
    Born,
    /// A crush (1.17).
    Crush,
    /// Refused (1.17, [`protocol::Why`]): the rabbit that accepts has
    /// parents already…
    Adoption,
    /// … one of the two is married already…
    Married,
    /// … they are of the same family…
    Kin,
    /// … one of the two has three crushes…
    Crushes,
    /// … or the rabbit that accepts, of 1.16, cannot have a crush.
    Old,
}

impl PairingEnd {
    /// The end said by a refusal.
    fn of(why: Why) -> PairingEnd {
        match why {
            Why::Adoption => PairingEnd::Adoption,
            Why::Married => PairingEnd::Married,
            Why::Busy => PairingEnd::Busy,
            Why::Kin => PairingEnd::Kin,
            Why::Crushes => PairingEnd::Crushes,
            Why::Old => PairingEnd::Old,
            Why::Unknown => PairingEnd::Failed,
        }
    }
}

/// An effect on the rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Ears to these positions, with the discreet sound or silently (state
    /// read back online).
    Ears { left: u8, right: u8, sound: bool },
    /// A pink wink of the lights.
    Wink,
    /// « Je pense à toi » from a member: a soft animation, a sound.
    Thinking,
    /// A choreography sent by a member (checked), to play.
    Dance(nabchor::Choreography),
    /// The wedding: melody, pink lights, ears in phase.
    Ceremony,
    /// Someone left the family (or this rabbit did).
    Farewell,
    /// A birth into the family (1.17): the ceremony, softer, and the
    /// lullaby.
    Lullaby,
    /// The meeting of a crush at meadow time (1.17): an ear quivers from
    /// the last ears of the family, a pale glow at the nose, no sound.
    Frisson { left: u8, right: u8 },
    /// The greeting of the Rabbit Day from a member (1.20): the beat of
    /// « je pense à toi » in the colours of the carrot, if this rabbit
    /// celebrates the Day (the service reads it).
    RabbitDay,
}

/// What a call produced: to apply, always (the service publishes, plays
/// and saves it).
#[derive(Debug, Default)]
#[must_use]
pub struct Output {
    pub publish: Vec<Event>,
    /// A new state of this rabbit (replaceable: published again at each
    /// connection).
    pub state: Option<Event>,
    pub effects: Vec<Effect>,
    /// What members offer to put on a tag (1.16), checked: to keep for a
    /// person there (`nabwarrend_offer`).
    pub offers: Vec<(PublicKey, Offer)>,
    /// The members changed: to save.
    pub members_changed: bool,
    /// The last ears changed: to save.
    pub ears_changed: bool,
    pub pairing_end: Option<PairingEnd>,
    /// Refused events (counted).
    pub refused: Vec<Refusal>,
    /// A stored event was refused for want of budget (or of rate): to
    /// ask the relays again a little later.
    pub ask_again: bool,
    /// A new record of this rabbit (1.17, replaceable: published again at
    /// each connection, signed again every week).
    pub record: Option<Event>,
    /// The records changed, this rabbit's own included (1.17): to save
    /// ([`Family::records`]).
    pub records_changed: bool,
    /// The couple, the family name, the wedding date or the roles changed
    /// (1.17): to save ([`Family::family_name`], [`Family::wed_at`],
    /// [`Family::roles`]).
    pub family_changed: bool,
    /// The lineage changed (1.17): to save ([`Family::lineage`]); the
    /// subscriptions may have changed too.
    pub lineage_changed: bool,
    /// The crushes changed (1.17): to save ([`Family::crushes`]).
    pub crushes_changed: bool,
}

impl Output {
    /// Adds `other` after what is here (a later state or record wins).
    pub fn absorb(&mut self, other: Output) {
        self.publish.extend(other.publish);
        self.state = other.state.or(self.state.take());
        self.effects.extend(other.effects);
        self.offers.extend(other.offers);
        self.members_changed |= other.members_changed;
        self.ears_changed |= other.ears_changed;
        self.pairing_end = other.pairing_end.or(self.pairing_end);
        self.refused.extend(other.refused);
        self.ask_again |= other.ask_again;
        self.record = other.record.or(self.record.take());
        self.records_changed |= other.records_changed;
        self.family_changed |= other.family_changed;
        self.lineage_changed |= other.lineage_changed;
        self.crushes_changed |= other.crushes_changed;
    }
}

/// A pairing in progress.
struct Rendezvous {
    role: Role,
    /// What the code makes (the proposer's side).
    intent: Intent,
    keys: Keys,
    /// End (s).
    expires: u64,
    /// The rabbit answered with this code (the proposer's side), and the
    /// answer: the code served once; the same rabbit asking again gets the
    /// same answer.
    answered: Option<(PublicKey, Pairing)>,
    /// The family was full: every request gets that answer.
    full: bool,
    /// Start (s).
    started: u64,
    /// A relay has the subscription to the answers (the side that accepts).
    ready: bool,
    last_join: Option<u64>,
}

/// What the service saves of the kin, compared after each call.
#[derive(Debug, Default, PartialEq, Eq)]
struct Seen {
    family: (
        Vec<(PublicKey, FamilyRole)>,
        Option<FamilyName>,
        Option<u64>,
    ),
    lineage: Vec<KinRow>,
}

pub struct Family {
    keys: Keys,
    me: PublicKey,
    name: String,
    members: Members,
    gate: Gate,
    /// Last ears, and when they were moved (ms).
    ears: Option<(u8, u8)>,
    ears_at: u64,
    rendezvous: Option<Rendezvous>,
    /// Start of the service (s).
    started: u64,
    /// When the last state was signed (s): the next one is later, even if
    /// the clock went back (relays keep the latest of a replaceable kind).
    last_state: u64,
    /// The request of the side that accepts is sent again this often (s).
    join_every: u64,
    /// When the last gift of each member was played (s): one each
    /// [`protocol::GIFT_EVERY_SECS`].
    gifts: BTreeMap<PublicKey, u64>,
    /// When the last greeting of the Rabbit Day was played (s, 1.20): one
    /// each [`protocol::RABBIT_DAY_EVERY_SECS`], of any member.
    rabbit_day_at: Option<u64>,
    /// The record of this rabbit (1.17), with its own part.
    own: Record,
    /// … as last signed (or saved).
    signed: Record,
    /// When it was signed (s): the next one is later.
    record_at: u64,
    /// The records received, checked.
    records: BTreeMap<PublicKey, Received>,
    crushes: Crushes,
    /// Married on Mastodon, or being married there (the row of
    /// nabmastodond): the place of the spouse is taken.
    married_on_mastodon: bool,
    /// The family names drawn in French.
    french: bool,
    /// Rabbits arrived in the family, waiting for the record that says
    /// why, until then (s).
    arriving: Vec<(PublicKey, u64)>,
    seen: Seen,
}

fn ms(now: u64) -> u64 {
    now.saturating_mul(1000)
}

/// Whether an offer leads to the rabbit itself or to an address of the
/// local network written as such (its address not readable: as if): an
/// address sent by another rabbit never reaches the house (the rule of the
/// webhooks of 1.15). A name, or a redirection, is judged when the rabbit
/// that accepts it fetches it, by the Internet only: the radio when it is
/// tried (nabweb-rs), the podcast at each reading of its feed (nabz,
/// `nabpodcastd_feed.elsewhere`).
pub fn reaches_home(offer: &Offer) -> bool {
    offer
        .url()
        .is_some_and(nabweb_settings::address::leads_home)
}

impl Family {
    /// The warren of `keys`, as saved: members (the rabbit's own entry is
    /// added if missing), last ears, when its last state was signed (s);
    /// its costly checks paid from `budget` (the hub's, shared by every
    /// service). The kin saved comes after ([`Family::restore_records`],
    /// [`Family::restore_crushes`]).
    pub fn new(
        keys: Keys,
        name: String,
        members: Members,
        (ears, ears_at): (Option<(u8, u8)>, u64),
        last_state: u64,
        now: u64,
        budget: Budget,
    ) -> Family {
        let me = keys.public_key();
        let mut family = Family {
            keys,
            me,
            name,
            members,
            gate: Gate::new(budget),
            ears,
            ears_at,
            rendezvous: None,
            started: now,
            last_state,
            join_every: JOIN_EVERY_SECS,
            gifts: BTreeMap::new(),
            rabbit_day_at: None,
            own: Record::default(),
            signed: Record::default(),
            record_at: 0,
            records: BTreeMap::new(),
            crushes: Crushes::default(),
            married_on_mastodon: false,
            french: true,
            arriving: Vec::new(),
            seen: Seen::default(),
        };
        if !family.members.is_present(&me) {
            family.set_own(true, ms(now));
        }
        family
    }

    /// The records saved (`nabwarrend_record`: key, payload, when signed,
    /// s), this rabbit's own among them (when it was signed: the next one
    /// is later). A row that does not read is left out.
    pub fn restore_records(&mut self, rows: Vec<(PublicKey, String, u64)>) {
        for (key, payload, signed_at) in rows {
            let Some(record) = protocol::from_json::<Record>(&payload) else {
                continue;
            };
            if key == self.me {
                self.own = record.clone();
                self.signed = record;
                self.record_at = signed_at;
            } else if let Some(record) = record.received() {
                self.records.insert(key, Received { record, signed_at });
            }
        }
        self.seen = self.seen_now();
    }

    /// The crushes saved (`nabwarrend_crush`).
    pub fn restore_crushes(&mut self, crushes: Vec<Crush>) {
        self.crushes = Crushes::new(crushes);
    }

    /// Married on Mastodon (or being married there), or not (the row of
    /// nabmastodond): no marriage nor kit in the warren then.
    pub fn set_married_on_mastodon(&mut self, married: bool) {
        self.married_on_mastodon = married;
    }

    /// The family names drawn in French, or not (`nabvoices::is_french` of
    /// the locale).
    pub fn set_french(&mut self, french: bool) {
        self.french = french;
    }

    #[cfg(test)]
    pub fn public_key(&self) -> PublicKey {
        self.me
    }

    /// The key of the rabbit (its profile is signed with it).
    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    pub fn members(&self) -> &Members {
        &self.members
    }

    pub fn ears(&self) -> (Option<(u8, u8)>, u64) {
        (self.ears, self.ears_at)
    }

    /// The other rabbits of the family.
    pub fn others(&self) -> Vec<PublicKey> {
        self.members.others(&self.me)
    }

    /// The records to save (`nabwarrend_record`): key, payload, when
    /// signed (s); this rabbit's own first, its own part with it, always
    /// within [`MAX_RECORD`] bytes ([`fitted`]).
    pub fn records(&self) -> Vec<(PublicKey, String, u64)> {
        let mut rows = vec![(self.me, fitted(self.own.clone()), self.record_at)];
        rows.extend(self.records.iter().filter_map(|(key, received)| {
            let payload = protocol::to_json(&received.record).ok()?;
            Some((*key, payload, received.signed_at))
        }));
        rows
    }

    /// Computes with the [`View`] of this rabbit.
    fn with_view<T>(&self, compute: impl FnOnce(&View<'_>) -> T) -> T {
        let admitted = self.members.admitted();
        compute(&View {
            me: self.me,
            own: &self.own,
            records: &self.records,
            admitted: &admitted,
        })
    }

    /// The role of each member, seen from this rabbit
    /// (`nabwarrend_member.role`).
    pub fn roles(&self) -> Vec<(PublicKey, FamilyRole)> {
        self.with_view(|view| view.roles().into_iter().collect())
    }

    /// The family name and when it was written (ms).
    pub fn family_name(&self) -> Option<FamilyName> {
        self.with_view(|view| view.family_name())
    }

    /// The date of the wedding in the warren (ms), if in a couple.
    pub fn wed_at(&self) -> Option<u64> {
        self.spouse()?;
        self.own.family.as_ref()?.wed_at
    }

    /// The spouse in the warren (both records agreeing, or a spouse of
    /// 1.16).
    pub fn spouse(&self) -> Option<PublicKey> {
        self.with_view(|view| view.spouse())
    }

    /// The lineage (`nabwarrend_kin`).
    pub fn lineage(&self) -> Vec<KinRow> {
        self.with_view(|view| view.lineage(&self.members))
    }

    /// The crushes (`nabwarrend_crush`).
    pub fn crushes(&self) -> &[Crush] {
        self.crushes.all()
    }

    fn status(&self) -> Status {
        self.with_view(|view| view.status(self.married_on_mastodon))
    }

    /// The kits of this rabbit (welcomed by it or by its spouse).
    fn children(&self) -> Vec<OwnChild> {
        self.own
            .own
            .as_ref()
            .map(|own| own.children.clone())
            .unwrap_or_default()
    }

    /// The kits that left the burrow, followed by their records.
    fn followed(&self) -> Vec<PublicKey> {
        let mut followed: Vec<PublicKey> = self
            .children()
            .iter()
            .rev()
            .filter_map(|child| key_of(&child.key))
            .filter(|key| !self.members.is_present(key))
            .collect();
        followed.truncate(MAX_FOLLOWED);
        followed
    }

    /// The members this rabbit stopped waiting for.
    fn forgotten(&self) -> Vec<PublicKey> {
        self.own
            .own
            .as_ref()
            .map(|own| own.forgotten.iter().filter_map(|hex| key_of(hex)).collect())
            .unwrap_or_default()
    }

    /// The readers of the state: the others, and a rabbit beyond the
    /// family (two invitations at once) so that it learns it is.
    fn recipients(&self) -> Vec<PublicKey> {
        self.members.present_others(&self.me)
    }

    /// The request sent again every `secs` (the integration test: a lost
    /// one costs a second, not twenty).
    #[cfg(test)]
    pub fn set_join_every(&mut self, secs: u64) {
        self.join_every = secs;
    }

    #[cfg(test)]
    pub fn pairing(&self) -> Option<Role> {
        self.rendezvous.as_ref().map(|rendezvous| rendezvous.role)
    }

    /// Writes the rabbit's own entry at `now_ms`, or just after the one
    /// known if the clock is behind (a Lamport clock: the last write of
    /// the rabbit always wins); returns its `at`.
    fn set_own(&mut self, present: bool, now_ms: u64) -> u64 {
        let at = self.after_known(&self.me, now_ms);
        let entry = Entry {
            name: self.name.clone(),
            present,
            at,
        };
        self.members.set(self.me, entry);
        at
    }

    /// `now_ms`, or just after the entry known for `key`.
    fn after_known(&self, key: &PublicKey, now_ms: u64) -> u64 {
        self.members
            .get(key)
            .map_or(now_ms, |known| now_ms.max(known.at.saturating_add(1)))
    }

    /// The name of this rabbit changed in the row.
    pub fn rename(&mut self, name: String, now: u64) -> Output {
        let mut output = Output::default();
        if name == self.name {
            return output;
        }
        self.name = name;
        self.set_own(true, ms(now));
        output.members_changed = true;
        self.announce_members(now, &mut output);
        self.settle(now, &mut output);
        output
    }

    /// « Changer le nom » (a spouse, or a single parent): the family name,
    /// written after the one known (last writer wins).
    pub fn set_family_name(&mut self, text: String, now: u64) -> Output {
        let mut output = Output::default();
        let current = self.family_name();
        if self.status() != Status::Founder
            || !nabpresence::settings::valid_name(&text)
            || current.as_ref().is_some_and(|name| name.text == text)
        {
            return output;
        }
        let at = current.map_or(ms(now), |name| ms(now).max(name.at.saturating_add(1)));
        self.own.family.get_or_insert_default().name = Some(FamilyName { text, at });
        self.settle(now, &mut output);
        output
    }

    /// The date of the wedding changed in the row (ms): a couple only, never
    /// in the future.
    pub fn set_wed_at(&mut self, at: u64, now: u64) -> Output {
        let mut output = Output::default();
        if self.spouse().is_none() || at > ms(now) {
            return output;
        }
        self.own.family.get_or_insert_default().wed_at = Some(at);
        self.settle(now, &mut output);
        output
    }

    /// « Ne plus l'attendre » (« Stop waiting »): a member whose record was not signed again
    /// for [`SILENT_DAYS`] goes out of the family of this rabbit only;
    /// back if it writes again.
    pub fn forget(&mut self, key: PublicKey, now: u64) -> Output {
        let mut output = Output::default();
        let silent = self
            .records
            .get(&key)
            .is_some_and(|received| received.signed_at + SILENT_DAYS * DAY_SECS <= now);
        let Some(known) = self.members.get(&key).cloned() else {
            return output;
        };
        if key == self.me || !known.present || !silent {
            return output;
        }
        self.members.set(
            key,
            Entry {
                present: false,
                at: known.at.saturating_add(1),
                ..known
            },
        );
        let own = self.own.own.get_or_insert_default();
        own.forgotten.retain(|hex| *hex != key.to_hex());
        own.forgotten.push(key.to_hex());
        own.forgotten.truncate(MAX_MEMBERS);
        output.members_changed = true;
        output.effects.push(Effect::Farewell);
        self.announce_members(now, &mut output);
        self.settle(now, &mut output);
        output
    }

    /// « Laisser passer ce béguin » (« Let this crush pass »): a discreet
    /// adieu goes to it.
    pub fn let_pass(&mut self, key: PublicKey, now: u64) -> Output {
        let mut output = Output::default();
        if self.crushes.pass(&key, now) {
            output.crushes_changed = true;
            self.signal(&Signal::Adieu, &[key], now, &mut output);
        }
        output
    }

    /// Meadow time: the meeting of the evening to each crush, one envelope
    /// each (the service calls it once an evening).
    pub fn meadow(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        for crush in self.crushes.keys() {
            self.signal(&Signal::Meadow, &[crush], now, &mut output);
        }
        output
    }

    /// What to ask the relays (the same filters as long as nothing
    /// changes: a relay is not asked again for nothing).
    pub fn subscriptions(&self) -> Subscriptions {
        let since = Timestamp::from_secs(self.started.saturating_sub(WINDOW_PAST_SECS));
        let mut subscriptions = BTreeMap::from([(
            "signals".to_owned(),
            Filter::new()
                .kind(protocol::kind(KIND_SIGNAL))
                .pubkey(self.me)
                .since(since),
        )]);
        let others = self.others();
        if !others.is_empty() {
            subscriptions.insert(
                "states".to_owned(),
                Filter::new()
                    .kind(protocol::kind(KIND_STATE))
                    .authors(others.clone()),
            );
            // The records (1.17) apart: the filter of the states stays the
            // one of 1.4.0.
            subscriptions.insert(
                "records".to_owned(),
                Filter::new()
                    .kind(protocol::kind(KIND_RECORD))
                    .authors(others),
            );
        }
        let mut lineage = self.followed();
        lineage.extend(self.forgotten());
        if !lineage.is_empty() {
            subscriptions.insert(
                "lineage".to_owned(),
                Filter::new()
                    .kind(protocol::kind(KIND_RECORD))
                    .authors(lineage),
            );
        }
        if let Some(rendezvous) = &self.rendezvous {
            subscriptions.insert(
                PAIRING.to_owned(),
                Filter::new()
                    .kind(protocol::kind(KIND_PAIRING))
                    .author(rendezvous.keys.public_key())
                    .since(Timestamp::from_secs(
                        rendezvous.started.saturating_sub(WINDOW_PAST_SECS),
                    )),
            );
        }
        subscriptions
    }

    /// Signs an event of ours (`None`: could not, which never happens with
    /// a valid key).
    fn sign(keys: &Keys, kind: u16, content: String, tags: Vec<Tag>, now: u64) -> Option<Event> {
        EventBuilder::new(protocol::kind(kind), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(now))
            .finalize(keys)
            .ok()
    }

    /// A signal to `recipients` (members of the family, or a crush).
    fn signal(&self, signal: &Signal, recipients: &[PublicKey], now: u64, output: &mut Output) {
        if recipients.is_empty() {
            return;
        }
        let Some(clear) = signal.clear() else {
            return;
        };
        let Ok((content, tags)) = protocol::seal(&self.keys, recipients, &clear) else {
            return;
        };
        output
            .publish
            .extend(Family::sign(&self.keys, KIND_SIGNAL, content, tags, now));
    }

    /// The state of this rabbit for the other members (after leaving: for
    /// those it left, with its departure).
    fn state(&mut self, recipients: &[PublicKey], now: u64, output: &mut Output) {
        if recipients.is_empty() {
            return;
        }
        let state = State {
            v: protocol::VERSION,
            ears: self.ears.map(|(left, right)| [left, right]),
            ears_at: self.ears_at,
            members: self.members.to_wire(),
        };
        let Ok(clear) = serde_json::to_string(&state) else {
            return;
        };
        let Ok((content, tags)) = protocol::seal(&self.keys, recipients, &clear) else {
            return;
        };
        let made = now.max(self.last_state.saturating_add(1));
        output.state = Family::sign(&self.keys, KIND_STATE, content, tags, made);
        if output.state.is_some() {
            self.last_state = made;
        }
    }

    /// The members changed: the new state to the others.
    fn announce_members(&mut self, now: u64, output: &mut Output) {
        let recipients = self.recipients();
        self.state(&recipients, now, output);
    }

    /// The record of this rabbit, signed: whole for the family, its lineage
    /// only for its parents beyond the burrow and, a while, the family it
    /// left (so that a member away then learns the departure).
    fn sign_record(&mut self, now: u64, output: &mut Output) {
        if self.own != self.signed {
            self.signed = self.own.clone();
            output.records_changed = true;
        }
        let family = self.recipients();
        let mut beyond: Vec<PublicKey> = self
            .with_view(|view| view.parents())
            .into_iter()
            .filter(|parent| !self.members.is_present(parent))
            .collect();
        let left_lately = self
            .own
            .lineage
            .as_ref()
            .and_then(|lineage| lineage.left_at)
            .is_some_and(|left| ms(now) < left.saturating_add(protocol::TOMBSTONE_SECS * 1000));
        if left_lately && let Some(own) = &self.own.own {
            beyond.extend(own.left_behind.iter().filter_map(|hex| key_of(hex)));
        }
        beyond.retain(|key| *key != self.me && !family.contains(key));
        beyond.sort_unstable();
        beyond.dedup();
        let mut readers = family.clone();
        readers.extend(beyond);
        readers.truncate(protocol::MAX_RECORD_READERS);
        if readers.is_empty() {
            return;
        }
        let (Some(whole), Some(lineage)) = (self.own.for_family(), self.own.for_lineage()) else {
            tracing::warn!("warren: record too long, not sent");
            return;
        };
        let clear = |reader: &PublicKey| {
            if family.contains(reader) {
                whole.as_str()
            } else {
                lineage.as_str()
            }
        };
        let Ok((content, tags)) = protocol::seal_for(&self.keys, &readers, clear) else {
            return;
        };
        let made = now.max(self.record_at.saturating_add(1));
        output.record = Family::sign(&self.keys, KIND_RECORD, content, tags, made);
        if output.record.is_some() {
            self.record_at = made;
            output.records_changed = true;
        }
    }

    fn seen_now(&self) -> Seen {
        Seen {
            family: (self.roles(), self.family_name(), self.wed_at()),
            lineage: self.lineage(),
        }
    }

    /// After every change: the own record kept true (no spouse gone, the
    /// kits of the couple, the names of the lineage), a simple family of
    /// two made a couple, the crushes that entered the family forgotten; the
    /// record signed if it changed; what to save told.
    fn settle(&mut self, now: u64, output: &mut Output) {
        let admitted = self.members.admitted();
        let me = self.me;
        // A spouse that left: no couple.
        let family = self.own.family.get_or_insert_default();
        if family
            .spouse
            .as_deref()
            .and_then(key_of)
            .is_some_and(|spouse| !admitted.contains(&spouse))
        {
            family.spouse = None;
            family.wed_at = None;
        }
        // A simple family of two rabbits of 1.17: a couple
        // (docs/garenne.md, « Avec un lapin d'avant la 1.17 »).
        self.couple_simple_family(&admitted, now);
        // The kits of the couple, attested by either spouse, are its own.
        let kits: Vec<PublicKey> = self
            .roles()
            .into_iter()
            .filter(|(_, role)| *role == FamilyRole::Kit)
            .map(|(key, _)| key)
            .collect();
        let names: Vec<(PublicKey, String)> = kits
            .iter()
            .map(|key| {
                let name = self
                    .members
                    .get(key)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                (*key, name)
            })
            .collect();
        let own = self.own.own.get_or_insert_default();
        for (key, name) in names {
            if !own.children.iter().any(|child| child.key == key.to_hex()) {
                own.children.push(OwnChild {
                    key: key.to_hex(),
                    name,
                    at: ms(now),
                });
            }
        }
        while own.children.len() > MAX_CHILDREN {
            own.children.remove(0);
        }
        // The wire, from what is known.
        let children = own.children.clone();
        let spouse = self.spouse();
        let family_name = self.family_name().map(|name| name.text).unwrap_or_default();
        let spouse_name = spouse
            .and_then(|key| self.members.get(&key))
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        let family = self.own.family.get_or_insert_default();
        family.kits = children
            .iter()
            .filter(|child| key_of(&child.key).is_some_and(|key| admitted.contains(&key)))
            .map(|child| child.key.clone())
            .collect();
        family.kits.truncate(MAX_KITS);
        let lineage = self.own.lineage.get_or_insert_default();
        lineage.family = family_name;
        lineage.spouse = spouse_name;
        lineage.children = children
            .iter()
            .map(|child| {
                let name = key_of(&child.key)
                    .and_then(|key| self.members.get(&key))
                    .map_or(child.name.clone(), |entry| entry.name.clone());
                protocol::Child { name, at: child.at }
            })
            .collect();
        // The record on the wire within its bound: the oldest children go
        // (names of 40 characters of four bytes, a long lineage).
        while self.own.for_family().is_none()
            && let Some(lineage) = self.own.lineage.as_mut()
            && !lineage.children.is_empty()
        {
            lineage.children.remove(0);
        }
        // A crush that entered the family is no crush.
        for key in &admitted {
            if *key != me && self.crushes.forget(key) {
                output.crushes_changed = true;
            }
        }
        if self.own != self.signed {
            self.sign_record(now, output);
        }
        let seen = self.seen_now();
        output.family_changed |= seen.family != self.seen.family;
        output.lineage_changed |= seen.lineage != self.seen.lineage;
        self.seen = seen;
    }

    /// Two rabbits of 1.17 alone in a simple family (both records without
    /// a spouse, no parent nor kit between them): a couple, wed today; the
    /// smaller key draws the family name.
    fn couple_simple_family(&mut self, admitted: &[PublicKey], now: u64) {
        let [first, second] = admitted else {
            return;
        };
        let other = if *first == self.me { *second } else { *first };
        let Some(theirs) = self
            .records
            .get(&other)
            .and_then(|received| received.record.family.as_ref())
        else {
            return;
        };
        let me = self.me.to_hex();
        let ours = self.own.family.clone().unwrap_or_default();
        let related = ours.parents.contains(&other.to_hex())
            || ours.kits.contains(&other.to_hex())
            || self
                .children()
                .iter()
                .any(|child| child.key == other.to_hex())
            || theirs.parents.contains(&me)
            || theirs.kits.contains(&me);
        if related || ours.spouse.is_some() || theirs.spouse.is_some() {
            return;
        }
        let name = (self.me < other && self.family_name().is_none()).then(|| FamilyName {
            text: kin::draw_name(&self.me.to_bytes(), self.french).to_owned(),
            at: ms(now),
        });
        self.marry(other, name, now);
    }

    /// This rabbit marries `spouse` today, under `name` if given (else
    /// the family name it has, or none until the spouse's record says it).
    fn marry(&mut self, spouse: PublicKey, name: Option<FamilyName>, now: u64) {
        let family = self.own.family.get_or_insert_default();
        family.spouse = Some(spouse.to_hex());
        family.wed_at = Some(ms(now));
        if name.is_some() {
            family.name = name;
        }
    }

    /// The state (and the record) to publish at start (the members may
    /// have changed while the rabbit was away), or once the clock jumped:
    /// back before the start, the start moves back with it (the
    /// subscriptions never ask for events after the present).
    pub fn start(&mut self, now: u64) -> Output {
        if now < self.started {
            self.started = now;
        }
        if let Some(rendezvous) = &mut self.rendezvous {
            rendezvous.started = rendezvous.started.min(now);
        }
        let mut output = Output::default();
        let recipients = self.recipients();
        self.state(&recipients, now, &mut output);
        self.settle(now, &mut output);
        output
    }

    /// The ears were moved by hand.
    pub fn ears_moved(&mut self, left: u8, right: u8, now_ms: u64) -> Output {
        let mut output = Output::default();
        self.ears = Some((left, right));
        self.ears_at = now_ms.max(self.ears_at + 1);
        output.ears_changed = true;
        let recipients = self.recipients();
        self.state(&recipients, now_ms / 1000, &mut output);
        output
    }

    /// The ears asked by a person allowed in the row (`crate::people`), at
    /// `now_ms`: as if moved by hand on this rabbit (the family follows),
    /// and moved here too, with the discreet sound.
    pub fn ears_asked(&mut self, left: u8, right: u8, now_ms: u64) -> Output {
        let mut output = Output::default();
        if left > protocol::MAX_EAR || right > protocol::MAX_EAR {
            return output;
        }
        output = self.ears_moved(left, right, now_ms);
        output.effects.push(Effect::Ears {
            left,
            right,
            sound: true,
        });
        output
    }

    /// The head was pressed.
    pub fn pressed(&mut self, now_ms: u64) -> Output {
        let mut output = Output::default();
        self.signal(&Signal::Wink, &self.others(), now_ms / 1000, &mut output);
        output
    }

    /// A gift asked by a person allowed in the row (`crate::people`): to
    /// the member `to`, or to every other member (None). Nothing for a key
    /// that is not in the family, nor for a signal too long
    /// ([`Signal::clear`]).
    pub fn give(&mut self, signal: &Signal, to: Option<PublicKey>, now: u64) -> Output {
        let mut output = Output::default();
        let mut recipients = self.others();
        if let Some(to) = to {
            recipients.retain(|member| *member == to);
        }
        self.signal(signal, &recipients, now, &mut output);
        output
    }

    /// Leaves the family (« Quitter la famille », « Divorcer », « Quitter
    /// le terrier »: the same departure): the others are told, then the
    /// rabbit is alone. It keeps its parents and its kits in its lineage;
    /// the one that stays keeps the burrow and its name.
    pub fn leave(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        if self.others().is_empty() {
            return output;
        }
        self.depart(now, &mut output);
        output.effects.push(Effect::Farewell);
        self.settle(now, &mut output);
        output
    }

    /// The departure: its state to the others (in `output.state`), the
    /// rabbit alone, out of the couple, its departure in its record.
    fn depart(&mut self, now: u64, output: &mut Output) {
        let others = self.others();
        let departed = self.set_own(false, ms(now));
        self.state(&others, now, output);
        // Alone again; the departure is ours only: the others' entries go.
        self.members = Members::new();
        self.set_own(true, departed.saturating_add(1));
        output.members_changed = true;
        let family = self.own.family.get_or_insert_default();
        family.spouse = None;
        family.wed_at = None;
        family.name = None;
        self.own.lineage.get_or_insert_default().left_at = Some(departed);
        self.own.own.get_or_insert_default().left_behind =
            others.iter().map(PublicKey::to_hex).collect();
    }

    /// The departure before a marriage: its state goes with the events
    /// (the state of the new family comes after).
    fn leave_burrow(&mut self, now: u64, output: &mut Output) {
        self.depart(now, output);
        output.publish.extend(output.state.take());
    }

    /// Starts a pairing with the key of its code, until `expires` (s): the
    /// proposer's code makes `intent`.
    pub fn start_pairing(
        &mut self,
        role: Role,
        intent: Intent,
        keys: Keys,
        expires: u64,
        now: u64,
    ) -> Output {
        let mut output = Output::default();
        // A code this rabbit cannot give ends at once.
        let refused = match (role, intent) {
            (Role::Propose, Intent::Crush) if self.crushes.is_full() => Some(PairingEnd::Crushes),
            (Role::Propose, Intent::Marry)
                if self.spouse().is_some() || self.status() == Status::Mastodon =>
            {
                Some(PairingEnd::Married)
            }
            (Role::Propose, Intent::Kit) if self.status() != Status::Founder => {
                Some(PairingEnd::Busy)
            }
            _ => None,
        };
        if let Some(end) = refused {
            self.rendezvous = None;
            output.pairing_end = Some(end);
            return output;
        }
        self.rendezvous = Some(Rendezvous {
            role,
            intent,
            keys,
            expires: expires.min(now + CODE_SECS),
            answered: None,
            full: false,
            started: now,
            ready: false,
            last_join: None,
        });
        // The request waits for the subscription to its answer.
        output
    }

    /// A relay has the subscription to the answers of the pairing: the
    /// first request goes.
    pub fn pairing_ready(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        if let Some(rendezvous) = &mut self.rendezvous
            && rendezvous.role == Role::Accept
        {
            rendezvous.ready = true;
            if rendezvous.last_join.is_none() {
                self.send_join(now, &mut output);
            }
        }
        output
    }

    pub fn cancel_pairing(&mut self) {
        self.rendezvous = None;
    }

    /// The request: `join` for a free rabbit (understood by 1.16 too),
    /// `knock` for one that is not (a rabbit of 1.16 ignores it, and never
    /// takes it into its family).
    fn send_join(&mut self, now: u64, output: &mut Output) {
        let status = self.status();
        let crushes_full = self.crushes.is_full();
        let Some(rendezvous) = &mut self.rendezvous else {
            return;
        };
        rendezvous.last_join = Some(now);
        let (key, name) = (self.me.to_hex(), self.name.clone());
        let request = match status {
            Status::Free | Status::Grown => Pairing::Join {
                key,
                name,
                status: Some(status),
                crushes_full,
            },
            _ => Pairing::Knock {
                key,
                name,
                status,
                crushes_full,
            },
        };
        let keys = rendezvous.keys.clone();
        if let Some(event) = Family::pairing_event(&keys, request, now) {
            output.publish.push(event);
        }
    }

    fn pairing_event(keys: &Keys, message: Pairing, now: u64) -> Option<Event> {
        let clear = protocol::to_json(message).ok()?;
        let content = protocol::seal_to_self(keys, &clear).ok()?;
        Family::sign(keys, KIND_PAIRING, content, Vec::new(), now)
    }

    /// The clock: the pairing ends after its time; the request is sent
    /// again while unanswered; the record signed again every week; the
    /// crushes pass; an arrival without a record says the ceremony.
    pub fn tick(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        if self.crushes.tick(now) {
            output.crushes_changed = true;
        }
        let before = self.arriving.len();
        self.arriving.retain(|(_, until)| now < *until);
        if self.arriving.len() < before {
            output.effects.push(Effect::Ceremony);
        }
        if self.record_at > 0 && now >= self.record_at + RECORD_EVERY_DAYS * DAY_SECS {
            self.sign_record(now, &mut output);
        }
        let Some(rendezvous) = &self.rendezvous else {
            return output;
        };
        if now >= rendezvous.expires {
            // The proposer's code that served already ended (well, or full).
            if rendezvous.answered.is_none() && !rendezvous.full {
                output.pairing_end = Some(PairingEnd::Expired);
            }
            self.rendezvous = None;
        } else if rendezvous.role == Role::Accept
            && (rendezvous.ready || now >= rendezvous.started.saturating_add(READY_WAIT_SECS))
            && rendezvous
                .last_join
                .is_none_or(|last| now >= last.saturating_add(self.join_every))
        {
            self.send_join(now, &mut output);
        }
        output
    }

    /// An event from a relay.
    pub fn received(&mut self, event: &Event, now: u64) -> Output {
        let mut output = Output::default();
        let kind = event.kind.as_u16();
        let ephemeral = matches!(kind, KIND_SIGNAL | KIND_PAIRING);
        // The author first (cheap), then the gate (the signature).
        if let Err(refusal) = self
            .expected_author(event)
            .and_then(|()| self.gate.admit(event, now, ephemeral, 1))
        {
            output.ask_again = refusal == Refusal::Flood && !ephemeral;
            output.refused.push(refusal);
            return output;
        }
        let result = match kind {
            KIND_SIGNAL => self.on_signal(event, now, &mut output),
            KIND_STATE => self.on_state(event, now, &mut output),
            KIND_RECORD => self.on_record(event, now, &mut output),
            KIND_PAIRING => self.on_pairing(event, now, &mut output),
            _ => Err(Refusal::Unreadable),
        };
        if let Err(refusal) = result {
            output.refused.push(refusal);
        }
        output
    }

    /// Is the claimed author of `event` one we listen to (not checked
    /// yet: the signature comes after, only for them)?
    fn expected_author(&self, event: &Event) -> Result<(), Refusal> {
        let author = &event.pubkey;
        let member = *author != self.me && self.members.is_present(author);
        let expected = match event.kind.as_u16() {
            KIND_STATE => member,
            KIND_SIGNAL => member || self.crushes.is_crush(author),
            KIND_RECORD => {
                member || self.followed().contains(author) || self.forgotten().contains(author)
            }
            KIND_PAIRING => self
                .rendezvous
                .as_ref()
                .is_some_and(|rendezvous| rendezvous.keys.public_key() == event.pubkey),
            _ => return Err(Refusal::Unreadable),
        };
        if expected {
            Ok(())
        } else {
            Err(Refusal::Stranger)
        }
    }

    /// Merges members written by `author`: never this rabbit's own entry
    /// (only its row makes it leave), a departure only from the rabbit
    /// that leaves, nothing written in the future (beyond the clocks a
    /// little apart: a write after a Lamport step is still in the present).
    /// Returns the rabbits arrived in the family, and whether one left.
    fn merge(
        &mut self,
        members: Vec<(PublicKey, Entry)>,
        author: PublicKey,
        now: u64,
        output: &mut Output,
    ) -> (Vec<PublicKey>, bool) {
        let before = self.members.admitted();
        let latest = ms(now.saturating_add(WINDOW_FUTURE_SECS));
        for (key, entry) in members {
            if key != self.me && (entry.present || key == author) && entry.at <= latest {
                output.members_changed |= self.members.merge(key, entry);
            }
        }
        self.members.forget_old(ms(now));
        let after = self.members.admitted();
        let joined: Vec<PublicKey> = after
            .iter()
            .filter(|key| !before.contains(key))
            .copied()
            .collect();
        let left = before.iter().any(|key| !after.contains(key));
        (joined, left)
    }

    /// Rabbits arrived in the family: the lullaby for a birth (a record
    /// attests it), the ceremony otherwise; in a family that writes
    /// records, the ceremony waits a little for the record that may say a
    /// birth.
    fn arrived(&mut self, joined: Vec<PublicKey>, now: u64, output: &mut Output) {
        let mut ceremony = false;
        for key in joined {
            match self.arrival(&key) {
                Some(effect) => output.effects.push(effect),
                None if self
                    .records
                    .keys()
                    .any(|author| self.members.is_present(author)) =>
                {
                    self.arriving.push((key, now + ARRIVAL_WAIT_SECS));
                }
                None => ceremony = true,
            }
        }
        if ceremony {
            output.effects.push(Effect::Ceremony);
        }
    }

    /// What a record says of the arrival of `key`: a birth (a record of
    /// the family attests it), a marriage (a record names it spouse), or
    /// nothing yet.
    fn arrival(&self, key: &PublicKey) -> Option<Effect> {
        let hex = key.to_hex();
        let families = self
            .records
            .iter()
            .filter(|(author, _)| self.members.is_present(author))
            .filter_map(|(_, received)| received.record.family.as_ref());
        let mut married = false;
        for family in families {
            if family.kits.contains(&hex) {
                return Some(Effect::Lullaby);
            }
            married |= family.spouse.as_deref() == Some(hex.as_str());
        }
        married.then_some(Effect::Ceremony)
    }

    /// Beyond the family (two invitations at once made nine, and this
    /// rabbit arrived last, for every rabbit): it leaves by itself.
    fn step_out(&mut self, now: u64, output: &mut Output) {
        let left = self.leave(now);
        output.effects.clear();
        output.absorb(left);
        output.members_changed = true;
        output.pairing_end = Some(PairingEnd::Full);
    }

    /// Ears moved at `at` (ms), received at `now` (s).
    fn move_ears(
        &mut self,
        (left, right): (u8, u8),
        at: u64,
        now: u64,
        sound: bool,
        output: &mut Output,
    ) {
        if at <= self.ears_at
            || at > ms(now.saturating_add(WINDOW_FUTURE_SECS))
            || left > protocol::MAX_EAR
            || right > protocol::MAX_EAR
        {
            return;
        }
        self.ears = Some((left, right));
        self.ears_at = at;
        output.ears_changed = true;
        output.effects.push(Effect::Ears { left, right, sound });
    }

    /// A signal of a member: a wink, a gift (one a minute of each member, a
    /// dance of one minute at most), or an offer (1.16, counted with the
    /// gifts), kept if it is valid and leads neither to the rabbit nor to
    /// its local network; the greeting of the Rabbit Day (1.20, counted
    /// with the gifts, and one each twenty hours of the whole family),
    /// answered by nothing. From a crush (1.17): its meeting (one each
    /// twenty hours) or its adieu, nothing else.
    fn on_signal(&mut self, event: &Event, now: u64, output: &mut Output) -> Result<(), Refusal> {
        let clear = protocol::open(&self.keys, event).ok_or(Refusal::Unreadable)?;
        let signal = protocol::from_json::<Signal>(&clear).ok_or(Refusal::Unreadable)?;
        if signal.too_long() {
            return Err(Refusal::Unreadable);
        }
        let from_crush = !self.members.is_present(&event.pubkey);
        if from_crush != matches!(signal, Signal::Meadow | Signal::Adieu) {
            return Err(Refusal::Unreadable);
        }
        let (effect, offer) = match signal {
            Signal::Wink => {
                output.effects.push(Effect::Wink);
                return Ok(());
            }
            Signal::Meadow => {
                if !self.crushes.meadow(&event.pubkey, now) {
                    return Err(Refusal::Flood);
                }
                let (left, right) = self.ears.unwrap_or((0, 0));
                output.effects.push(Effect::Frisson { left, right });
                output.crushes_changed = true;
                return Ok(());
            }
            Signal::Adieu => {
                output.crushes_changed |= self.crushes.pass(&event.pubkey, now);
                return Ok(());
            }
            Signal::Thinking => (Some(Effect::Thinking), None),
            Signal::RabbitDay => {
                if protocol::too_soon(self.rabbit_day_at, protocol::RABBIT_DAY_EVERY_SECS, now) {
                    return Err(Refusal::Flood);
                }
                (Some(Effect::RabbitDay), None)
            }
            Signal::Dance { choreography } => {
                choreography.check().map_err(|_| Refusal::Unreadable)?;
                (Some(Effect::Dance(choreography)), None)
            }
            Signal::Offer(offer) => {
                if !offer.valid()
                    || reaches_home(&offer)
                    || protocol::offer_payload(&offer).is_none()
                {
                    return Err(Refusal::Unreadable);
                }
                (None, Some(offer))
            }
        };
        let last = self.gifts.get(&event.pubkey).copied();
        if protocol::too_soon(last, protocol::GIFT_EVERY_SECS, now) {
            return Err(Refusal::Flood);
        }
        self.gifts.insert(event.pubkey, now);
        if effect == Some(Effect::RabbitDay) {
            self.rabbit_day_at = Some(now);
        }
        output.effects.extend(effect);
        output
            .offers
            .extend(offer.map(|offer| (event.pubkey, offer)));
        Ok(())
    }

    fn on_state(&mut self, event: &Event, now: u64, output: &mut Output) -> Result<(), Refusal> {
        let clear = protocol::open(&self.keys, event).ok_or(Refusal::Unreadable)?;
        let state: State = serde_json::from_str(&clear).map_err(|_| Refusal::Unreadable)?;
        if state.v != protocol::VERSION {
            return Err(Refusal::Unreadable);
        }
        let mut members = Members::from_wire(&state.members).ok_or(Refusal::Unreadable)?;
        // A key forgotten (its departure older than the departures kept)
        // is not brought back by a rabbit that was away longer.
        let horizon = ms(now).saturating_sub(protocol::TOMBSTONE_SECS * 1000);
        members.retain(|(key, entry)| self.members.get(key).is_some() || entry.at >= horizon);
        let (joined, left) = self.merge(members, event.pubkey, now, output);
        let changed = !joined.is_empty() || left;
        if !joined.is_empty() {
            self.arrived(joined, now, output);
        } else if left {
            output.effects.push(Effect::Farewell);
        }
        if let Some([left, right]) = state.ears {
            // Ears moved lately sound; older ones (a rabbit back online)
            // move in silence.
            let recent = state.ears_at / 1000 + WINDOW_PAST_SECS >= now;
            self.move_ears((left, right), state.ears_at, now, recent, output);
        }
        if !self.members.is_present(&self.me) {
            self.step_out(now, output);
        } else if changed {
            // The members this rabbit knows changed: its state again, for
            // all of them (a newcomer learns the others, the stored state
            // is readable by the new list).
            self.announce_members(now, output);
            self.settle(now, output);
        }
        Ok(())
    }

    /// A record (1.17) of a member, of a kit followed, or of a member this
    /// rabbit stopped waiting for: kept if newer; its departure applied
    /// (`left_at`), the arrivals it explains played, the lineage followed.
    fn on_record(&mut self, event: &Event, now: u64, output: &mut Output) -> Result<(), Refusal> {
        let author = event.pubkey;
        let clear = protocol::open(&self.keys, event).ok_or(Refusal::Unreadable)?;
        if clear.len() > MAX_RECORD {
            return Err(Refusal::Unreadable);
        }
        let record = protocol::from_json::<Record>(&clear)
            .and_then(Record::received)
            .ok_or(Refusal::Unreadable)?;
        let signed_at = event.created_at.as_secs();
        // The gate refuses the future already; kept here too, as for
        // `left_at`: a record from 2100 would hold every later one.
        if signed_at > now.saturating_add(WINDOW_FUTURE_SECS) {
            return Err(Refusal::Unreadable);
        }
        if self
            .records
            .get(&author)
            .is_some_and(|known| known.signed_at >= signed_at)
        {
            // Older, or the same from another relay.
            return Ok(());
        }
        let name_before = self.family_name().map(|name| name.text);
        let lineage = record.lineage.clone().unwrap_or_default();
        let counts_me = record.family.is_some();
        if !self.records.contains_key(&author) {
            self.make_room_for_a_record();
        }
        let previous = self.records.insert(author, Received { record, signed_at });
        output.records_changed = true;
        let mut members_changed = false;
        // Back after « Ne plus l'attendre »: it still counts this rabbit
        // in its family.
        if counts_me && self.forgotten().contains(&author) {
            if let Some(known) = self.members.get(&author).cloned() {
                self.members.set(
                    author,
                    Entry {
                        present: true,
                        at: known.at.saturating_add(1),
                        ..known
                    },
                );
                members_changed = true;
            }
            if let Some(own) = &mut self.own.own {
                own.forgotten.retain(|hex| *hex != author.to_hex());
            }
        }
        // Its departure, written by itself: as from its state.
        if let (Some(left_at), Some(known)) = (lineage.left_at, self.members.get(&author).cloned())
            && known.present
            && known.at < left_at
            && left_at <= ms(now.saturating_add(WINDOW_FUTURE_SECS))
        {
            self.members.merge(
                author,
                Entry {
                    present: false,
                    at: left_at,
                    ..known
                },
            );
            output.effects.push(Effect::Farewell);
            members_changed = true;
        }
        // The arrivals it explains.
        let arriving = std::mem::take(&mut self.arriving);
        for (key, until) in arriving {
            match self.arrival(&key) {
                Some(effect) => output.effects.push(effect),
                None => self.arriving.push((key, until)),
            }
        }
        // A kit that left: its marriage, its kits.
        if self.followed().contains(&author) {
            let before = previous
                .and_then(|known| known.record.lineage)
                .unwrap_or_default();
            if !lineage.spouse.is_empty() && lineage.spouse != before.spouse {
                output.effects.push(Effect::Wink);
            }
            if lineage.children.len() > before.children.len() {
                output.effects.push(Effect::Thinking);
            }
        }
        if members_changed {
            output.members_changed = true;
            self.announce_members(now, output);
        }
        self.settle(now, output);
        let name_after = self.family_name().map(|name| name.text);
        let written_here = self
            .own
            .family
            .as_ref()
            .and_then(|family| family.name.as_ref())
            .map(|name| &name.text);
        if name_before.is_some() && name_after != name_before && name_after.as_ref() != written_here
        {
            // Renamed by a spouse or a parent: a pink wink.
            output.effects.push(Effect::Wink);
        }
        Ok(())
    }

    /// Room for one more record ([`MAX_RECORDS`] at most, this rabbit's
    /// own counted): the oldest of a rabbit neither in the family nor
    /// followed goes first.
    fn make_room_for_a_record(&mut self) {
        while self.records.len() + 1 >= MAX_RECORDS {
            let followed = self.followed();
            let oldest = self
                .records
                .iter()
                .filter(|(key, _)| !self.members.is_present(key) && !followed.contains(key))
                .min_by_key(|(_, received)| received.signed_at)
                .or_else(|| {
                    self.records
                        .iter()
                        .min_by_key(|(_, received)| received.signed_at)
                })
                .map(|(key, _)| *key);
            match oldest {
                Some(key) => self.records.remove(&key),
                None => return,
            };
        }
    }

    fn on_pairing(&mut self, event: &Event, now: u64, output: &mut Output) -> Result<(), Refusal> {
        let Some(rendezvous) = &self.rendezvous else {
            return Err(Refusal::Stranger);
        };
        if now >= rendezvous.expires {
            return Err(Refusal::Stranger);
        }
        let clear = protocol::open_from_self(&rendezvous.keys, &event.content)
            .ok_or(Refusal::Unreadable)?;
        let message = protocol::from_json::<Pairing>(&clear).ok_or(Refusal::Unreadable)?;
        let me = self.me.to_hex();
        match (rendezvous.role, message) {
            (
                Role::Propose,
                Pairing::Join {
                    key,
                    name,
                    status,
                    crushes_full,
                },
            ) => self.answer(&key, name, status, crushes_full, now, output),
            (
                Role::Propose,
                Pairing::Knock {
                    key,
                    name,
                    status,
                    crushes_full,
                },
            ) => self.answer(&key, name, Some(status), crushes_full, now, output),
            (Role::Accept, Pairing::Full { to }) if to == me => {
                self.rendezvous = None;
                output.pairing_end = Some(PairingEnd::Full);
                Ok(())
            }
            (Role::Accept, Pairing::No { to, why }) if to == me => {
                self.rendezvous = None;
                output.pairing_end = Some(PairingEnd::of(why));
                Ok(())
            }
            (
                Role::Accept,
                Pairing::Crush {
                    to,
                    from,
                    name,
                    family,
                },
            ) if to == me => {
                let from = PublicKey::from_hex(&from).map_err(|_| Refusal::Unreadable)?;
                self.crush_answered(from, name, family, now, output);
                Ok(())
            }
            (
                Role::Accept,
                Pairing::Welcome {
                    to,
                    from,
                    members,
                    tie,
                    family,
                    parents,
                    grandparents,
                },
            ) if to == me => {
                let from = PublicKey::from_hex(&from).map_err(|_| Refusal::Unreadable)?;
                let members = Members::from_wire(&members).ok_or(Refusal::Unreadable)?;
                if !members
                    .iter()
                    .any(|(key, entry)| *key == from && entry.present)
                {
                    return Err(Refusal::Unreadable);
                }
                let birth = (parents, grandparents);
                self.welcomed(members, from, tie, family, birth, now, output);
                Ok(())
            }
            (Role::Accept, Pairing::Full { .. } | Pairing::No { .. })
            | (Role::Accept, Pairing::Crush { .. } | Pairing::Welcome { .. }) => {
                Err(Refusal::Stranger)
            }
            // Our own messages, back from the relays.
            _ => Ok(()),
        }
    }

    /// The proposer answers the request of `key`: the first rabbit that
    /// asks with the code; the same again gets the same answer, another
    /// nothing.
    fn answer(
        &mut self,
        key: &str,
        name: String,
        status: Option<Status>,
        crushes_full: bool,
        now: u64,
        output: &mut Output,
    ) -> Result<(), Refusal> {
        let key = PublicKey::from_hex(key).map_err(|_| Refusal::Unreadable)?;
        if !protocol::valid_name(&name) || key == self.me {
            return Err(Refusal::Unreadable);
        }
        let Some(rendezvous) = &self.rendezvous else {
            return Err(Refusal::Stranger);
        };
        let (intent, code) = (rendezvous.intent, rendezvous.keys.clone());
        if let Some((answered, message)) = &rendezvous.answered {
            if *answered != key {
                return Err(Refusal::Stranger);
            }
            output
                .publish
                .extend(Family::pairing_event(&code, message.clone(), now));
            return Ok(());
        }
        let status_here = self.status();
        let proposer = Proposer {
            intent,
            status: status_here,
            couple: self.spouse().is_some(),
            full: rendezvous.full
                || (!self.members.is_present(&key) && self.members.present_count() >= MAX_MEMBERS),
            crushes_full: self.crushes.is_full(),
        };
        let asker = Asker {
            status,
            crushes_full,
            kin: self.members.is_present(&key),
            crush: self.crushes.is_crush(&key),
        };
        let to = key.to_hex();
        let from = self.me.to_hex();
        let (message, end) = match kin::decide(&proposer, &asker) {
            Decision::Full => {
                // Full: the same answer to every request, the end once.
                if let Some(rendezvous) = &mut self.rendezvous
                    && !rendezvous.full
                {
                    rendezvous.full = true;
                    output.pairing_end = Some(PairingEnd::Full);
                }
                let full = Pairing::Full { to };
                output
                    .publish
                    .extend(Family::pairing_event(&code, full, now));
                return Ok(());
            }
            Decision::No(why) => (Pairing::No { to, why }, PairingEnd::of(why)),
            Decision::Crush => {
                let name = protocol::kept_name(&name);
                if self.crushes.add(key, name, String::new(), now) {
                    output.crushes_changed = true;
                }
                let (left, right) = self.ears.unwrap_or((0, 0));
                output.effects.push(Effect::Frisson { left, right });
                let family = self.family_name().map(|name| name.text).unwrap_or_default();
                let crush = Pairing::Crush {
                    to,
                    from,
                    name: self.name.clone(),
                    family,
                };
                (crush, PairingEnd::Crush)
            }
            answer @ (Decision::Spouse | Decision::Kit | Decision::Simple) => {
                if answer == Decision::Spouse && status_here == Status::Nest {
                    // A kit marries: it leaves the burrow of its parents.
                    self.leave_burrow(now, output);
                }
                let entry = Entry {
                    name: name.clone(),
                    present: true,
                    // After a departure known, even with a clock behind.
                    at: self.after_known(&key, ms(now)),
                };
                self.members.merge(key, entry);
                if !self.members.is_present(&key) {
                    return Err(Refusal::Unreadable);
                }
                output.members_changed = true;
                let tie = match answer {
                    Decision::Spouse => {
                        // The family name kept (a single parent), or drawn.
                        let name = self.family_name().is_none().then(|| FamilyName {
                            text: kin::draw_name(&code.public_key().to_bytes(), self.french)
                                .to_owned(),
                            at: ms(now),
                        });
                        self.marry(key, name, now);
                        Some(Tie::Spouse)
                    }
                    Decision::Kit => {
                        let own = self.own.own.get_or_insert_default();
                        own.children.push(OwnChild {
                            key: key.to_hex(),
                            name,
                            at: ms(now),
                        });
                        Some(Tie::Kit)
                    }
                    _ => None,
                };
                let (effect, end) = tied(tie);
                output.effects.push(effect);
                let (parents, grandparents) = if tie == Some(Tie::Kit) {
                    self.birth_of_a_kit()
                } else {
                    (Vec::new(), Vec::new())
                };
                let family = tie.and(self.family_name().map(|name| name.text));
                let welcome = Pairing::Welcome {
                    to,
                    from,
                    members: self.members.to_wire(),
                    tie,
                    family,
                    parents,
                    grandparents,
                };
                self.announce_members(now, output);
                (welcome, end)
            }
        };
        if let Some(rendezvous) = &mut self.rendezvous {
            rendezvous.answered = Some((key, message.clone()));
        }
        output.pairing_end = Some(end);
        output
            .publish
            .extend(Family::pairing_event(&code, message, now));
        self.settle(now, output);
        Ok(())
    }

    /// The parents (keys) and grandparents (names) of a kit welcomed by
    /// this rabbit.
    fn birth_of_a_kit(&self) -> (Vec<String>, Vec<String>) {
        let mut parents = vec![self.me.to_hex()];
        let mut grandparents = born_parents(&self.own);
        if let Some(spouse) = self.spouse() {
            parents.push(spouse.to_hex());
            if let Some(received) = self.records.get(&spouse) {
                grandparents.extend(born_parents(&received.record));
            }
        }
        grandparents.truncate(MAX_GRANDPARENTS);
        (parents, grandparents)
    }

    /// The rabbit that accepted is in the family: as a spouse, a kit, or a
    /// member of a simple family (no tie: as in 1.16). Not if what it is
    /// cannot take that tie (its situation changed meanwhile).
    #[allow(clippy::too_many_arguments)]
    fn welcomed(
        &mut self,
        members: Vec<(PublicKey, Entry)>,
        from: PublicKey,
        tie: Option<Tie>,
        family_name: Option<String>,
        (parents, grandparents): (Vec<String>, Vec<String>),
        now: u64,
        output: &mut Output,
    ) {
        if self.members.is_present(&from) {
            // Of the family already.
            return;
        }
        let status = self.status();
        let parents: Vec<PublicKey> = parents.iter().filter_map(|hex| key_of(hex)).collect();
        let fits = match tie {
            Some(Tie::Spouse) => matches!(status, Status::Free | Status::Grown | Status::Nest),
            Some(Tie::Kit) => {
                status == Status::Free
                    && parents.contains(&from)
                    && parents.len() <= MAX_PARENTS
                    && parents.iter().all(|parent| {
                        members
                            .iter()
                            .any(|(key, entry)| key == parent && entry.present)
                    })
            }
            _ => matches!(status, Status::Free | Status::Grown),
        };
        if !fits {
            self.rendezvous = None;
            output.pairing_end = Some(PairingEnd::Failed);
            return;
        }
        if tie == Some(Tie::Spouse) && status == Status::Nest {
            self.leave_burrow(now, output);
        }
        let parent_names: Vec<String> = parents
            .iter()
            .filter_map(|parent| members.iter().find(|(key, _)| key == parent))
            .map(|(_, entry)| entry.name.clone())
            .collect();
        let mut merged = Output::default();
        self.merge(members, from, now, &mut merged);
        if !self.members.is_present(&from) {
            // A departure of `from` known after its welcome: not married.
            return;
        }
        self.rendezvous = None;
        self.set_own(true, ms(now));
        output.members_changed = true;
        let text = family_name
            .map(|text| protocol::kept_name(&text))
            .filter(|text| !text.is_empty());
        match tie {
            Some(Tie::Spouse) => {
                // The proposer's name, until its record says when.
                self.marry(from, text.map(|text| FamilyName { text, at: 0 }), now);
            }
            Some(Tie::Kit) => {
                self.own.family.get_or_insert_default().parents =
                    parents.iter().map(PublicKey::to_hex).collect();
                let lineage = self.own.lineage.get_or_insert_default();
                lineage.born = Some(Birth {
                    parents: parent_names,
                    family: text.unwrap_or_default(),
                    grandparents: grandparents
                        .iter()
                        .map(|name| protocol::kept_name(name))
                        .take(MAX_GRANDPARENTS)
                        .collect(),
                });
            }
            _ => {}
        }
        let (effect, end) = tied(tie);
        output.pairing_end = Some(end);
        output.effects.push(effect);
        let recipients = self.recipients();
        self.state(&recipients, now, output);
        self.settle(now, output);
    }

    /// A crush answered by the proposer: kept if there is room and it is
    /// not of the family.
    fn crush_answered(
        &mut self,
        from: PublicKey,
        name: String,
        family: String,
        now: u64,
        output: &mut Output,
    ) {
        self.rendezvous = None;
        if self.members.is_present(&from) {
            output.pairing_end = Some(PairingEnd::Kin);
            return;
        }
        let name = protocol::kept_name(&name);
        let family = protocol::kept_name(&family);
        if self.crushes.add(from, name, family, now) {
            output.crushes_changed = true;
        } else if !self.crushes.is_crush(&from) {
            output.pairing_end = Some(PairingEnd::Crushes);
            return;
        }
        let (left, right) = self.ears.unwrap_or((0, 0));
        output.effects.push(Effect::Frisson { left, right });
        output.pairing_end = Some(PairingEnd::Crush);
    }
}

/// What a pairing that made `tie` plays, and how it ends for the row:
/// the ceremony for a couple (or a member of a simple family, no tie), the
/// lullaby for a birth.
fn tied(tie: Option<Tie>) -> (Effect, PairingEnd) {
    match tie {
        Some(Tie::Kit) => (Effect::Lullaby, PairingEnd::Born),
        _ => (Effect::Ceremony, PairingEnd::Done),
    }
}

/// The clear content of the own record of this rabbit as saved (its own
/// part with it), within [`MAX_RECORD`] bytes: its oldest kits go first,
/// then the oldest children of its lineage, then the rabbits it left or
/// stopped waiting for (never seen but with long names everywhere).
fn fitted(mut record: Record) -> String {
    loop {
        let payload = protocol::to_json(&record).unwrap_or_default();
        if payload.len() <= MAX_RECORD {
            return payload;
        }
        let own = record.own.as_mut();
        let lineage = record.lineage.as_mut();
        if let Some(own) = own.filter(|own| !own.children.is_empty()) {
            own.children.remove(0);
        } else if let Some(lineage) = lineage.filter(|lineage| !lineage.children.is_empty()) {
            lineage.children.remove(0);
        } else if let Some(own) = record
            .own
            .as_mut()
            .filter(|own| !own.left_behind.is_empty() || !own.forgotten.is_empty())
        {
            own.left_behind.clear();
            own.forgotten.clear();
        } else {
            // The family part alone holds within its bounds (7 kits, 2
            // parents, names of 40 characters): never reached.
            return payload;
        }
    }
}

/// The names of the parents of the author of `record`.
fn born_parents(record: &Record) -> Vec<String> {
    record
        .lineage
        .as_ref()
        .and_then(|lineage| lineage.born.as_ref())
        .map(|born| born.parents.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::warren::pairing::rendezvous;

    const NOW: u64 = 1_800_000_000;

    fn rabbit(name: &str) -> Family {
        Family::new(
            Keys::generate(),
            name.to_owned(),
            Members::new(),
            (None, 0),
            0,
            NOW,
            Budget::default(),
        )
    }

    /// Delivers `events` to `family` at `now`; returns the merged outputs.
    fn deliver(family: &mut Family, events: &[Event], now: u64) -> Output {
        let mut all = Output::default();
        for event in events {
            all.absorb(family.received(event, now));
        }
        all
    }

    /// The state published by `output` (the only way of the ears and of
    /// the members), as a slice to deliver.
    fn state(output: &Output) -> anyhow::Result<Vec<Event>> {
        Ok(vec![
            output
                .state
                .clone()
                .ok_or_else(|| anyhow::anyhow!("no state"))?,
        ])
    }

    /// `family` accepts the code of `key`; its subscription is ready at
    /// once: its request.
    fn accept(family: &mut Family, key: Keys, now: u64) -> Output {
        let started = family.start_pairing(Role::Accept, Intent::Marry, key, now + CODE_SECS, now);
        assert!(started.publish.is_empty(), "the request waits");
        family.pairing_ready(now)
    }

    /// `proposer` gives a code, `joiner` accepts it: both families joined.
    /// The code a rabbit gives to grow its family: a couple (1.17)
    /// welcomes a kit, anyone else marries.
    fn intent_of(proposer: &Family) -> Intent {
        if proposer.status() == Status::Founder {
            Intent::Kit
        } else {
            Intent::Marry
        }
    }

    fn marry(
        proposer: &mut Family,
        joiner: &mut Family,
        code: &str,
        now: u64,
    ) -> anyhow::Result<Output> {
        let key = rendezvous(code)?;
        let intent = intent_of(proposer);
        let _ = proposer.start_pairing(Role::Propose, intent, key.clone(), now + CODE_SECS, now);
        let join = accept(joiner, key, now);
        assert_eq!(join.publish.len(), 1);
        let answer = deliver(proposer, &join.publish, now);
        let joined = [Some(PairingEnd::Done), Some(PairingEnd::Born)];
        assert!(
            joined.contains(&answer.pairing_end),
            "{:?}",
            answer.pairing_end
        );
        let welcomed = deliver(joiner, &answer.publish, now);
        assert!(
            joined.contains(&welcomed.pairing_end),
            "{:?}",
            welcomed.pairing_end
        );
        Ok(answer)
    }

    #[test]
    fn marriage_then_ears_and_wink() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        assert_eq!(anis.others(), vec![bao.public_key()]);
        assert_eq!(bao.others(), vec![anis.public_key()]);
        assert!(bao.pairing().is_none());
        // Ears of Anis: Bao follows, with the sound.
        let moved = anis.ears_moved(4, 10, NOW * 1000 + 5);
        assert!(moved.publish.is_empty(), "one channel: the state");
        let got = deliver(&mut bao, &state(&moved)?, NOW);
        assert_eq!(
            got.effects,
            vec![Effect::Ears {
                left: 4,
                right: 10,
                sound: true
            }]
        );
        // The same state from a second relay moves nothing more.
        assert!(
            deliver(&mut bao, &state(&moved)?, NOW + 1)
                .effects
                .is_empty()
        );
        let wink = bao.pressed(NOW * 1000 + 9);
        assert_eq!(
            deliver(&mut anis, &wink.publish, NOW).effects,
            vec![Effect::Wink]
        );
        Ok(())
    }

    #[test]
    fn older_ears_are_ignored() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let first = anis.ears_moved(1, 1, NOW * 1000 + 100);
        let second = anis.ears_moved(2, 2, NOW * 1000 + 200);
        // Same second, delivered in the reverse order: only the last counts.
        let got = deliver(&mut bao, &state(&second)?, NOW);
        assert_eq!(got.effects.len(), 1);
        let got = deliver(&mut bao, &state(&first)?, NOW);
        assert!(got.effects.is_empty());
        assert_eq!(bao.ears().0, Some((2, 2)));
        Ok(())
    }

    #[test]
    fn strangers_and_replays_are_refused() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut eve) = (rabbit("Anis"), rabbit("Bao"), rabbit("Eve"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Eve is not of the family: her signal to Bao is refused.
        let mut fake = rabbit("faux");
        let _ = marry(&mut eve, &mut fake, "pomme-lune-violon-tambour", NOW)?;
        let foreign = eve.ears_moved(9, 9, NOW * 1000);
        let mut to_bao = state(&foreign)?;
        // Eve's members are Eve and the fake rabbit: rebuild for Bao.
        let (content, tags) = protocol::seal(
            &eve.keys,
            &[bao.public_key()],
            &protocol::to_json(Signal::Wink)?,
        )?;
        to_bao.push(
            EventBuilder::new(protocol::kind(KIND_SIGNAL), content)
                .tags(tags)
                .finalize(&eve.keys)?,
        );
        let got = deliver(&mut bao, &to_bao, NOW);
        assert!(got.effects.is_empty());
        assert!(got.refused.contains(&Refusal::Stranger));
        // Replay of a real state: refused the second time.
        let moved = anis.ears_moved(5, 5, NOW * 1000 + 50);
        assert_eq!(deliver(&mut bao, &state(&moved)?, NOW).effects.len(), 1);
        let again = deliver(&mut bao, &state(&moved)?, NOW + 10);
        assert_eq!(again.refused, vec![Refusal::Seen]);
        // A wink of Anis replayed much later by a relay (its time is
        // checked).
        let late = anis.pressed(NOW * 1000 + 60);
        let got = deliver(&mut bao, &late.publish, NOW + WINDOW_PAST_SECS + 5);
        assert_eq!(got.refused, vec![Refusal::Stale]);
        Ok(())
    }

    #[test]
    fn code_serves_once() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut eve) = (rabbit("Anis"), rabbit("Bao"), rabbit("Eve"));
        let key = rendezvous("carotte-lune-violon-tambour")?;
        let _ = anis.start_pairing(
            Role::Propose,
            Intent::Marry,
            key.clone(),
            NOW + CODE_SECS,
            NOW,
        );
        let bao_join = accept(&mut bao, key.clone(), NOW);
        let first = deliver(&mut anis, &bao_join.publish, NOW);
        assert_eq!(first.pairing_end, Some(PairingEnd::Done));
        // Bao asks again (answer lost): the same welcome, no second ceremony.
        let again = bao.tick(NOW + JOIN_EVERY_SECS);
        assert_eq!(again.publish.len(), 1);
        let second = deliver(&mut anis, &again.publish, NOW + JOIN_EVERY_SECS);
        assert_eq!(second.publish.len(), 1);
        assert!(second.effects.is_empty());
        // Eve with the same code, after: nothing.
        let eve_join = accept(&mut eve, key, NOW + 30);
        let third = deliver(&mut anis, &eve_join.publish, NOW + 30);
        assert!(third.publish.is_empty());
        assert_eq!(anis.others(), vec![bao.public_key()]);
        // A welcome addressed to Bao is not for Eve.
        let to_eve = deliver(&mut eve, &first.publish, NOW + 30);
        assert!(to_eve.pairing_end.is_none());
        assert!(eve.others().is_empty());
        Ok(())
    }

    #[test]
    fn wrong_code_or_expired() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = anis.start_pairing(
            Role::Propose,
            Intent::Marry,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + CODE_SECS,
            NOW,
        );
        let join = accept(&mut bao, rendezvous("carotte-lune-violon-tamis")?, NOW);
        let got = deliver(&mut anis, &join.publish, NOW);
        assert_eq!(got.refused, vec![Refusal::Stranger]);
        assert_eq!(
            anis.tick(NOW + CODE_SECS).pairing_end,
            Some(PairingEnd::Expired)
        );
        assert!(anis.pairing().is_none());
        assert_eq!(
            bao.tick(NOW + CODE_SECS).pairing_end,
            Some(PairingEnd::Expired)
        );
        // The row cannot give more than ten minutes.
        let mut carol = rabbit("Carol");
        let _ = carol.start_pairing(
            Role::Propose,
            Intent::Marry,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + 86_400,
            NOW,
        );
        assert_eq!(
            carol.tick(NOW + CODE_SECS).pairing_end,
            Some(PairingEnd::Expired)
        );
        Ok(())
    }

    /// A small choreography: the nose pink, then off.
    fn little_dance() -> nabchor::Choreography {
        serde_json::from_value(serde_json::json!({
            "tempo_ms": 100,
            "steps": [{"ticks": 5, "leds": {"nose": "#ff4fa3"}}, {"ticks": 5, "leds": {"nose": "off"}}]
        }))
        .unwrap_or_else(|_| unreachable!())
    }

    /// The p tags of `event`.
    fn recipients(event: &Event) -> Vec<PublicKey> {
        event.tags.public_keys().collect()
    }

    /// « Je pense à toi » to one member reaches her alone (her key only in
    /// the event); to the family, every other member; to a key out of the
    /// family, nothing is published.
    #[test]
    fn gift_to_one_member_or_to_all() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let answer = marry(&mut bao, &mut carol, "pomme-lune-violon-tambour", NOW + 60)?;
        let _ = deliver(&mut anis, &state(&answer)?, NOW + 60);
        let to_bao = anis.give(&Signal::Thinking, Some(bao.public_key()), NOW + 61);
        assert_eq!(to_bao.publish.len(), 1);
        assert_eq!(recipients(&to_bao.publish[0]), vec![bao.public_key()]);
        assert_eq!(
            deliver(&mut bao, &to_bao.publish, NOW + 61).effects,
            vec![Effect::Thinking]
        );
        // Carol has no part of it (a relay that sends it anyway).
        let got = deliver(&mut carol, &to_bao.publish, NOW + 61);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Unreadable]);
        let to_all = anis.give(&Signal::Thinking, None, NOW + 62);
        let mut all = recipients(&to_all.publish[0]);
        all.sort_unstable();
        assert_eq!(all, anis.others());
        let stranger = Keys::generate().public_key();
        assert!(
            anis.give(&Signal::Thinking, Some(stranger), NOW + 63)
                .publish
                .is_empty()
        );
        assert!(
            rabbit("Seul")
                .give(&Signal::Thinking, None, NOW)
                .publish
                .is_empty()
        );
        Ok(())
    }

    /// The greeting of the Rabbit Day (1.20): played by each member, once
    /// in twenty hours whoever sends it (a family that greets all at once),
    /// counted with the gifts; answered by nothing (no loop); refused from
    /// a crush.
    #[test]
    fn rabbit_day_greeted_once() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let answer = marry(&mut bao, &mut carol, "pomme-lune-violon-tambour", NOW + 60)?;
        let _ = deliver(&mut anis, &state(&answer)?, NOW + 60);
        let day = NOW + 3600;
        let from_anis = anis.give(&Signal::RabbitDay, None, day);
        assert_eq!(from_anis.publish.len(), 1, "one event for the family");
        let got = deliver(&mut bao, &from_anis.publish, day);
        assert_eq!(got.effects, vec![Effect::RabbitDay]);
        assert!(got.publish.is_empty() && got.state.is_none(), "no answer");
        assert_eq!(
            deliver(&mut carol, &from_anis.publish, day).effects,
            vec![Effect::RabbitDay]
        );
        // Carol greets too: Bao danced already, Anis not yet.
        let from_carol = carol.give(&Signal::RabbitDay, None, day + 5);
        let got = deliver(&mut bao, &from_carol.publish, day + 5);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Flood]);
        assert_eq!(
            deliver(&mut anis, &from_carol.publish, day + 5).effects,
            vec![Effect::RabbitDay]
        );
        // A gift of Carol is not held by the greeting refused…
        let gift = carol.give(&Signal::Thinking, Some(bao.public_key()), day + 70);
        assert_eq!(
            deliver(&mut bao, &gift.publish, day + 70).effects,
            vec![Effect::Thinking]
        );
        // … nor the next Day by this one.
        let later = day + protocol::RABBIT_DAY_EVERY_SECS;
        let next = carol.give(&Signal::RabbitDay, None, later);
        assert_eq!(
            deliver(&mut bao, &next.publish, later).effects,
            vec![Effect::RabbitDay]
        );
        Ok(())
    }

    /// A crush does not greet: refused, as everything but its meeting.
    #[test]
    fn rabbit_day_not_from_a_crush() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = propose(
            &mut anis,
            &mut bao,
            Intent::Crush,
            "carotte-lune-violon-tambour",
            NOW,
        )?;
        let mut greeting = Output::default();
        anis.signal(
            &Signal::RabbitDay,
            &[bao.public_key()],
            NOW + 60,
            &mut greeting,
        );
        let got = deliver(&mut bao, &greeting.publish, NOW + 60);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Unreadable]);
        // The family of nobody: nothing goes.
        assert!(
            anis.give(&Signal::RabbitDay, None, NOW + 61)
                .publish
                .is_empty()
        );
        Ok(())
    }

    /// A choreography sent is played once, checked first; replayed, too
    /// old, or too long to send, it is not.
    #[test]
    fn choreography_sent_played_once() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let dance = Signal::Dance {
            choreography: little_dance(),
        };
        let sent = anis.give(&dance, Some(bao.public_key()), NOW + 1);
        assert_eq!(
            deliver(&mut bao, &sent.publish, NOW + 1).effects,
            vec![Effect::Dance(little_dance())]
        );
        // The same event from a second relay, or replayed: once.
        let again = deliver(&mut bao, &sent.publish, NOW + 2);
        assert!(again.effects.is_empty());
        assert_eq!(again.refused, vec![Refusal::Seen]);
        // An old gift kept by a relay and given later: refused.
        let old = anis.give(&dance, Some(bao.public_key()), NOW + 3);
        let late = deliver(&mut bao, &old.publish, NOW + 3 + WINDOW_PAST_SECS + 5);
        assert_eq!(late.refused, vec![Refusal::Stale]);
        // A choreography a member could not have made (a tempo of 5 ms).
        let mut wrong = little_dance();
        wrong.tempo_ms = 5;
        let (content, tags) = protocol::seal(
            &anis.keys,
            &[bao.public_key()],
            &protocol::to_json(Signal::Dance {
                choreography: wrong,
            })?,
        )?;
        let forged = EventBuilder::new(protocol::kind(KIND_SIGNAL), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(NOW + 4))
            .finalize(&anis.keys)?;
        let got = deliver(&mut bao, &[forged], NOW + 4);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Unreadable]);
        // Too long to send: nothing goes.
        let mut long = little_dance();
        long.steps = vec![long.steps[0].clone(); nabchor::chor::MAX_STEPS];
        let long = Signal::Dance { choreography: long };
        assert!(long.clear().is_none());
        assert!(anis.give(&long, None, NOW + 5).publish.is_empty());
        Ok(())
    }

    /// One gift a minute of each member is played, the wink always; a
    /// dance of more than a minute, never.
    #[test]
    fn gifts_limited_per_member() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let to_bao = Some(bao.public_key());
        // Three minutes (two steps of 90 ticks of one second): refused,
        // and it does not count as the gift of the minute.
        let mut long = little_dance();
        long.tempo_ms = 1000;
        long.steps[0].ticks = 90;
        long.steps[1].ticks = 90;
        long.check()?;
        let long = Signal::Dance { choreography: long };
        assert!(long.clear().is_none());
        assert!(anis.give(&long, to_bao, NOW + 1).publish.is_empty());
        // Sent anyway (a rabbit of another program): refused.
        let (content, tags) =
            protocol::seal(&anis.keys, &[bao.public_key()], &protocol::to_json(long)?)?;
        let forged = EventBuilder::new(protocol::kind(KIND_SIGNAL), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(NOW + 1))
            .finalize(&anis.keys)?;
        let got = deliver(&mut bao, &[forged], NOW + 1);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Unreadable]);
        let first = anis.give(&Signal::Thinking, to_bao, NOW + 2);
        assert_eq!(
            deliver(&mut bao, &first.publish, NOW + 2).effects,
            vec![Effect::Thinking]
        );
        let second = anis.give(&Signal::Thinking, to_bao, NOW + 30);
        let got = deliver(&mut bao, &second.publish, NOW + 30);
        assert!(got.effects.is_empty());
        assert_eq!(got.refused, vec![Refusal::Flood]);
        let dance = Signal::Dance {
            choreography: little_dance(),
        };
        let got = deliver(
            &mut bao,
            &anis.give(&dance, to_bao, NOW + 31).publish,
            NOW + 31,
        );
        assert_eq!(got.refused, vec![Refusal::Flood]);
        // The wink is free.
        let wink = anis.pressed(ms(NOW + 32));
        assert_eq!(
            deliver(&mut bao, &wink.publish, NOW + 32).effects,
            vec![Effect::Wink]
        );
        // A minute later, a gift again.
        let later = anis.give(&dance, to_bao, NOW + 62);
        assert_eq!(
            deliver(&mut bao, &later.publish, NOW + 62).effects,
            vec![Effect::Dance(little_dance())]
        );
        Ok(())
    }

    /// A choreography written compact by another program fits a signal,
    /// but would not fit once written again as nabz keeps it (each step
    /// with its `leds` and `ears`): refused, as one too long to be sent.
    #[test]
    fn offer_compact_refused() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let steps = vec![r#"{"ticks":1}"#; 400].join(",");
        let clear = format!(
            r#"{{"v":1,"type":"choreography","title":"Fête","choreography":{{"tempo_ms":100,"steps":[{steps}]}}}}"#
        );
        assert!(clear.len() <= protocol::MAX_SIGNAL);
        let event = forged(&anis, &bao, &clear, NOW + 1)?;
        let got = deliver(&mut bao, &[event], NOW + 1);
        assert!(got.offers.is_empty());
        assert_eq!(got.refused, vec![Refusal::Unreadable]);
        // Every offer kept fits the column (MAX_SIGNAL).
        let sent = anis.give(
            &Signal::Offer(Offer::Choreography {
                title: "Fête".to_owned(),
                choreography: little_dance(),
            }),
            Some(bao.public_key()),
            NOW + 62,
        );
        let got = deliver(&mut bao, &sent.publish, NOW + 62);
        for (_, offer) in &got.offers {
            assert!(protocol::offer_payload(offer).is_some());
        }
        assert_eq!(got.offers.len(), 1);
        Ok(())
    }

    /// An event of `from` to `to` carrying `clear` as it is (a rabbit of
    /// another program, or a later version), at `now`.
    fn forged(from: &Family, to: &Family, clear: &str, now: u64) -> anyhow::Result<Event> {
        let (content, tags) = protocol::seal(&from.keys, &[to.public_key()], clear)?;
        Ok(EventBuilder::new(protocol::kind(KIND_SIGNAL), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(now))
            .finalize(&from.keys)?)
    }

    /// An offer (1.16) is kept, no effect played (the service winks once it
    /// is saved); invalid, to the local network, or a kind unknown, it is
    /// refused; it counts with the gifts of the minute.
    #[test]
    fn offers_kept_checked_and_counted() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let radio = |url: &str| {
            Signal::Offer(Offer::Radio {
                name: "FIP".to_owned(),
                url: url.to_owned(),
            })
        };
        let sent = anis.give(
            &radio("https://radio.example.org/fip.mp3"),
            Some(bao.public_key()),
            NOW + 1,
        );
        let got = deliver(&mut bao, &sent.publish, NOW + 1);
        assert!(got.effects.is_empty() && got.refused.is_empty());
        assert_eq!(
            got.offers,
            vec![(
                anis.public_key(),
                Offer::Radio {
                    name: "FIP".to_owned(),
                    url: "https://radio.example.org/fip.mp3".to_owned()
                }
            )]
        );
        // Within the minute: refused as a second gift.
        let second = anis.give(&Signal::Thinking, Some(bao.public_key()), NOW + 20);
        assert_eq!(
            deliver(&mut bao, &second.publish, NOW + 20).refused,
            vec![Refusal::Flood]
        );
        // Each a minute apart, from a rabbit that would send them: refused.
        let mut at = NOW + 61;
        for url in [
            "http://10.0.2.10/flux",
            "http://10.0.2.1/",
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://[::1]/",
            "http://[::ffff:c0a8:101]/",
            "http://169.254.1.1/",
            "https://user:secret@radio.example.org/",
            "ftp://radio.example.org/",
        ] {
            let clear = protocol::to_json(radio(url))?;
            let event = forged(&anis, &bao, &clear, at)?;
            let got = deliver(&mut bao, &[event], at);
            assert!(got.offers.is_empty(), "{url}");
            assert_eq!(got.refused, vec![Refusal::Unreadable], "{url}");
            at += 61;
        }
        for clear in [
            r#"{"v":1,"type":"radio","name":"","url":"https://radio.example.org/"}"#,
            r#"{"v":1,"type":"radio","name":"F\u202eIP","url":"https://radio.example.org/"}"#,
            r#"{"v":1,"type":"book","id":0,"title":"x","language":"French"}"#,
            r#"{"v":1,"type":"radio","name":"FIP"}"#,
            r#"{"v":1,"type":"podcast","url":"https://podcast.example.org/rss"}"#,
            r#"{"v":1,"type":"radio","name":"FIP","url":"javascript:alert(1)"}"#,
            r#"{"v":1,"type":"radio","name":"FIP","url":"https://radio.example.org/a b"}"#,
            r#"{"v":1,"type":"webhook","url":"https://hooks.example.org/"}"#,
            r#"{"v":1,"type":"shutdown"}"#,
        ] {
            let event = forged(&anis, &bao, clear, at)?;
            let got = deliver(&mut bao, &[event], at);
            assert!(got.offers.is_empty(), "{clear}");
            assert_eq!(got.refused, vec![Refusal::Unreadable], "{clear}");
            at += 61;
        }
        // A book and a choreography, a minute apart.
        let book = Signal::Offer(Offer::Book {
            id: 47,
            title: "Les Misérables".to_owned(),
            language: "French".to_owned(),
        });
        let sent = anis.give(&book, Some(bao.public_key()), at);
        let got = deliver(&mut bao, &sent.publish, at);
        assert_eq!(got.offers.len(), 1);
        let dance = Signal::Offer(Offer::Choreography {
            title: "Fête".to_owned(),
            choreography: little_dance(),
        });
        let sent = anis.give(&dance, Some(bao.public_key()), at + 61);
        let got = deliver(&mut bao, &sent.publish, at + 61);
        assert!(matches!(
            got.offers.as_slice(),
            [(_, Offer::Choreography { .. })]
        ));
        Ok(())
    }

    #[test]
    fn third_member_and_departure() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Bao invites Carol: Anis learns it from Bao's state.
        let answer = marry(&mut bao, &mut carol, "pomme-lune-violon-tambour", NOW + 60)?;
        let got = deliver(&mut anis, &state(&answer)?, NOW + 60);
        assert_eq!(got.effects, vec![Effect::Ceremony]);
        assert_eq!(anis.others().len(), 2);
        assert_eq!(carol.others().len(), 2);
        // Anis's ears reach both.
        let moved = anis.ears_moved(3, 3, (NOW + 61) * 1000);
        for other in [&mut bao, &mut carol] {
            assert_eq!(deliver(other, &state(&moved)?, NOW + 61).effects.len(), 1);
        }
        // Carol leaves: the others are told, she is alone.
        let left = carol.leave(NOW + 120);
        assert_eq!(left.effects, vec![Effect::Farewell]);
        assert!(carol.others().is_empty());
        for other in [&mut anis, &mut bao] {
            let got = deliver(other, &state(&left)?, NOW + 120);
            assert_eq!(got.effects, vec![Effect::Farewell]);
            assert_eq!(other.others().len(), 1);
        }
        // A later signal of Carol is refused.
        let wink = {
            let (content, tags) = protocol::seal(
                &carol.keys,
                &[anis.public_key()],
                &protocol::to_json(Signal::Wink)?,
            )?;
            EventBuilder::new(protocol::kind(KIND_SIGNAL), content)
                .tags(tags)
                .custom_created_at(Timestamp::from_secs(NOW + 121))
                .finalize(&carol.keys)?
        };
        assert_eq!(
            deliver(&mut anis, &[wink], NOW + 121).refused,
            vec![Refusal::Stranger]
        );
        // Bao's older state (Carol still there), from another relay that
        // gives it again: refused, or too old to bring her back.
        let _ = deliver(&mut anis, &state(&answer)?, NOW + 122);
        assert_eq!(anis.others(), vec![bao.public_key()]);
        Ok(())
    }

    fn entry(name: &str, present: bool, at: u64) -> Entry {
        Entry {
            name: name.to_owned(),
            present,
            at,
        }
    }

    /// A state of `author` written by hand (a member that errs or lies).
    fn state_with(
        author: &Family,
        members: &Members,
        ears: Option<(u8, u8)>,
        ears_at: u64,
        made: u64,
    ) -> anyhow::Result<Event> {
        let state = State {
            v: protocol::VERSION,
            ears: ears.map(|(left, right)| [left, right]),
            ears_at,
            members: members.to_wire(),
        };
        let (content, tags) = protocol::seal(
            &author.keys,
            &author.others(),
            &serde_json::to_string(&state)?,
        )?;
        Ok(EventBuilder::new(protocol::kind(KIND_STATE), content)
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(made))
            .finalize(&author.keys)?)
    }

    /// Anis, Bao and Carol in one family, each knowing the two others.
    fn three() -> anyhow::Result<(Family, Family, Family)> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let answer = marry(&mut anis, &mut carol, "pomme-lune-violon-tambour", NOW + 10)?;
        let _ = deliver(&mut bao, &state(&answer)?, NOW + 10);
        for rabbit in [&anis, &bao, &carol] {
            assert_eq!(rabbit.others().len(), 2);
        }
        Ok((anis, bao, carol))
    }

    #[test]
    fn departure_only_from_its_owner() -> anyhow::Result<()> {
        let (anis, mut bao, mut carol) = three()?;
        // Anis says Bao left: nobody believes it, Bao the first.
        let mut lie = anis.members.clone();
        lie.set(bao.public_key(), entry("Bao", false, (NOW + 20) * 1000));
        let event = state_with(&anis, &lie, None, 0, NOW + 20)?;
        for rabbit in [&mut bao, &mut carol] {
            let _ = deliver(rabbit, std::slice::from_ref(&event), NOW + 20);
            assert_eq!(rabbit.others().len(), 2);
        }
        // Bao leaves by itself: everybody sees it.
        let mut anis = anis;
        let left = bao.leave(NOW + 30);
        for rabbit in [&mut anis, &mut carol] {
            let _ = deliver(rabbit, &state(&left)?, NOW + 30);
            assert_eq!(rabbit.others().len(), 1);
            assert!(!rabbit.members.is_present(&bao.public_key()));
        }
        Ok(())
    }

    #[test]
    fn at_from_the_future_is_bounded() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = three()?;
        // Anis writes Bao present for ever: Carol does not take it.
        let mut lie = anis.members.clone();
        lie.set(bao.public_key(), entry("Bao", true, u64::MAX));
        let event = state_with(&anis, &lie, None, 0, NOW + 20)?;
        let _ = deliver(&mut carol, &[event], NOW + 20);
        assert!(
            carol
                .members
                .get(&bao.public_key())
                .is_some_and(|known| known.at < u64::MAX)
        );
        // Bao leaves later, with its ordinary clock: everybody sees it.
        let left = bao.leave(NOW + 30);
        for rabbit in [&mut anis, &mut carol] {
            let _ = deliver(rabbit, &state(&left)?, NOW + 30);
            assert!(!rabbit.members.is_present(&bao.public_key()));
        }
        Ok(())
    }

    #[test]
    fn future_ears_at_is_clamped() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Ears dated far after their event: not taken, nothing blocked.
        let event = state_with(&anis, &anis.members, Some((1, 1)), u64::MAX, NOW + 5)?;
        assert!(deliver(&mut bao, &[event], NOW + 5).effects.is_empty());
        let moved = anis.ears_moved(2, 3, (NOW + 6) * 1000);
        assert_eq!(deliver(&mut bao, &state(&moved)?, NOW + 6).effects.len(), 1);
        assert_eq!(bao.ears().0, Some((2, 3)));
        Ok(())
    }

    #[test]
    fn signing_never_goes_back_in_time() -> anyhow::Result<()> {
        // The last state was signed later than the clock says now (the
        // clock went back): the next ones are still later.
        let mut anis = Family::new(
            Keys::generate(),
            "Anis".to_owned(),
            Members::new(),
            (None, 0),
            NOW + 100,
            NOW,
            Budget::default(),
        );
        let mut bao = rabbit("Bao");
        let answer = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let mut last = NOW + 100;
        for output in [
            answer,
            anis.ears_moved(1, 2, NOW * 1000),
            anis.start(NOW),
            anis.rename("Anis la grande".to_owned(), NOW),
        ] {
            let made = state(&output)?[0].created_at.as_secs();
            assert!(made > last, "{made} > {last}");
            last = made;
        }
        Ok(())
    }

    #[test]
    fn departure_wins_with_a_late_clock() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Bao's clock is ten minutes behind the one of Anis, that wrote
        // its arrival: its departure still comes after.
        let left = bao.leave(NOW - 600);
        let _ = deliver(&mut anis, &state(&left)?, NOW + 1);
        assert!(anis.others().is_empty());
        Ok(())
    }

    #[test]
    fn rejoin_after_departure_with_skewed_clocks() -> anyhow::Result<()> {
        // Bao's clock is 20 s ahead of the one of Anis.
        const AHEAD: u64 = 20;
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let left = bao.leave(NOW + 10 + AHEAD);
        let _ = deliver(&mut anis, &state(&left)?, NOW + 10);
        assert!(anis.others().is_empty());
        // Married again a few seconds later, before the departure by the
        // clock of Anis: the arrival still wins, everywhere.
        let key = rendezvous("pomme-lune-violon-tambour")?;
        let _ = anis.start_pairing(
            Role::Propose,
            Intent::Marry,
            key.clone(),
            NOW + CODE_SECS,
            NOW + 12,
        );
        let join = accept(&mut bao, key, NOW + 12 + AHEAD);
        let answer = deliver(&mut anis, &join.publish, NOW + 12);
        assert_eq!(answer.pairing_end, Some(PairingEnd::Done));
        let welcomed = deliver(&mut bao, &answer.publish, NOW + 12 + AHEAD);
        assert_eq!(welcomed.pairing_end, Some(PairingEnd::Done));
        assert_eq!(anis.others(), vec![bao.public_key()]);
        assert_eq!(bao.others(), vec![anis.public_key()]);
        Ok(())
    }

    #[test]
    fn stranger_costs_no_verify() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let eve = Keys::generate();
        let budget = bao.gate.budget();
        // A stranger's state and wink, their signatures broken: refused as
        // strangers, before any signature is checked.
        for number in [KIND_STATE, KIND_SIGNAL] {
            let mut forged = EventBuilder::new(protocol::kind(number), "x")
                .custom_created_at(Timestamp::from_secs(NOW))
                .finalize(&eve)?;
            forged.content = "y".to_owned();
            assert_eq!(
                deliver(&mut bao, &[forged], NOW).refused,
                vec![Refusal::Stranger]
            );
        }
        assert_eq!(bao.gate.budget(), budget);
        // A gift wrap (a person's message: `crate::people`) is not the
        // warren's.
        let wrap = crate::nostr_hub::letters::wrap(&eve, &bao.public_key(), "coucou", NOW)?;
        assert!(!protocol::worth_reading(&wrap));
        assert_eq!(
            deliver(&mut bao, &[wrap], NOW).refused,
            vec![Refusal::Unreadable]
        );
        assert_eq!(bao.gate.budget(), budget);
        Ok(())
    }

    /// A state refused for want of budget (the gift wraps of strangers
    /// never take all of it: `people::postbox`) is not remembered, the
    /// relays are asked again.
    #[test]
    fn state_refused_for_want_of_budget_asked_again() -> anyhow::Result<()> {
        use crate::nostr_hub::gate::{Author, COSTLY_BURST};
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let at = NOW + 60;
        let moved = anis.ears_moved(3, 12, at * 1000);
        let taken = deliver(&mut bao, &state(&moved)?, at);
        assert!(taken.refused.is_empty(), "{:?}", taken.refused);
        assert!(taken.effects.contains(&Effect::Ears {
            left: 3,
            right: 12,
            sound: true
        }));
        // The whole budget spent: refused, asked again, taken a second later.
        let later = at + 10;
        bao.gate
            .spend(later, COSTLY_BURST, Author::Expected)
            .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        let moved = anis.ears_moved(5, 9, later * 1000);
        let refused = deliver(&mut bao, &state(&moved)?, later);
        assert_eq!(refused.refused, vec![Refusal::Flood]);
        assert!(refused.ask_again);
        let taken = deliver(&mut bao, &state(&moved)?, later + 1);
        assert!(taken.refused.is_empty() && taken.ears_changed);
        Ok(())
    }

    /// The clock goes back ten minutes after the start: no subscription asks
    /// for events after the present.
    #[test]
    fn backward_clock_jump_keeps_listening() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let back = NOW - 600;
        let _ = anis.start(back);
        for (id, filter) in anis.subscriptions() {
            assert!(
                filter.since.is_none_or(|since| since.as_secs() <= back),
                "{id}"
            );
        }
        Ok(())
    }

    /// Delivers `first` to `rabbits` as relays would (a state or a wink to
    /// the rabbits of its `p` tags, a pairing message to all), then what
    /// they publish in turn, until nothing more; returns the refusals that
    /// show a fault (unreadable).
    fn bus(rabbits: &mut [&mut Family], first: Vec<Event>, now: u64) -> Vec<Refusal> {
        let mut queue: std::collections::VecDeque<Event> = first.into();
        let mut faults = Vec::new();
        let mut delivered = 0;
        while let Some(event) = queue.pop_front() {
            delivered += 1;
            assert!(delivered < 10_000, "the rabbits never stop");
            let to: Vec<PublicKey> = event.tags.public_keys().collect();
            for rabbit in rabbits.iter_mut() {
                let pairing = event.kind == protocol::kind(KIND_PAIRING);
                if event.pubkey == rabbit.me || !(pairing || to.contains(&rabbit.me)) {
                    continue;
                }
                let output = rabbit.received(&event, now);
                queue.extend(output.publish);
                queue.extend(output.state);
                faults.extend(
                    output
                        .refused
                        .into_iter()
                        .filter(|refusal| *refusal == Refusal::Unreadable),
                );
            }
        }
        faults
    }

    /// Anis and `count - 1` rabbits married by Anis, all knowing the others.
    fn family_of(count: usize) -> anyhow::Result<Vec<Family>> {
        let mut rabbits = vec![rabbit("Anis")];
        for index in 1..count {
            let mut other = rabbit(&format!("Lapin {index}"));
            let code = format!(
                "pomme-lune-violon-{}",
                "abcdefgh".get(..index).unwrap_or("a")
            );
            let answer = marry(&mut rabbits[0], &mut other, &code, NOW)?;
            rabbits.push(other);
            let mut all: Vec<&mut Family> = rabbits.iter_mut().collect();
            assert!(bus(&mut all, state(&answer)?, NOW).is_empty());
            rabbits[0].cancel_pairing();
        }
        for rabbit in &rabbits {
            assert_eq!(rabbit.others().len(), count - 1);
        }
        Ok(rabbits)
    }

    #[test]
    fn full_family_answers_full() -> anyhow::Result<()> {
        let mut rabbits = family_of(MAX_MEMBERS)?;
        let anis = &mut rabbits[0];
        let key = rendezvous("carotte-lune-violon-tambour")?;
        let mut last = rabbit("Neuvième");
        let intent = intent_of(anis);
        let _ = anis.start_pairing(Role::Propose, intent, key.clone(), NOW + CODE_SECS, NOW);
        let join = accept(&mut last, key, NOW);
        let got = deliver(anis, &join.publish, NOW);
        assert_eq!(got.pairing_end, Some(PairingEnd::Full));
        assert_eq!(got.publish.len(), 1, "the answer: full");
        assert_eq!(anis.members.present_count(), MAX_MEMBERS);
        let told = deliver(&mut last, &got.publish, NOW);
        assert_eq!(told.pairing_end, Some(PairingEnd::Full));
        assert!(last.pairing().is_none() && last.others().is_empty());
        // Asked again (the answer lost): the same answer, the end once.
        let again = deliver(anis, &join.publish[..0], NOW);
        assert!(again.pairing_end.is_none());
        let mut other = rabbit("Dixième");
        let join = accept(
            &mut other,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + 1,
        );
        let got = deliver(anis, &join.publish, NOW + 1);
        assert_eq!((got.pairing_end, got.publish.len()), (None, 1));
        assert_eq!(anis.tick(NOW + CODE_SECS).pairing_end, None);
        Ok(())
    }

    #[test]
    fn two_simultaneous_invitations_cap_at_eight() -> anyhow::Result<()> {
        let mut rabbits = family_of(MAX_MEMBERS - 1)?;
        // Anis invites X, and Lapin 1 invites Y, at the same time: each
        // sees a family of seven.
        let (mut x, mut y) = (rabbit("X"), rabbit("Y"));
        let (code_x, code_y) = (
            rendezvous("carotte-x-violon-a")?,
            rendezvous("carotte-y-violon-a")?,
        );
        for (rabbit, code) in rabbits.iter_mut().zip([&code_x, &code_y]) {
            let intent = intent_of(rabbit);
            let _ = rabbit.start_pairing(
                Role::Propose,
                intent,
                code.clone(),
                NOW + CODE_SECS,
                NOW + 5,
            );
        }
        let mut first = accept(&mut x, code_x, NOW + 5).publish;
        first.extend(accept(&mut y, code_y, NOW + 5).publish);
        let mut all: Vec<&mut Family> = rabbits.iter_mut().collect();
        all.push(&mut x);
        all.push(&mut y);
        assert_eq!(bus(&mut all, first, NOW + 5), Vec::new());
        // Eight everywhere, the same eight; the ninth alone again.
        let inside: Vec<&&mut Family> = all.iter().filter(|r| !r.others().is_empty()).collect();
        assert_eq!(inside.len(), MAX_MEMBERS);
        let family = inside[0].members.admitted();
        for rabbit in &inside {
            assert_eq!(rabbit.members.admitted(), family);
            assert!(rabbit.members.present_count() <= MAX_MEMBERS);
        }
        Ok(())
    }

    #[test]
    fn concurrent_newcomers_learn_each_other() -> anyhow::Result<()> {
        let mut rabbits = family_of(3)?;
        // Anis invites X while Lapin 1 invites Y: X and Y were told of
        // nobody but their host, they learn each other from the states.
        let (mut x, mut y) = (rabbit("X"), rabbit("Y"));
        let (code_x, code_y) = (
            rendezvous("carotte-x-violon-a")?,
            rendezvous("carotte-y-violon-a")?,
        );
        for (rabbit, code) in rabbits.iter_mut().zip([&code_x, &code_y]) {
            let intent = intent_of(rabbit);
            let _ = rabbit.start_pairing(
                Role::Propose,
                intent,
                code.clone(),
                NOW + CODE_SECS,
                NOW + 5,
            );
        }
        let mut first = accept(&mut x, code_x, NOW + 5).publish;
        first.extend(accept(&mut y, code_y, NOW + 5).publish);
        let mut all: Vec<&mut Family> = rabbits.iter_mut().collect();
        all.push(&mut x);
        all.push(&mut y);
        assert_eq!(bus(&mut all, first, NOW + 5), Vec::new());
        for rabbit in &all {
            assert_eq!(rabbit.others().len(), 4, "{}", rabbit.name);
        }
        Ok(())
    }

    #[test]
    fn state_republished_for_newcomer() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let moved = bao.ears_moved(3, 4, NOW * 1000 + 1);
        let _ = deliver(&mut anis, &state(&moved)?, NOW);
        // Anis welcomes Carol; Bao learns it from the state of Anis and
        // publishes its own again, readable by Carol (its ears with it).
        let answer = marry(&mut anis, &mut carol, "pomme-lune-violon-tambour", NOW + 10)?;
        let got = deliver(&mut bao, &state(&answer)?, NOW + 10);
        let again = state(&got)?;
        assert!(again[0].tags.public_keys().any(|key| key == carol.me));
        let read = deliver(&mut carol, &again, NOW + 10);
        assert!(read.refused.is_empty());
        assert_eq!(carol.others().len(), 2);
        // Nothing new for Bao: no state again (no endless echo).
        let echo = deliver(&mut bao, &state(&read).unwrap_or_default(), NOW + 10);
        assert!(echo.state.is_none());
        Ok(())
    }

    #[test]
    fn ghost_after_tombstone_expiry() -> anyhow::Result<()> {
        let (mut anis, mut bao, carol) = three()?;
        // Carol away; Bao leaves; a month and more later, Anis forgot it.
        let carol_old_state = {
            let mut output = Output::default();
            let mut carol = carol;
            let others = carol.others();
            carol.state(&others, NOW + 15, &mut output);
            state(&output)?
        };
        let left = bao.leave(NOW + 20);
        let _ = deliver(&mut anis, &state(&left)?, NOW + 20);
        let later = NOW + 20 + protocol::TOMBSTONE_SECS + 60;
        anis.members.forget_old(ms(later));
        assert!(anis.members.get(&bao.public_key()).is_none());
        // Carol comes back with her old state (Bao in it): no ghost.
        let _ = deliver(&mut anis, &carol_old_state, later);
        assert!(!anis.members.is_present(&bao.public_key()));
        assert_eq!(anis.others().len(), 1);
        Ok(())
    }

    /// The ears asked by a person (`crate::people`): moved here, with the
    /// sound, and on the other rabbits, as by hand.
    #[test]
    fn ears_asked_by_a_person() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let asked = anis.ears_asked(2, 14, (NOW + 5) * 1000);
        let moved = Effect::Ears {
            left: 2,
            right: 14,
            sound: true,
        };
        assert_eq!(asked.effects, vec![moved.clone()]);
        assert!(asked.ears_changed);
        let read = deliver(&mut bao, &state(&asked)?, NOW + 6);
        assert_eq!(read.effects, vec![moved]);
        assert!(anis.ears_asked(2, 17, (NOW + 7) * 1000).effects.is_empty());
        Ok(())
    }

    #[test]
    fn state_brings_back_ears_and_members() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut carol) = (rabbit("Anis"), rabbit("Bao"), rabbit("Carol"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Carol joins through Anis while Bao is away (Bao misses the signal).
        let _ = marry(&mut anis, &mut carol, "pomme-lune-violon-tambour", NOW + 10)?;
        let moved = anis.ears_moved(7, 8, (NOW + 20) * 1000);
        // Bao comes back: reads Anis's state an hour later.
        let got = deliver(&mut bao, &state(&moved)?, NOW + 3600);
        assert!(got.effects.contains(&Effect::Ceremony));
        assert!(got.effects.contains(&Effect::Ears {
            left: 7,
            right: 8,
            sound: false
        }));
        assert_eq!(bao.others().len(), 2);
        Ok(())
    }

    #[test]
    fn join_waits_for_pairing_eose() -> anyhow::Result<()> {
        let mut bao = rabbit("Bao");
        let key = rendezvous("carotte-lune-violon-tambour")?;
        let started = bao.start_pairing(
            Role::Accept,
            Intent::Marry,
            key.clone(),
            NOW + CODE_SECS,
            NOW,
        );
        assert!(started.publish.is_empty());
        assert!(bao.tick(NOW + 1).publish.is_empty(), "no request yet");
        // The relay has the subscription: the request goes, once.
        assert_eq!(bao.pairing_ready(NOW + 1).publish.len(), 1);
        assert!(bao.pairing_ready(NOW + 2).publish.is_empty());
        assert!(bao.tick(NOW + 2).publish.is_empty());
        assert_eq!(bao.tick(NOW + 1 + JOIN_EVERY_SECS).publish.len(), 1);
        // A relay that never says so: the request goes after a while.
        let mut carol = rabbit("Carol");
        let _ = carol.start_pairing(Role::Accept, Intent::Marry, key, NOW + CODE_SECS, NOW);
        assert!(carol.tick(NOW + READY_WAIT_SECS - 1).publish.is_empty());
        assert_eq!(carol.tick(NOW + READY_WAIT_SECS).publish.len(), 1);
        Ok(())
    }

    /// A rabbit in a family accepts a code (1.17): it knocks, and the
    /// proposer refuses a second marriage; both rows say why.
    #[test]
    fn a_married_rabbit_is_refused() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut cyr) = (rabbit("Anis"), rabbit("Bao"), rabbit("Cyr"));
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let (answer, answered) = propose(
            &mut cyr,
            &mut bao,
            Intent::Marry,
            "pomme-lune-violon-tambour",
            NOW + 1,
        )?;
        assert_eq!(answer.pairing_end, Some(PairingEnd::Married));
        assert_eq!(answered.pairing_end, Some(PairingEnd::Married));
        assert_eq!(bao.others(), vec![anis.public_key()]);
        assert!(cyr.others().is_empty());
        Ok(())
    }

    #[test]
    fn married_on_mastodon_english_names_crushes_restored() -> anyhow::Result<()> {
        let (mut anis, mut bao, mut cyr) = (rabbit("Anis"), rabbit("Bao"), rabbit("Cyr"));
        // Married on Mastodon: no code of marriage, given or taken.
        anis.set_married_on_mastodon(true);
        let started = anis.start_pairing(
            Role::Propose,
            Intent::Marry,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + CODE_SECS,
            NOW,
        );
        assert_eq!(started.pairing_end, Some(PairingEnd::Married));
        let (answer, _) = propose(
            &mut cyr,
            &mut anis,
            Intent::Marry,
            "pomme-lune-violon-tambour",
            NOW + 1,
        )?;
        assert_eq!(answer.pairing_end, Some(PairingEnd::Married));
        assert!(anis.others().is_empty());
        // In English, a name of the English list.
        bao.set_french(false);
        cyr.set_french(false);
        let _ = marry(&mut bao, &mut cyr, "radis-lune-violon-tambour", NOW + 2)?;
        let name = bao.family_name().map(|name| name.text).unwrap_or_default();
        assert!(
            nabpresence::warren::family_names(false).contains(&name.as_str()),
            "{name}"
        );
        // Saved rows beyond the bound: three at most.
        let saved = (0..5)
            .map(|index| Crush {
                key: Keys::generate().public_key(),
                name: format!("Béguin {index}"),
                family_name: String::new(),
                since: NOW,
                last_meadow: None,
                passed_at: None,
            })
            .collect();
        anis.restore_crushes(saved);
        assert_eq!(anis.crushes().len(), nabpresence::warren::MAX_CRUSHES);
        Ok(())
    }

    #[test]
    fn subscriptions_follow_the_family() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let alone = anis.subscriptions();
        assert_eq!(alone.keys().collect::<Vec<_>>(), vec!["signals"]);
        let _ = anis.start_pairing(
            Role::Propose,
            Intent::Marry,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + CODE_SECS,
            NOW,
        );
        assert!(anis.subscriptions().contains_key("pairing"));
        anis.cancel_pairing();
        let _ = marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let married = bao.subscriptions();
        assert!(married.contains_key("states"));
        assert!(!married.contains_key("pairing"));
        // The proposer keeps the code until its end (Bao may ask again),
        // then forgets it, without a second end for the row.
        assert!(anis.subscriptions().contains_key("pairing"));
        assert_eq!(anis.tick(NOW + CODE_SECS).pairing_end, None);
        assert!(!anis.subscriptions().contains_key("pairing"));
        Ok(())
    }

    // The marriage (1.17).

    const DAY: u64 = 24 * 3600;

    /// Every event of `output`: the others, the state, the record.
    fn events(output: &Output) -> Vec<Event> {
        output
            .publish
            .iter()
            .chain(&output.state)
            .chain(&output.record)
            .cloned()
            .collect()
    }

    /// `proposer` gives a code for `intent`, `asker` accepts it: the
    /// output of each.
    fn propose(
        proposer: &mut Family,
        asker: &mut Family,
        intent: Intent,
        code: &str,
        now: u64,
    ) -> anyhow::Result<(Output, Output)> {
        let key = rendezvous(code)?;
        let started =
            proposer.start_pairing(Role::Propose, intent, key.clone(), now + CODE_SECS, now);
        anyhow::ensure!(started.pairing_end.is_none(), "{:?}", started.pairing_end);
        let request = accept(asker, key, now);
        assert_eq!(request.publish.len(), 1);
        let answer = deliver(proposer, &request.publish, now);
        let answered = deliver(asker, &answer.publish, now);
        Ok((answer, answered))
    }

    /// Anis and Bao married, their records exchanged.
    fn couple(now: u64) -> anyhow::Result<(Family, Family)> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let (a, b) = propose(
            &mut anis,
            &mut bao,
            Intent::Marry,
            "carotte-lune-violon-tambour",
            now,
        )?;
        assert_eq!(
            (a.pairing_end, b.pairing_end),
            (Some(PairingEnd::Done), Some(PairingEnd::Done))
        );
        let _ = deliver(&mut bao, &events(&a), now);
        let back = deliver(&mut anis, &events(&b), now);
        let _ = deliver(&mut bao, &events(&back), now);
        Ok((anis, bao))
    }

    fn role(family: &Family, key: PublicKey) -> Option<FamilyRole> {
        family
            .roles()
            .into_iter()
            .find(|(member, _)| *member == key)
            .map(|(_, role)| role)
    }

    #[test]
    fn a_couple_with_its_name() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        assert_eq!(anis.spouse(), Some(bao.public_key()));
        assert_eq!(bao.spouse(), Some(anis.public_key()));
        assert_eq!(role(&anis, bao.public_key()), Some(FamilyRole::Spouse));
        assert_eq!(role(&anis, anis.public_key()), Some(FamilyRole::Me));
        let name = anis.family_name().map(|name| name.text);
        assert!(name.is_some());
        assert_eq!(bao.family_name().map(|name| name.text), name);
        assert_eq!(anis.wed_at(), Some(NOW * 1000));
        // Bao renames the family: Anis follows, with a pink wink.
        let renamed = bao.set_family_name("du Thym".to_owned(), NOW + 5);
        assert!(renamed.family_changed);
        let got = deliver(&mut anis, &events(&renamed), NOW + 5);
        assert!(got.effects.contains(&Effect::Wink));
        assert!(got.family_changed);
        assert_eq!(
            anis.family_name().map(|name| name.text),
            Some("du Thym".to_owned())
        );
        // The same name again: nothing.
        assert!(
            bao.set_family_name("du Thym".to_owned(), NOW + 6)
                .record
                .is_none()
        );
        // A wedding date in the future is refused.
        assert!(
            anis.set_wed_at(NOW * 1000 + 3_600_000, NOW)
                .record
                .is_none()
        );
        let dated = anis.set_wed_at(NOW * 1000 - DAY * 1000, NOW + 7);
        assert!(dated.family_changed);
        assert_eq!(anis.wed_at(), Some((NOW - DAY) * 1000));
        // Saved and read again: the same couple.
        let mut again = Family::new(
            anis.keys().clone(),
            "Anis".to_owned(),
            anis.members().clone(),
            (None, 0),
            0,
            NOW + 8,
            Budget::default(),
        );
        again.restore_records(anis.records());
        assert_eq!(again.spouse(), Some(bao.public_key()));
        assert_eq!(again.family_name(), anis.family_name());
        assert_eq!(again.wed_at(), anis.wed_at());
        // Restored: nothing new to sign.
        assert!(again.start(NOW + 8).record.is_none());
        Ok(())
    }

    #[test]
    fn a_kit_is_born_then_marries() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        let (mut cyr, mut dan) = (rabbit("Cyr"), rabbit("Dan"));
        let (a, c) = propose(
            &mut anis,
            &mut cyr,
            Intent::Kit,
            "pomme-lune-violon-tambour",
            NOW + 10,
        )?;
        assert_eq!(a.pairing_end, Some(PairingEnd::Born));
        assert_eq!(c.pairing_end, Some(PairingEnd::Born));
        assert!(a.effects.contains(&Effect::Lullaby) && c.effects.contains(&Effect::Lullaby));
        // Bao: the state first, then the record that says a birth.
        let b = deliver(&mut bao, &events(&a), NOW + 10);
        assert_eq!(b.effects, vec![Effect::Lullaby]);
        // Cyr's record, then the records of its parents.
        let _ = deliver(&mut anis, &events(&c), NOW + 11);
        let b2 = deliver(&mut bao, &events(&c), NOW + 11);
        let _ = deliver(&mut cyr, &events(&a), NOW + 11);
        let _ = deliver(&mut cyr, &events(&b), NOW + 11);
        let _ = deliver(&mut cyr, &events(&b2), NOW + 11);
        let cyr_key = cyr.public_key();
        assert_eq!(role(&anis, cyr_key), Some(FamilyRole::Kit));
        assert_eq!(role(&bao, cyr_key), Some(FamilyRole::Kit));
        assert_eq!(role(&cyr, anis.public_key()), Some(FamilyRole::Parent));
        assert_eq!(role(&cyr, bao.public_key()), Some(FamilyRole::Parent));
        assert_eq!(cyr.status(), Status::Nest);
        assert_eq!(
            cyr.family_name().map(|n| n.text),
            anis.family_name().map(|n| n.text)
        );
        // A kit cannot change the name of the family.
        assert!(
            cyr.set_family_name("des Radis".to_owned(), NOW + 12)
                .record
                .is_none()
        );
        // Cyr founds its own family with Dan: it leaves the burrow first.
        let (c2, d) = propose(
            &mut cyr,
            &mut dan,
            Intent::Marry,
            "poire-lune-violon-tambour",
            NOW + 20,
        )?;
        assert_eq!(c2.pairing_end, Some(PairingEnd::Done));
        assert_eq!(d.pairing_end, Some(PairingEnd::Done));
        assert_eq!(cyr.others(), vec![dan.public_key()]);
        assert_eq!(cyr.spouse(), Some(dan.public_key()));
        // Anis gets the departure state.
        let a3 = deliver(&mut anis, &c2.publish, NOW + 20);
        assert!(a3.effects.contains(&Effect::Farewell));
        assert_eq!(anis.others(), vec![bao.public_key()]);
        // Bao was away: Cyr's record alone says the departure (left_at).
        let record = c2.record.clone().ok_or_else(|| anyhow::anyhow!("record"))?;
        let b3 = deliver(&mut bao, std::slice::from_ref(&record), NOW + 30);
        assert!(b3.effects.contains(&Effect::Farewell), "{:?}", b3.effects);
        assert_eq!(bao.others(), vec![anis.public_key()]);
        // Anis reads it too (a kit followed): the marriage, a pink wink.
        let a4 = deliver(&mut anis, &[record], NOW + 30);
        assert!(a4.effects.contains(&Effect::Wink), "{:?}", a4.effects);
        assert!(anis.subscriptions().contains_key("lineage"));
        let lineage = anis.lineage();
        let child = lineage
            .iter()
            .find(|row| row.relation == nabpresence::warren::Relation::Child)
            .ok_or_else(|| anyhow::anyhow!("child"))?;
        assert_eq!(
            (child.name.as_str(), child.partner.as_str()),
            ("Cyr", "Dan")
        );
        assert!(child.left_burrow);
        // The family name of Cyr's new family is its own.
        assert!(cyr.family_name().is_some());
        Ok(())
    }

    #[test]
    fn a_birth_without_record_gets_the_ceremony() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        let mut cyr = rabbit("Cyr");
        let (a, _) = propose(
            &mut anis,
            &mut cyr,
            Intent::Kit,
            "pomme-lune-violon-tambour",
            NOW + 10,
        )?;
        let state = a.state.clone().ok_or_else(|| anyhow::anyhow!("state"))?;
        let b = deliver(&mut bao, &[state], NOW + 10);
        assert!(b.effects.is_empty(), "waits for the record");
        assert!(
            bao.tick(NOW + 10 + ARRIVAL_WAIT_SECS - 1)
                .effects
                .is_empty()
        );
        assert_eq!(
            bao.tick(NOW + 10 + ARRIVAL_WAIT_SECS).effects,
            vec![Effect::Ceremony]
        );
        Ok(())
    }

    #[test]
    fn no_adoption_no_kin() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        let mut cyr = rabbit("Cyr");
        let (a, c) = propose(
            &mut anis,
            &mut cyr,
            Intent::Kit,
            "pomme-lune-violon-tambour",
            NOW + 10,
        )?;
        let _ = deliver(&mut bao, &events(&a), NOW + 10);
        // Of the family already.
        let (kin, _) = propose(
            &mut bao,
            &mut cyr,
            Intent::Crush,
            "figue-lune-violon-tambour",
            NOW + 20,
        )?;
        assert_eq!(kin.pairing_end, Some(PairingEnd::Kin));
        // Cyr leaves the burrow: it keeps its parents, and cannot be born
        // again.
        let left = cyr.leave(NOW + 30);
        assert!(left.record.is_some());
        let _ = deliver(&mut anis, &events(&left), NOW + 30);
        let _ = c;
        assert_eq!(cyr.status(), Status::Grown);
        let (no, refused) = propose(
            &mut anis,
            &mut cyr,
            Intent::Kit,
            "kiwi-lune-violon-tambour",
            NOW + 40,
        )?;
        assert_eq!(no.pairing_end, Some(PairingEnd::Adoption));
        assert_eq!(refused.pairing_end, Some(PairingEnd::Adoption));
        assert!(cyr.others().is_empty());
        Ok(())
    }

    #[test]
    fn a_crush_its_meetings_and_its_adieu() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let (a, b) = propose(
            &mut anis,
            &mut bao,
            Intent::Crush,
            "carotte-lune-violon-tambour",
            NOW,
        )?;
        assert_eq!(
            (a.pairing_end, b.pairing_end),
            (Some(PairingEnd::Crush), Some(PairingEnd::Crush))
        );
        assert!(a.crushes_changed && b.crushes_changed);
        assert!(matches!(b.effects[..], [Effect::Frisson { .. }]));
        assert!(
            anis.others().is_empty() && bao.others().is_empty(),
            "not a family"
        );
        assert_eq!(bao.crushes()[0].name, "Anis");
        // Meadow time: Bao's ear quivers once in twenty hours.
        let meeting = anis.meadow(NOW + 3600);
        assert_eq!(recipients(&meeting.publish[0]), vec![bao.public_key()]);
        let got = deliver(&mut bao, &meeting.publish, NOW + 3600);
        assert!(matches!(got.effects[..], [Effect::Frisson { .. }]));
        let again = anis.meadow(NOW + 3700);
        let got = deliver(&mut bao, &again.publish, NOW + 3700);
        assert_eq!(got.refused, vec![Refusal::Flood]);
        // A crush sends nothing else; a wink from it is refused.
        let mut wink = Output::default();
        anis.signal(&Signal::Wink, &[bao.public_key()], NOW + 3800, &mut wink);
        assert_eq!(
            deliver(&mut bao, &wink.publish, NOW + 3800).refused,
            vec![Refusal::Unreadable]
        );
        // Bao lets it pass: an adieu goes to Anis.
        let adieu = bao.let_pass(anis.public_key(), NOW + 4000);
        assert!(adieu.crushes_changed);
        let got = deliver(&mut anis, &adieu.publish, NOW + 4000);
        assert!(got.crushes_changed && got.effects.is_empty());
        assert!(anis.crushes()[0].passed_at.is_some());
        // Passed: its signals are strangers now.
        let late = anis.meadow(NOW + 5000);
        assert!(late.publish.is_empty());
        Ok(())
    }

    #[test]
    fn a_crush_needs_a_rabbit_of_1_17() -> anyhow::Result<()> {
        let (mut anis, old) = (rabbit("Anis"), rabbit("Old"));
        let key = rendezvous("carotte-lune-violon-tambour")?;
        let _ = anis.start_pairing(
            Role::Propose,
            Intent::Crush,
            key.clone(),
            NOW + CODE_SECS,
            NOW,
        );
        // A join of 1.16: no status.
        let join = Pairing::Join {
            key: old.public_key().to_hex(),
            name: "Old".to_owned(),
            status: None,
            crushes_full: false,
        };
        let event =
            Family::pairing_event(&key, join, NOW).ok_or_else(|| anyhow::anyhow!("event"))?;
        let answer = deliver(&mut anis, &[event], NOW);
        assert_eq!(answer.pairing_end, Some(PairingEnd::Old));
        assert!(anis.crushes().is_empty());
        Ok(())
    }

    #[test]
    fn three_crushes_at_most() -> anyhow::Result<()> {
        let mut anis = rabbit("Anis");
        for (i, code) in [
            "carotte-lune-violon-tambour",
            "pomme-lune-violon-tambour",
            "poire-lune-violon-tambour",
        ]
        .into_iter()
        .enumerate()
        {
            let mut other = rabbit("Other");
            let (a, _) = propose(&mut anis, &mut other, Intent::Crush, code, NOW + i as u64)?;
            assert_eq!(a.pairing_end, Some(PairingEnd::Crush));
        }
        let key = rendezvous("figue-lune-violon-tambour")?;
        let full = anis.start_pairing(Role::Propose, Intent::Crush, key, NOW + CODE_SECS, NOW + 9);
        assert_eq!(full.pairing_end, Some(PairingEnd::Crushes));
        Ok(())
    }

    #[test]
    fn stop_waiting_then_back() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        let bao_key = bao.public_key();
        assert!(
            !anis.forget(bao_key, NOW + 89 * DAY).members_changed,
            "not silent yet"
        );
        let forgot = anis.forget(bao_key, NOW + 91 * DAY);
        assert!(forgot.members_changed && forgot.effects.contains(&Effect::Farewell));
        assert!(anis.others().is_empty());
        assert_eq!(anis.spouse(), None, "the couple ends");
        assert!(anis.subscriptions().contains_key("lineage"));
        // Bao writes again (its weekly record): back in the family.
        let weekly = bao.tick(NOW + 91 * DAY + 60);
        let record = weekly
            .record
            .ok_or_else(|| anyhow::anyhow!("weekly record"))?;
        let back = deliver(&mut anis, &[record], NOW + 91 * DAY + 60);
        assert!(back.members_changed);
        assert_eq!(anis.others(), vec![bao_key]);
        Ok(())
    }

    #[test]
    fn divorce_the_other_keeps_the_burrow() -> anyhow::Result<()> {
        let (mut anis, mut bao) = couple(NOW)?;
        let name = anis.family_name().map(|n| n.text);
        let left = bao.leave(NOW + 10);
        assert_eq!(bao.spouse(), None);
        assert_eq!(bao.family_name(), None);
        let got = deliver(&mut anis, &events(&left), NOW + 10);
        assert!(got.effects.contains(&Effect::Farewell));
        assert!(got.family_changed);
        assert_eq!(anis.spouse(), None);
        assert_eq!(anis.wed_at(), None);
        assert_eq!(anis.family_name().map(|n| n.text), name);
        Ok(())
    }

    /// A simple family of two (before 1.17): both rabbits in 1.17 make a
    /// couple, with one family name.
    #[test]
    fn a_simple_family_of_two_becomes_a_couple() -> anyhow::Result<()> {
        let (anis_keys, bao_keys) = (Keys::generate(), Keys::generate());
        let mut members = Members::new();
        for (keys, name) in [(&anis_keys, "Anis"), (&bao_keys, "Bao")] {
            members.set(keys.public_key(), entry(name, true, NOW * 1000));
        }
        let make = |keys: &Keys, name: &str| {
            Family::new(
                keys.clone(),
                name.to_owned(),
                members.clone(),
                (None, 0),
                0,
                NOW,
                Budget::default(),
            )
        };
        let (mut anis, mut bao) = (make(&anis_keys, "Anis"), make(&bao_keys, "Bao"));
        assert_eq!(anis.spouse(), None, "no record yet: a simple family");
        let a = anis.start(NOW);
        let b = bao.start(NOW);
        let a2 = deliver(&mut anis, &events(&b), NOW + 1);
        let b2 = deliver(&mut bao, &events(&a), NOW + 1);
        let _ = deliver(&mut anis, &events(&b2), NOW + 2);
        let _ = deliver(&mut bao, &events(&a2), NOW + 2);
        assert_eq!(anis.spouse(), Some(bao.public_key()));
        assert_eq!(bao.spouse(), Some(anis.public_key()));
        let name = anis.family_name().map(|n| n.text);
        assert!(name.is_some());
        assert_eq!(bao.family_name().map(|n| n.text), name);
        Ok(())
    }

    /// The own record always kept within [`MAX_RECORD`] bytes, with names
    /// of 40 characters of four bytes everywhere: its oldest kits go
    /// first, then the oldest children of its lineage, then the rabbits it
    /// left or stopped waiting for; what stays reads back.
    #[test]
    fn own_record_always_fits() {
        let long = "🐇".repeat(40);
        let key = || Keys::generate().public_key().to_hex();
        let record = Record {
            lineage: Some(protocol::Lineage {
                children: (0..MAX_CHILDREN as u64)
                    .map(|at| protocol::Child {
                        name: long.clone(),
                        at,
                    })
                    .collect(),
                spouse: long.clone(),
                family: long.clone(),
                ..Default::default()
            }),
            own: Some(protocol::Own {
                children: (0..MAX_CHILDREN as u64)
                    .map(|at| OwnChild {
                        key: key(),
                        name: long.clone(),
                        at,
                    })
                    .collect(),
                left_behind: (0..MAX_MEMBERS).map(|_| key()).collect(),
                forgotten: (0..MAX_MEMBERS).map(|_| key()).collect(),
            }),
            ..Default::default()
        };
        assert!(protocol::to_json(&record).unwrap_or_default().len() > MAX_RECORD);
        let payload = fitted(record);
        assert!(payload.len() <= MAX_RECORD, "{}", payload.len());
        let kept = protocol::from_json::<Record>(&payload);
        let own = kept.as_ref().and_then(|kept| kept.own.as_ref());
        // The latest kit stays the longest.
        assert!(own.is_none_or(|own| {
            own.children
                .last()
                .is_none_or(|kit| kit.at + 1 == MAX_CHILDREN as u64)
        }));
        assert!(kept.is_some());
        // A record that fits is kept as it is.
        let small = Record::default();
        assert_eq!(
            fitted(small.clone()),
            protocol::to_json(&small).unwrap_or_default()
        );
    }

    /// A rabbit of 1.16 gave the code, one of 1.17 accepts it with «
    /// Demander en mariage »: the welcome of 1.16 (no tie, no family
    /// name, no parents) makes a simple family, never a couple.
    #[test]
    fn a_welcome_of_1_16_makes_a_simple_family() -> anyhow::Result<()> {
        let (mut anis, old) = (rabbit("Anis"), rabbit("Old"));
        let key = rendezvous("carotte-lune-violon-tambour")?;
        let _ = anis.start_pairing(
            Role::Accept,
            Intent::Marry,
            key.clone(),
            NOW + CODE_SECS,
            NOW,
        );
        let _ = anis.pairing_ready(NOW + 1);
        let mut members = Members::new();
        members.set(old.public_key(), entry("Old", true, NOW * 1000));
        let welcome = Pairing::Welcome {
            to: anis.public_key().to_hex(),
            from: old.public_key().to_hex(),
            members: members.to_wire(),
            tie: None,
            family: None,
            parents: Vec::new(),
            grandparents: Vec::new(),
        };
        let event = Family::pairing_event(&key, welcome, NOW + 2)
            .ok_or_else(|| anyhow::anyhow!("event"))?;
        let got = deliver(&mut anis, &[event], NOW + 2);
        assert_eq!(got.pairing_end, Some(PairingEnd::Done));
        assert!(got.effects.contains(&Effect::Ceremony));
        assert_eq!(anis.others(), vec![old.public_key()]);
        assert_eq!((anis.spouse(), anis.wed_at()), (None, None));
        assert_eq!(anis.status(), Status::Simple);
        Ok(())
    }
}
