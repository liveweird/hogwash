//! Replay records: the ordered input sequence a run is verified against.
//!
//! Determinism is the contract that makes replays meaningful: the same
//! [`crate::cave::CaveDefinition`] plus the same ordered [`ReplayInput`]s always
//! produce the same run. The Phase 3 server re-runs a submitted replay through
//! [`crate::world::World`] and checks the resulting score and completion before
//! persisting it to the leaderboard.

use serde::{Deserialize, Serialize};

use crate::{CaveDefinition, CoreError, Engine, InputFlags, RunStatus};

/// One recorded input, applied at exactly `tick`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct ReplayInput {
    /// The 0-based logic tick this input applies to.
    pub tick: u32,
    /// The input held on that tick.
    pub input: InputFlags,
}

impl ReplayInput {
    /// Creates a replay input.
    pub const fn new(tick: u32, input: InputFlags) -> Self {
        Self { tick, input }
    }
}

/// A complete run recording: inputs in tick order.
///
/// Ticks with no entry mean "no input held". The list is expected to be sorted
/// by `tick`; the Phase 2/3 replay runner enforces and normalises that.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Replay {
    /// The recorded inputs, in tick order.
    pub inputs: Vec<ReplayInput>,
}

impl Replay {
    /// Creates a replay from an ordered input list.
    pub fn new(inputs: Vec<ReplayInput>) -> Self {
        Self { inputs }
    }

    /// The largest tick referenced by the replay, if any.
    pub fn max_tick(&self) -> Option<u32> {
        self.inputs.iter().map(|i| i.tick).max()
    }

    /// Whether the replay recorded no inputs at all.
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty()
    }
}

/// The authoritative result of replaying a [`Replay`] on a cave.
///
/// This is what the Phase 3 server computes when it re-runs a submitted replay
/// to verify a score before persisting it to the leaderboard.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct ReplayOutcome {
    /// Whether the miner reached the open exit.
    pub completed: bool,
    /// Final score.
    pub score: u32,
    /// Diamonds collected.
    pub gems_collected: u16,
    /// Logic ticks the run lasted.
    pub ticks: u32,
}

/// Replays `replay` on `cave`, tick by tick, and reports the authoritative
/// result.
///
/// Each input is applied on the tick it references; ticks with no entry use
/// [`InputFlags::NONE`]. The run stops as soon as it ends — by completion,
/// failure or timeout — so inputs recorded after the run ended are moot. The
/// run always terminates (the time limit bounds it), which is what makes this
/// safe to call on untrusted input.
///
/// # Errors
///
/// Returns [`CoreError::Cave`] if the replay's inputs are not in strictly
/// increasing tick order — a malformed recording the server must reject rather
/// than guess at.
pub fn run_replay(cave: &CaveDefinition, replay: &Replay) -> Result<ReplayOutcome, CoreError> {
    // The input list must be strictly increasing by tick.
    let mut prev: Option<u32> = None;
    for recorded in &replay.inputs {
        if let Some(p) = prev {
            if recorded.tick <= p {
                return Err(CoreError::Cave {
                    message: "replay inputs are not in increasing tick order".into(),
                });
            }
        }
        prev = Some(recorded.tick);
    }

    let mut engine = Engine::new(cave);
    let mut pending = replay.inputs.iter().peekable();
    let mut tick = 0u32;
    while engine.is_running() {
        let input = match pending.peek() {
            Some(recorded) if recorded.tick == tick => pending.next().expect("peeked item").input,
            _ => InputFlags::NONE,
        };
        engine.step(input);
        tick += 1;
    }

    Ok(ReplayOutcome {
        completed: engine.world().status == RunStatus::Completed,
        score: engine.world().score,
        gems_collected: engine.world().gems_collected,
        ticks: engine.world().ticks_elapsed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AmoebaConfig, CaveMeta, CaveSource, Chance, Difficulty, Grid, Palette, PhysicsConfig,
        Point, ScoringConfig, Tile,
    };

    /// A 6x4 cave: one diamond at (2,1) and the exit at (3,1), quota 1.
    fn cave() -> CaveDefinition {
        let mut grid = Grid::new(6, 4, Tile::Empty).unwrap();
        for x in 0..6 {
            grid.set(Point::new(x, 0), Tile::Steel).unwrap();
            grid.set(Point::new(x, 3), Tile::Steel).unwrap();
        }
        for y in 0..4 {
            grid.set(Point::new(0, y), Tile::Steel).unwrap();
            grid.set(Point::new(5, y), Tile::Steel).unwrap();
        }
        grid.set(Point::new(2, 1), Tile::Diamond).unwrap();
        grid.set(Point::new(3, 1), Tile::Exit).unwrap();
        CaveDefinition {
            meta: CaveMeta {
                id: "replay-test".into(),
                name: "Replay Test".into(),
                pack_id: "test".into(),
                pack_name: "Test".into(),
                difficulty: Difficulty::Normal,
                source: CaveSource::Bdcff,
                width: 6,
                height: 4,
            },
            grid,
            player_start: Point::new(1, 1),
            enemy_spawns: vec![],
            amoeba_spawns: vec![],
            quota: 1,
            time_limit_ticks: 100,
            physics: PhysicsConfig {
                tick_ms: 150,
                push_success: Chance::CERTAIN,
                magic_wall_time_ticks: 0,
                amoeba: AmoebaConfig::classic(),
                scoring: ScoringConfig {
                    diamond_value: 10,
                    extra_diamond_value: 15,
                    time_bonus_per_tick: 1,
                },
            },
            palette: Palette::classic(),
            seed: 7,
        }
    }

    fn right_at(tick: u32) -> ReplayInput {
        ReplayInput::new(
            tick,
            InputFlags {
                right: true,
                ..InputFlags::NONE
            },
        )
    }

    #[test]
    fn replay_completes_the_cave() {
        let cave = cave();
        // Tick 0: walk into the diamond. Tick 1: step onto the open exit.
        let replay = Replay::new(vec![right_at(0), right_at(1)]);
        let outcome = run_replay(&cave, &replay).unwrap();
        assert!(outcome.completed);
        // 10 (diamond) + 98 (remaining time at 1 point/tick).
        assert_eq!(outcome.score, 108);
        assert_eq!(outcome.gems_collected, 1);
        assert_eq!(outcome.ticks, 2);
    }

    #[test]
    fn replay_with_gaps_fills_none() {
        let cave = cave();
        // Only tick 1 is recorded; tick 0 is a gap (no input). The miner only
        // moves on tick 1, so the run does not complete in two ticks.
        let replay = Replay::new(vec![right_at(1)]);
        let outcome = run_replay(&cave, &replay).unwrap();
        assert!(!outcome.completed);
        // The run times out at tick 100 with the single recorded move applied.
        assert_eq!(outcome.ticks, 100);
    }

    #[test]
    fn unsorted_replay_is_rejected() {
        let cave = cave();
        let replay = Replay::new(vec![right_at(5), right_at(2)]);
        let err = run_replay(&cave, &replay).unwrap_err();
        assert!(matches!(err, CoreError::Cave { .. }));
    }

    #[test]
    fn duplicate_tick_is_rejected() {
        let cave = cave();
        let replay = Replay::new(vec![right_at(3), right_at(3)]);
        assert!(run_replay(&cave, &replay).is_err());
    }

    #[test]
    fn replay_is_deterministic() {
        let cave = cave();
        let replay = Replay::new(vec![right_at(0), right_at(1)]);
        let a = run_replay(&cave, &replay).unwrap();
        let b = run_replay(&cave, &replay).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_self_destruct_replay_ends_uncompleted() {
        let cave = cave();
        // Tick 0: the abort input — the run ends on the spot, uncompleted.
        let replay = Replay::new(vec![ReplayInput::new(
            0,
            InputFlags {
                self_destruct: true,
                ..InputFlags::NONE
            },
        )]);
        let outcome = run_replay(&cave, &replay).unwrap();
        assert!(!outcome.completed);
        assert_eq!(outcome.ticks, 1);
        assert_eq!(outcome.gems_collected, 0);
    }
}
