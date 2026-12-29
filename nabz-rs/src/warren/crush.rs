//! The crushes of a rabbit (1.17, « Au fond du pré »): a quiet tie with a
//! rabbit of another family, born of a code accepted on both rabbits, kept
//! by meetings at meadow time. Pure: the time given, nothing sent here
//! (the family sends the signals).
//!
//! A crush passes when this rabbit lets it pass (an adieu goes), when the
//! other does (an adieu comes), or after
//! [`CRUSH_PASSES_DAYS`] without a meeting; « A crush has passed » shows
//! [`CRUSH_PASSED_SHOWN_DAYS`], then the crush is forgotten. A crush that
//! enters the family is forgotten at once, without « passed ».

use nabpresence::warren::{
    CRUSH_PASSED_SHOWN_DAYS, CRUSH_PASSES_DAYS, DAY_SECS, MAX_CRUSHES, MEADOW_EVERY_HOURS,
};
use nostr::prelude::PublicKey;

/// A crush, as `nabwarrend_crush` keeps it (times in seconds here, in
/// milliseconds in the table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crush {
    pub key: PublicKey,
    pub name: String,
    pub family_name: String,
    pub since: u64,
    /// The last meeting played.
    pub last_meadow: Option<u64>,
    /// When it passed (shown a while).
    pub passed_at: Option<u64>,
}

impl Crush {
    fn active(&self) -> bool {
        self.passed_at.is_none()
    }
}

/// The crushes of this rabbit: [`MAX_CRUSHES`] active at most, and those
/// passed lately.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Crushes(Vec<Crush>);

impl Crushes {
    /// The crushes saved, the active ones beyond [`MAX_CRUSHES`] left out
    /// (a row written by hand).
    pub fn new(mut saved: Vec<Crush>) -> Crushes {
        saved.sort_by_key(|crush| crush.since);
        let mut active = 0;
        saved.retain(|crush| {
            active += usize::from(crush.active());
            !crush.active() || active <= MAX_CRUSHES
        });
        Crushes(saved)
    }

    /// Every crush kept, active or passed lately (oldest first).
    pub fn all(&self) -> &[Crush] {
        &self.0
    }

    /// The active crushes.
    pub fn count(&self) -> usize {
        self.0.iter().filter(|crush| crush.active()).count()
    }

    /// Whether `key` is an active crush.
    pub fn is_crush(&self, key: &PublicKey) -> bool {
        self.0
            .iter()
            .any(|crush| crush.active() && crush.key == *key)
    }

    /// The keys of the active crushes.
    pub fn keys(&self) -> Vec<PublicKey> {
        self.0
            .iter()
            .filter(|crush| crush.active())
            .map(|crush| crush.key)
            .collect()
    }

    /// Whether there are [`MAX_CRUSHES`] active crushes: no new one.
    pub fn is_full(&self) -> bool {
        self.count() >= MAX_CRUSHES
    }

    /// A new crush `key`; false if it is one already or there is no room.
    /// A crush passed with the same rabbit is replaced.
    pub fn add(&mut self, key: PublicKey, name: String, family_name: String, now: u64) -> bool {
        if self.is_crush(&key) || self.is_full() {
            return false;
        }
        self.0.retain(|crush| crush.key != key);
        self.0.push(Crush {
            key,
            name,
            family_name,
            since: now,
            last_meadow: None,
            passed_at: None,
        });
        true
    }

    /// A meeting of `key` at `now`: true if played (one each
    /// [`MEADOW_EVERY_HOURS`]; a clock gone back does not hold the next).
    pub fn meadow(&mut self, key: &PublicKey, now: u64) -> bool {
        let every = MEADOW_EVERY_HOURS * 3600;
        let Some(crush) = self
            .0
            .iter_mut()
            .find(|crush| crush.active() && crush.key == *key)
        else {
            return false;
        };
        if crush
            .last_meadow
            .is_some_and(|last| (last..last.saturating_add(every)).contains(&now))
        {
            return false;
        }
        crush.last_meadow = Some(now);
        true
    }

    /// `key` passes (let pass, or an adieu received); true if it was a
    /// crush.
    pub fn pass(&mut self, key: &PublicKey, now: u64) -> bool {
        match self
            .0
            .iter_mut()
            .find(|crush| crush.active() && crush.key == *key)
        {
            Some(crush) => {
                crush.passed_at = Some(now);
                true
            }
            None => false,
        }
    }

    /// Forgets `key` without « passed » (it entered the family); true if
    /// it was there.
    pub fn forget(&mut self, key: &PublicKey) -> bool {
        let before = self.0.len();
        self.0.retain(|crush| crush.key != *key);
        self.0.len() != before
    }

    /// The crushes without a meeting for [`CRUSH_PASSES_DAYS`] pass; those
    /// passed [`CRUSH_PASSED_SHOWN_DAYS`] ago are forgotten. True if any
    /// changed.
    pub fn tick(&mut self, now: u64) -> bool {
        let mut changed = false;
        for crush in &mut self.0 {
            let last = crush.last_meadow.unwrap_or(crush.since).max(crush.since);
            if crush.active() && now >= last.saturating_add(CRUSH_PASSES_DAYS * DAY_SECS) {
                crush.passed_at = Some(now);
                changed = true;
            }
        }
        let before = self.0.len();
        self.0.retain(|crush| {
            crush.passed_at.is_none_or(|passed| {
                now < passed.saturating_add(CRUSH_PASSED_SHOWN_DAYS * DAY_SECS)
            })
        });
        changed || self.0.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::Keys;

    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;

    fn key() -> PublicKey {
        Keys::generate().public_key()
    }

    #[test]
    fn three_at_most_and_once_each() {
        let mut crushes = Crushes::default();
        let noisette = key();
        assert!(crushes.add(noisette, "Noisette".into(), String::new(), NOW));
        assert!(
            !crushes.add(noisette, "Noisette".into(), String::new(), NOW),
            "the same twice"
        );
        assert!(crushes.add(key(), "Grain".into(), String::new(), NOW));
        assert!(crushes.add(key(), "Plume".into(), String::new(), NOW));
        assert!(crushes.is_full());
        assert!(!crushes.add(key(), "Praline".into(), String::new(), NOW));
        assert!(crushes.pass(&noisette, NOW + 1));
        assert!(!crushes.is_full());
        // Again with the one passed: a new crush, no double row.
        assert!(crushes.add(noisette, "Noisette".into(), String::new(), NOW + 2));
        assert_eq!(crushes.all().len(), 3);
    }

    #[test]
    fn one_meeting_in_twenty_hours() {
        let mut crushes = Crushes::default();
        let noisette = key();
        crushes.add(noisette, "Noisette".into(), String::new(), NOW);
        assert!(crushes.meadow(&noisette, NOW + HOUR));
        // Replayed, ten in the minute: refused.
        for second in 0..10 {
            assert!(!crushes.meadow(&noisette, NOW + HOUR + second));
        }
        assert!(!crushes.meadow(&noisette, NOW + 20 * HOUR + HOUR - 1));
        assert!(crushes.meadow(&noisette, NOW + 21 * HOUR));
        // A clock gone back does not hold the next one.
        assert!(crushes.meadow(&noisette, NOW));
        assert!(!crushes.meadow(&key(), NOW + 100 * HOUR), "a stranger");
    }

    #[test]
    fn passes_then_forgotten() {
        let mut crushes = Crushes::default();
        let noisette = key();
        crushes.add(noisette, "Noisette".into(), String::new(), NOW);
        crushes.meadow(&noisette, NOW + HOUR);
        assert!(!crushes.tick(NOW + 30 * 24 * HOUR));
        assert!(crushes.tick(NOW + 30 * 24 * HOUR + HOUR));
        assert!(!crushes.is_crush(&noisette));
        assert_eq!(crushes.all().len(), 1, "« passed » shown");
        assert!(!crushes.tick(NOW + 37 * 24 * HOUR));
        assert!(crushes.tick(NOW + 37 * 24 * HOUR + HOUR));
        assert!(crushes.all().is_empty());
    }

    #[test]
    fn entered_the_family_forgotten_at_once() {
        let mut crushes = Crushes::default();
        let noisette = key();
        crushes.add(noisette, "Noisette".into(), String::new(), NOW);
        assert!(crushes.forget(&noisette));
        assert!(crushes.all().is_empty());
        assert!(!crushes.pass(&noisette, NOW), "nothing to pass");
    }

    #[test]
    fn saved_rows_bounded() {
        let rows: Vec<Crush> = (0..5)
            .map(|i| Crush {
                key: key(),
                name: format!("L{i}"),
                family_name: String::new(),
                since: NOW + i,
                last_meadow: None,
                passed_at: None,
            })
            .collect();
        let crushes = Crushes::new(rows);
        assert_eq!(crushes.count(), MAX_CRUSHES);
        assert_eq!(crushes.all()[0].name, "L0", "the oldest kept");
    }
}
