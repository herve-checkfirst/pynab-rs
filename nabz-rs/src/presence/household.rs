//! Who is at home: one state per phone, from the answers of nabz-bt, and
//! when to ask next. Pure (the time and the randomness are given): tested
//! with a fake clock.
//!
//! - Unknown, at the start: the first answer settles it (never a greeting:
//!   nabz does not know since when the phone was there or away).
//! - Every phone is asked every [`PERIOD`] (± [`JITTER`]), whatever its
//!   state: a listener of the radio cannot tell from the rhythm of the
//!   calls whether someone is at home.
//! - Present: taken for gone only after [`MISSES_TO_LEAVE`] misses in a row
//!   (2 to 3 minutes): a phone asleep in a pocket sometimes misses one call.
//! - Absent: a phone back is home only once it has answered without a miss
//!   for [`SEEN_BEFORE_ARRIVAL`] (two answers in a row, that long apart: the
//!   person is through the door, no longer in the hall of the building).
//!   Then it is an arrival, with the time it was away (from when it was last
//!   seen to its first answer back). A miss meanwhile starts the count again.
//! - A failure (chip, daemon) changes nothing: it is never a departure.
//!
//! One question at a time for the whole house, their starts at least [`GAP`]
//! apart: each call slows the Wi-Fi down (shared antenna). The period is
//! counted from the start of a question, never from its end: a phone away
//! (a call of 2 s) is asked as often as a phone at home (an answer within
//! 1.3 s). A round of the [`MAX_PHONES`] of the card, each question taking
//! at worst an ordinary call and the 5 s nabz-bt keeps after it, fits in the
//! shortest period (checked at compile time): the queue never saturates, and
//! the jitter stays.

use std::collections::BTreeMap;
use std::time::Duration;

use nabpresence::Address;
use nabpresence::protocol::{DAEMON_GAP, ORDINARY_CALL, Outcome};
use nabpresence::settings::MAX_PHONES;
use nabpresence::status::State;
use tokio::time::Instant;

use super::sleep::Home;

/// Every phone, every minute or so: a return is seen within about a
/// minute.
pub const PERIOD: Duration = Duration::from_secs(60);
/// The period is drawn each time within ± this percentage of it.
pub const JITTER_PERCENT: u32 = 15;
/// The same, as a fraction.
pub const JITTER: f64 = JITTER_PERCENT as f64 / 100.0;
/// Misses in a row before a phone at home is taken for gone.
pub const MISSES_TO_LEAVE: u8 = 3;
/// The least time between two questions (nabz-bt keeps 5 s at least between
/// two calls, whatever it is asked: a safeguard of its own).
pub const GAP: Duration = Duration::from_secs(6);
/// The longest a question takes at worst, from its start to the next
/// possible start: an ordinary call then the gap of nabz-bt, or [`GAP`].
pub const SLOT: Duration = {
    let busy = ORDINARY_CALL.saturating_add(DAEMON_GAP);
    if busy.as_millis() > GAP.as_millis() {
        busy
    } else {
        GAP
    }
};

// A round of every phone fits in the shortest period.
const _: () = assert!(
    SLOT.as_millis() * MAX_PHONES as u128
        <= PERIOD.as_millis() * (100 - JITTER_PERCENT as u128) / 100
);

/// A phone back must answer this long without a miss before it is home
/// (and greeted). With the period, the greeting comes at the answer after
/// the first one back: about a minute later.
pub const SEEN_BEFORE_ARRIVAL: Duration = Duration::from_secs(30);

// The second answer of a return comes after the wait, even at the shortest
// period: it is the one greeted.
const _: () = assert!(
    SEEN_BEFORE_ARRIVAL.as_millis() < PERIOD.as_millis() * (100 - JITTER_PERCENT as u128) / 100
);

/// Two answers of a return further apart than this (failures between them,
/// for a long time): the first one is too old, the wait starts again.
pub const RETURN_GAP: Duration = Duration::from_secs(2 * PERIOD.as_secs());

/// A phone still unknown after this long (its questions keep failing) no
/// longer keeps the house from being "everyone away".
pub const UNKNOWN_GRACE: Duration = Duration::from_secs(600);

/// What an answer changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing (a failure, a miss not yet a departure).
    None,
    /// Still at home.
    Seen,
    /// The first state since the start: no greeting.
    Settled(State),
    /// Back, after `away`.
    Arrived { away: Duration },
    /// Gone (the last miss).
    Left,
}

/// The next due time after `now`: [`PERIOD`] ± [`JITTER`], `random` in 0..1.
fn next_due(now: Instant, random: f64) -> Instant {
    now + PERIOD.mul_f64(1.0 + JITTER * (2.0 * random.clamp(0.0, 1.0) - 1.0))
}

/// One phone.
#[derive(Debug, Clone, PartialEq)]
pub struct Tracker {
    pub address: Address,
    pub state: State,
    misses: u8,
    /// Followed since.
    since: Instant,
    /// Its last answer.
    seen: Option<Instant>,
    /// Its first miss in a row.
    missed_since: Option<Instant>,
    /// While absent: when the phone first answered again, before it counts
    /// as home ([`SEEN_BEFORE_ARRIVAL`]).
    back_since: Option<Instant>,
    /// While absent: its last answer since `back_since` ([`RETURN_GAP`]).
    back_last: Option<Instant>,
    due: Instant,
}

impl Tracker {
    pub fn new(address: Address, now: Instant) -> Tracker {
        Tracker {
            address,
            state: State::Unknown,
            misses: 0,
            since: now,
            seen: None,
            missed_since: None,
            back_since: None,
            back_last: None,
            due: now,
        }
    }

    /// Takes the outcome of the question asked (started) at `now`; the next
    /// one comes a period after that start (`random` in 0..1 draws it).
    pub fn record(&mut self, outcome: Outcome, now: Instant, random: f64) -> Change {
        self.due = next_due(now, random);
        match outcome {
            Outcome::Present => {
                let before = self.state;
                // Away since it was last seen, or since its first miss (seen
                // only by an earlier nabz).
                let away_since = self.seen.or(self.missed_since).unwrap_or(now);
                let mut back_since = now;
                if before == State::Absent {
                    if self
                        .back_last
                        .is_some_and(|last| now.saturating_duration_since(last) > RETURN_GAP)
                    {
                        self.back_since = None;
                    }
                    back_since = *self.back_since.get_or_insert(now);
                    self.back_last = Some(now);
                    if now.saturating_duration_since(back_since) < SEEN_BEFORE_ARRIVAL {
                        // Perhaps still in the hall: not home yet.
                        return Change::None;
                    }
                }
                self.state = State::Present;
                self.misses = 0;
                self.seen = Some(now);
                self.missed_since = None;
                self.back_since = None;
                self.back_last = None;
                match before {
                    State::Unknown => Change::Settled(State::Present),
                    State::Present => Change::Seen,
                    State::Absent => Change::Arrived {
                        away: back_since.saturating_duration_since(away_since),
                    },
                }
            }
            Outcome::Absent => {
                // A return not yet home starts again from its next answer.
                self.back_since = None;
                self.back_last = None;
                self.misses = self.misses.saturating_add(1);
                self.missed_since.get_or_insert(now);
                if self.state == State::Absent || self.misses < MISSES_TO_LEAVE {
                    return Change::None;
                }
                let before = self.state;
                self.state = State::Absent;
                if before == State::Unknown {
                    Change::Settled(State::Absent)
                } else {
                    Change::Left
                }
            }
            Outcome::Failed(_) => Change::None,
        }
    }
}

/// Isolated misses (a phone at home that missed a call, then answered): how
/// often, without saying whose (logged at debug level by nabz).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Misses {
    pub questions: u32,
    pub isolated: u32,
}

/// The phones of the house, by their id in the card.
#[derive(Debug)]
pub struct Household {
    pub trackers: BTreeMap<i32, Tracker>,
    last_question: Option<Instant>,
    random: fastrand::Rng,
    pub misses: Misses,
}

impl Household {
    pub fn new(random: fastrand::Rng) -> Household {
        Household {
            trackers: BTreeMap::new(),
            last_question: None,
            random,
            misses: Misses::default(),
        }
    }

    /// Follows exactly `phones` (id, address): a phone new, or whose address
    /// changed, starts unknown; the others keep their state. Returns the ids
    /// that start unknown.
    pub fn follow(&mut self, phones: &[(i32, Address)], now: Instant) -> Vec<i32> {
        self.trackers
            .retain(|id, tracker| phones.contains(&(*id, tracker.address)));
        let mut started = Vec::new();
        for (id, address) in phones {
            if !self.trackers.contains_key(id) {
                self.trackers.insert(*id, Tracker::new(*address, now));
                started.push(*id);
            }
        }
        started
    }

    /// The next phone to ask, and when: the one due first, never sooner than
    /// [`GAP`] after the start of the previous question.
    pub fn next(&self) -> Option<(i32, Instant)> {
        let (id, tracker) = self
            .trackers
            .iter()
            .min_by_key(|(_, tracker)| tracker.due)?;
        let earliest = self.last_question.map(|last| last + GAP);
        Some((
            *id,
            earliest.map_or(tracker.due, |earliest| earliest.max(tracker.due)),
        ))
    }

    /// Takes the outcome of the question asked to `id`, started at `asked_at`.
    pub fn record(&mut self, id: i32, outcome: Outcome, asked_at: Instant) -> Change {
        let now = asked_at;
        self.last_question = Some(asked_at);
        let random = self.random.f64();
        let Some(tracker) = self.trackers.get_mut(&id) else {
            return Change::None;
        };
        let misses_before = tracker.misses;
        let change = tracker.record(outcome, now, random);
        self.misses.questions = self.misses.questions.saturating_add(1);
        if change == Change::Seen && misses_before > 0 {
            self.misses.isolated = self
                .misses
                .isolated
                .saturating_add(u32::from(misses_before));
        }
        change
    }

    /// Who is at home: somebody, everyone away, or not known yet.
    pub fn home(&self, now: Instant) -> Home {
        if self
            .trackers
            .values()
            .any(|tracker| tracker.state == State::Present)
        {
            Home::Someone
        } else if self.all_away(now) {
            Home::Away
        } else {
            Home::Unknown
        }
    }

    /// Everyone is away: nobody present, somebody known to be away, and no
    /// phone unknown for less than [`UNKNOWN_GRACE`] (one still to be asked
    /// after the start may be at home; one whose questions keep failing
    /// does not hold the house back for ever).
    pub fn all_away(&self, now: Instant) -> bool {
        let mut absent = false;
        for tracker in self.trackers.values() {
            match tracker.state {
                State::Present => return false,
                State::Absent => absent = true,
                State::Unknown if now.saturating_duration_since(tracker.since) < UNKNOWN_GRACE => {
                    return false;
                }
                State::Unknown => {}
            }
        }
        absent
    }
}

#[cfg(test)]
mod tests {
    use nabpresence::protocol::Failure;

    use super::*;

    fn address(last: u8) -> Address {
        Address::from_wire([last, 0xee, 0xdd, 0xcc, 0xbb, 0xaa])
    }

    const PRESENT: Outcome = Outcome::Present;
    const ABSENT: Outcome = Outcome::Absent;
    const FAILED: Outcome = Outcome::Failed(Failure::Controller);
    /// The middle of the jitter: exactly a period.
    const MIDDLE: f64 = 0.5;

    fn house() -> Household {
        Household::new(fastrand::Rng::with_seed(7))
    }

    #[test]
    fn first_state_is_never_an_arrival() {
        let start = Instant::now();
        let mut alice = Tracker::new(address(1), start);
        assert_eq!(
            alice.record(PRESENT, start, MIDDLE),
            Change::Settled(State::Present)
        );
        let mut bruno = Tracker::new(address(2), start);
        assert_eq!(bruno.record(ABSENT, start, MIDDLE), Change::None);
        assert_eq!(bruno.record(ABSENT, start + PERIOD, MIDDLE), Change::None);
        assert_eq!(
            bruno.record(ABSENT, start + PERIOD * 2, MIDDLE),
            Change::Settled(State::Absent)
        );
    }

    #[test]
    fn leaves_after_three_misses_then_comes_back() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut alice = Tracker::new(address(1), start);
        alice.record(PRESENT, at(0), MIDDLE);
        assert_eq!(alice.due, at(60));
        assert_eq!(alice.record(ABSENT, at(60), MIDDLE), Change::None);
        assert_eq!(alice.state, State::Present, "one miss is not a departure");
        assert_eq!(alice.record(ABSENT, at(120), MIDDLE), Change::None);
        assert_eq!(alice.record(ABSENT, at(180), MIDDLE), Change::Left);
        assert_eq!(alice.state, State::Absent);
        assert_eq!(alice.record(ABSENT, at(240), MIDDLE), Change::None);
        // Back 40 minutes after she was last seen: home at the next answer.
        assert_eq!(alice.record(PRESENT, at(2400), MIDDLE), Change::None);
        assert_eq!(alice.state, State::Absent, "perhaps still in the hall");
        assert_eq!(
            alice.record(PRESENT, at(2460), MIDDLE),
            Change::Arrived {
                away: Duration::from_secs(2400)
            }
        );
        assert_eq!(alice.state, State::Present);
    }

    /// Alice gone (three misses from `start`), as at the start of each case.
    fn gone(start: Instant) -> Tracker {
        let mut alice = Tracker::new(address(1), start);
        alice.record(PRESENT, start, MIDDLE);
        for step in 1..=3u32 {
            alice.record(ABSENT, start + PERIOD * step, MIDDLE);
        }
        assert_eq!(alice.state, State::Absent);
        alice
    }

    #[test]
    fn home_once_seen_for_thirty_seconds() {
        let start = Instant::now();
        let back = start + Duration::from_secs(3600);
        let mut alice = gone(start);
        assert_eq!(alice.record(PRESENT, back, MIDDLE), Change::None);
        assert_eq!(
            alice.record(PRESENT, back + SEEN_BEFORE_ARRIVAL, MIDDLE),
            Change::Arrived {
                away: Duration::from_secs(3600)
            }
        );
    }

    #[test]
    fn seen_twenty_nine_seconds_is_not_yet_home() {
        let start = Instant::now();
        let back = start + Duration::from_secs(3600);
        let mut alice = gone(start);
        alice.record(PRESENT, back, MIDDLE);
        assert_eq!(
            alice.record(PRESENT, back + Duration::from_secs(29), MIDDLE),
            Change::None
        );
        assert_eq!(alice.state, State::Absent);
        // The count goes on from the first answer, not from the last one.
        assert!(matches!(
            alice.record(PRESENT, back + SEEN_BEFORE_ARRIVAL, MIDDLE),
            Change::Arrived { .. }
        ));
    }

    /// Seen 29 s, then lost (the neighbour's flat, the hall): the count
    /// starts again from the next answer.
    #[test]
    fn a_miss_while_waiting_starts_the_count_again() {
        let start = Instant::now();
        let back = start + Duration::from_secs(3600);
        let at = |seconds: u64| back + Duration::from_secs(seconds);
        let mut alice = gone(start);
        alice.record(PRESENT, back, MIDDLE);
        assert_eq!(alice.record(ABSENT, at(29), MIDDLE), Change::None);
        assert_eq!(alice.state, State::Absent, "still away, never a departure");
        // Back again during the wait: a new first answer.
        assert_eq!(alice.record(PRESENT, at(60), MIDDLE), Change::None);
        assert_eq!(alice.record(PRESENT, at(89), MIDDLE), Change::None);
        assert_eq!(
            alice.record(PRESENT, at(90), MIDDLE),
            Change::Arrived {
                away: Duration::from_secs(3660)
            }
        );
    }

    /// A failure while waiting neither confirms nor cancels the return.
    #[test]
    fn a_failure_while_waiting_changes_nothing() {
        let start = Instant::now();
        let back = start + Duration::from_secs(3600);
        let mut alice = gone(start);
        alice.record(PRESENT, back, MIDDLE);
        assert_eq!(
            alice.record(FAILED, back + SEEN_BEFORE_ARRIVAL, MIDDLE),
            Change::None
        );
        assert_eq!(alice.state, State::Absent);
        assert!(matches!(
            alice.record(PRESENT, back + PERIOD, MIDDLE),
            Change::Arrived { .. }
        ));
    }

    /// A long failure while waiting (nabz-bt down): the first answer of the
    /// return is too old, the wait starts again from the next one.
    #[test]
    fn a_long_failure_while_waiting_starts_the_wait_again() {
        let start = Instant::now();
        let back = start + Duration::from_secs(3600);
        let at = |seconds: u64| back + Duration::from_secs(seconds);
        let mut alice = gone(start);
        assert_eq!(alice.record(PRESENT, back, MIDDLE), Change::None);
        for minute in 1..20 {
            assert_eq!(alice.record(FAILED, at(60 * minute), MIDDLE), Change::None);
        }
        assert_eq!(alice.record(PRESENT, at(1200), MIDDLE), Change::None);
        assert_eq!(
            alice.record(PRESENT, at(1260), MIDDLE),
            Change::Arrived {
                away: Duration::from_secs(4800)
            }
        );
    }

    /// The wait is for a return only: the first state after the start, and
    /// a phone at home, are taken at once.
    #[test]
    fn no_wait_when_not_a_return() {
        let start = Instant::now();
        let mut alice = Tracker::new(address(1), start);
        assert_eq!(
            alice.record(PRESENT, start, MIDDLE),
            Change::Settled(State::Present)
        );
        assert_eq!(
            alice.record(PRESENT, start + Duration::from_secs(1), MIDDLE),
            Change::Seen
        );
    }

    /// The same rhythm whatever the state: present, away, failing.
    #[test]
    fn constant_cadence_with_jitter() {
        let start = Instant::now();
        let mut alice = Tracker::new(address(1), start);
        for outcome in [PRESENT, ABSENT, ABSENT, ABSENT, ABSENT, FAILED, PRESENT] {
            alice.record(outcome, start, MIDDLE);
            assert_eq!(alice.due, start + PERIOD);
        }
        alice.record(ABSENT, start, 0.0);
        assert_eq!(alice.due, start + PERIOD.mul_f64(1.0 - JITTER));
        alice.record(ABSENT, start, 1.0);
        assert_eq!(alice.due, start + PERIOD.mul_f64(1.0 + JITTER));
    }

    #[test]
    fn isolated_misses_are_counted_and_forgotten() {
        let start = Instant::now();
        let mut house = house();
        house.follow(&[(1, address(1))], start);
        house.record(1, PRESENT, start);
        for round in 1..10u32 {
            let now = start + PERIOD * 3 * round;
            assert_eq!(house.record(1, ABSENT, now), Change::None);
            assert_eq!(house.record(1, ABSENT, now + PERIOD), Change::None);
            assert_eq!(house.record(1, PRESENT, now + PERIOD * 2), Change::Seen);
        }
        assert_eq!(
            house.trackers.get(&1).map(|t| t.state),
            Some(State::Present)
        );
        assert_eq!(
            house.misses,
            Misses {
                questions: 28,
                isolated: 18
            }
        );
    }

    #[test]
    fn failures_change_nothing() {
        let start = Instant::now();
        let mut alice = Tracker::new(address(1), start);
        alice.record(PRESENT, start, MIDDLE);
        for _ in 0..10 {
            assert_eq!(alice.record(FAILED, start, MIDDLE), Change::None);
        }
        assert_eq!(alice.state, State::Present);
        let mut bruno = Tracker::new(address(2), start);
        assert_eq!(bruno.record(FAILED, start, MIDDLE), Change::None);
        assert_eq!(bruno.state, State::Unknown);
        // Misses then failures: still not gone.
        alice.record(ABSENT, start, MIDDLE);
        alice.record(FAILED, start, MIDDLE);
        alice.record(ABSENT, start, MIDDLE);
        assert_eq!(alice.state, State::Present);
    }

    #[test]
    fn away_since_the_first_miss_when_never_seen() {
        let start = Instant::now();
        let mut bruno = Tracker::new(address(2), start);
        for step in 0..3u32 {
            bruno.record(ABSENT, start + PERIOD * step, MIDDLE);
        }
        let back = start + Duration::from_secs(600);
        assert_eq!(bruno.record(PRESENT, back, MIDDLE), Change::None);
        assert_eq!(
            bruno.record(PRESENT, back + PERIOD, MIDDLE),
            Change::Arrived {
                away: Duration::from_secs(600)
            }
        );
    }

    #[test]
    fn one_question_at_a_time_spaced() {
        let start = Instant::now();
        let mut house = house();
        let started = house.follow(&[(1, address(1)), (2, address(2))], start);
        assert_eq!(started, [1, 2]);
        assert_eq!(house.next(), Some((1, start)));
        house.record(1, PRESENT, start);
        // Bruno is due at once, but GAP after the question to Alice.
        assert_eq!(house.next(), Some((2, start + GAP)));
    }

    /// The card full (MAX_PHONES), half at home (answers in 1.3 s), half
    /// away (calls of 2 s), with the 5 s nabz-bt keeps after each call, for
    /// four hours: a phone at home and a phone away are asked at the same
    /// rhythm (a listener of the radio cannot tell them apart), the jitter
    /// stays, nobody is starved.
    #[test]
    fn full_card_cadence() {
        let start = Instant::now();
        let mut house = house();
        let count = i32::try_from(MAX_PHONES).unwrap_or(6);
        let phones: Vec<(i32, Address)> = (1..=count).map(|id| (id, address(id as u8))).collect();
        house.follow(&phones, start);
        let at_home = |id: i32| id <= count / 2;
        let mut last: BTreeMap<i32, Instant> = BTreeMap::new();
        let mut periods: BTreeMap<bool, Vec<f64>> = BTreeMap::new();
        let mut now = start;
        let mut chip_free = start;
        while now < start + Duration::from_secs(4 * 3600) {
            let Some((id, when)) = house.next() else {
                break;
            };
            let asked_at = now.max(when);
            if let Some(previous) = last.insert(id, asked_at) {
                periods
                    .entry(at_home(id))
                    .or_default()
                    .push((asked_at - previous).as_secs_f64());
            }
            let (outcome, call) = if at_home(id) {
                (PRESENT, Duration::from_millis(1300))
            } else {
                (ABSENT, Duration::from_secs(2))
            };
            house.record(id, outcome, asked_at);
            // The answer comes at the end of the call, which waits for the chip.
            now = asked_at.max(chip_free) + call;
            chip_free = now + DAEMON_GAP;
        }
        let stats = |values: &[f64]| {
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            let variance =
                values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64;
            (
                mean,
                variance.sqrt(),
                values.iter().copied().fold(0.0, f64::max),
            )
        };
        let (home_mean, home_spread, home_longest) = stats(&periods[&true]);
        let (away_mean, away_spread, away_longest) = stats(&periods[&false]);
        let period = PERIOD.as_secs_f64();
        assert!(
            (home_mean - away_mean).abs() < 0.5,
            "{home_mean} / {away_mean}"
        );
        // A little over the period: a phone due waits now and then for the
        // question before it.
        assert!((period..period + 3.0).contains(&away_mean), "{away_mean}");
        // Uniform within ± 9 s: a spread of about 5 s, at home as away.
        for spread in [home_spread, away_spread] {
            assert!((4.0..6.5).contains(&spread), "spread {spread}");
        }
        // At worst, the longest period, then the questions of all the others.
        let longest = PERIOD.mul_f64(1.0 + JITTER) + SLOT * (count.unsigned_abs() - 1);
        for observed in [home_longest, away_longest] {
            assert!(observed <= longest.as_secs_f64(), "{observed}");
        }
    }

    #[test]
    fn everyone_away() {
        let start = Instant::now();
        let mut house = house();
        assert!(!house.all_away(start), "nobody followed");
        house.follow(&[(1, address(1)), (2, address(2))], start);
        for step in 0..3u32 {
            let now = start + PERIOD * step;
            house.record(1, ABSENT, now);
            assert!(!house.all_away(now));
            house.record(2, ABSENT, now);
        }
        assert!(house.all_away(start + PERIOD * 2));
        // Bruno back: home (and the house no longer away) at the next answer.
        house.record(2, PRESENT, start + PERIOD * 3);
        assert!(house.all_away(start + PERIOD * 3));
        house.record(2, PRESENT, start + PERIOD * 4);
        assert!(!house.all_away(start + PERIOD * 4));
    }

    /// A phone that stays unknown (its questions fail) holds the house back
    /// for UNKNOWN_GRACE only.
    #[test]
    fn unknown_phone_does_not_block_for_ever() {
        let start = Instant::now();
        let mut house = house();
        house.follow(&[(1, address(1)), (2, address(2))], start);
        for step in 0..3u32 {
            let now = start + PERIOD * step;
            house.record(1, ABSENT, now);
            house.record(2, FAILED, now);
        }
        assert!(!house.all_away(start + PERIOD * 3));
        assert!(house.all_away(start + UNKNOWN_GRACE));
    }

    #[test]
    fn removing_last_present_phone() {
        let start = Instant::now();
        let mut house = house();
        house.follow(&[(1, address(1)), (2, address(2))], start);
        house.record(1, PRESENT, start);
        for step in 0..3u32 {
            house.record(2, ABSENT, start + PERIOD * step);
        }
        let now = start + PERIOD * 3;
        assert!(!house.all_away(now));
        // Alice removed from the card: everyone left is away.
        house.follow(&[(2, address(2))], now);
        assert!(house.all_away(now));
    }

    #[test]
    fn follow_keeps_known_phones() {
        let start = Instant::now();
        let mut house = house();
        house.follow(&[(1, address(1)), (2, address(2))], start);
        house.record(1, PRESENT, start);
        // Bruno's address changed, Chloé added…
        let started = house.follow(&[(1, address(1)), (2, address(3)), (3, address(4))], start);
        assert_eq!(started, [2, 3]);
        assert_eq!(
            house.trackers.get(&1).map(|t| t.state),
            Some(State::Present)
        );
        // …Alice removed.
        house.follow(&[(2, address(3))], start);
        assert_eq!(house.trackers.keys().copied().collect::<Vec<_>>(), [2]);
        assert_eq!(house.record(9, PRESENT, start), Change::None);
    }
}
