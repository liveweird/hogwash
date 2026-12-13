//! Movable entities: the miner, the enemies, and the amoeba colony.

use serde::{Deserialize, Serialize};

use crate::{Direction, Point};

/// The two wandering enemy types of the classic game.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EnemyKind {
    /// Follows walls keeping **left**-hand contact; explodes into empty space
    /// on contact with the miner or the amoeba.
    Firefly,
    /// Follows walls keeping **right**-hand contact; explodes into a 3x3 patch
    /// of diamonds on contact with the miner, the amoeba, or falling objects.
    Butterfly,
}

impl EnemyKind {
    /// Whether this enemy hugs walls with its left hand (firefly) or its right
    /// hand (butterfly).
    pub const fn follows_left_hand(self) -> bool {
        matches!(self, EnemyKind::Firefly)
    }
}

/// The miner ("Rockford" in the original).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Player {
    /// Current cell.
    pub pos: Point,
    /// Direction the miner is facing (used by the renderer and by "snapping").
    pub facing: Direction,
}

impl Player {
    /// Creates a miner at `pos` facing `facing`.
    pub const fn new(pos: Point, facing: Direction) -> Self {
        Self { pos, facing }
    }
}

/// A firefly or butterfly.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Enemy {
    /// Which kind of enemy this is.
    pub kind: EnemyKind,
    /// Current cell.
    pub pos: Point,
    /// Current travel direction (updated by the wall-hugging scan).
    pub facing: Direction,
}

impl Enemy {
    /// Creates an enemy at `pos` traveling in `facing`.
    pub const fn new(kind: EnemyKind, pos: Point, facing: Direction) -> Self {
        Self { kind, pos, facing }
    }
}

/// One cell of the amoeba colony.
///
/// The classic amoeba is a colony of cells that grows pseudo-randomly into
/// adjacent empty/dirt cells. `timer` is the per-cell growth countdown the
/// engine decrements each tick (semantics finalised in Phase 2 with the
/// growth tests).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct AmoebaCell {
    /// Current cell.
    pub pos: Point,
    /// Per-cell growth countdown, in ticks.
    pub timer: u16,
}

impl AmoebaCell {
    /// Creates an amoeba cell at `pos` with an initial growth `timer`.
    pub const fn new(pos: Point, timer: u16) -> Self {
        Self { pos, timer }
    }
}

/// Convenience alias for the colony as stored on the [`crate::world::World`].
pub type AmoebaColony = Vec<AmoebaCell>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemy_kinds_follow_opposite_hands() {
        assert!(EnemyKind::Firefly.follows_left_hand());
        assert!(!EnemyKind::Butterfly.follows_left_hand());
    }
}
