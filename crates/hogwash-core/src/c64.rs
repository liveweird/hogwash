//! The C64 procedural cave generator and cave-data constants.
//!
//! # The original cave format
//!
//! The 1984 game stores each cave as a short program of drawing commands, not
//! as an expanded `40 x 22` array. Decoding it is three steps (see the
//! module docs on [`C64Random`] for the generator):
//!
//! 1. **Random fill** — a seeded [`C64Random`] writes one of up to four
//!    elements into every cell (left-to-right, top-to-bottom), defaulting to
//!    dirt. A later odds match replaces an earlier one.
//! 2. **Steel border** — a `40 x 22` box of steel is drawn over the edges.
//! 3. **Object commands** — point / line / filled-box / box commands are drawn
//!    over the fill until an `$FF` terminator. A `$25` (inbox) command marks
//!    the miner's start.
//!
//! The full command decoder and cell-code table land in Phase 2; this module
//! ships the one executable primitive — the generator — pinned by reference
//! vectors taken from the original disassembly, plus the cell-code knowledge as
//! documentation.

/// The C64 Boulder Dash cave random generator.
///
/// A 16-bit state machine split across two bytes (`seed1`, `seed2`). It is a
/// faithful reproduction of `next_cave_random` (`$6CED`) from the original
/// game's disassembly, including the 6502's byte-wise `ADC` carry semantics —
/// each addition is masked to a byte and its carry feeds the next step. This
/// is *not* a textbook Galois/Fibonacci LFSR; it is the additive generator the
/// original actually used, and fidelity is pinned by the reference vectors in
/// the tests below.
///
/// `load_cave_data` seeds it the way the game does: `seed1` from the cave
/// header (one seed per difficulty level) and `seed2 = 0`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct C64Random {
    seed1: u8,
    seed2: u8,
}

impl C64Random {
    /// Creates a generator seeded the way the game seeds it: `seed1` from the
    /// cave header, `seed2 = 0`.
    pub const fn new(seed1: u8) -> Self {
        Self { seed1, seed2: 0 }
    }

    /// The current high byte of the generator state.
    pub const fn seed1(&self) -> u8 {
        self.seed1
    }

    /// The current low byte of the generator state.
    pub const fn seed2(&self) -> u8 {
        self.seed2
    }

    /// Advances the generator and returns the new low byte.
    ///
    /// The random-fill loop compares this value against the cave's four odds
    /// bytes to pick which element lands in the current cell. (Named
    /// `next_value` rather than `next` to avoid colliding with
    /// [`Iterator::next`] — this generator is not an iterator.)
    pub fn next_value(&mut self) -> u8 {
        // t1 = (seed2 & 1) << 7 ; t2 = seed1 >> 1  (both from the *old* state)
        let t1 = (self.seed2 & 1) << 7;
        let t2 = self.seed1 >> 1;

        // a = seed1 + ((seed1 & 1) << 7) — first ADC, byte-masked, carry c1.
        let a = u16::from(self.seed1) + u16::from((self.seed1 & 1) << 7);
        let a_masked = (a & 0xFF) as u8;
        let c1 = (a >> 8) as u8;

        // seed1 = (a_masked + $13 + c1) & $FF — second ADC, carry c2.
        let s1 = u16::from(a_masked) + 0x13 + u16::from(c1);
        self.seed1 = (s1 & 0xFF) as u8;
        let c2 = (s1 >> 8) as u8;

        // seed2 = ((seed2 + t1 + c2) & $FF, carry c3) + t2 + c3, & $FF.
        let b = u16::from(self.seed2) + u16::from(t1) + u16::from(c2);
        let b_masked = (b & 0xFF) as u8;
        let c3 = (b >> 8) as u8;
        let s2 = u16::from(b_masked) + u16::from(t2) + u16::from(c3);
        self.seed2 = (s2 & 0xFF) as u8;

        self.seed2
    }
}

/// The C64 cell codes (the low six bits of a map cell), as knowledge for the
/// Phase 2 decoder. Documented here so the domain stays the single source of
/// truth; the decoder itself lands in Phase 2.
///
/// | Code      | Element                                  |
/// |-----------|------------------------------------------|
/// | `$00`     | Space (empty)                            |
/// | `$01`     | Dirt                                     |
/// | `$02`     | Brick wall                               |
/// | `$03`     | Magic wall                               |
/// | `$04`     | Closed exit (looks like steel)           |
/// | `$05`     | Open exit (flashes)                      |
/// | `$07`     | Steel wall                               |
/// | `$08-$0B` | Firefly (bits 0-1 = facing)              |
/// | `$10`     | Boulder                                  |
/// | `$12`     | Falling boulder                          |
/// | `$14`     | Diamond                                  |
/// | `$16`     | Falling diamond                          |
/// | `$1B-$1F` | Explosion ending in space                |
/// | `$20-$24` | Explosion ending in diamonds             |
/// | `$25`     | Inbox (miner start)                      |
/// | `$30-$33` | Butterfly (bits 0-1 = facing)            |
/// | `$38`     | Rockford (miner)                         |
/// | `$3A`     | Amoeba                                   |
///
/// The object-command stream that follows the 32-byte header uses the top two
/// bits as the command kind: `00` point, `01` line, `10` filled box, `11` box,
/// with `$FF` ending the list. Line directions are `0`=up .. `7`=up-left
/// (clockwise). Full rasterizer semantics land in Phase 2.
pub mod cellcode {
    /// Space / empty cell.
    pub const SPACE: u8 = 0x00;
    /// Dirt.
    pub const DIRT: u8 = 0x01;
    /// Brick wall.
    pub const BRICK: u8 = 0x02;
    /// Magic wall.
    pub const MAGIC: u8 = 0x03;
    /// Closed exit (looks like steel wall).
    pub const EXIT_CLOSED: u8 = 0x04;
    /// Open exit (flashes).
    pub const EXIT_OPEN: u8 = 0x05;
    /// Steel wall.
    pub const STEEL: u8 = 0x07;
    /// First firefly code (`$08-$0B`, facing in bits 0-1).
    pub const FIREFLY: u8 = 0x08;
    /// Boulder.
    pub const BOULDER: u8 = 0x10;
    /// Falling boulder.
    pub const FALLING_BOULDER: u8 = 0x12;
    /// Diamond.
    pub const DIAMOND: u8 = 0x14;
    /// Falling diamond.
    pub const FALLING_DIAMOND: u8 = 0x16;
    /// Inbox — the miner's start cell.
    pub const INBOX: u8 = 0x25;
    /// First butterfly code (`$30-$33`, facing in bits 0-1).
    pub const BUTTERFLY: u8 = 0x30;
    /// Rockford (the miner).
    pub const ROCKFORD: u8 = 0x38;
    /// Amoeba.
    pub const AMOEBA: u8 = 0x3A;
    /// End-of-objects terminator.
    pub const END: u8 = 0xFF;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first 14 generator outputs for cave A, level 1 (seed `$0A`), taken
    /// from the worked example in the disassembly docs. These pin the exact
    /// 6502 carry semantics.
    const CAVE_A_LEVEL1_FIRST_14: [u8; 14] = [
        0x05, 0x93, 0x6C, 0xCD, 0x79, 0x6E, 0xEC, 0x34, 0x46, 0xA2, 0x07, 0xB6, 0x30, 0x32,
    ];

    #[test]
    fn matches_disassembly_worked_example() {
        let mut rng = C64Random::new(0x0A);
        for &expected in &CAVE_A_LEVEL1_FIRST_14 {
            assert_eq!(rng.next_value(), expected);
        }
    }

    #[test]
    fn matches_documented_seed_transitions() {
        // The docs trace the state byte-by-byte for the first two steps.
        let mut rng = C64Random::new(0x0A);
        assert_eq!(rng.next_value(), 0x05);
        assert_eq!((rng.seed1(), rng.seed2()), (0x1D, 0x05));
        assert_eq!(rng.next_value(), 0x93);
        assert_eq!((rng.seed1(), rng.seed2()), (0xB0, 0x93));
    }

    #[test]
    fn is_deterministic_for_a_seed() {
        let mut a = C64Random::new(0x42);
        let mut b = C64Random::new(0x42);
        for _ in 0..256 {
            assert_eq!(a.next_value(), b.next_value());
        }
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = C64Random::new(0x00);
        let mut b = C64Random::new(0x01);
        // Over 64 steps the two seeds should not produce identical streams.
        let mut same = true;
        for _ in 0..64 {
            if a.next_value() != b.next_value() {
                same = false;
                break;
            }
        }
        assert!(!same, "distinct seeds must diverge");
    }
}
