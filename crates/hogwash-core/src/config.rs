//! Physics and rules tuning.
//!
//! [`PhysicsConfig::classic`] reproduces the documented 1984 rules. Per-cave
//! values (diamond counts, time limits, magic-wall windows, amoeba growth)
//! ride on the [`crate::cave::CaveDefinition`], which carries its own
//! [`PhysicsConfig`]; the classic config is the template caves override.

use serde::{Deserialize, Serialize};

/// A deterministic rational probability, e.g. `7/8` or `227/1000`.
///
/// The engine never uses floating point: all randomness is integer arithmetic
/// so replays verify identically on every platform. `u16` is wide enough for
/// the classic per-mille thresholds (`227/1000`) as well as simple ratios.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Chance {
    /// Successful outcomes.
    pub numerator: u16,
    /// Total equally-likely outcomes. A `denominator` of `0` makes the ratio
    /// meaningless and [`Chance::is_certain`] returns `false`.
    pub denominator: u16,
}

impl Chance {
    /// Creates a chance of `numerator` out of `denominator`.
    pub const fn new(numerator: u16, denominator: u16) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    /// A chance that never occurs.
    pub const ZERO: Self = Self::new(0, 1);

    /// A chance that always occurs.
    pub const CERTAIN: Self = Self::new(1, 1);

    /// Whether this chance is zero.
    pub const fn is_zero(self) -> bool {
        self.numerator == 0
    }

    /// Whether this chance is certain.
    pub const fn is_certain(self) -> bool {
        self.numerator >= self.denominator && self.denominator > 0
    }
}

/// Amoeba growth tuning (see the classic `AmoebaGrowthProb` /
/// `AmoebaThreshold` attributes).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct AmoebaConfig {
    /// Per-tick growth probability while the colony grows slowly.
    pub slow_growth_prob: Chance,
    /// Per-tick growth probability once the colony grows fast.
    pub fast_growth_prob: Chance,
    /// Tick at which the colony switches from slow to fast growth (the C64
    /// reuses the magic-wall time as this switch point).
    pub fast_growth_after_ticks: u32,
    /// Fraction of the cave area the colony may occupy before every cell
    /// converts into boulders (classic default `0.227`).
    pub threshold: Chance,
}

impl AmoebaConfig {
    /// The documented classic defaults (`0.03` / `0.25` growth, `0.227`
    /// threshold).
    pub const fn classic() -> Self {
        Self {
            slow_growth_prob: Chance::new(3, 100),
            fast_growth_prob: Chance::new(25, 100),
            fast_growth_after_ticks: 0,
            threshold: Chance::new(227, 1000),
        }
    }
}

/// Scoring tuning.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct ScoringConfig {
    /// Points per diamond collected.
    pub diamond_value: u32,
    /// Points per diamond collected *after* the quota is met (classic
    /// "extra diamond value").
    pub extra_diamond_value: u32,
    /// Points awarded per remaining tick when the cave is completed.
    pub time_bonus_per_tick: u32,
}

impl ScoringConfig {
    /// The documented classic defaults.
    pub const fn classic() -> Self {
        Self {
            diamond_value: 10,
            extra_diamond_value: 15,
            time_bonus_per_tick: 0,
        }
    }
}

/// Physics and rules tuning for a run.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct PhysicsConfig {
    /// Milliseconds of wall-clock time per logic tick (the renderer
    /// interpolates between ticks; the simulation only sees ticks).
    pub tick_ms: u32,
    /// Probability that a pushed boulder actually moves (classic `7/8`: one
    /// tick in eight the push "sticks" and nothing moves).
    pub push_success: Chance,
    /// Ticks a magic wall stays active for. While active, a falling boulder
    /// striking it (with an empty cell below) becomes a diamond, and a falling
    /// diamond becomes a boulder. `0` disables the transformation; caves
    /// supply the real window.
    pub magic_wall_time_ticks: u32,
    /// Amoeba growth tuning.
    pub amoeba: AmoebaConfig,
    /// Scoring.
    pub scoring: ScoringConfig,
}

impl PhysicsConfig {
    /// The documented 1984 defaults: 150 ms ticks, 7/8 push success, classic
    /// amoeba and scoring values.
    pub const fn classic() -> Self {
        Self {
            tick_ms: 150,
            push_success: Chance::new(7, 8),
            magic_wall_time_ticks: 0,
            amoeba: AmoebaConfig::classic(),
            scoring: ScoringConfig::classic(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_push_is_seven_eighths() {
        let cfg = PhysicsConfig::classic();
        assert_eq!(cfg.push_success.numerator, 7);
        assert_eq!(cfg.push_success.denominator, 8);
        assert_eq!(cfg.tick_ms, 150);
    }

    #[test]
    fn chance_helpers() {
        assert!(Chance::ZERO.is_zero());
        assert!(!Chance::ZERO.is_certain());
        assert!(Chance::CERTAIN.is_certain());
        assert!(!Chance::new(7, 8).is_certain());
    }

    #[test]
    fn classic_amoeba_threshold_is_227_per_mille() {
        let amoeba = AmoebaConfig::classic();
        assert_eq!(amoeba.threshold.numerator, 227);
        assert_eq!(amoeba.threshold.denominator, 1000);
    }
}
