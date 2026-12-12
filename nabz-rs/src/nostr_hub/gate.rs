//! The gate every received event goes through before a service reads it:
//! replay (the same event comes from each relay), age, rate, then its
//! signature, paid from a budget of costly checks shared by every service
//! of the hub. An event of an author the service expects is never refused
//! because of strangers: a gift wrap (anyone's, by a throwaway key) has a
//! rate of its own, and part of the budget is kept from it. Unless they
//! forge events in its name (its key is public): those count in its rate,
//! so its events are refused as a flood for the rest of the minute, and
//! the forger has spent no more of the budget than that rate. Its memory
//! is bounded whatever the relays send.
//!
//! Pure: no network, no clock of its own (the time is given).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use nostr::prelude::*;

/// An ephemeral event is taken if made at most this long ago…
pub const WINDOW_PAST_SECS: u64 = 120;
/// … or this far in the future (clocks a little apart).
pub const WINDOW_FUTURE_SECS: u64 = 30;
/// The most events taken from one author in a minute.
pub const MAX_PER_MINUTE: u32 = 30;
/// The most authors counted in a minute (only authors a service expects
/// are counted: members, a pairing code, people): beyond, a new author
/// waits for the next minute.
const MAX_AUTHORS: usize = 256;
/// The most gift wraps checked in a minute, whoever sent them (each has a
/// throwaway key: they are not counted by author).
pub const MAX_WRAPS_PER_MINUTE: u32 = 60;
/// The most costly checks (a signature, a decryption) at once…
pub const COSTLY_BURST: u32 = 120;
/// … and in a second beyond them (a few milliseconds each on a Pi Zero).
pub const COSTLY_PER_SECOND: u32 = 20;
/// The part of the budget an unknown author (a gift wrap) never takes:
/// kept for the authors a service expects.
pub const KEPT_FOR_EXPECTED: u32 = COSTLY_BURST / 2;
/// Ids of the events seen, kept this long (beyond the window: replays are
/// refused by their age).
const SEEN_SECS: u64 = 600;
/// The most ids kept: beyond, the oldest go first.
const MAX_SEEN: usize = 2048;
/// The most forged events remembered (a relay that sends one again costs
/// nothing more): beyond, they are forgotten at once.
const MAX_FORGED: usize = 256;

/// Why an event was not taken (counted, never logged with its content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Its id or signature is wrong.
    Forged,
    /// Already seen (another relay, or a replay).
    Seen,
    /// Made too long ago, or in the future.
    Stale,
    /// Its author sent too many this minute, or the budget is spent: not
    /// remembered, a copy may be taken later.
    Flood,
    /// Its author is not one the service listens to.
    Stranger,
    /// Not readable: not for us, another version, invalid values.
    Unreadable,
}

/// Who pays a costly check: an author the service expects (checked
/// before: a member, a pairing code, a person allowed), or anyone (a gift
/// wrap, until its seal is opened).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    Expected,
    Anyone,
}

/// The costly checks left to the whole rabbit: one bucket for every
/// service of the hub (two services do not make two budgets of CPU).
#[derive(Debug, Clone)]
pub struct Budget(Arc<Mutex<Bucket>>);

#[derive(Debug)]
struct Bucket {
    /// The checks left…
    left: u32,
    /// … counted at this second.
    at: u64,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget(Arc::new(Mutex::new(Bucket {
            left: COSTLY_BURST,
            at: 0,
        })))
    }
}

impl Budget {
    /// `count` costly checks (signatures, decryptions) at `now`, all or
    /// none: refused beyond [`COSTLY_BURST`] at once and
    /// [`COSTLY_PER_SECOND`] after; an author not expected never takes the
    /// last [`KEPT_FOR_EXPECTED`].
    pub fn spend(&self, now: u64, count: u32, author: Author) -> Result<(), Refusal> {
        let mut bucket = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let elapsed = now.saturating_sub(bucket.at);
        if elapsed > 0 {
            let refill = u32::try_from(elapsed)
                .unwrap_or(u32::MAX)
                .saturating_mul(COSTLY_PER_SECOND);
            bucket.left = bucket.left.saturating_add(refill).min(COSTLY_BURST);
            bucket.at = now;
        }
        let kept = match author {
            Author::Expected => 0,
            Author::Anyone => KEPT_FOR_EXPECTED,
        };
        if bucket.left < count.saturating_add(kept) {
            return Err(Refusal::Flood);
        }
        bucket.left -= count;
        Ok(())
    }

    #[cfg(test)]
    pub fn left(&self) -> u32 {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).left
    }
}

/// The gate of the received events of a service: replay, age, rate, then
/// signature. Its caller checks the author first (one it listens to): a
/// stranger costs no signature check.
#[derive(Debug)]
pub struct Gate {
    /// Id of each event taken, and when it was taken (s).
    seen: HashMap<EventId, u64>,
    /// The minute counted in `rates` and `wraps` (s / 60).
    minute: u64,
    /// The events taken from each author this minute.
    rates: HashMap<PublicKey, u32>,
    /// The gift wraps checked this minute.
    wraps: u32,
    /// Events whose id was right and their signature wrong.
    forged: HashSet<(EventId, Signature)>,
    budget: Budget,
}

#[cfg(test)]
impl Default for Gate {
    /// A gate with a budget of its own (the tests).
    fn default() -> Gate {
        Gate::new(Budget::default())
    }
}

impl Gate {
    /// A gate that pays its costly checks from `budget` (the hub's).
    pub fn new(budget: Budget) -> Gate {
        Gate {
            seen: HashMap::new(),
            minute: 0,
            rates: HashMap::new(),
            wraps: 0,
            forged: HashSet::new(),
            budget,
        }
    }

    /// Checks `event` of an author the service expects, received at `now`
    /// (s); `ephemeral`: its age counts (a stored event, whatever its age,
    /// must not come from the future either). `cost`: the costly checks
    /// it needs, its signature included, all paid at once before it is
    /// remembered (the budget spent: refused, not remembered). Every event
    /// that passes the cheap checks counts in the rate of its author, its
    /// signature right or wrong. An event let through is remembered: the
    /// same id never again.
    pub fn admit(
        &mut self,
        event: &Event,
        now: u64,
        ephemeral: bool,
        cost: u32,
    ) -> Result<(), Refusal> {
        self.cheap_checks(event, now, ephemeral)?;
        let count = self.rates.get(&event.pubkey).copied().unwrap_or(0);
        if count >= MAX_PER_MINUTE || (count == 0 && self.rates.len() >= MAX_AUTHORS) {
            return Err(Refusal::Flood);
        }
        // The attempt counts, even refused: events forged in the name of an
        // author (its key is public) spend at most its rate of the budget.
        self.rates.insert(event.pubkey, count + 1);
        self.verify(event, now, cost, Author::Expected)?;
        self.remember(event.id, now);
        Ok(())
    }

    /// Checks the gift wrap `wrap` (stored, signed by a throwaway key) at
    /// `now`: at most [`MAX_WRAPS_PER_MINUTE`], its signature and `cost`
    /// more checks paid by [`Author::Anyone`].
    pub fn admit_wrap(&mut self, wrap: &Event, now: u64, cost: u32) -> Result<(), Refusal> {
        self.cheap_checks(wrap, now, false)?;
        if self.wraps >= MAX_WRAPS_PER_MINUTE {
            return Err(Refusal::Flood);
        }
        self.wraps += 1;
        self.verify(wrap, now, cost, Author::Anyone)?;
        self.remember(wrap.id, now);
        Ok(())
    }

    /// Seen, age, an id that is not its own (a hash: cheap).
    fn cheap_checks(&mut self, event: &Event, now: u64, ephemeral: bool) -> Result<(), Refusal> {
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
        if self.forged.contains(&(event.id, event.sig)) || !event.verify_id() {
            return Err(Refusal::Forged);
        }
        Ok(())
    }

    /// Pays `cost` checks, then the signature (the costly check, once the
    /// cheap ones passed).
    fn verify(
        &mut self,
        event: &Event,
        now: u64,
        cost: u32,
        author: Author,
    ) -> Result<(), Refusal> {
        self.budget.spend(now, cost, author)?;
        if !event.verify_signature() {
            if self.forged.len() >= MAX_FORGED {
                self.forged.clear();
            }
            self.forged.insert((event.id, event.sig));
            return Err(Refusal::Forged);
        }
        Ok(())
    }

    /// `count` costly checks at `now`, paid by `author`.
    pub fn spend(&mut self, now: u64, count: u32, author: Author) -> Result<(), Refusal> {
        self.budget.spend(now, count, author)
    }

    /// Forgets the event `id` (taken, then refused for want of budget: a
    /// copy from another relay may be read).
    pub fn forget(&mut self, id: &EventId) {
        self.seen.remove(id);
    }

    /// A new minute: the counts start again, the old ids go.
    fn roll(&mut self, now: u64) {
        let minute = now / 60;
        if minute != self.minute {
            self.minute = minute;
            self.rates.clear();
            self.wraps = 0;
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
        self.budget.left()
    }

    /// The checks left at `now`, once refilled (nothing spent).
    #[cfg(test)]
    pub fn budget_at(&self, now: u64) -> u32 {
        let bucket = self.budget.0.lock().unwrap_or_else(PoisonError::into_inner);
        let elapsed = u32::try_from(now.saturating_sub(bucket.at)).unwrap_or(u32::MAX);
        bucket
            .left
            .saturating_add(elapsed.saturating_mul(COSTLY_PER_SECOND))
            .min(COSTLY_BURST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ephemeral kind and a stored one (any: the gate reads no kind).
    const EPHEMERAL: u16 = 20_001;
    const STORED: u16 = 10_001;

    fn event(keys: &Keys, kind: u16, content: &str, created: u64) -> Event {
        EventBuilder::new(Kind::from(kind), content)
            .custom_created_at(Timestamp::from_secs(created))
            .finalize(keys)
            .unwrap_or_else(|error| unreachable!("{error}"))
    }

    #[test]
    fn gate_refuses_forged_stale_replayed_and_floods() -> anyhow::Result<()> {
        let alice = Keys::generate();
        let now = 1_800_000_000;
        let mut gate = Gate::default();
        let fresh = event(&alice, EPHEMERAL, "a", now - 5);
        assert_eq!(gate.admit(&fresh, now, true, 1), Ok(()));
        // The same from a second relay, or replayed later.
        assert_eq!(gate.admit(&fresh, now, true, 1), Err(Refusal::Seen));
        assert_eq!(gate.admit(&fresh, now + 60, true, 1), Err(Refusal::Seen));
        let old = event(&alice, EPHEMERAL, "b", now - WINDOW_PAST_SECS - 1);
        assert_eq!(gate.admit(&old, now, true, 1), Err(Refusal::Stale));
        let future = event(&alice, EPHEMERAL, "c", now + WINDOW_FUTURE_SECS + 1);
        assert_eq!(gate.admit(&future, now, true, 1), Err(Refusal::Stale));
        // A stored event is taken whatever its age.
        let state = event(&alice, STORED, "d", now - 86_400);
        assert_eq!(gate.admit(&state, now, false, 1), Ok(()));
        // Content changed after the signature: refused.
        let mut forged = event(&alice, EPHEMERAL, "e", now);
        forged.content = "changé".to_owned();
        assert_eq!(gate.admit(&forged, now, true, 1), Err(Refusal::Forged));
        // Signature of another event.
        let mut swapped = event(&alice, EPHEMERAL, "f", now);
        swapped.sig = fresh.sig;
        assert_eq!(gate.admit(&swapped, now, true, 1), Err(Refusal::Forged));
        // Flood: at most MAX_PER_MINUTE a minute for one author.
        let bob = Keys::generate();
        let start = now - now % 60;
        for index in 0..MAX_PER_MINUTE {
            let sent = event(&bob, EPHEMERAL, &index.to_string(), start);
            assert_eq!(gate.admit(&sent, start, true, 1), Ok(()));
        }
        let more = event(&bob, EPHEMERAL, "encore", start);
        assert_eq!(gate.admit(&more, start, true, 1), Err(Refusal::Flood));
        // The next minute: taken again.
        assert_eq!(gate.admit(&more, start + 60, true, 1), Ok(()));
        Ok(())
    }

    #[test]
    fn gate_budget_of_costly_checks() {
        let mut gate = Gate::default();
        let now = 1_800_000_000;
        for _ in 0..COSTLY_BURST {
            assert_eq!(gate.spend(now, 1, Author::Expected), Ok(()));
        }
        assert_eq!(gate.spend(now, 1, Author::Expected), Err(Refusal::Flood));
        assert_eq!(gate.spend(now + 1, 1, Author::Expected), Ok(()));
        assert_eq!(gate.budget(), COSTLY_PER_SECOND - 1);
        // A clock that goes back gives nothing.
        assert_eq!(gate.spend(now - 100, 1, Author::Expected), Ok(()));
        assert_eq!(gate.budget(), COSTLY_PER_SECOND - 2);
    }

    /// Two services of one hub: one budget, spent by either.
    #[test]
    fn budget_shared_by_the_gates_of_a_hub() {
        let budget = Budget::default();
        let (mut warren, mut other) = (Gate::new(budget.clone()), Gate::new(budget.clone()));
        let now = 1_800_000_000;
        for _ in 0..COSTLY_BURST / 2 {
            assert_eq!(warren.spend(now, 1, Author::Expected), Ok(()));
            assert_eq!(other.spend(now, 1, Author::Expected), Ok(()));
        }
        assert_eq!(warren.spend(now, 1, Author::Expected), Err(Refusal::Flood));
        assert_eq!(other.spend(now, 1, Author::Expected), Err(Refusal::Flood));
        assert_eq!(budget.left(), 0);
        // A gate of its own keeps its own.
        assert_eq!(Gate::default().spend(now, 1, Author::Expected), Ok(()));
    }

    /// A cost is paid all at once, or not at all.
    #[test]
    fn budget_all_or_nothing() {
        let budget = Budget::default();
        let now = 1_800_000_000;
        assert_eq!(
            budget.spend(now, COSTLY_BURST - 1, Author::Expected),
            Ok(())
        );
        assert_eq!(budget.spend(now, 2, Author::Expected), Err(Refusal::Flood));
        assert_eq!(budget.left(), 1);
    }

    /// Gift wraps by the hundred (throwaway keys): a few minutes of them
    /// never take the part of the budget kept for the authors expected,
    /// nor their places among the authors counted.
    #[test]
    fn wraps_never_starve_expected_authors() -> anyhow::Result<()> {
        let mut gate = Gate::default();
        // The start of a minute.
        let now = 1_800_000_000;
        let mut checked = 0;
        for index in 0..300u32 {
            let wrap = event(&Keys::generate(), 1059, &index.to_string(), now - 3600);
            if gate.admit_wrap(&wrap, now, 1).is_ok() {
                checked += 1;
            }
        }
        assert!(checked <= MAX_WRAPS_PER_MINUTE, "{checked}");
        assert!(gate.budget() >= KEPT_FOR_EXPECTED, "{}", gate.budget());
        assert!(gate.rates.is_empty());
        let member = Keys::generate();
        let state = event(&member, STORED, "état", now - 10);
        assert_eq!(gate.admit(&state, now, false, 1), Ok(()));
        Ok(())
    }

    /// A forged event sent again costs nothing more; the true one, with
    /// the same id, is still taken.
    #[test]
    fn forged_again_costs_nothing() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let mut gate = Gate::default();
        let now = 1_800_000_000;
        let genuine = event(&alice, STORED, "vrai", now);
        let mut forged = genuine.clone();
        forged.sig = event(&bob, STORED, "autre", now).sig;
        assert_eq!(gate.admit(&forged, now, false, 1), Err(Refusal::Forged));
        let left = gate.budget();
        assert_eq!(gate.admit(&forged, now, false, 1), Err(Refusal::Forged));
        assert_eq!(gate.budget(), left);
        assert_eq!(gate.admit(&genuine, now, false, 1), Ok(()));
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
            let mut sent = event(&keys, EPHEMERAL, "x", now);
            if index % 2 == 1 {
                sent.content = "changé".to_owned();
            }
            if gate.admit(&sent, now, true, 1).is_ok() {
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
            let sent = event(keys, EPHEMERAL, &index.to_string(), now);
            gate.admit(&sent, now, true, 1)
                .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        }
        assert!(gate.seen.len() <= MAX_SEEN);
        Ok(())
    }
}
