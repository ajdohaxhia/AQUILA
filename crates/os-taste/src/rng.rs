// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A small deterministic random generator, so the same seed always makes the same questions and the same
//! particle cloud. SplitMix64 as described by G. L. Steele Jr., D. Lea and C. H. Flood, "Fast Splittable
//! Pseudorandom Number Generators", OOPSLA 2014. No dependencies, no hidden state, no system randomness.

/// SplitMix64: one 64-bit state word, a bijective mix for every output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// A generator for `seed`. Every `u64` is a valid seed, including zero.
    pub const fn new(seed: u64) -> Rng {
        Rng { state: seed }
    }

    /// The next 64 random bits.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in [0, 1), using the top 24 bits (exact in `f32`).
    #[inline]
    pub fn unit(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / 16_777_216.0)
    }

    /// A number in [-1, 1).
    #[inline]
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    /// Fisher-Yates shuffle in place. Every permutation is equally likely.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        let mut i = items.len();
        while i > 1 {
            i -= 1;
            let j = (self.next_u64() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_numbers() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut c = Rng::new(43);
        assert_ne!(Rng::new(42).next_u64(), c.next_u64());
    }

    #[test]
    fn ranges_and_spread() {
        let mut rng = Rng::new(7);
        let mut sum = 0.0f64;
        let mut low = 1.0f32;
        let mut high = -1.0f32;
        for _ in 0..20_000 {
            let x = rng.signed();
            assert!((-1.0..1.0).contains(&x));
            low = low.min(x);
            high = high.max(x);
            sum += x as f64;
        }
        // Uniform on [-1, 1): the mean is near zero and both ends are reached.
        assert!((sum / 20_000.0).abs() < 0.02, "mean {}", sum / 20_000.0);
        assert!(low < -0.99 && high > 0.99, "range {low}..{high}");
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut rng = Rng::new(99);
        let mut items: Vec<u32> = (0..64).collect();
        rng.shuffle(&mut items);
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..64).collect::<Vec<_>>());
        assert_ne!(items, (0..64).collect::<Vec<_>>());
    }
}
