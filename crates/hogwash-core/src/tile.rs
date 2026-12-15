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
    /// A boulder at rest: it obeys gravity but has not moved this run yet. A
    /// resting boulder carried over the miner's head is held up by the miner
    /// and is *not* lethal — only a [`Tile::FallingBoulder`] crushes.
    Boulder,
    /// A diamond (gem) at rest: collected by the miner, obeys gravity like a
    /// boulder but is not yet in motion.
    Diamond,
    /// A boulder in motion — it has dropped at least one tile or rolled
    /// sideways off a rounded surface. Only a falling boulder crushes the
    /// miner on impact.
    FallingBoulder,
    /// A diamond in motion (see [`Tile::FallingBoulder`] for the state rule).
    FallingDiamond,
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
    /// or diamond can roll across. The classic set is boulder, diamond, their
    /// falling forms and the brick wall.
    pub const fn is_rounded(self) -> bool {
        matches!(
            self,
            Tile::Boulder
                | Tile::Diamond
                | Tile::FallingBoulder
                | Tile::FallingDiamond
                | Tile::Brick
        )
    }

    /// Whether this tile blocks movement (everything except `Empty`).
    pub const fn is_solid(self) -> bool {
        !matches!(self, Tile::Empty)
    }

    /// Whether this tile obeys gravity: a boulder or diamond in *either* its
    /// resting or its falling state. The physics scan processes these each
    /// tick (they fall, roll, or come to rest).
    pub const fn is_gravity_affected(self) -> bool {
        matches!(
            self,
            Tile::Boulder | Tile::Diamond | Tile::FallingBoulder | Tile::FallingDiamond
        )
    }

    /// Whether this tile is in the *falling* state — it has dropped at least
    /// one tile or rolled sideways off a rounded surface and has not yet come
    /// to rest. Only a falling boulder or diamond is lethal on impact; a
    /// resting one (`Boulder` / `Diamond`) carried over the miner's head is
    /// held up by the miner and does no harm.
    pub const fn is_falling(self) -> bool {
        matches!(self, Tile::FallingBoulder | Tile::FallingDiamond)
    }

    /// The falling counterpart of this tile: a rock that drops or rolls into
    /// motion enters the falling state. Every other tile is its own
    /// counterpart.
    pub const fn in_motion(self) -> Tile {
        match self {
            Tile::Boulder => Tile::FallingBoulder,
            Tile::Diamond => Tile::FallingDiamond,
            other => other,
        }
    }

    /// The stationary counterpart of this tile: a rock that lands comes to
    /// rest. Every other tile is its own counterpart.
    pub const fn at_rest(self) -> Tile {
        match self {
            Tile::FallingBoulder => Tile::Boulder,
            Tile::FallingDiamond => Tile::Diamond,
            other => other,
        }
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
            Tile::FallingBoulder,
            Tile::FallingDiamond,
            Tile::Brick,
            Tile::Steel,
            Tile::Magic,
            Tile::Exit,
        ] {
            assert_eq!(tile.is_diggable(), tile == Tile::Dirt, "{tile:?}");
        }
    }

    #[test]
    fn rounded_set_is_rocks_and_brick() {
        assert!(Tile::Boulder.is_rounded());
        assert!(Tile::Diamond.is_rounded());
        assert!(Tile::FallingBoulder.is_rounded());
        assert!(Tile::FallingDiamond.is_rounded());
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
        assert!(Tile::FallingBoulder.is_solid());
    }

    #[test]
    fn gravity_affected_set_is_all_rocks() {
        for tile in [
            Tile::Boulder,
            Tile::Diamond,
            Tile::FallingBoulder,
            Tile::FallingDiamond,
        ] {
            assert!(tile.is_gravity_affected(), "{tile:?}");
        }
        for tile in [
            Tile::Empty,
            Tile::Dirt,
            Tile::Brick,
            Tile::Steel,
            Tile::Magic,
            Tile::Exit,
        ] {
            assert!(!tile.is_gravity_affected(), "{tile:?}");
        }
    }

    #[test]
    fn falling_state_is_only_the_moving_rocks() {
        // The lethal state: a rock that has dropped or rolled and not landed.
        assert!(Tile::FallingBoulder.is_falling());
        assert!(Tile::FallingDiamond.is_falling());
        // Resting rocks obey gravity but are *not* in the falling state.
        assert!(!Tile::Boulder.is_falling());
        assert!(!Tile::Diamond.is_falling());
        assert!(!Tile::Brick.is_falling());
        assert!(!Tile::Dirt.is_falling());
    }

    #[test]
    fn state_transitions_swap_only_the_rocks() {
        // Rocks swap between rest and motion; everything else is unchanged.
        assert_eq!(Tile::Boulder.in_motion(), Tile::FallingBoulder);
        assert_eq!(Tile::Diamond.in_motion(), Tile::FallingDiamond);
        assert_eq!(Tile::FallingBoulder.at_rest(), Tile::Boulder);
        assert_eq!(Tile::FallingDiamond.at_rest(), Tile::Diamond);
        assert_eq!(Tile::Boulder.in_motion().at_rest(), Tile::Boulder);
        for tile in [
            Tile::Empty,
            Tile::Dirt,
            Tile::Brick,
            Tile::Steel,
            Tile::Magic,
            Tile::Exit,
        ] {
            assert_eq!(tile.in_motion(), tile, "{tile:?}");
            assert_eq!(tile.at_rest(), tile, "{tile:?}");
        }
    }
}
