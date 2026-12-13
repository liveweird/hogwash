//! Replay records: the ordered input sequence a run is verified against.
//!
//! Determinism is the contract that makes replays meaningful: the same
//! [`crate::cave::CaveDefinition`] plus the same ordered [`ReplayInput`]s always
//! produce the same run. The Phase 3 server re-runs a submitted replay through
//! [`crate::world::World`] and checks the resulting score and completion before
//! persisting it to the leaderboard.

use serde::{Deserialize, Serialize};

use crate::InputFlags;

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
