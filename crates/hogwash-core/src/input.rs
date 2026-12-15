//! One tick's worth of player input.

use serde::{Deserialize, Serialize};

/// The player's input for a single logic tick.
///
/// A replay is an ordered sequence of these (see [`crate::replay`]). Holding
/// `action` together with a direction enables *snapping*: digging/collecting
/// the adjacent tile without moving into it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct InputFlags {
    /// Move up.
    pub up: bool,
    /// Move down.
    pub down: bool,
    /// Move left.
    pub left: bool,
    /// Move right.
    pub right: bool,
    /// The action / fire button: enables snapping when combined with a
    /// direction.
    pub action: bool,
    /// The abort button: the manual self-destruct — the miner detonates in
    /// place and the run ends, whatever else this tick holds.
    pub self_destruct: bool,
}

impl InputFlags {
    /// Bit order used by [`InputFlags::to_bits`] / [`InputFlags::from_bits`]:
    /// bit 0 = up, 1 = down, 2 = left, 3 = right, 4 = action, 5 =
    /// self-destruct.
    const BIT_UP: u8 = 1 << 0;
    const BIT_DOWN: u8 = 1 << 1;
    const BIT_LEFT: u8 = 1 << 2;
    const BIT_RIGHT: u8 = 1 << 3;
    const BIT_ACTION: u8 = 1 << 4;
    const BIT_SELF_DESTRUCT: u8 = 1 << 5;

    /// An input with nothing held.
    pub const NONE: Self = Self {
        up: false,
        down: false,
        left: false,
        right: false,
        action: false,
        self_destruct: false,
    };

    /// Returns `true` if no buttons are held.
    pub const fn is_empty(self) -> bool {
        !self.up && !self.down && !self.left && !self.right && !self.action && !self.self_destruct
    }

    /// Packs the flags into the documented bit layout.
    pub const fn to_bits(self) -> u8 {
        let mut bits = 0;
        if self.up {
            bits |= Self::BIT_UP;
        }
        if self.down {
            bits |= Self::BIT_DOWN;
        }
        if self.left {
            bits |= Self::BIT_LEFT;
        }
        if self.right {
            bits |= Self::BIT_RIGHT;
        }
        if self.action {
            bits |= Self::BIT_ACTION;
        }
        if self.self_destruct {
            bits |= Self::BIT_SELF_DESTRUCT;
        }
        bits
    }

    /// Unpacks a byte produced by [`InputFlags::to_bits`]. Bits 6-7 are
    /// reserved and ignored.
    pub const fn from_bits(bits: u8) -> Self {
        Self {
            up: bits & Self::BIT_UP != 0,
            down: bits & Self::BIT_DOWN != 0,
            left: bits & Self::BIT_LEFT != 0,
            right: bits & Self::BIT_RIGHT != 0,
            action: bits & Self::BIT_ACTION != 0,
            self_destruct: bits & Self::BIT_SELF_DESTRUCT != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_is_empty() {
        assert!(InputFlags::NONE.is_empty());
        assert!(InputFlags::default().is_empty());
        assert!(!InputFlags {
            action: true,
            ..InputFlags::NONE
        }
        .is_empty());
        assert!(!InputFlags {
            self_destruct: true,
            ..InputFlags::NONE
        }
        .is_empty());
    }

    #[test]
    fn bits_round_trip() {
        for up in [false, true] {
            for down in [false, true] {
                for left in [false, true] {
                    for right in [false, true] {
                        for action in [false, true] {
                            for self_destruct in [false, true] {
                                let input = InputFlags {
                                    up,
                                    down,
                                    left,
                                    right,
                                    action,
                                    self_destruct,
                                };
                                assert_eq!(InputFlags::from_bits(input.to_bits()), input);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn reserved_bits_are_ignored() {
        // 0b1100_0001 sets bit 0 (up) plus reserved bits 6 and 7; the six
        // real flags must decode to exactly "up held".
        let input = InputFlags::from_bits(0b1100_0001);
        assert_eq!(
            input,
            InputFlags {
                up: true,
                ..InputFlags::NONE
            }
        );
    }

    #[test]
    fn self_destruct_is_bit_five() {
        // The abort button packs into bit 5 — the byte a recorded replay
        // carries for a self-destruct tick.
        let input = InputFlags {
            self_destruct: true,
            ..InputFlags::NONE
        };
        assert_eq!(input.to_bits(), 0b0010_0000);
        assert_eq!(InputFlags::from_bits(0b0010_0000), input);
    }
}
