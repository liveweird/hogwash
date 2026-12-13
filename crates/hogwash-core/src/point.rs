//! Grid coordinates.

use serde::{Deserialize, Serialize};

/// A cell coordinate in the cave grid.
///
/// `x` is the column (`0` = left edge) and `y` is the row (`0` = top edge),
/// matching the top-to-bottom, left-to-right scan order of the simulation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    /// Column, `0..width`.
    pub x: u16,
    /// Row, `0..height`.
    pub y: u16,
}

impl Point {
    /// Creates a point at `(x, y)`.
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    /// Returns the point translated by `(dx, dy)`, or `None` if the result
    /// would leave the `u16` coordinate space.
    ///
    /// This is a pure arithmetic helper; bounds against the *grid* are the
    /// caller's responsibility (see [`crate::Grid::contains`]).
    pub fn translate(&self, dx: i16, dy: i16) -> Option<Self> {
        let nx = i32::from(self.x) + i32::from(dx);
        let ny = i32::from(self.y) + i32::from(dy);
        if (0..=u16::MAX as i32).contains(&nx) && (0..=u16::MAX as i32).contains(&ny) {
            Some(Self::new(nx as u16, ny as u16))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_stays_in_bounds() {
        let p = Point::new(10, 20);
        assert_eq!(p.translate(1, -1), Some(Point::new(11, 19)));
        assert_eq!(p.translate(-10, -20), Some(Point::new(0, 0)));
        assert_eq!(p.translate(-11, 0), None);
        assert_eq!(p.translate(0, -21), None);
    }

    #[test]
    fn origin_translates_up_to_none() {
        assert_eq!(Point::new(0, 0).translate(-1, 0), None);
    }
}
