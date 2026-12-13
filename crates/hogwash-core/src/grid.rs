//! The cave grid container.

use serde::{Deserialize, Serialize};

use crate::{CoreError, Point, Tile};

/// A rectangular cave grid of `width * height` tiles in row-major order.
///
/// The classic playfield is `40 x 22`; the outer ring of [`Tile::Steel`]
/// (titanium) walls is stored explicitly as part of the tiles, so the engine
/// never needs to reason about "off-grid" cells. Out-of-bounds access returns
/// [`None`] / [`CoreError::OutOfBounds`] rather than panicking.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Grid {
    width: u16,
    height: u16,
    tiles: Vec<Tile>,
}

impl Grid {
    /// Creates a `width x height` grid filled with `fill`.
    ///
    /// Returns [`CoreError::InvalidGrid`] if either dimension is zero.
    pub fn new(width: u16, height: u16, fill: Tile) -> Result<Self, CoreError> {
        if width == 0 || height == 0 {
            return Err(CoreError::InvalidGrid { width, height });
        }
        let len = usize::from(width) * usize::from(height);
        let tiles = vec![fill; len];
        Ok(Self {
            width,
            height,
            tiles,
        })
    }

    /// Grid width in columns.
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Grid height in rows.
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Total number of cells.
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// Whether the grid has no cells (only possible via a zero-sized grid,
    /// which [`Grid::new`] rejects).
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Whether `p` lies inside the grid.
    pub const fn contains(&self, p: Point) -> bool {
        p.x < self.width && p.y < self.height
    }

    /// The row-major index of `p`, or `None` if out of bounds.
    pub const fn index(&self, p: Point) -> Option<usize> {
        if self.contains(p) {
            Some(p.y as usize * self.width as usize + p.x as usize)
        } else {
            None
        }
    }

    /// The tile at `p`, or `None` if out of bounds.
    pub fn get(&self, p: Point) -> Option<Tile> {
        self.index(p).map(|i| self.tiles[i])
    }

    /// Writes `tile` at `p`.
    ///
    /// Returns [`CoreError::OutOfBounds`] if `p` is outside the grid.
    pub fn set(&mut self, p: Point, tile: Tile) -> Result<(), CoreError> {
        match self.index(p) {
            Some(i) => {
                self.tiles[i] = tile;
                Ok(())
            }
            None => Err(CoreError::OutOfBounds { x: p.x, y: p.y }),
        }
    }

    /// Row-major slice of every tile (the renderer's flat view).
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_sized_grids() {
        assert!(Grid::new(0, 22, Tile::Empty).is_err());
        assert!(Grid::new(40, 0, Tile::Empty).is_err());
    }

    #[test]
    fn get_set_round_trip() {
        let mut grid = Grid::new(40, 22, Tile::Empty).unwrap();
        let p = Point::new(3, 4);
        assert_eq!(grid.get(p), Some(Tile::Empty));
        grid.set(p, Tile::Dirt).unwrap();
        assert_eq!(grid.get(p), Some(Tile::Dirt));
    }

    #[test]
    fn out_of_bounds_is_none_not_panic() {
        let mut grid = Grid::new(40, 22, Tile::Empty).unwrap();
        assert_eq!(grid.get(Point::new(40, 0)), None);
        assert_eq!(grid.get(Point::new(0, 22)), None);
        assert!(grid.set(Point::new(41, 41), Tile::Dirt).is_err());
    }

    #[test]
    fn index_is_row_major() {
        let grid = Grid::new(40, 22, Tile::Empty).unwrap();
        assert_eq!(grid.index(Point::new(0, 0)), Some(0));
        assert_eq!(grid.index(Point::new(1, 0)), Some(1));
        assert_eq!(grid.index(Point::new(0, 1)), Some(40));
        assert_eq!(grid.len(), 40 * 22);
    }
}
