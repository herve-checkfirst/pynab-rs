//! The generator of the draws: SplitMix64 (Steele, Lea and Flood, 2014),
//! small and the same on every machine, so that a seed gives the same
//! sentence on the rabbit and in the tests. Not for secrets.

/// A generator started from a seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `count` (0 if `count` is 0); the bias of the modulo
    /// is of one in 2^54 for our lists.
    pub fn below(&mut self, count: usize) -> usize {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        if count == 0 {
            return 0;
        }
        usize::try_from(self.next() % count).unwrap_or(0)
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    /// One of `items`, None if there is none.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.below(items.len()))
    }

    /// One of `items` for which `keep` holds, None if there is none.
    pub fn pick_where<'a, T>(
        &mut self,
        items: &'a [T],
        keep: impl Fn(&T) -> bool,
    ) -> Option<&'a T> {
        self.pick_map(items, |item| keep(item).then_some(item))
    }

    /// What `map` makes of one of `items`, drawn among those it makes
    /// something of; None if there is none. Without allocation: the items
    /// are gone through twice.
    pub fn pick_map<'a, T, U>(
        &mut self,
        items: &'a [T],
        map: impl Fn(&'a T) -> Option<U>,
    ) -> Option<U> {
        let count = items.iter().filter_map(&map).count();
        let index = self.below(count);
        items.iter().filter_map(map).nth(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_numbers() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        let first: Vec<usize> = (0..20).map(|_| a.below(1000)).collect();
        let second: Vec<usize> = (0..20).map(|_| b.below(1000)).collect();
        assert_eq!(first, second);
        let mut other = Rng::new(43);
        assert_ne!(
            first,
            (0..20).map(|_| other.below(1000)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn bounds() {
        let mut rng = Rng::new(7);
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.pick::<u8>(&[]), None);
        assert!((0..1000).all(|_| rng.below(3) < 3));
        assert!((0..100).all(|_| !rng.chance(0)));
        assert!((0..100).all(|_| rng.chance(100)));
        assert_eq!(rng.pick_where(&[1, 2, 3], |n| *n == 2), Some(&2));
        assert_eq!(rng.pick_where(&[1, 3], |n| *n == 2), None);
        assert_eq!(
            rng.pick_map(&[1, 2, 3], |n| (*n > 2).then_some(n * 10)),
            Some(30)
        );
        assert_eq!(rng.pick_map(&[1, 2], |n| (*n > 2).then_some(n * 10)), None);
    }
}
