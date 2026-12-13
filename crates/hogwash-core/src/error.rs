//! Errors raised by cave ingestion and replay verification.
//!
//! Phase 1 defines the two errors the domain container needs. The Phase 2
//! parsers (BDCFF, C64) and the Phase 3 replay verifier extend this enum with
//! ingestion / mismatch variants as they land.

use core::fmt;

/// Errors from the deterministic core.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CoreError {
    /// A grid was requested with a zero width or height.
    InvalidGrid {
        /// Requested width.
        width: u16,
        /// Requested height.
        height: u16,
    },
    /// A cell coordinate fell outside the grid.
    OutOfBounds {
        /// Column that was out of range.
        x: u16,
        /// Row that was out of range.
        y: u16,
    },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::InvalidGrid { width, height } => {
                write!(f, "invalid grid dimensions: {width}x{height}")
            }
            CoreError::OutOfBounds { x, y } => {
                write!(f, "cell ({x}, {y}) is outside the grid")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_is_human_readable() {
        let err = CoreError::InvalidGrid {
            width: 0,
            height: 22,
        };
        assert_eq!(err.to_string(), "invalid grid dimensions: 0x22");
        let err = CoreError::OutOfBounds { x: 41, y: 41 };
        assert_eq!(err.to_string(), "cell (41, 41) is outside the grid");
    }
}
