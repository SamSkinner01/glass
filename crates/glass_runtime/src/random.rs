//! `std.random`, reproducible from a seed (PROMPT.md §4.9).
//!
//! The generator is xoshiro256** seeded through SplitMix64, written out here so that a
//! seed gives the same sequence in every Glass version and on every platform: `glass test
//! --seed N` replays a failure exactly. The algorithms behind each function (Lemire's
//! unbiased range reduction, 53-bit floats, Fisher–Yates) are part of that contract; don't
//! change them without changing the seed format.

use crate::panic::{Panic, RtResult};

/// SplitMix64: expands a 64-bit seed into the generator state.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A seeded xoshiro256** generator. Not thread-safe; share it behind a lock.
#[derive(Debug, Clone)]
pub struct Rng {
    s: [u64; 4],
    seed: u64,
}

impl Rng {
    /// The generator for `seed`.
    pub fn from_seed(seed: u64) -> Rng {
        let mut sm = seed;
        let s = [splitmix64(&mut sm), splitmix64(&mut sm), splitmix64(&mut sm), splitmix64(&mut sm)];
        Rng { s, seed }
    }

    /// A generator seeded from the OS ([`entropy_seed`]), for `glass run`.
    pub fn from_entropy() -> Rng {
        Rng::from_seed(entropy_seed())
    }

    /// The seed this generator started from (printed when a test fails).
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// A uniform value in `0..n` (`n > 0`), without modulo bias (Lemire's method).
    pub fn below(&mut self, n: u64) -> u64 {
        debug_assert!(n > 0);
        let mut m = (self.next_u64() as u128) * (n as u128);
        let mut low = m as u64;
        if low < n {
            let threshold = n.wrapping_neg() % n;
            while low < threshold {
                m = (self.next_u64() as u128) * (n as u128);
                low = m as u64;
            }
        }
        (m >> 64) as u64
    }

    /// `random.int(min:, max:)`: uniform over `min..=max`, both ends included. Panics (R0013)
    /// when `min > max`.
    pub fn int(&mut self, min: i64, max: i64) -> RtResult<i64> {
        if min > max {
            return Err(Panic::invalid_arg(format!("random.int(min: {min}, max: {max}): min is greater than max")));
        }
        let span = (max as i128 - min as i128) as u128 + 1;
        if span > u64::MAX as u128 {
            return Ok(self.next_u64() as i64);
        }
        Ok((min as i128 + self.below(span as u64) as i128) as i64)
    }

    /// `random.float()`: uniform in `[0.0, 1.0)`, with 53 random bits.
    pub fn float(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// For `random.choice(items)`: a uniform index into a list of length `len`, or `None`
    /// when it is empty.
    pub fn choice_index(&mut self, len: usize) -> Option<usize> {
        (len > 0).then(|| self.below(len as u64) as usize)
    }

    /// For `random.shuffled(items)`: shuffles in place (Fisher–Yates, from the end).
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

/// 64 bits from the OS (`/dev/urandom`), falling back to the clock, the process id and the
/// std hasher's random keys where that file doesn't exist.
pub fn entropy_seed() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            return u64::from_le_bytes(buf);
        }
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.write_u32(std::process::id());
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_sequences_are_stable() {
        // Pinned values: changing them breaks `--seed` replay across versions.
        let mut r = Rng::from_seed(42);
        let first: Vec<u64> = (0..3).map(|_| r.next_u64()).collect();
        let mut again = Rng::from_seed(42);
        assert_eq!(first, (0..3).map(|_| again.next_u64()).collect::<Vec<_>>());
        let mut sm = 0u64;
        assert_eq!(splitmix64(&mut sm), 0xE220_A839_7B1D_CDAF); // SplitMix64 reference value
        assert_eq!(first, [GOLDEN_42[0], GOLDEN_42[1], GOLDEN_42[2]]);
        assert_ne!(Rng::from_seed(43).next_u64(), first[0]);
        assert_eq!(Rng::from_seed(7).seed(), 7);
    }

    // Cross-checked against an independent implementation of SplitMix64 + xoshiro256**.
    const GOLDEN_42: [u64; 3] = [0x1578_0B2E_0C2E_C716, 0x6104_D986_6D11_3A7E, 0xAE17_5332_39E4_99A1];

    #[test]
    fn int_covers_range_inclusively() {
        let mut r = Rng::from_seed(1);
        let mut seen = [false; 6];
        for _ in 0..1000 {
            let v = r.int(-2, 3).unwrap();
            assert!((-2..=3).contains(&v));
            seen[(v + 2) as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(r.int(5, 5).unwrap(), 5);
        assert_eq!(r.int(3, 2).unwrap_err().code, "R0013");
        let _ = r.int(i64::MIN, i64::MAX).unwrap();
        let v = r.int(i64::MAX - 1, i64::MAX).unwrap();
        assert!(v >= i64::MAX - 1);
    }

    #[test]
    fn floats_in_unit_interval() {
        let mut r = Rng::from_seed(2);
        for _ in 0..1000 {
            let f = r.float();
            assert!((0.0..1.0).contains(&f));
        }
    }

    #[test]
    fn choice_and_shuffle() {
        let mut r = Rng::from_seed(3);
        assert_eq!(r.choice_index(0), None);
        assert!(r.choice_index(5).unwrap() < 5);
        let mut v: Vec<i32> = (0..20).collect();
        r.shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        assert_ne!(v, sorted);
        let mut a: Vec<i32> = (0..20).collect();
        let mut b = a.clone();
        Rng::from_seed(9).shuffle(&mut a);
        Rng::from_seed(9).shuffle(&mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn entropy_differs() {
        assert_ne!(entropy_seed(), entropy_seed());
    }
}
