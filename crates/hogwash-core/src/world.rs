//! The mutable game state.
//!
//! Phase 1 ships the state container and its pure construction from a
//! [`CaveDefinition`]. The tick engine — the top-to-bottom, left-to-right scan
//! with per-tick `has_moved` flags — lands in Phase 2 and evolves this state.

use serde::{Deserialize, Serialize};

use crate::{AmoebaCell, CaveDefinition, Direction, Enemy, EnemyKind, Grid, PhysicsConfig, Player};

/// Why a run ended in failure.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum FailureCause {
    /// A falling boulder or diamond crushed the miner.
    Crushed,
    /// An enemy caught the miner.
    Enemy(EnemyKind),
    /// The time limit expired.
    Timeout,
    /// The miner triggered the manual self-destruct (abort) input.
    SelfDestruct,
}

/// How a run is progressing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum RunStatus {
    /// The run is in progress.
    #[default]
    Running,
    /// The miner reached the open exit; remaining time became bonus score.
    Completed,
    /// The run ended in failure (see [`FailureCause`]).
    Failed,
}

/// The full mutable game state of one run.
///
/// Constructed from a [`CaveDefinition`]; evolved tick-by-tick by the Phase 2
/// engine. Every field is plain data so a [`crate::event::Snapshot`] can be
/// exported for the renderer and a replay can be verified deterministically.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct World {
    /// The tile grid.
    pub grid: Grid,
    /// The miner.
    pub player: Player,
    /// The enemy colony.
    pub enemies: Vec<Enemy>,
    /// The amoeba colony.
    pub amoeba: Vec<AmoebaCell>,
    /// Physics and rules tuning.
    pub config: PhysicsConfig,
    /// Diamonds required to open the exit.
    pub quota: u16,
    /// Diamonds collected so far.
    pub gems_collected: u16,
    /// Total run time, in logic ticks.
    pub time_limit_ticks: u32,
    /// Logic ticks elapsed so far.
    pub ticks_elapsed: u32,
    /// Score so far.
    pub score: u32,
    /// Whether the exit has opened (quota met).
    pub exit_open: bool,
    /// How the run is progressing.
    pub status: RunStatus,
    /// Why the run failed, if it did.
    pub failure: Option<FailureCause>,
    /// Deterministic seed the in-run PRNG is derived from.
    pub seed: u16,
}

impl World {
    /// Builds the initial state from a decoded cave. Pure: no RNG draws, no
    /// side effects — the same cave always yields the same starting world.
    pub fn new(cave: &CaveDefinition) -> Self {
        Self {
            grid: cave.grid.clone(),
            player: Player::new(cave.player_start, Direction::Right),
            enemies: cave.enemy_spawns.clone(),
            amoeba: cave.amoeba_spawns.clone(),
            config: cave.physics,
            quota: cave.quota,
            gems_collected: 0,
            time_limit_ticks: cave.time_limit_ticks,
            ticks_elapsed: 0,
            score: 0,
            exit_open: false,
            status: RunStatus::Running,
            failure: None,
            seed: cave.seed,
        }
    }

    /// Whether the run is still in progress.
    pub fn is_running(&self) -> bool {
        matches!(self.status, RunStatus::Running)
    }

    /// Logic ticks remaining before the time limit expires.
    pub fn time_remaining_ticks(&self) -> u32 {
        self.time_limit_ticks.saturating_sub(self.ticks_elapsed)
    }

    /// Whether the miner has met the diamond quota (and the exit may open).
    pub fn quota_met(&self) -> bool {
        self.gems_collected >= self.quota
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CaveDefinition, CaveMeta, CaveSource, Difficulty, Grid, Palette, PhysicsConfig, Point, Tile,
    };

    fn sample_cave() -> CaveDefinition {
        let grid = Grid::new(40, 22, Tile::Empty).unwrap();
        CaveDefinition {
            meta: CaveMeta {
                id: "test".into(),
                name: "Test Cave".into(),
                pack_id: "test-pack".into(),
                pack_name: "Test Pack".into(),
                difficulty: Difficulty::Normal,
                source: CaveSource::C64,
                width: 40,
                height: 22,
            },
            grid,
            player_start: Point::new(3, 4),
            enemy_spawns: vec![],
            amoeba_spawns: vec![],
            quota: 12,
            time_limit_ticks: 1000,
            physics: PhysicsConfig::classic(),
            palette: Palette::classic(),
            seed: 0x0A,
        }
    }

    #[test]
    fn new_starts_running_with_zeroed_progress() {
        let cave = sample_cave();
        let world = World::new(&cave);
        assert!(world.is_running());
        assert_eq!(world.gems_collected, 0);
        assert_eq!(world.score, 0);
        assert_eq!(world.ticks_elapsed, 0);
        assert!(!world.exit_open);
        assert_eq!(world.time_remaining_ticks(), 1000);
        assert!(!world.quota_met());
    }

    #[test]
    fn quota_met_flips_at_quota() {
        let cave = sample_cave();
        let mut world = World::new(&cave);
        world.gems_collected = cave.quota - 1;
        assert!(!world.quota_met());
        world.gems_collected = cave.quota;
        assert!(world.quota_met());
    }
}
