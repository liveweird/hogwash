//! The four grid directions, with C64-compatible encodings.

use serde::{Deserialize, Serialize};

/// One of the four cardinal grid directions.
///
/// The classic game moves entities in these four directions only. The C64
/// stored a firefly's/butterfly's facing in two bits with a non-obvious order
/// (`00`=down, `01`=left, `10`=up, `11`=right); [`Direction::c64_code`] and
/// [`Direction::from_c64_code`] bridge that encoding so decoded caves and
/// replays line up with the original.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Direction {
    /// Up (row decreases).
    Up,
    /// Down (row increases).
    Down,
    /// Left (column decreases).
    Left,
    /// Right (column increases).
    Right,
}

impl Direction {
    /// All four directions, in a stable order.
    pub const ALL: [Direction; 4] = [
        Direction::Up,
        Direction::Down,
        Direction::Left,
        Direction::Right,
    ];

    /// The `(dx, dy)` step for this direction in grid coordinates
    /// (`+x` right, `+y` down).
    pub const fn delta(self) -> (i8, i8) {
        match self {
            Direction::Up => (0, -1),
            Direction::Down => (0, 1),
            Direction::Left => (-1, 0),
            Direction::Right => (1, 0),
        }
    }

    /// The direction pointing the opposite way.
    pub const fn opposite(self) -> Direction {
        match self {
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
        }
    }

    /// The two-bit facing used by the C64 for fireflies and butterflies:
    /// `00`=down, `01`=left, `10`=up, `11`=right.
    pub const fn c64_code(self) -> u8 {
        match self {
            Direction::Down => 0b00,
            Direction::Left => 0b01,
            Direction::Up => 0b10,
            Direction::Right => 0b11,
        }
    }

    /// Inverse of [`Direction::c64_code`].
    pub const fn from_c64_code(code: u8) -> Option<Direction> {
        match code & 0b11 {
            0b00 => Some(Direction::Down),
            0b01 => Some(Direction::Left),
            0b10 => Some(Direction::Up),
            0b11 => Some(Direction::Right),
            _ => None,
        }
    }

    /// The direction 90° counter-clockwise from this one (a left turn).
    ///
    /// Up→Left, Left→Down, Down→Right, Right→Up. Used by the wall-hugging
    /// enemy scan (`crate::engine`) to turn along a wall.
    pub const fn turn_left(self) -> Direction {
        match self {
            Direction::Up => Direction::Left,
            Direction::Left => Direction::Down,
            Direction::Down => Direction::Right,
            Direction::Right => Direction::Up,
        }
    }

    /// The direction 90° clockwise from this one (a right turn).
    ///
    /// Up→Right, Right→Down, Down→Left, Left→Up. The inverse of
    /// [`Direction::turn_left`].
    pub const fn turn_right(self) -> Direction {
        match self {
            Direction::Up => Direction::Right,
            Direction::Right => Direction::Down,
            Direction::Down => Direction::Left,
            Direction::Left => Direction::Up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_matches_axis_convention() {
        assert_eq!(Direction::Up.delta(), (0, -1));
        assert_eq!(Direction::Down.delta(), (0, 1));
        assert_eq!(Direction::Left.delta(), (-1, 0));
        assert_eq!(Direction::Right.delta(), (1, 0));
    }

    #[test]
    fn opposite_is_an_involution() {
        for d in Direction::ALL {
            assert_eq!(d.opposite().opposite(), d);
            assert_ne!(d.opposite(), d);
        }
    }

    #[test]
    fn c64_code_round_trips() {
        for d in Direction::ALL {
            assert_eq!(Direction::from_c64_code(d.c64_code()), Some(d));
        }
        // The C64 order is *not* the enum order; pin the classic mapping.
        assert_eq!(Direction::Down.c64_code(), 0b00);
        assert_eq!(Direction::Left.c64_code(), 0b01);
        assert_eq!(Direction::Up.c64_code(), 0b10);
        assert_eq!(Direction::Right.c64_code(), 0b11);
    }

    #[test]
    fn turns_are_involutions_and_oriented() {
        // A left turn followed by a right turn returns to the start.
        for d in Direction::ALL {
            assert_eq!(d.turn_left().turn_right(), d);
            assert_eq!(d.turn_right().turn_left(), d);
            assert_ne!(d.turn_left(), d);
            assert_ne!(d.turn_right(), d);
            assert_eq!(d.turn_left(), d.opposite().turn_right());
        }
        // Pin the compass orientation: left of Up is Left, right of Up is Right.
        assert_eq!(Direction::Up.turn_left(), Direction::Left);
        assert_eq!(Direction::Up.turn_right(), Direction::Right);
        assert_eq!(Direction::Down.turn_left(), Direction::Right);
        assert_eq!(Direction::Down.turn_right(), Direction::Left);
        assert_eq!(Direction::Left.turn_left(), Direction::Down);
        assert_eq!(Direction::Left.turn_right(), Direction::Up);
        assert_eq!(Direction::Right.turn_left(), Direction::Up);
        assert_eq!(Direction::Right.turn_right(), Direction::Down);
    }
}
