//! The rendering event contract: what the WASM bridge emits per tick so the
//! Three.js client can interpolate motion and fire particle/SFX cues without
//! re-deriving any simulation state.

use serde::{Deserialize, Serialize};

use crate::{AmoebaCell, Enemy, EnemyKind, Player, Point, RunStatus, Tile};

/// The kind of a 3x3 explosion.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ExplosionKind {
    /// The explosion clears the 3x3 area to empty space (firefly / amoeba
    /// contact, or a falling object crushing the miner).
    ToEmpty,
    /// The explosion converts the 3x3 area to diamonds (butterfly contact).
    ToDiamonds,
}

/// Something that happened during one logic tick.
///
/// The engine emits an ordered stream of these per tick; the client animates
/// between them (smooth interpolation over the tick duration). Every variant
/// carries only the coordinates/kinds needed to drive the renderer — never raw
/// simulation internals.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum DeltaEvent {
    /// The miner moved from `from` to `to`.
    PlayerMoved {
        /// Cell the miner occupied before the move.
        from: Point,
        /// Cell the miner occupies after the move.
        to: Point,
    },
    /// A boulder or diamond fell or rolled from `from` to `to`.
    TileMoved {
        /// Cell the object occupied before the move.
        from: Point,
        /// Cell the object occupies after the move.
        to: Point,
        /// Which object moved.
        tile: Tile,
    },
    /// A falling object landed: it came to rest at `at`, back in the
    /// stationary state. The renderer answers with the landing cue.
    TileLanded {
        /// Cell the object landed on.
        at: Point,
        /// The object that landed, in its stationary state.
        tile: Tile,
    },
    /// Dirt was dug at `at`.
    DirtDug {
        /// Cell whose dirt was dug away.
        at: Point,
    },
    /// A diamond was collected at `at`.
    GemCollected {
        /// Cell whose diamond was collected.
        at: Point,
    },
    /// A 3x3 explosion centred at `at`.
    Explosion {
        /// Centre of the 3x3 blast.
        at: Point,
        /// Whether the blast clears to empty space or converts to diamonds.
        kind: ExplosionKind,
    },
    /// The amoeba grew into `at`.
    AmoebaGrew {
        /// Cell the colony grew into.
        at: Point,
    },
    /// The whole amoeba colony converted into `into` (diamonds or boulders).
    AmoebaConverted {
        /// Cells the colony occupied before conversion.
        cells: Vec<Point>,
        /// Tile every colony cell became.
        into: Tile,
    },
    /// A magic wall at `at` transformed `from` into `to`.
    MagicWallTransformed {
        /// Cell of the magic wall.
        at: Point,
        /// Tile before the transformation.
        from: Tile,
        /// Tile after the transformation.
        to: Tile,
    },
    /// An enemy of `kind` moved from `from` to `to`.
    EnemyMoved {
        /// Which kind of enemy moved.
        kind: EnemyKind,
        /// Cell the enemy occupied before the move.
        from: Point,
        /// Cell the enemy occupies after the move.
        to: Point,
    },
    /// The exit opened because the quota was met.
    ExitOpened,
    /// The run finished; `completed` is true when the miner reached the exit.
    RunFinished {
        /// `true` when the miner reached the open exit, `false` on failure.
        completed: bool,
    },
}

/// A full renderable snapshot of the world at one tick.
///
/// The WASM bridge exports a [`Snapshot`] (and a [`DeltaEvent`] stream) so the
/// renderer always has a consistent view even if it misses ticks.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    /// Logic tick this snapshot represents.
    pub tick: u32,
    /// Row-major tile grid.
    pub grid: Vec<Tile>,
    /// The miner.
    pub player: Player,
    /// The enemy colony.
    pub enemies: Vec<Enemy>,
    /// The amoeba colony.
    pub amoeba: Vec<AmoebaCell>,
    /// Diamonds collected so far.
    pub gems_collected: u16,
    /// Diamonds required to open the exit.
    pub quota: u16,
    /// Whether the exit is open.
    pub exit_open: bool,
    /// Logic ticks remaining before the time limit expires.
    pub time_remaining_ticks: u32,
    /// Score so far.
    pub score: u32,
    /// How the run is progressing.
    pub status: RunStatus,
}
