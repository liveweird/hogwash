//! Static cell contents of the cave grid.

use serde::{Deserialize, Serialize};

/// A static tile occupying one grid cell.
///
/// The player, fireflies, butterflies and amoeba are *entities*, not tiles —
/// they move and interact independently of the grid (see [`crate::entity`]).
/// Everything else that can sit in a cell is a [`Tile`].
///
/// Dirt colour is **not** part of the tile: the classic game uses one dirt
/// colour per cave, carried by the [`crate::cave::Palette`], so `Dirt` stays a
/// single variant.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Tile {
    /// Nothing — an empty, walkable cell.
    #[default]
    Empty,
    /// Diggable earth. The only tile the miner can dig away.
    Dirt,
    /// A boulder: falls and rolls, crushes the miner, feeds the amoeba chain.
    Boulder,
    /// A diamond (gem): collected by the miner, falls and rolls like a boulder.
    Diamond,
    /// A brick wall: indestructible, and a *rounded* surface boulders roll on.
    Brick,
    /// The indestructible titanium/steel wall forming the cave boundary.
    Steel,
    /// A magic wall: a falling boulder striking it while the wall's timer is
    /// active transforms it into a diamond (and vice versa).
    Magic,
    /// The exit. Sealed until the diamond quota is met, then it opens.
    Exit,
}

impl Tile {
    /// Whether the miner can dig this tile away (only `Dirt`).
    pub const fn is_diggable(self) -> bool {
        matches!(self, Tile::Dirt)
    }

    /// Whether this tile is a *rounded* surface — one that a resting boulder
    /// or diamond can roll across. The classic set is boulder, diamond and
    /// brick wall.
    pub const fn is_rounded(self) -> bool {
        matches!(self, Tile::Boulder | Tile::Diamond | Tile::Brick)
    }

    /// Whether this tile blocks movement (everything except `Empty`).
    pub const fn is_solid(self) -> bool {
        !matches!(self, Tile::Empty)
    }

    /// Whether this tile obeys gravity (falls and rolls): boulder or diamond.
    pub const fn is_falling(self) -> bool {
        matches!(self, Tile::Boulder | Tile::Diamond)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dirt_is_diggable() {
        for tile in [
            Tile::Empty,
            Tile::Dirt,
            Tile::Boulder,
            Tile::Diamond,
            Tile::Brick,
            Tile::Steel,
            Tile::Magic,
            Tile::Exit,
        ] {
            assert_eq!(tile.is_diggable(), tile == Tile::Dirt, "{tile:?}");
        }
    }

    #[test]
    fn rounded_set_is_boulder_diamond_brick() {
        assert!(Tile::Boulder.is_rounded());
        assert!(Tile::Diamond.is_rounded());
        assert!(Tile::Brick.is_rounded());
        assert!(!Tile::Steel.is_rounded());
        assert!(!Tile::Dirt.is_rounded());
        assert!(!Tile::Empty.is_rounded());
    }

    #[test]
    fn solid_is_complement_of_empty() {
        assert!(!Tile::Empty.is_solid());
        assert!(Tile::Dirt.is_solid());
        assert!(Tile::Steel.is_solid());
    }

    #[test]
    fn falling_set_is_boulder_diamond() {
        assert!(Tile::Boulder.is_falling());
        assert!(Tile::Diamond.is_falling());
        assert!(!Tile::Brick.is_falling());
        assert!(!Tile::Dirt.is_falling());
    }
}
