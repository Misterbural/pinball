use serde::{Deserialize, Serialize};

/// Deterministic `Xoshiro256++` pseudo-random number generator with explicit seed (PH-3).
///
/// Pure Rust without OS entropy so native and `wasm32-unknown-unknown` runs with the
/// same seed produce bit-identical sequences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Xoshiro256PlusPlus {
    state: [u64; 4],
}

impl Xoshiro256PlusPlus {
    /// Constructs a generator from a 64-bit seed using `SplitMix64` state expansion.
    pub fn from_seed(seed: u64) -> Self {
        let mut sm = seed;
        let mut state = [0u64; 4];
        for word in &mut state {
            sm = sm.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = sm;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            *word = z ^ (z >> 31);
        }
        if state == [0, 0, 0, 0] {
            state = [
                0x9E37_79B9_7F4A_7C15,
                0xBF58_476D_1CE4_E5B9,
                0x94D0_49BB_1331_11EB,
                0xD6E8_FEB8_6659_FD93,
            ];
        }
        Self { state }
    }

    /// Returns the internal 256-bit state (used for deterministic state hashing).
    #[inline]
    pub const fn state(&self) -> [u64; 4] {
        self.state
    }

    /// Generates the next deterministic `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = self.state[0]
            .wrapping_add(self.state[3])
            .rotate_left(23)
            .wrapping_add(self.state[0]);

        let t = self.state[1] << 17;

        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];

        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);

        result
    }

    /// Generates a deterministic `f64` uniformly distributed in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / ((1u64 << 53) as f64);
        ((self.next_u64() >> 11) as f64) * SCALE
    }

    /// Generates a deterministic `f64` uniformly distributed in `[min, max)` (or `min` if `max <= min`).
    #[inline]
    pub fn gen_range_f64(&mut self, min: f64, max: f64) -> f64 {
        if max <= min {
            min
        } else {
            min + (max - min) * self.next_f64()
        }
    }

    /// Generates a deterministic `f64` uniformly distributed in `[-half_width, half_width)`.
    #[inline]
    pub fn gen_symmetric(&mut self, half_width: f64) -> f64 {
        if half_width <= 0.0 {
            0.0
        } else {
            (2.0 * self.next_f64() - 1.0) * half_width
        }
    }

    /// Generates a standard normal `N(0, 1)` sample via Box-Muller transform.
    #[inline]
    pub fn next_normal(&mut self) -> f64 {
        let u1 = self.next_f64().max(1e-15);
        let u2 = self.next_f64();
        let r = (-2.0 * u1.ln()).sqrt();
        let theta = core::f64::consts::TAU * u2;
        r * theta.cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_sequence() {
        let mut a = Xoshiro256PlusPlus::from_seed(123456);
        let mut b = Xoshiro256PlusPlus::from_seed(123456);
        for _ in 0..1000 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut c = Xoshiro256PlusPlus::from_seed(654321);
        assert_ne!(a.next_u64(), c.next_u64());
    }

    #[test]
    fn zero_seed_non_degenerate() {
        let mut rng = Xoshiro256PlusPlus::from_seed(0);
        let v1 = rng.next_u64();
        let v2 = rng.next_u64();
        assert_ne!(v1, 0);
        assert_ne!(v1, v2);
    }

    #[test]
    fn unit_interval_bounds() {
        let mut rng = Xoshiro256PlusPlus::from_seed(42);
        for _ in 0..10_000 {
            let u = rng.next_f64();
            assert!((0.0..1.0).contains(&u));
        }
    }
}
