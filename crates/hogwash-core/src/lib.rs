//! # hogwash-core
//!
//! The pure, deterministic simulation core of **Hogwash**, a modern 3D
//! re-creation of the classic 1984 *Boulder Dash* (single player).
//!
//! ## Design contract
//!
//! - **Pure.** This crate performs no I/O and knows nothing about WebAssembly
//!   bindings, Three.js, HTTP frameworks, or databases. It is compiled both to
//!   WebAssembly (for the browser) and natively (for server-side replay
//!   verification) from a *single* source of truth.
//! - **Deterministic.** Given the same [`CaveDefinition`] and the same ordered
//!   sequence of [`InputFlags`], a [`World`] evolves identically on every
//!   platform and every run. This is what makes server-side replay verification
//!   possible: the server re-runs a submitted replay through this exact engine.
//! - **Classic-faithful.** The grid physics (top-to-bottom, left-to-right scan,
//!   per-tick `has_moved` flag, falling/rolling boulders, magic walls, wall-hugging
//!   enemies, growing amoeba) and the original cave data (BDCFF + the C64
//!   procedural cave decoder) reproduce the 1984 game.
//!
//! ## Phase map
//!
//! This crate currently contains the **domain model** (Phase 1): tiles, entities,
//! the grid, the world state container, the cave definition, input, config,
//! replay records, and the rendering event contract. The Phase 2 work — the tick
//! engine, the BDCFF parser, the C64 command decoder, and the replay runner —
//! layers on top of these types without changing them.
//!
//! The one executable primitive shipped in Phase 1 is [`c64::C64Random`], the
//! C64 cave generator, pinned by reference vectors taken from the original
//! game's disassembly.

#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

// NOTE: the domain modules below use only collection types (`Vec`, `String`)
// and never touch I/O. They are written so a future `no_std` build is a matter
// of switching to `extern crate alloc` + `#![no_std]`; for now the crate links
// `std` (which the API and the WASM bridge both do anyway).

pub mod c64;
pub mod cave;
pub mod config;
pub mod direction;
pub mod entity;
pub mod error;
pub mod event;
pub mod grid;
pub mod input;
pub mod point;
pub mod replay;
pub mod tile;
pub mod world;

pub use cave::{CaveDefinition, CaveMeta, CaveSource, Difficulty, Palette, Rgb};
pub use config::{AmoebaConfig, Chance, PhysicsConfig, ScoringConfig};
pub use direction::Direction;
pub use entity::{AmoebaCell, Enemy, EnemyKind, Player};
pub use error::CoreError;
pub use event::{DeltaEvent, ExplosionKind, Snapshot};
pub use grid::Grid;
pub use input::InputFlags;
pub use point::Point;
pub use replay::{Replay, ReplayInput};
pub use tile::Tile;
pub use world::{FailureCause, RunStatus, World};
