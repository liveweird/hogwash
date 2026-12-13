//! The cave: catalog metadata plus the full decoded definition the engine runs
//! from.
//!
//! A [`CaveDefinition`] is the single source of truth for a run. It is produced
//! by the Phase 2 ingestion paths (the BDCFF parser and the C64 decoder) and
//! consumed by [`crate::world::World::new`] and the Phase 3 replay verifier.

use serde::{Deserialize, Serialize};

use crate::{AmoebaCell, Enemy, Grid, PhysicsConfig, Point};

/// How a cave was authored / ingested.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum CaveSource {
    /// A BDCFF text file (map-coded or object-coded).
    Bdcff,
    /// The original C64 procedural cave byte definition.
    C64,
}

/// Classification of a cave for the catalog.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Difficulty {
    /// Gentle, forgiving layouts.
    Easy,
    /// The classic default.
    #[default]
    Normal,
    /// Demanding layouts.
    Hard,
    /// Expert-only layouts.
    Expert,
}

/// Catalog metadata for a cave (the projection the list endpoint serves).
///
/// This is intentionally lightweight — identity and classification only. The
/// runnable numbers (quota, time limit, grid) live on [`CaveDefinition`]; the
/// API layer projects whatever the list response needs.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct CaveMeta {
    /// Stable slug, e.g. `"c64-cave-a"`.
    pub id: String,
    /// Display name, e.g. `"Cave A"`.
    pub name: String,
    /// Pack this cave belongs to.
    pub pack_id: String,
    /// Human-readable pack name.
    pub pack_name: String,
    /// Difficulty classification.
    pub difficulty: Difficulty,
    /// How the cave was ingested.
    pub source: CaveSource,
    /// Grid width in columns.
    pub width: u16,
    /// Grid height in rows.
    pub height: u16,
}

/// A fully decoded cave, ready to run.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CaveDefinition {
    /// Catalog metadata.
    pub meta: CaveMeta,
    /// The tile grid, including the steel boundary ring.
    pub grid: Grid,
    /// Where the miner spawns.
    pub player_start: Point,
    /// Initial firefly / butterfly positions and facings.
    pub enemy_spawns: Vec<Enemy>,
    /// Initial amoeba colony cells.
    pub amoeba_spawns: Vec<AmoebaCell>,
    /// Diamonds required to open the exit.
    pub quota: u16,
    /// Total run time, in logic ticks.
    pub time_limit_ticks: u32,
    /// Physics and rules tuning for this cave.
    pub physics: PhysicsConfig,
    /// Colour hints for the renderer.
    pub palette: Palette,
    /// Deterministic seed the in-run PRNG is derived from (the C64 cave header
    /// carries one seed per difficulty level; the engine derives its run PRNG
    /// from this value so replays verify identically).
    pub seed: u16,
}

/// An 8-bit RGB colour hint for the renderer.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Creates an RGB colour.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// The lowercase `#rrggbb` form used by the API's palette hints.
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(7);
        s.push('#');
        for byte in [self.r, self.g, self.b] {
            s.push(HEX[(byte >> 4) as usize] as char);
            s.push(HEX[(byte & 0x0F) as usize] as char);
        }
        s
    }
}

/// Renderer colour hints for a cave. The classic game uses one dirt colour per
/// cave; these are starting points the client may refine.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Palette {
    /// Diggable earth.
    pub dirt: Rgb,
    /// Diamonds / gems.
    pub gem: Rgb,
    /// Walls (brick / steel / magic).
    pub wall: Rgb,
    /// The miner.
    pub player: Rgb,
    /// Fireflies.
    pub firefly: Rgb,
    /// Butterflies.
    pub butterfly: Rgb,
    /// The amoeba colony.
    pub amoeba: Rgb,
    /// The exit.
    pub exit: Rgb,
    /// Background / void.
    pub background: Rgb,
}

impl Palette {
    /// A classic-flavoured default palette (C64-inspired hues).
    pub const fn classic() -> Self {
        Self {
            dirt: Rgb::new(0xC0, 0x60, 0x20),
            gem: Rgb::new(0x40, 0xE0, 0xE0),
            wall: Rgb::new(0x80, 0x80, 0x80),
            player: Rgb::new(0xE0, 0x40, 0x40),
            firefly: Rgb::new(0xF0, 0xF0, 0x40),
            butterfly: Rgb::new(0xE0, 0x60, 0xE0),
            amoeba: Rgb::new(0x40, 0xC0, 0x40),
            exit: Rgb::new(0xF0, 0xF0, 0xF0),
            background: Rgb::new(0x10, 0x10, 0x10),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_to_hex_is_lowercase_and_padded() {
        assert_eq!(Rgb::new(0x00, 0x00, 0x00).to_hex(), "#000000");
        assert_eq!(Rgb::new(0xC0, 0x60, 0x20).to_hex(), "#c06020");
        assert_eq!(Rgb::new(0xFF, 0xAB, 0x0F).to_hex(), "#ffab0f");
    }

    #[test]
    fn difficulty_defaults_to_normal() {
        assert_eq!(Difficulty::default(), Difficulty::Normal);
    }
}
