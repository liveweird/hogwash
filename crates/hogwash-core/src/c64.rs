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
//! [`decode_cave`] reproduces all three steps and yields a runnable
//! [`CaveDefinition`]; the generator below is pinned by reference vectors taken
//! from the original disassembly so the random fill matches the 1984 layouts.

use crate::{
    AmoebaCell, AmoebaConfig, CaveDefinition, CaveMeta, CaveSource, Chance, CoreError, Difficulty,
    Direction, Enemy, EnemyKind, Grid, Palette, PhysicsConfig, Point, ScoringConfig, Tile,
};

/// The C64 map buffer is 40 columns by 24 rows; the cave itself occupies rows
/// 2-23 (rows 0-1 are the status line).
const MAP_W: usize = 40;
const MAP_H: usize = 24;
/// The first map row that is part of the cave.
const CAVE_TOP_ROW: u8 = 2;
/// Milliseconds per logic tick in this re-creation (the original varied the
/// frame rate per difficulty; the re-creation fixes it and converts the cave's
/// seconds to ticks).
const TICK_MS: u32 = 150;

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

/// Writes `code` at map cell `(x, y)`, skipping out-of-map cells.
fn put(map: &mut [u8; MAP_W * MAP_H], code: u8, x: i8, y: i8) {
    if x >= 0 && y >= 0 && (x as usize) < MAP_W && (y as usize) < MAP_H {
        map[y as usize * MAP_W + x as usize] = code;
    }
}

/// Draws a single cell.
fn draw_point(map: &mut [u8; MAP_W * MAP_H], code: u8, col: u8, row: u8) {
    put(map, code, col as i8, row as i8);
}

/// Draws `length` cells starting at `(col, row)`, stepping in `dir` after each
/// cell. Direction `0` is up and the numbers run clockwise (up, up-right,
/// right, down-right, down, down-left, left, up-left).
fn draw_line(map: &mut [u8; MAP_W * MAP_H], code: u8, col: u8, row: u8, length: u8, dir: u8) {
    const DX: [i8; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
    const DY: [i8; 8] = [-1, -1, 0, 1, 1, 1, 0, -1];
    let (dx, dy) = (DX[dir as usize], DY[dir as usize]);
    let mut x = col as i8;
    let mut y = row as i8;
    for _ in 0..length {
        put(map, code, x, y);
        x = x.wrapping_add(dx);
        y = y.wrapping_add(dy);
    }
}

/// Draws the edge of a `width x height` box: the top and bottom rows and the
/// left and right columns.
fn draw_box(map: &mut [u8; MAP_W * MAP_H], code: u8, col: u8, row: u8, width: u8, height: u8) {
    let (w, h) = (width as i8, height as i8);
    if w <= 0 || h <= 0 {
        return;
    }
    let (c, r) = (col as i8, row as i8);
    for d in 0..w {
        put(map, code, c + d, r);
        put(map, code, c + d, r + h - 1);
    }
    for d in 0..h {
        put(map, code, c, r + d);
        put(map, code, c + w - 1, r + d);
    }
}

/// Draws a filled box: the full `width x height` rectangle with `code`, then
/// the inside (two cells smaller in each direction) with `inside`.
fn draw_filled_box(
    map: &mut [u8; MAP_W * MAP_H],
    code: u8,
    col: u8,
    row: u8,
    width: u8,
    height: u8,
    inside: u8,
) {
    let (w, h) = (width as i8, height as i8);
    if w <= 0 || h <= 0 {
        return;
    }
    let (c, r) = (col as i8, row as i8);
    for dy in 0..h {
        for dx in 0..w {
            put(map, code, c + dx, r + dy);
        }
    }
    if w >= 2 && h >= 2 {
        for dy in 1..h - 1 {
            for dx in 1..w - 1 {
                put(map, inside, c + dx, r + dy);
            }
        }
    }
}

/// Decodes the C64 Boulder Dash cave byte stream into a runnable
/// [`CaveDefinition`].
///
/// `level` selects one of the five difficulty levels the 32-byte header
/// carries (`0`-`4`, shown as 1-5). Each level has its own random-fill seed,
/// diamond quota and time limit — and because the seed drives the random fill,
/// each level is a different layout of the same cave.
///
/// # Errors
///
/// Returns [`CoreError::Cave`] when the stream is malformed: shorter than the
/// header, an out-of-range level, an unterminated or truncated object list, a
/// line direction past `7`, or no inbox (`$25`) marking the miner's start.
pub fn decode_cave(bytes: &[u8], level: u8) -> Result<CaveDefinition, CoreError> {
    if bytes.len() < 32 {
        return Err(CoreError::Cave {
            message: "cave data is shorter than the 32-byte header".into(),
        });
    }
    if level > 4 {
        return Err(CoreError::Cave {
            message: "difficulty level must be 0-4".into(),
        });
    }
    let level = level as usize;

    // ---- header ----
    let cave_number = bytes[0];
    let magic_time_secs = bytes[1];
    let diamond_value = bytes[2];
    let extra_diamond_value = bytes[3];
    let seed = bytes[4 + level];
    let quota = bytes[9 + level];
    let time_secs = bytes[14 + level];
    let random_elements = [bytes[24], bytes[25], bytes[26], bytes[27]];
    let random_odds = [bytes[28], bytes[29], bytes[30], bytes[31]];

    let mut map = [cellcode::SPACE; MAP_W * MAP_H];

    // ---- 1. random fill: rows 3-23, columns 0-39, one draw per cell ----
    let mut rng = C64Random::new(seed);
    for row in 3..=23u8 {
        for col in 0..MAP_W as u8 {
            let r = rng.next_value();
            let mut cell = cellcode::DIRT;
            // A later match replaces an earlier one: last match wins.
            for i in 0..4 {
                if r < random_odds[i] {
                    cell = random_elements[i];
                }
            }
            map[row as usize * MAP_W + col as usize] = cell;
        }
    }

    // ---- 2. steel border: a 40 x 22 box of steel at column 0, row 2 ----
    draw_box(&mut map, cellcode::STEEL, 0, CAVE_TOP_ROW, MAP_W as u8, 22);

    // ---- 3. object commands until $FF ----
    let mut player_start: Option<Point> = None;
    let mut p = 32usize;
    loop {
        let Some(&first) = bytes.get(p) else {
            return Err(CoreError::Cave {
                message: "object list is not terminated by $FF".into(),
            });
        };
        if first == cellcode::END {
            break;
        }
        let code = first & 0x3F;
        // The inbox ($25) marks the miner's start, whatever the command kind.
        if code == cellcode::INBOX {
            let Some(&col) = bytes.get(p + 1) else {
                return Err(CoreError::Cave {
                    message: "truncated inbox command".into(),
                });
            };
            let Some(&row) = bytes.get(p + 2) else {
                return Err(CoreError::Cave {
                    message: "truncated inbox command".into(),
                });
            };
            player_start = Some(Point::new(
                u16::from(col),
                u16::from(row).saturating_sub(u16::from(CAVE_TOP_ROW)),
            ));
        }
        match first & 0xC0 {
            0x00 => {
                let Some(&col) = bytes.get(p + 1) else {
                    return Err(truncated());
                };
                let Some(&row) = bytes.get(p + 2) else {
                    return Err(truncated());
                };
                draw_point(&mut map, code, col, row);
                p += 3;
            }
            0x40 => {
                let Some(&col) = bytes.get(p + 1) else {
                    return Err(truncated());
                };
                let Some(&row) = bytes.get(p + 2) else {
                    return Err(truncated());
                };
                let Some(&length) = bytes.get(p + 3) else {
                    return Err(truncated());
                };
                let Some(&dir) = bytes.get(p + 4) else {
                    return Err(truncated());
                };
                if dir > 7 {
                    return Err(CoreError::Cave {
                        message: "line direction out of range".into(),
                    });
                }
                draw_line(&mut map, code, col, row, length, dir);
                p += 5;
            }
            0x80 => {
                let Some(&col) = bytes.get(p + 1) else {
                    return Err(truncated());
                };
                let Some(&row) = bytes.get(p + 2) else {
                    return Err(truncated());
                };
                let Some(&width) = bytes.get(p + 3) else {
                    return Err(truncated());
                };
                let Some(&height) = bytes.get(p + 4) else {
                    return Err(truncated());
                };
                let Some(&inside) = bytes.get(p + 5) else {
                    return Err(truncated());
                };
                draw_filled_box(&mut map, code, col, row, width, height, inside);
                p += 6;
            }
            _ => {
                // 0xC0: box (edge only).
                let Some(&col) = bytes.get(p + 1) else {
                    return Err(truncated());
                };
                let Some(&row) = bytes.get(p + 2) else {
                    return Err(truncated());
                };
                let Some(&width) = bytes.get(p + 3) else {
                    return Err(truncated());
                };
                let Some(&height) = bytes.get(p + 4) else {
                    return Err(truncated());
                };
                draw_box(&mut map, code, col, row, width, height);
                p += 5;
            }
        }
    }

    let Some(player_start) = player_start else {
        return Err(CoreError::Cave {
            message: "cave has no miner start (inbox $25)".into(),
        });
    };
    if player_start.x >= 40 || player_start.y >= 22 {
        return Err(CoreError::Cave {
            message: "miner start is outside the cave".into(),
        });
    }

    // ---- build the 40 x 22 grid from map rows 2-23 ----
    let mut grid = Grid::new(40, 22, Tile::Empty)?;
    let mut enemy_spawns: Vec<Enemy> = Vec::new();
    let mut amoeba_spawns: Vec<AmoebaCell> = Vec::new();
    for row in 0..22u16 {
        for col in 0..40u16 {
            let code = map[(row + u16::from(CAVE_TOP_ROW)) as usize * MAP_W + col as usize];
            let pos = Point::new(col, row);
            match code {
                c if (cellcode::FIREFLY..=cellcode::FIREFLY + 3).contains(&c) => {
                    let facing = Direction::from_c64_code(c & 0x03).unwrap_or(Direction::Down);
                    enemy_spawns.push(Enemy::new(EnemyKind::Firefly, pos, facing));
                }
                c if (cellcode::BUTTERFLY..=cellcode::BUTTERFLY + 3).contains(&c) => {
                    let facing = Direction::from_c64_code(c & 0x03).unwrap_or(Direction::Down);
                    enemy_spawns.push(Enemy::new(EnemyKind::Butterfly, pos, facing));
                }
                cellcode::AMOEBA => amoeba_spawns.push(AmoebaCell::new(pos, 0)),
                cellcode::DIRT => {
                    let _ = grid.set(pos, Tile::Dirt);
                }
                cellcode::BRICK => {
                    let _ = grid.set(pos, Tile::Brick);
                }
                cellcode::MAGIC => {
                    let _ = grid.set(pos, Tile::Magic);
                }
                cellcode::EXIT_CLOSED | cellcode::EXIT_OPEN => {
                    let _ = grid.set(pos, Tile::Exit);
                }
                cellcode::STEEL => {
                    let _ = grid.set(pos, Tile::Steel);
                }
                cellcode::BOULDER => {
                    let _ = grid.set(pos, Tile::Boulder);
                }
                cellcode::FALLING_BOULDER => {
                    let _ = grid.set(pos, Tile::FallingBoulder);
                }
                cellcode::DIAMOND => {
                    let _ = grid.set(pos, Tile::Diamond);
                }
                cellcode::FALLING_DIAMOND => {
                    let _ = grid.set(pos, Tile::FallingDiamond);
                }
                // Space, the inbox (already captured) and every transient or
                // unused code stay empty.
                _ => {}
            }
        }
    }

    // ---- per-cave physics and scoring ----
    let magic_wall_time_ticks = magic_time_secs as u32 * 1000 / TICK_MS;
    let time_limit_ticks = time_secs as u32 * 1000 / TICK_MS;
    let physics = PhysicsConfig {
        tick_ms: TICK_MS,
        // The classic push chance; the original drew it from the CIA timer at
        // roughly 1-in-4, but this is a config knob (see the engine docs).
        push_success: Chance::new(7, 8),
        magic_wall_time_ticks,
        amoeba: AmoebaConfig {
            slow_growth_prob: Chance::new(3, 100),
            fast_growth_prob: Chance::new(25, 100),
            // The C64 reuses the magic-wall time as the amoeba fast-growth
            // switch point.
            fast_growth_after_ticks: magic_wall_time_ticks,
            threshold: Chance::new(227, 1000),
        },
        scoring: ScoringConfig {
            diamond_value: u32::from(diamond_value),
            extra_diamond_value: u32::from(extra_diamond_value),
            // The cave header carries no time-bonus value; the original scores
            // by diamonds alone, so decoded caves award no per-tick bonus.
            time_bonus_per_tick: 0,
        },
    };

    // ---- catalog metadata ----
    let difficulty = match level {
        0 => Difficulty::Easy,
        1 | 2 => Difficulty::Normal,
        3 => Difficulty::Hard,
        _ => Difficulty::Expert,
    };
    let name = if (1..=16).contains(&cave_number) {
        format!(
            "Cave {} level {}",
            char::from(b'A' + cave_number - 1),
            level + 1
        )
    } else {
        format!("Intermission {} level {}", cave_number - 16, level + 1)
    };
    let meta = CaveMeta {
        id: format!("c64-cave-{cave_number:02}-level-{}", level + 1),
        name,
        pack_id: "c64-classic".into(),
        pack_name: "Classic C64 Caves".into(),
        difficulty,
        source: CaveSource::C64,
        width: 40,
        height: 22,
    };

    Ok(CaveDefinition {
        meta,
        grid,
        player_start,
        enemy_spawns,
        amoeba_spawns,
        quota: u16::from(quota),
        time_limit_ticks,
        physics,
        // The C64 per-cave colours are not mapped to the re-creation palette
        // yet; the classic palette is a faithful stand-in.
        palette: Palette::classic(),
        // The in-run PRNG is seeded from the cave's own level seed so replays
        // verify identically.
        seed: u16::from(seed),
    })
}

/// The shared "truncated object command" error.
fn truncated() -> CoreError {
    CoreError::Cave {
        message: "truncated object command".into(),
    }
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

    // ---------------------------------------------------------- decoder --

    /// The 49 bytes of cave A, level 1, from the disassembly docs.
    const CAVE_A: [u8; 49] = [
        0x01, 0x14, 0x0A, 0x0F, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x96,
        0x6E, 0x46, 0x28, 0x1E, 0x08, 0x0B, 0x09, 0xD4, 0x20, 0x00, 0x10, 0x14, 0x00, 0x3C, 0x32,
        0x09, 0x00, 0x42, 0x01, 0x09, 0x1E, 0x02, 0x42, 0x09, 0x10, 0x1E, 0x02, 0x25, 0x03, 0x04,
        0x04, 0x26, 0x12, 0xFF,
    ];

    fn tile(grid: &Grid, x: u16, y: u16) -> Tile {
        grid.get(Point::new(x, y)).unwrap()
    }

    #[test]
    fn decodes_cave_a_header_and_metadata() {
        let cave = decode_cave(&CAVE_A, 0).unwrap();
        assert_eq!(cave.meta.source, CaveSource::C64);
        assert_eq!(cave.meta.width, 40);
        assert_eq!(cave.meta.height, 22);
        assert_eq!(cave.meta.name, "Cave A level 1");
        // Level 0: seed $0A, quota 12, 150 s => 1000 ticks.
        assert_eq!(cave.seed, 0x0A);
        assert_eq!(cave.quota, 12);
        assert_eq!(cave.time_limit_ticks, 1000);
        // Magic wall 20 s => 133 ticks; the amoeba switch reuses it.
        assert_eq!(cave.physics.magic_wall_time_ticks, 133);
        assert_eq!(cave.physics.amoeba.fast_growth_after_ticks, 133);
        assert_eq!(cave.physics.push_success, Chance::new(7, 8));
        assert_eq!(cave.physics.scoring.diamond_value, 10);
        assert_eq!(cave.physics.scoring.extra_diamond_value, 15);
        // The inbox at map (3, 4) is grid (3, 2).
        assert_eq!(cave.player_start, Point::new(3, 2));
    }

    #[test]
    fn decodes_cave_a_random_fill() {
        let cave = decode_cave(&CAVE_A, 0).unwrap();
        let g = &cave.grid;
        // The steel border overwrites the random diamond at column 0.
        assert_eq!(tile(g, 0, 1), Tile::Steel);
        // Row 3 (grid row 1): dirt, then space at 7, diamond at 10, boulder
        // at 12, space at 13 — straight from the documented generator output.
        assert_eq!(tile(g, 1, 1), Tile::Dirt);
        assert_eq!(tile(g, 7, 1), Tile::Empty);
        assert_eq!(tile(g, 10, 1), Tile::Diamond);
        assert_eq!(tile(g, 12, 1), Tile::Boulder);
        assert_eq!(tile(g, 13, 1), Tile::Empty);
    }

    #[test]
    fn decodes_cave_a_steel_border() {
        let cave = decode_cave(&CAVE_A, 0).unwrap();
        let g = &cave.grid;
        // The 40 x 22 border ring is steel on all four edges.
        assert_eq!(tile(g, 0, 0), Tile::Steel);
        assert_eq!(tile(g, 39, 0), Tile::Steel);
        assert_eq!(tile(g, 20, 0), Tile::Steel);
        assert_eq!(tile(g, 0, 21), Tile::Steel);
        assert_eq!(tile(g, 39, 21), Tile::Steel);
        assert_eq!(tile(g, 20, 21), Tile::Steel);
        assert_eq!(tile(g, 0, 10), Tile::Steel);
        assert_eq!(tile(g, 39, 10), Tile::Steel);
    }

    #[test]
    fn decodes_cave_a_objects() {
        let cave = decode_cave(&CAVE_A, 0).unwrap();
        let g = &cave.grid;
        // Brick line from map (1, 9) length 30 right => grid row 7, cols 1-30.
        assert_eq!(tile(g, 1, 7), Tile::Brick);
        assert_eq!(tile(g, 30, 7), Tile::Brick);
        // Brick line from map (9, 16) length 30 right => grid row 14, cols 9-38.
        assert_eq!(tile(g, 9, 14), Tile::Brick);
        assert_eq!(tile(g, 38, 14), Tile::Brick);
        // Closed exit at map (38, 18) => grid (38, 16).
        assert_eq!(tile(g, 38, 16), Tile::Exit);
    }

    #[test]
    fn different_levels_are_different_layouts() {
        let a = decode_cave(&CAVE_A, 0).unwrap();
        let b = decode_cave(&CAVE_A, 1).unwrap();
        // Level 1: seed $0B, 110 s => 733 ticks.
        assert_eq!(b.seed, 0x0B);
        assert_eq!(b.time_limit_ticks, 733);
        // A different seed means a different random fill.
        assert_ne!(a.grid, b.grid);
    }

    #[test]
    fn rejects_short_cave() {
        assert!(decode_cave(&CAVE_A[..10], 0).is_err());
    }

    #[test]
    fn rejects_level_out_of_range() {
        assert!(decode_cave(&CAVE_A, 5).is_err());
    }

    #[test]
    fn rejects_unterminated_object_list() {
        // Drop the trailing $FF.
        assert!(decode_cave(&CAVE_A[..48], 0).is_err());
    }

    #[test]
    fn rejects_cave_without_inbox() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&CAVE_A[..32]);
        // A single dirt point and the terminator — no inbox ($25).
        bytes.extend_from_slice(&[0x01, 0x05, 0x05, 0xFF]);
        let err = decode_cave(&bytes, 0).unwrap_err();
        assert!(matches!(err, CoreError::Cave { .. }));
    }

    #[test]
    fn decodes_all_five_levels() {
        for level in 0..=4 {
            assert!(decode_cave(&CAVE_A, level).is_ok());
        }
    }
}
