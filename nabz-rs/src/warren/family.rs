//! The warren of one rabbit, without the network, the database nor nabd:
//! what it does with each event received, each gesture of its own (ears
//! moved by hand, head pressed), the pairing and the departure. Every call
//! gives the time and returns the [`Output`]: events to publish, effects on
//! the rabbit, what to save. The service (`mod.rs`) and the integration
//! test run it the same way.

use std::collections::BTreeMap;

use nostr::prelude::*;

use super::protocol::{
    self, Entry, KIND_PAIRING, KIND_SIGNAL, KIND_STATE, MAX_MEMBERS, Members, Offer, Pairing,
    Signal, State,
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

/// The side of a pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Gave the code (« Demander en mariage »).
    Propose,
    /// Typed the code of another rabbit (« Accepter »).
    Accept,
}

/// How a pairing ended, for the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingEnd {
    Done,
    Expired,
    /// The family is full.
    Full,
    /// This rabbit is in a family already: it must leave it before
    /// accepting a code.
    Busy,
    /// The code could not be made a key (never seen: about 2^-128).
    Failed,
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
}

/// What a call produced.
#[derive(Debug, Default)]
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
}

/// A pairing in progress.
struct Rendezvous {
    role: Role,
    keys: Keys,
    /// End (s).
    expires: u64,
    /// The rabbit welcomed with this code (the proposer's side): the code
    /// served once; the same rabbit asking again gets the same answer.
    welcomed: Option<PublicKey>,
    /// The family was full: every request gets that answer.
    full: bool,
    /// Start (s).
    started: u64,
    /// A relay has the subscription to the answers (the side that accepts).
    ready: bool,
    last_join: Option<u64>,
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
    /// service).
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
        };
        if !family.members.is_present(&me) {
            family.set_own(true, ms(now));
        }
        family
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
                    .authors(others),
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

    /// A signal to `recipients` (members of the family).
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

    /// The state to publish at start (the members may have changed while
    /// the rabbit was away), or once the clock jumped: back before the
    /// start, the start moves back with it (the subscriptions never ask
    /// for events after the present).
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

    /// Leaves the family: the others are told, then the rabbit is alone.
    pub fn leave(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        let others = self.others();
        if others.is_empty() {
            return output;
        }
        let departed = self.set_own(false, ms(now));
        self.state(&others, now, &mut output);
        // Alone again; the departure is ours only: the others' entries go.
        self.members = Members::new();
        self.set_own(true, departed.saturating_add(1));
        output.members_changed = true;
        output.effects.push(Effect::Farewell);
        output
    }

    /// Starts a pairing with the key of its code, until `expires` (s).
    pub fn start_pairing(&mut self, role: Role, keys: Keys, expires: u64, now: u64) -> Output {
        let mut output = Output::default();
        if role == Role::Accept && !self.others().is_empty() {
            self.rendezvous = None;
            output.pairing_end = Some(PairingEnd::Busy);
            return output;
        }
        self.rendezvous = Some(Rendezvous {
            role,
            keys,
            expires: expires.min(now + CODE_SECS),
            welcomed: None,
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

    fn send_join(&mut self, now: u64, output: &mut Output) {
        let Some(rendezvous) = &mut self.rendezvous else {
            return;
        };
        rendezvous.last_join = Some(now);
        let join = Pairing::Join {
            key: self.me.to_hex(),
            name: self.name.clone(),
        };
        let keys = rendezvous.keys.clone();
        if let Some(event) = Family::pairing_event(&keys, join, now) {
            output.publish.push(event);
        }
    }

    fn pairing_event(keys: &Keys, message: Pairing, now: u64) -> Option<Event> {
        let clear = protocol::to_json(message).ok()?;
        let content = protocol::seal_to_self(keys, &clear).ok()?;
        Family::sign(keys, KIND_PAIRING, content, Vec::new(), now)
    }

    /// The clock: the pairing ends after its time; the request is sent
    /// again while unanswered.
    pub fn tick(&mut self, now: u64) -> Output {
        let mut output = Output::default();
        let Some(rendezvous) = &self.rendezvous else {
            return output;
        };
        if now >= rendezvous.expires {
            // The proposer's code that served already ended (well, or full).
            if rendezvous.welcomed.is_none() && !rendezvous.full {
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
        let expected = match event.kind.as_u16() {
            KIND_SIGNAL | KIND_STATE => {
                event.pubkey != self.me && self.members.is_present(&event.pubkey)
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
    fn merge(
        &mut self,
        members: Vec<(PublicKey, Entry)>,
        author: PublicKey,
        now: u64,
        output: &mut Output,
    ) -> bool {
        let before = self.members.admitted();
        let latest = ms(now.saturating_add(WINDOW_FUTURE_SECS));
        for (key, entry) in members {
            if key != self.me && (entry.present || key == author) && entry.at <= latest {
                output.members_changed |= self.members.merge(key, entry);
            }
        }
        self.members.forget_old(ms(now));
        let after = self.members.admitted();
        let joined = after.iter().any(|key| !before.contains(key));
        let left = before.iter().any(|key| !after.contains(key));
        if joined {
            output.effects.push(Effect::Ceremony);
        } else if left {
            output.effects.push(Effect::Farewell);
        }
        joined || left
    }

    /// Beyond the family (two invitations at once made nine, and this
    /// rabbit arrived last, for every rabbit): it leaves by itself.
    fn step_out(&mut self, now: u64, output: &mut Output) {
        let left = self.leave(now);
        output.publish.extend(left.publish);
        output.state = left.state;
        output.effects = left.effects;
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
    /// its local network.
    fn on_signal(&mut self, event: &Event, now: u64, output: &mut Output) -> Result<(), Refusal> {
        let clear = protocol::open(&self.keys, event).ok_or(Refusal::Unreadable)?;
        let signal = protocol::from_json::<Signal>(&clear).ok_or(Refusal::Unreadable)?;
        if signal.too_long() {
            return Err(Refusal::Unreadable);
        }
        let (effect, offer) = match signal {
            Signal::Wink => {
                output.effects.push(Effect::Wink);
                return Ok(());
            }
            Signal::Thinking => (Some(Effect::Thinking), None),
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
        // A clock gone back does not hold the next gift.
        let last = self.gifts.get(&event.pubkey).copied();
        if last.is_some_and(|last| {
            (last..last.saturating_add(protocol::GIFT_EVERY_SECS)).contains(&now)
        }) {
            return Err(Refusal::Flood);
        }
        self.gifts.insert(event.pubkey, now);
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
        let changed = self.merge(members, event.pubkey, now, output);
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
        }
        Ok(())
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
        match (rendezvous.role, message) {
            (Role::Propose, Pairing::Join { key, name }) => {
                let key = PublicKey::from_hex(&key).map_err(|_| Refusal::Unreadable)?;
                if !protocol::valid_name(&name) || key == self.me {
                    return Err(Refusal::Unreadable);
                }
                self.welcome(key, name, now, output)
            }
            (Role::Accept, Pairing::Full { to }) => {
                if to != self.me.to_hex() {
                    return Err(Refusal::Stranger);
                }
                self.rendezvous = None;
                output.pairing_end = Some(PairingEnd::Full);
                Ok(())
            }
            (Role::Accept, Pairing::Welcome { to, from, members }) => {
                if to != self.me.to_hex() {
                    return Err(Refusal::Stranger);
                }
                let from = PublicKey::from_hex(&from).map_err(|_| Refusal::Unreadable)?;
                let members = Members::from_wire(&members).ok_or(Refusal::Unreadable)?;
                if !members
                    .iter()
                    .any(|(key, entry)| *key == from && entry.present)
                {
                    return Err(Refusal::Unreadable);
                }
                self.welcomed(members, from, now, output);
                Ok(())
            }
            // Our own messages, back from the relays.
            _ => Ok(()),
        }
    }

    /// The proposer welcomes `key`: the first rabbit that asks with the
    /// code; the same again gets the same answer, another nothing.
    fn welcome(
        &mut self,
        key: PublicKey,
        name: String,
        now: u64,
        output: &mut Output,
    ) -> Result<(), Refusal> {
        let Some(rendezvous) = &self.rendezvous else {
            return Err(Refusal::Stranger);
        };
        match rendezvous.welcomed {
            Some(welcomed) if welcomed != key => return Err(Refusal::Stranger),
            Some(_) => {}
            None if rendezvous.full
                || (!self.members.is_present(&key)
                    && self.members.present_count() >= MAX_MEMBERS) =>
            {
                // Full: the same answer to every request, the end once.
                if let Some(rendezvous) = &mut self.rendezvous
                    && !rendezvous.full
                {
                    rendezvous.full = true;
                    output.pairing_end = Some(PairingEnd::Full);
                }
                let full = Pairing::Full { to: key.to_hex() };
                if let Some(rendezvous) = &self.rendezvous
                    && let Some(event) = Family::pairing_event(&rendezvous.keys, full, now)
                {
                    output.publish.push(event);
                }
                return Ok(());
            }
            None => {
                let entry = Entry {
                    name,
                    present: true,
                    // After a departure known, even with a clock behind.
                    at: self.after_known(&key, ms(now)),
                };
                self.members.merge(key, entry);
                if !self.members.is_present(&key) {
                    return Err(Refusal::Unreadable);
                }
                output.members_changed = true;
                output.pairing_end = Some(PairingEnd::Done);
                output.effects.push(Effect::Ceremony);
                if let Some(rendezvous) = &mut self.rendezvous {
                    rendezvous.welcomed = Some(key);
                }
                self.announce_members(now, output);
            }
        }
        let welcome = Pairing::Welcome {
            to: key.to_hex(),
            from: self.me.to_hex(),
            members: self.members.to_wire(),
        };
        if let Some(rendezvous) = &self.rendezvous
            && let Some(event) = Family::pairing_event(&rendezvous.keys, welcome, now)
        {
            output.publish.push(event);
        }
        Ok(())
    }

    /// The rabbit that accepted is in the family.
    fn welcomed(
        &mut self,
        members: Vec<(PublicKey, Entry)>,
        from: PublicKey,
        now: u64,
        output: &mut Output,
    ) {
        let mut merged = Output::default();
        self.merge(members, from, now, &mut merged);
        if !self.members.is_present(&from) {
            // A departure of `from` known after its welcome: not married.
            return;
        }
        self.rendezvous = None;
        self.set_own(true, ms(now));
        output.members_changed = true;
        output.pairing_end = Some(PairingEnd::Done);
        output.effects.push(Effect::Ceremony);
        let recipients = self.recipients();
        self.state(&recipients, now, output);
    }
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
            let output = family.received(event, now);
            all.publish.extend(output.publish);
            all.state = output.state.or(all.state);
            all.effects.extend(output.effects);
            all.offers.extend(output.offers);
            all.members_changed |= output.members_changed;
            all.ears_changed |= output.ears_changed;
            all.pairing_end = output.pairing_end.or(all.pairing_end);
            all.refused.extend(output.refused);
            all.ask_again |= output.ask_again;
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
        let started = family.start_pairing(Role::Accept, key, now + CODE_SECS, now);
        assert!(started.publish.is_empty(), "the request waits");
        family.pairing_ready(now)
    }

    /// `proposer` gives a code, `joiner` accepts it: both families joined.
    fn marry(
        proposer: &mut Family,
        joiner: &mut Family,
        code: &str,
        now: u64,
    ) -> anyhow::Result<Output> {
        let key = rendezvous(code)?;
        proposer.start_pairing(Role::Propose, key.clone(), now + CODE_SECS, now);
        let join = accept(joiner, key, now);
        assert_eq!(join.publish.len(), 1);
        let answer = deliver(proposer, &join.publish, now);
        assert_eq!(answer.pairing_end, Some(PairingEnd::Done));
        let welcomed = deliver(joiner, &answer.publish, now);
        assert_eq!(welcomed.pairing_end, Some(PairingEnd::Done));
        Ok(answer)
    }

    #[test]
    fn marriage_then_ears_and_wink() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Eve is not of the family: her signal to Bao is refused.
        let mut fake = rabbit("faux");
        marry(&mut eve, &mut fake, "pomme-lune-violon-tambour", NOW)?;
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
        anis.start_pairing(Role::Propose, key.clone(), NOW + CODE_SECS, NOW);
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
        anis.start_pairing(
            Role::Propose,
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
        carol.start_pairing(
            Role::Propose,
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let answer = marry(&mut bao, &mut carol, "pomme-lune-violon-tambour", NOW + 60)?;
        deliver(&mut anis, &state(&answer)?, NOW + 60);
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

    /// A choreography sent is played once, checked first; replayed, too
    /// old, or too long to send, it is not.
    #[test]
    fn choreography_sent_played_once() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        deliver(&mut anis, &state(&answer)?, NOW + 122);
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let answer = marry(&mut anis, &mut carol, "pomme-lune-violon-tambour", NOW + 10)?;
        deliver(&mut bao, &state(&answer)?, NOW + 10);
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
            deliver(rabbit, std::slice::from_ref(&event), NOW + 20);
            assert_eq!(rabbit.others().len(), 2);
        }
        // Bao leaves by itself: everybody sees it.
        let mut anis = anis;
        let left = bao.leave(NOW + 30);
        for rabbit in [&mut anis, &mut carol] {
            deliver(rabbit, &state(&left)?, NOW + 30);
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
        deliver(&mut carol, &[event], NOW + 20);
        assert!(
            carol
                .members
                .get(&bao.public_key())
                .is_some_and(|known| known.at < u64::MAX)
        );
        // Bao leaves later, with its ordinary clock: everybody sees it.
        let left = bao.leave(NOW + 30);
        for rabbit in [&mut anis, &mut carol] {
            deliver(rabbit, &state(&left)?, NOW + 30);
            assert!(!rabbit.members.is_present(&bao.public_key()));
        }
        Ok(())
    }

    #[test]
    fn future_ears_at_is_clamped() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Bao's clock is ten minutes behind the one of Anis, that wrote
        // its arrival: its departure still comes after.
        let left = bao.leave(NOW - 600);
        deliver(&mut anis, &state(&left)?, NOW + 1);
        assert!(anis.others().is_empty());
        Ok(())
    }

    #[test]
    fn rejoin_after_departure_with_skewed_clocks() -> anyhow::Result<()> {
        // Bao's clock is 20 s ahead of the one of Anis.
        const AHEAD: u64 = 20;
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let left = bao.leave(NOW + 10 + AHEAD);
        deliver(&mut anis, &state(&left)?, NOW + 10);
        assert!(anis.others().is_empty());
        // Married again a few seconds later, before the departure by the
        // clock of Anis: the arrival still wins, everywhere.
        let key = rendezvous("pomme-lune-violon-tambour")?;
        anis.start_pairing(Role::Propose, key.clone(), NOW + CODE_SECS, NOW + 12);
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let back = NOW - 600;
        anis.start(back);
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
        anis.start_pairing(Role::Propose, key.clone(), NOW + CODE_SECS, NOW);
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
        rabbits[0].start_pairing(Role::Propose, code_x.clone(), NOW + CODE_SECS, NOW + 5);
        rabbits[1].start_pairing(Role::Propose, code_y.clone(), NOW + CODE_SECS, NOW + 5);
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
        rabbits[0].start_pairing(Role::Propose, code_x.clone(), NOW + CODE_SECS, NOW + 5);
        rabbits[1].start_pairing(Role::Propose, code_y.clone(), NOW + CODE_SECS, NOW + 5);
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let moved = bao.ears_moved(3, 4, NOW * 1000 + 1);
        deliver(&mut anis, &state(&moved)?, NOW);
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
        deliver(&mut anis, &state(&left)?, NOW + 20);
        let later = NOW + 20 + protocol::TOMBSTONE_SECS + 60;
        anis.members.forget_old(ms(later));
        assert!(anis.members.get(&bao.public_key()).is_none());
        // Carol comes back with her old state (Bao in it): no ghost.
        deliver(&mut anis, &carol_old_state, later);
        assert!(!anis.members.is_present(&bao.public_key()));
        assert_eq!(anis.others().len(), 1);
        Ok(())
    }

    /// The ears asked by a person (`crate::people`): moved here, with the
    /// sound, and on the other rabbits, as by hand.
    #[test]
    fn ears_asked_by_a_person() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        // Carol joins through Anis while Bao is away (Bao misses the signal).
        marry(&mut anis, &mut carol, "pomme-lune-violon-tambour", NOW + 10)?;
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
        let started = bao.start_pairing(Role::Accept, key.clone(), NOW + CODE_SECS, NOW);
        assert!(started.publish.is_empty());
        assert!(bao.tick(NOW + 1).publish.is_empty(), "no request yet");
        // The relay has the subscription: the request goes, once.
        assert_eq!(bao.pairing_ready(NOW + 1).publish.len(), 1);
        assert!(bao.pairing_ready(NOW + 2).publish.is_empty());
        assert!(bao.tick(NOW + 2).publish.is_empty());
        assert_eq!(bao.tick(NOW + 1 + JOIN_EVERY_SECS).publish.len(), 1);
        // A relay that never says so: the request goes after a while.
        let mut carol = rabbit("Carol");
        carol.start_pairing(Role::Accept, key, NOW + CODE_SECS, NOW);
        assert!(carol.tick(NOW + READY_WAIT_SECS - 1).publish.is_empty());
        assert_eq!(carol.tick(NOW + READY_WAIT_SECS).publish.len(), 1);
        Ok(())
    }

    #[test]
    fn a_married_rabbit_cannot_accept_a_code() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
        let key = rendezvous("pomme-lune-violon-tambour")?;
        let output = bao.start_pairing(Role::Accept, key, NOW + CODE_SECS, NOW);
        assert_eq!(output.pairing_end, Some(PairingEnd::Busy));
        assert!(output.publish.is_empty());
        assert!(bao.pairing().is_none());
        Ok(())
    }

    #[test]
    fn subscriptions_follow_the_family() -> anyhow::Result<()> {
        let (mut anis, mut bao) = (rabbit("Anis"), rabbit("Bao"));
        let alone = anis.subscriptions();
        assert_eq!(alone.keys().collect::<Vec<_>>(), vec!["signals"]);
        anis.start_pairing(
            Role::Propose,
            rendezvous("carotte-lune-violon-tambour")?,
            NOW + CODE_SECS,
            NOW,
        );
        assert!(anis.subscriptions().contains_key("pairing"));
        anis.cancel_pairing();
        marry(&mut anis, &mut bao, "carotte-lune-violon-tambour", NOW)?;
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
}
