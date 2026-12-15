//! The deterministic in-run pseudo-random generator.
//!
//! # Why this exists
//!
//! The original 1984 game sourced its gameplay randomness (whether a push
//! connects, which way the amoeba grows) from the CIA timer — real hardware
//! timing, which is *not* reproducible. That is fine for a one-off game but
//! fatal for a replay-verified leaderboard: a server must re-run a submitted
//! replay and get bit-identical results on every platform.
//!
//! So the re-creation replaces the CIA timer with this pure integer generator,
//! seeded deterministically from [`crate::cave::CaveDefinition::seed`]. Given
//! the same cave and the same ordered inputs, every draw is identical everywhere
//! — which is what makes [`crate::replay::Replay`] verification possible.
//!
//! It is deliberately *not* the C64 cave generator ([`crate::c64::C64Random`]):
//! that one is pinned by disassembly reference vectors and exists to reproduce
//! the original cave *layouts*. This generator only has to be deterministic,
//! well-distributed and float-free; it uses the public-domain SplitMix64 mixer
//! over a 64-bit counter, which has no zero-state degeneracy and a 2^64 period.

use serde::{Deserialize, Serialize};

use crate::config::Chance;

/// SplitMix64 golden-ratio constant (the 64-bit odd increment).
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

/// The deterministic in-run pseudo-random generator.
///
/// Seeded from the cave's [`u16`] seed; every draw is a pure function of the
/// seed and the number of prior draws, so two runs of the same cave with the
/// same inputs consume the stream identically.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct RunRandom {
    state: u64,
}

impl RunRandom {
    /// Creates a generator seeded from `seed`.
    ///
    /// Any `u16` seed is valid (including `0`): SplitMix64 has no
    /// zero-state degeneracy, so the stream is well-defined for every seed.
    pub const fn new(seed: u16) -> Self {
        Self { state: seed as u64 }
    }

    /// Advances the counter and returns the next 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GOLDEN);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Advances the generator and returns the next 32-bit value.
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// The generator's current phase: its internal counter state.
    ///
    /// Every draw advances it, and two generators that share a phase draw
    /// identically from here on — so the phase is part of an engine state's
    /// identity. Anything that deduplicates or memoises engine states (the
    /// cave solver's seen-set) must include it: two runs at the same visible
    /// state but different phases have different futures.
    pub const fn phase(&self) -> u64 {
        self.state
    }

    /// Returns a uniform value in `0..n`.
    ///
    /// Uses modulo reduction; for the small `n` this engine draws with (up to
    /// a few thousand) the bias against a 32-bit draw is far below any
    /// gameplay-relevant threshold. `n == 0` yields `0`.
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            self.next_u32() % n
        }
    }

    /// Draws once against `chance`, returning `true` with probability
    /// `numerator / denominator`.
    ///
    /// Integer-only: a `denominator` of `0` is meaningless and returns `false`
    /// (matching [`Chance::is_certain`]); a numerator at or past the
    /// denominator is certain and returns `true` without consuming a draw.
    pub fn chance(&mut self, chance: Chance) -> bool {
        if chance.denominator == 0 {
            return false;
        }
        if chance.numerator >= chance.denominator {
            return true;
        }
        self.below(u32::from(chance.denominator)) < u32::from(chance.numerator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_stream() {
        let mut a = RunRandom::new(0x0A);
        let mut b = RunRandom::new(0x0A);
        for _ in 0..1024 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn zero_seed_is_not_degenerate() {
        // SplitMix64 must produce a non-trivial stream from seed 0.
        let mut rng = RunRandom::new(0);
        let first = rng.next_u64();
        assert_ne!(first, 0);
        let mut all_zero = true;
        for _ in 0..64 {
            if rng.next_u64() != 0 {
                all_zero = false;
                break;
            }
        }
        assert!(!all_zero, "seed 0 must not stall at zero");
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = RunRandom::new(0x0000);
        let mut b = RunRandom::new(0x0001);
        let mut same = true;
        for _ in 0..64 {
            if a.next_u64() != b.next_u64() {
                same = false;
                break;
            }
        }
        assert!(!same, "distinct seeds must diverge");
    }

    #[test]
    fn below_respects_bounds() {
        let mut rng = RunRandom::new(7);
        for _ in 0..512 {
            let v = rng.below(8);
            assert!((0..8).contains(&v));
        }
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
    }

    #[test]
    fn phase_advances_with_draws() {
        let mut a = RunRandom::new(0x0A);
        let mut b = RunRandom::new(0x0A);
        assert_eq!(
            a.phase(),
            b.phase(),
            "the same seed starts at the same phase"
        );
        a.next_u64();
        assert_ne!(a.phase(), b.phase(), "a draw advances the phase");
        for _ in 0..7 {
            a.next_u64();
        }
        for _ in 0..8 {
            b.next_u64();
        }
        assert_eq!(
            a.phase(),
            b.phase(),
            "the same number of draws lands on the same phase"
        );
    }

    #[test]
    fn chance_edges() {
        let mut rng = RunRandom::new(3);
        // Zero denominator is meaningless -> never.
        assert!(!rng.chance(Chance::new(5, 0)));
        // Certain without consuming ambiguity.
        assert!(rng.chance(Chance::CERTAIN));
        assert!(!rng.chance(Chance::ZERO));
    }

    #[test]
    fn chance_frequency_is_roughly_right() {
        // 7/8 should land close to 875‰ over many draws (loose band: the
        // point is determinism + no float, not distribution proof). Integer
        // arithmetic only — the crate never touches floating point.
        let mut rng = RunRandom::new(12345);
        let mut hits = 0u32;
        let trials = 4096u32;
        for _ in 0..trials {
            if rng.chance(Chance::new(7, 8)) {
                hits += 1;
            }
        }
        let permille = hits * 1000 / trials;
        assert!(
            (800..=950).contains(&permille),
            "7/8 drew {permille}‰, expected ~875‰"
        );
    }
}
