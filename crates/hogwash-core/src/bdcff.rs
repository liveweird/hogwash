//! The BDCFF (Boulder Dash Common File Format) parser.
//!
//! # What this is
//!
//! BDCFF is Tim Stridmann's INI-style text format (v0.32) for describing
//! Boulder Dash caves. A file holds a `[game]` block of defaults and one or
//! more `[cave]` blocks; each cave is either **map-coded** (an ASCII `[map]`
//! of one-character codes) or **object-coded** (an `[objects]` list of
//! `Point` / `Line` / `Rectangle` / `FillRect` / `Raster` commands).
//!
//! [`parse_bdcff`] turns a file's text into the runnable [`CaveDefinition`]s
//! the engine runs from. It is pure text-in / data-out: no I/O, no floats.
//!
//! # Re-creation choices
//!
//! The format leaves a few things open; this parser decides them as follows:
//!
//! - **No automatic steel border.** Unlike the C64 decoder (which always draws
//!   one), a BDCFF cave is exactly what its `[map]` / `[objects]` describe.
//! - **Random fill.** One deterministic draw per cell ([`RunRandom`] seeded from
//!   `RandSeed`), each `RandomFill` pair compared in order, last match winning —
//!   the same shape as the C64 fill. Only object-coded caves use it.
//! - **Open attributes** (`DiamondsRequired`, `CaveTime`, `DiamondValue`,
//!   `MagicWallTime`, `AmoebaTime`, `RandSeed`) default to `0`/empty when the
//!   file omits them; a well-formed cave supplies the meaningful ones.
//! - **Seconds to ticks** convert via the fixed 150 ms tick, as in [`crate::c64`].
//! - `SLIME`, `HIDDENOUTBOX` and the expanding walls are recognised but not
//!   supported in this version: they yield [`CoreError::Unsupported`].

use crate::{
    AmoebaCell, AmoebaConfig, CaveDefinition, CaveMeta, CaveSource, Chance, CoreError, Difficulty,
    Direction, Enemy, EnemyKind, Grid, Palette, PhysicsConfig, Point, RunRandom, ScoringConfig,
    Tile,
};

/// Milliseconds per logic tick in this re-creation (matches [`crate::c64`]).
const TICK_MS: u32 = 150;

/// A BDCFF element, as named by map codes and object commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Element {
    Space,
    Dirt,
    Wall,
    MagicWall,
    Outbox,
    HiddenOutbox,
    SteelWall,
    Firefly(Direction),
    Boulder,
    BoulderFalling,
    Diamond,
    DiamondFalling,
    Inbox,
    HExpandingWall,
    VExpandingWall,
    ExpandingWall,
    Butterfly(Direction),
    Amoeba,
    Slime,
}

/// Parses an element name (case-insensitive) such as `DIRT` or `FIREFLYL`.
fn parse_element(name: &str) -> Option<Element> {
    let upper = name.to_ascii_uppercase();
    Some(match upper.as_str() {
        "SPACE" => Element::Space,
        "DIRT" => Element::Dirt,
        "WALL" => Element::Wall,
        "MAGICWALL" => Element::MagicWall,
        "OUTBOX" => Element::Outbox,
        "HIDDENOUTBOX" => Element::HiddenOutbox,
        "STEELWALL" => Element::SteelWall,
        "FIREFLYL" => Element::Firefly(Direction::Left),
        "FIREFLYU" => Element::Firefly(Direction::Up),
        "FIREFLYR" => Element::Firefly(Direction::Right),
        "FIREFLYD" => Element::Firefly(Direction::Down),
        "BOULDER" => Element::Boulder,
        "BOULDERF" => Element::BoulderFalling,
        "DIAMOND" => Element::Diamond,
        "DIAMONDF" => Element::DiamondFalling,
        "INBOX" => Element::Inbox,
        "HEXPANDINGWALL" => Element::HExpandingWall,
        "VEXPANDINGWALL" => Element::VExpandingWall,
        "EXPANDINGWALL" => Element::ExpandingWall,
        "BUTTERFLYD" => Element::Butterfly(Direction::Down),
        "BUTTERFLYL" => Element::Butterfly(Direction::Left),
        "BUTTERFLYU" => Element::Butterfly(Direction::Up),
        "BUTTERFLYR" => Element::Butterfly(Direction::Right),
        "AMOEBA" => Element::Amoeba,
        "SLIME" => Element::Slime,
        _ => return None,
    })
}

/// The default one-character map codes.
fn default_code_1(c: char) -> Option<Element> {
    Some(match c {
        ' ' => Element::Space,
        '.' => Element::Dirt,
        'w' => Element::Wall,
        'M' => Element::MagicWall,
        'X' => Element::Outbox,
        'H' => Element::HiddenOutbox,
        'W' => Element::SteelWall,
        'Q' => Element::Firefly(Direction::Left),
        'o' => Element::Firefly(Direction::Up),
        'O' => Element::Firefly(Direction::Right),
        'q' => Element::Firefly(Direction::Down),
        'r' => Element::Boulder,
        'd' => Element::Diamond,
        'P' => Element::Inbox,
        'x' => Element::HExpandingWall,
        'v' => Element::VExpandingWall,
        'V' => Element::ExpandingWall,
        'c' => Element::Butterfly(Direction::Down),
        'C' => Element::Butterfly(Direction::Left),
        'b' => Element::Butterfly(Direction::Up),
        'B' => Element::Butterfly(Direction::Right),
        'a' => Element::Amoeba,
        's' => Element::Slime,
        _ => return None,
    })
}

/// The default two-character map codes (only some elements have them).
fn default_code_2(s: &str) -> Option<Element> {
    Some(match s {
        "  " => Element::Space,
        ".." => Element::Dirt,
        "rr" => Element::Boulder,
        "dd" => Element::Diamond,
        "rf" => Element::BoulderFalling,
        "df" => Element::DiamondFalling,
        "ol" => Element::Firefly(Direction::Left),
        "ou" => Element::Firefly(Direction::Up),
        "or" => Element::Firefly(Direction::Right),
        "od" => Element::Firefly(Direction::Down),
        "bd" => Element::Butterfly(Direction::Down),
        "bl" => Element::Butterfly(Direction::Left),
        "bu" => Element::Butterfly(Direction::Up),
        "br" => Element::Butterfly(Direction::Right),
        _ => return None,
    })
}

/// The base tile for an element used as a grid fill.
fn initial_fill_tile(element: Element) -> Tile {
    match element {
        Element::Dirt => Tile::Dirt,
        Element::Space => Tile::Empty,
        Element::Wall => Tile::Brick,
        Element::MagicWall => Tile::Magic,
        Element::Outbox => Tile::Exit,
        Element::SteelWall => Tile::Steel,
        Element::Boulder => Tile::Boulder,
        Element::BoulderFalling => Tile::FallingBoulder,
        Element::Diamond => Tile::Diamond,
        Element::DiamondFalling => Tile::FallingDiamond,
        _ => Tile::Empty,
    }
}

/// The unsupported-element error for `name`.
fn unsupported(name: &str) -> CoreError {
    CoreError::Unsupported {
        name: name.to_string(),
    }
}

/// Accumulates the grid, entity spawns and miner start while a cave is drawn.
struct CaveBuilder {
    grid: Grid,
    player_start: Option<Point>,
    enemies: Vec<Enemy>,
    amoeba: Vec<AmoebaCell>,
}

impl CaveBuilder {
    fn new(width: u16, height: u16, fill: Tile) -> Self {
        Self {
            // Callers validate the dimensions before constructing.
            grid: Grid::new(width, height, fill).expect("validated grid dimensions"),
            player_start: None,
            enemies: Vec::new(),
            amoeba: Vec::new(),
        }
    }

    /// Places `element` at `at`, or skips it when `at` is off-grid.
    fn apply(&mut self, element: Element, at: Point) -> Result<(), CoreError> {
        if !self.grid.contains(at) {
            return Ok(());
        }
        match element {
            Element::Space => {
                let _ = self.grid.set(at, Tile::Empty);
            }
            Element::Dirt => {
                let _ = self.grid.set(at, Tile::Dirt);
            }
            Element::Wall => {
                let _ = self.grid.set(at, Tile::Brick);
            }
            Element::MagicWall => {
                let _ = self.grid.set(at, Tile::Magic);
            }
            Element::Outbox => {
                let _ = self.grid.set(at, Tile::Exit);
            }
            Element::SteelWall => {
                let _ = self.grid.set(at, Tile::Steel);
            }
            Element::Boulder => {
                let _ = self.grid.set(at, Tile::Boulder);
            }
            Element::BoulderFalling => {
                let _ = self.grid.set(at, Tile::FallingBoulder);
            }
            Element::Diamond => {
                let _ = self.grid.set(at, Tile::Diamond);
            }
            Element::DiamondFalling => {
                let _ = self.grid.set(at, Tile::FallingDiamond);
            }
            Element::Inbox => {
                self.player_start = Some(at);
                let _ = self.grid.set(at, Tile::Empty);
            }
            Element::Firefly(dir) => {
                self.enemies.push(Enemy::new(EnemyKind::Firefly, at, dir));
                let _ = self.grid.set(at, Tile::Empty);
            }
            Element::Butterfly(dir) => {
                self.enemies.push(Enemy::new(EnemyKind::Butterfly, at, dir));
                let _ = self.grid.set(at, Tile::Empty);
            }
            Element::Amoeba => {
                self.amoeba.push(AmoebaCell::new(at, 0));
                let _ = self.grid.set(at, Tile::Empty);
            }
            Element::HiddenOutbox => return Err(unsupported("HIDDENOUTBOX")),
            Element::HExpandingWall => return Err(unsupported("HEXPANDINGWALL")),
            Element::VExpandingWall => return Err(unsupported("VEXPANDINGWALL")),
            Element::ExpandingWall => return Err(unsupported("EXPANDINGWALL")),
            Element::Slime => return Err(unsupported("SLIME")),
        }
        Ok(())
    }
}

/// One parsed INI section. `children` indexes into the flat section list.
struct Section {
    name: String,
    attrs: Vec<(String, String)>,
    body: Vec<String>,
    children: Vec<usize>,
}

/// Splits BDCFF text into a flat list of sections joined by child indices.
///
/// Section tags (`[cave]`, `[/cave]`) nest via a stack; `key=value` lines
/// become attributes of the innermost open section; anything else becomes a
/// body line (kept verbatim so `[map]` rows preserve trailing space codes).
fn parse_sections(lines: &[&str]) -> Vec<Section> {
    let mut sections = vec![Section {
        name: String::new(),
        attrs: Vec::new(),
        body: Vec::new(),
        children: Vec::new(),
    }];
    let mut stack = vec![0usize];
    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with("[/") {
            if stack.len() > 1 {
                stack.pop();
            }
        } else if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            let name = trimmed[1..trimmed.len() - 1].trim().to_string();
            let parent = *stack.last().unwrap();
            let idx = sections.len();
            sections.push(Section {
                name,
                attrs: Vec::new(),
                body: Vec::new(),
                children: Vec::new(),
            });
            sections[parent].children.push(idx);
            stack.push(idx);
        } else if let Some((k, v)) = trimmed.split_once('=') {
            let parent = *stack.last().unwrap();
            sections[parent]
                .attrs
                .push((k.trim().to_string(), v.trim().to_string()));
        } else {
            // Body lines. Inside a body section (`[map]`) a blank line is
            // content — a row of all-space map codes — while anywhere else it
            // is just noise between attributes.
            let parent = *stack.last().unwrap();
            let body_section = matches!(sections[parent].name.as_str(), "map" | "demo");
            if !trimmed.is_empty() || body_section {
                sections[parent].body.push((*line).to_string());
            }
        }
    }
    sections
}

/// The index of `parent`'s first child section named `name`.
fn child(sections: &[Section], parent: usize, name: &str) -> Option<usize> {
    sections[parent]
        .children
        .iter()
        .copied()
        .find(|&i| sections[i].name == name)
}

/// The indices of `parent`'s child sections named `name`, in order.
fn children_with(sections: &[Section], parent: usize, name: &str) -> Vec<usize> {
    sections[parent]
        .children
        .iter()
        .copied()
        .filter(|&i| sections[i].name == name)
        .collect()
}

/// The value of attribute `name` in section `idx`.
fn attr<'a>(sections: &'a [Section], idx: usize, name: &str) -> Option<&'a str> {
    sections[idx]
        .attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// Parses `"40 22"` into `(40, 22)`.
fn parse_size(s: &str) -> Option<(u16, u16)> {
    let mut parts = s.split_whitespace();
    let w = parts.next()?.parse().ok()?;
    let h = parts.next()?.parse().ok()?;
    Some((w, h))
}

/// Parses the first number of `"12"` or `"12 12 12 12 12"`.
fn parse_first_u16(s: &str) -> Option<u16> {
    s.split_whitespace().next()?.parse().ok()
}

/// Parses `DiamondValue`: two numbers `(value, extra)` or one `(value, value)`.
fn parse_diamond_value(s: &str) -> Option<(u32, u32)> {
    let mut parts = s.split_whitespace();
    let first = parts.next()?.parse().ok()?;
    let second = parts.next().and_then(|p| p.parse().ok()).unwrap_or(first);
    Some((first, second))
}

/// Parses `AmoebaGrowthProb`: `(slow, fast)` from two decimals or one.
fn parse_growth_prob(s: &str) -> Option<(Chance, Chance)> {
    let mut parts = s.split_whitespace();
    let slow = parse_chance_decimal(parts.next()?)?;
    let fast = parts.next().and_then(parse_chance_decimal).unwrap_or(slow);
    Some((slow, fast))
}

/// The greatest common divisor (iterative, for small values).
fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Parses a decimal probability such as `0.03`, `0.25` or `0.227` into a
/// reduced [`Chance`].
///
/// `0.227` becomes `227/1000`. A fraction whose reduced denominator exceeds
/// `u16` is scaled down to fit (a documented approximation); the classic
/// values all fit exactly.
fn parse_chance_decimal(s: &str) -> Option<Chance> {
    let s = s.trim();
    let (mut num, mut den): (u64, u64) = if let Some((int_part, frac)) = s.split_once('.') {
        let int_val: u64 = if int_part.is_empty() {
            0
        } else {
            int_part.parse().ok()?
        };
        let frac_len = u32::try_from(frac.len()).ok()?;
        let frac_val: u64 = if frac.is_empty() {
            0
        } else {
            frac.parse().ok()?
        };
        let den = 10u64.pow(frac_len);
        (int_val.wrapping_mul(den) + frac_val, den)
    } else {
        (s.parse().ok()?, 1)
    };
    let g = gcd(num, den);
    num /= g;
    den /= g;
    if den > u64::from(u16::MAX) {
        let k = den.div_ceil(u64::from(u16::MAX));
        num /= k;
        den /= k;
    }
    if num > u64::from(u16::MAX) || den > u64::from(u16::MAX) {
        return None;
    }
    Some(Chance::new(num as u16, den as u16))
}

/// Parses `RandomFill` into `(element, chance)` pairs. Tokens are whitespace
/// separated, alternating element name and probability; parsing stops at the
/// first malformed pair.
fn parse_random_fill(s: &str) -> Vec<(Element, Chance)> {
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        match (
            parse_element(tokens[i]),
            parse_chance_decimal(tokens[i + 1]),
        ) {
            (Some(el), Some(prob)) => {
                pairs.push((el, prob));
                i += 2;
            }
            _ => break,
        }
    }
    pairs
}

/// Maps the `Difficulty` attribute (best effort) to a [`Difficulty`].
fn parse_difficulty(s: &str) -> Difficulty {
    match s.to_ascii_lowercase().as_str() {
        "easy" => Difficulty::Easy,
        "hard" => Difficulty::Hard,
        "expert" => Difficulty::Expert,
        _ => Difficulty::Normal,
    }
}

/// Bresenham line points from `(x1, y1)` to `(x2, y2)`, inclusive.
fn line_points(x1: u16, y1: u16, x2: u16, y2: u16) -> Vec<Point> {
    let mut points = Vec::new();
    let (mut x, mut y) = (i32::from(x1), i32::from(y1));
    let (ex, ey) = (i32::from(x2), i32::from(y2));
    let dx = (ex - x).abs();
    let dy = (ey - y).abs();
    let sx = if x < ex { 1 } else { -1 };
    let sy = if y < ey { 1 } else { -1 };
    let mut err = dx - dy;
    loop {
        if x >= 0 && y >= 0 {
            points.push(Point::new(x as u16, y as u16));
        }
        if x == ex && y == ey {
            break;
        }
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            y += sy;
        }
    }
    points
}

/// Builds one [`CaveDefinition`] from the `[cave]` section `ci`.
///
/// `game` locates the `[game]` defaults (notably `[mapcodes]`), and
/// `default_size` is the fallback cave size.
fn build_cave(
    sections: &[Section],
    ci: usize,
    game: usize,
    default_size: (u16, u16),
) -> Result<CaveDefinition, CoreError> {
    let (width, height) = attr(sections, ci, "Size")
        .and_then(parse_size)
        .unwrap_or(default_size);
    if width == 0 || height == 0 {
        return Err(CoreError::InvalidGrid { width, height });
    }

    let initial_element = attr(sections, ci, "InitialFill")
        .and_then(parse_element)
        .unwrap_or(Element::Dirt);
    let quota = attr(sections, ci, "DiamondsRequired")
        .and_then(parse_first_u16)
        .unwrap_or(0);
    let time_secs = attr(sections, ci, "CaveTime")
        .and_then(parse_first_u16)
        .unwrap_or(0);
    let (diamond_value, extra_diamond_value) = attr(sections, ci, "DiamondValue")
        .and_then(parse_diamond_value)
        .unwrap_or((0, 0));
    let magic_wall_time_ticks = attr(sections, ci, "MagicWallTime")
        .and_then(parse_first_u16)
        .map_or(0, |s| u32::from(s) * 1000 / TICK_MS);
    let amoeba_time_ticks = attr(sections, ci, "AmoebaTime")
        .and_then(parse_first_u16)
        .map_or(0, |s| u32::from(s) * 1000 / TICK_MS);
    let (slow_prob, fast_prob) = attr(sections, ci, "AmoebaGrowthProb")
        .and_then(parse_growth_prob)
        .unwrap_or((Chance::new(3, 100), Chance::new(25, 100)));
    let threshold = attr(sections, ci, "AmoebaThreshold")
        .and_then(parse_chance_decimal)
        .unwrap_or_else(|| Chance::new(227, 1000));
    let rand_seed = attr(sections, ci, "RandSeed")
        .and_then(parse_first_u16)
        .unwrap_or(0);
    let random_fill = parse_random_fill(attr(sections, ci, "RandomFill").unwrap_or(""));

    // ---- draw the cave ----
    let mut builder = CaveBuilder::new(width, height, initial_fill_tile(initial_element));
    let mapcodes = child(sections, ci, "mapcodes").or_else(|| child(sections, game, "mapcodes"));

    if let Some(map_idx) = child(sections, ci, "map") {
        // Map-coded cave: the ASCII map is the whole grid.
        let length = mapcodes
            .and_then(|m| attr(sections, m, "Length"))
            .and_then(parse_first_u16)
            .unwrap_or(1) as usize;
        let overrides = code_overrides(sections, mapcodes);
        for (y, row) in sections[map_idx]
            .body
            .iter()
            .enumerate()
            .take(height as usize)
        {
            let chars: Vec<char> = row.chars().collect();
            let mut x = 0;
            while x + length <= chars.len() && x < width as usize {
                let code: String = chars[x..x + length].iter().collect();
                if let Some(element) = lookup_code(&code, &overrides, length) {
                    builder.apply(element, Point::new(x as u16, y as u16))?;
                }
                x += length;
            }
        }
    } else if let Some(objects_idx) = child(sections, ci, "objects") {
        // Object-coded cave: random fill, then the object commands.
        let mut rng = RunRandom::new(rand_seed);
        let scaled: Vec<(Element, u32)> = random_fill
            .iter()
            .map(|(el, prob)| {
                (
                    *el,
                    u32::from(prob.numerator) * 10_000 / u32::from(prob.denominator),
                )
            })
            .collect();
        for y in 0..height {
            for x in 0..width {
                let mut cell = initial_element;
                let r = rng.below(10_000);
                for &(el, prob_scaled) in &scaled {
                    if r < prob_scaled {
                        cell = el;
                    }
                }
                builder.apply(cell, Point::new(x, y))?;
            }
        }
        apply_objects(sections, objects_idx, &mut builder)?;
    } else {
        return Err(CoreError::Cave {
            message: "cave has neither a [map] nor an [objects] section".into(),
        });
    }

    let Some(player_start) = builder.player_start else {
        return Err(CoreError::Cave {
            message: "cave has no INBOX marking the miner's start".into(),
        });
    };

    let difficulty = attr(sections, ci, "Difficulty")
        .map(parse_difficulty)
        .unwrap_or_default();
    let name = attr(sections, ci, "Name")
        .unwrap_or("Unnamed Cave")
        .to_string();
    let meta = CaveMeta {
        id: format!("bdcff-{}", name.to_lowercase().replace(' ', "-")),
        name,
        pack_id: "bdcff".into(),
        pack_name: "BDCFF Caves".into(),
        difficulty,
        source: CaveSource::Bdcff,
        width,
        height,
    };

    Ok(CaveDefinition {
        meta,
        grid: builder.grid,
        player_start,
        enemy_spawns: builder.enemies,
        amoeba_spawns: builder.amoeba,
        quota,
        time_limit_ticks: u32::from(time_secs) * 1000 / TICK_MS,
        physics: PhysicsConfig {
            tick_ms: TICK_MS,
            push_success: Chance::new(7, 8),
            magic_wall_time_ticks,
            amoeba: AmoebaConfig {
                slow_growth_prob: slow_prob,
                fast_growth_prob: fast_prob,
                fast_growth_after_ticks: amoeba_time_ticks,
                threshold,
            },
            scoring: ScoringConfig {
                diamond_value,
                extra_diamond_value,
                time_bonus_per_tick: 0,
            },
        },
        palette: Palette::classic(),
        seed: rand_seed,
    })
}

/// The custom code -> element overrides declared in a `[mapcodes]` section.
fn code_overrides(sections: &[Section], mapcodes: Option<usize>) -> Vec<(String, Element)> {
    let Some(m) = mapcodes else {
        return Vec::new();
    };
    sections[m]
        .attrs
        .iter()
        .filter(|(k, _)| k != "Length")
        .filter_map(|(k, v)| parse_element(v).map(|el| (k.clone(), el)))
        .collect()
}

/// Resolves a map code: overrides first, then the built-in table.
fn lookup_code(code: &str, overrides: &[(String, Element)], length: usize) -> Option<Element> {
    if let Some((_, el)) = overrides.iter().find(|(k, _)| k == code) {
        return Some(*el);
    }
    if length == 2 {
        default_code_2(code)
    } else {
        code.chars().next().and_then(default_code_1)
    }
}

/// Applies the `[objects]` commands to `builder`.
fn apply_objects(
    sections: &[Section],
    objects_idx: usize,
    builder: &mut CaveBuilder,
) -> Result<(), CoreError> {
    for (cmd, args) in &sections[objects_idx].attrs {
        let tokens: Vec<&str> = args.split_whitespace().collect();
        match cmd.as_str() {
            "Point" => {
                let (x, y, el) = point_args(&tokens)?;
                builder.apply(el, Point::new(x, y))?;
            }
            "Line" | "Rectangle" => {
                let (x1, y1, x2, y2, el) = line_args(&tokens)?;
                if cmd == "Line" {
                    for p in line_points(x1, y1, x2, y2) {
                        builder.apply(el, p)?;
                    }
                } else {
                    for p in rect_outline(x1, y1, x2, y2) {
                        builder.apply(el, p)?;
                    }
                }
            }
            "FillRect" => {
                let a = fill_rect_args(&tokens)?;
                for p in rect_filled(a.x1, a.y1, a.x2, a.y2) {
                    builder.apply(a.element, p)?;
                }
                if let Some(inner) = a.inside {
                    for p in rect_inner(a.x1, a.y1, a.x2, a.y2) {
                        builder.apply(inner, p)?;
                    }
                }
            }
            "Raster" => {
                let a = raster_args(&tokens)?;
                for j in 0..a.ny {
                    for i in 0..a.nx {
                        let px = a.x.wrapping_add(i.wrapping_mul(a.sx));
                        let py = a.y.wrapping_add(j.wrapping_mul(a.sy));
                        builder.apply(a.element, Point::new(px, py))?;
                    }
                }
            }
            "Add" => return Err(unsupported("Add")),
            other => {
                return Err(CoreError::Cave {
                    message: format!("unknown object command: {other}"),
                });
            }
        }
    }
    Ok(())
}

/// `Point=x y element`.
fn point_args(tokens: &[&str]) -> Result<(u16, u16, Element), CoreError> {
    if tokens.len() != 3 {
        return Err(object_arity("Point", 3, tokens.len()));
    }
    Ok((
        tokens[0].parse().map_err(|_| object_coord())?,
        tokens[1].parse().map_err(|_| object_coord())?,
        parse_element(tokens[2]).ok_or_else(|| object_element(tokens[2]))?,
    ))
}

/// `Line` / `Rectangle` `=x1 y1 x2 y2 element`.
fn line_args(tokens: &[&str]) -> Result<(u16, u16, u16, u16, Element), CoreError> {
    if tokens.len() != 5 {
        return Err(object_arity("Line", 5, tokens.len()));
    }
    Ok((
        tokens[0].parse().map_err(|_| object_coord())?,
        tokens[1].parse().map_err(|_| object_coord())?,
        tokens[2].parse().map_err(|_| object_coord())?,
        tokens[3].parse().map_err(|_| object_coord())?,
        parse_element(tokens[4]).ok_or_else(|| object_element(tokens[4]))?,
    ))
}

/// The parsed arguments of `FillRect=x1 y1 x2 y2 element [element2]`.
#[derive(Clone, Copy, Debug)]
struct FillRectArgs {
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
    element: Element,
    /// The second element, filling the interior one cell smaller each way.
    inside: Option<Element>,
}

/// Parses `FillRect` arguments.
fn fill_rect_args(tokens: &[&str]) -> Result<FillRectArgs, CoreError> {
    if tokens.len() != 5 && tokens.len() != 6 {
        return Err(object_arity("FillRect", 5, tokens.len()));
    }
    let inside = if tokens.len() == 6 {
        Some(parse_element(tokens[5]).ok_or_else(|| object_element(tokens[5]))?)
    } else {
        None
    };
    Ok(FillRectArgs {
        x1: tokens[0].parse().map_err(|_| object_coord())?,
        y1: tokens[1].parse().map_err(|_| object_coord())?,
        x2: tokens[2].parse().map_err(|_| object_coord())?,
        y2: tokens[3].parse().map_err(|_| object_coord())?,
        element: parse_element(tokens[4]).ok_or_else(|| object_element(tokens[4]))?,
        inside,
    })
}

/// The parsed arguments of `Raster=x y numberx numbery stepx stepy element`.
#[derive(Clone, Copy, Debug)]
struct RasterArgs {
    x: u16,
    y: u16,
    nx: u16,
    ny: u16,
    sx: u16,
    sy: u16,
    element: Element,
}

/// Parses `Raster` arguments.
fn raster_args(tokens: &[&str]) -> Result<RasterArgs, CoreError> {
    if tokens.len() != 7 {
        return Err(object_arity("Raster", 7, tokens.len()));
    }
    Ok(RasterArgs {
        x: tokens[0].parse().map_err(|_| object_coord())?,
        y: tokens[1].parse().map_err(|_| object_coord())?,
        nx: tokens[2].parse().map_err(|_| object_coord())?,
        ny: tokens[3].parse().map_err(|_| object_coord())?,
        sx: tokens[4].parse().map_err(|_| object_coord())?,
        sy: tokens[5].parse().map_err(|_| object_coord())?,
        element: parse_element(tokens[6]).ok_or_else(|| object_element(tokens[6]))?,
    })
}

fn object_arity(cmd: &str, expected: usize, got: usize) -> CoreError {
    CoreError::Cave {
        message: format!("{cmd} expects {expected} arguments, got {got}"),
    }
}

fn object_coord() -> CoreError {
    CoreError::Cave {
        message: "object command has a non-numeric coordinate".into(),
    }
}

fn object_element(name: &str) -> CoreError {
    CoreError::Cave {
        message: format!("unknown element: {name}"),
    }
}

/// The outline cells of the rectangle with opposite corners `(x1, y1)`, `(x2, y2)`.
fn rect_outline(x1: u16, y1: u16, x2: u16, y2: u16) -> Vec<Point> {
    let (xlo, xhi) = (x1.min(x2), x1.max(x2));
    let (ylo, yhi) = (y1.min(y2), y1.max(y2));
    let mut points = Vec::new();
    for x in xlo..=xhi {
        points.push(Point::new(x, ylo));
        points.push(Point::new(x, yhi));
    }
    for y in (ylo + 1)..yhi {
        points.push(Point::new(xlo, y));
        points.push(Point::new(xhi, y));
    }
    points
}

/// Every cell of the rectangle with opposite corners `(x1, y1)`, `(x2, y2)`.
fn rect_filled(x1: u16, y1: u16, x2: u16, y2: u16) -> Vec<Point> {
    let (xlo, xhi) = (x1.min(x2), x1.max(x2));
    let (ylo, yhi) = (y1.min(y2), y1.max(y2));
    let mut points = Vec::new();
    for y in ylo..=yhi {
        for x in xlo..=xhi {
            points.push(Point::new(x, y));
        }
    }
    points
}

/// The interior (one cell smaller each way) of a filled rectangle.
fn rect_inner(x1: u16, y1: u16, x2: u16, y2: u16) -> Vec<Point> {
    let (xlo, xhi) = (x1.min(x2), x1.max(x2));
    let (ylo, yhi) = (y1.min(y2), y1.max(y2));
    if xhi <= xlo || yhi <= ylo {
        return Vec::new();
    }
    let mut points = Vec::new();
    for y in (ylo + 1)..yhi {
        for x in (xlo + 1)..xhi {
            points.push(Point::new(x, y));
        }
    }
    points
}

/// Parses BDCFF text into the [`CaveDefinition`]s it describes.
///
/// A file holds a `[game]` block of defaults and one or more `[cave]` blocks;
/// each becomes one cave, in file order.
///
/// # Errors
///
/// Returns [`CoreError::Cave`] when the file is missing its `[BDCFF]` header or
/// contains no `[cave]`, and [`CoreError::Unsupported`] when a cave uses an
/// element this version does not implement.
pub fn parse_bdcff(text: &str) -> Result<Vec<CaveDefinition>, CoreError> {
    let lines: Vec<&str> = text.lines().collect();
    let sections = parse_sections(&lines);
    let bdcff = child(&sections, 0, "BDCFF").ok_or_else(|| CoreError::Cave {
        message: "missing [BDCFF] header".into(),
    })?;
    let game = child(&sections, bdcff, "game");
    let default_size = game
        .and_then(|g| attr(&sections, g, "CaveSize"))
        .and_then(parse_size)
        .unwrap_or((40, 22));

    let cave_idxs: Vec<usize> = game.map_or_else(Vec::new, |g| children_with(&sections, g, "cave"));
    if cave_idxs.is_empty() {
        return Err(CoreError::Cave {
            message: "no [cave] sections".into(),
        });
    }

    let mut caves = Vec::with_capacity(cave_idxs.len());
    for &ci in &cave_idxs {
        caves.push(build_cave(
            &sections,
            ci,
            game.unwrap_or(bdcff),
            default_size,
        )?);
    }
    Ok(caves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(grid: &Grid, x: u16, y: u16) -> Tile {
        grid.get(Point::new(x, y)).unwrap()
    }

    /// A minimal map-coded cave: steel border, inbox at (1,1), diamond at
    /// (2,1), exit at (4,1), quota 1, 100 s.
    const MAP_CAVE: &str = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 4
DiamondsRequired=1
CaveTime=100
DiamondValue=10 15
Name=Test Cave
[map]
WWWWWW
WPd.XW
W....W
WWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]";

    #[test]
    fn parses_a_map_cave() {
        let caves = parse_bdcff(MAP_CAVE).unwrap();
        assert_eq!(caves.len(), 1);
        let cave = &caves[0];
        assert_eq!(cave.meta.source, CaveSource::Bdcff);
        assert_eq!(cave.meta.width, 6);
        assert_eq!(cave.meta.height, 4);
        assert_eq!(cave.meta.name, "Test Cave");
        assert_eq!(cave.player_start, Point::new(1, 1));
        assert_eq!(cave.quota, 1);
        assert_eq!(cave.time_limit_ticks, 100 * 1000 / 150);
        assert_eq!(cave.physics.scoring.diamond_value, 10);
        assert_eq!(cave.physics.scoring.extra_diamond_value, 15);
        // The map codes landed as tiles.
        assert_eq!(tile(&cave.grid, 0, 0), Tile::Steel);
        assert_eq!(tile(&cave.grid, 2, 1), Tile::Diamond);
        assert_eq!(tile(&cave.grid, 3, 1), Tile::Dirt);
        assert_eq!(tile(&cave.grid, 4, 1), Tile::Exit);
        // The inbox cell is empty space under the miner.
        assert_eq!(tile(&cave.grid, 1, 1), Tile::Empty);
    }

    #[test]
    fn parses_an_object_cave() {
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 4
DiamondsRequired=2
CaveTime=100
InitialFill=DIRT
[objects]
Point=1 1 INBOX
Point=2 1 DIAMOND
Point=3 1 DIAMOND
Point=4 1 OUTBOX
Line=1 2 4 2 WALL
[/objects]
[/cave]
[/game]
[/BDCFF]";
        let caves = parse_bdcff(text).unwrap();
        let cave = &caves[0];
        assert_eq!(cave.player_start, Point::new(1, 1));
        assert_eq!(tile(&cave.grid, 2, 1), Tile::Diamond);
        assert_eq!(tile(&cave.grid, 3, 1), Tile::Diamond);
        assert_eq!(tile(&cave.grid, 4, 1), Tile::Exit);
        // The line of brick from (1,2) to (4,2).
        assert_eq!(tile(&cave.grid, 1, 2), Tile::Brick);
        assert_eq!(tile(&cave.grid, 4, 2), Tile::Brick);
        // Everything else is the initial dirt fill.
        assert_eq!(tile(&cave.grid, 2, 3), Tile::Dirt);
    }

    #[test]
    fn parses_multiple_caves() {
        // A file may hold several [cave] blocks under one [game]; each becomes
        // one CaveDefinition, in file order.
        let two = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 4
DiamondsRequired=1
CaveTime=100
Name=One
[map]
WWWWWW
WP...W
W...XW
WWWWWW
[/map]
[/cave]
[cave]
Size=6 4
DiamondsRequired=2
CaveTime=200
Name=Two
[map]
WWWWWW
WP..dW
W.X..W
WWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]";
        let caves = parse_bdcff(two).unwrap();
        assert_eq!(caves.len(), 2);
        assert_eq!(caves[0].meta.name, "One");
        assert_eq!(caves[1].meta.name, "Two");
        assert_eq!(caves[0].quota, 1);
        assert_eq!(caves[1].quota, 2);
        assert_eq!(caves[1].time_limit_ticks, 200 * 1000 / 150);
    }

    #[test]
    fn rejects_unsupported_element() {
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 4
DiamondsRequired=1
CaveTime=100
[map]
WWWWWW
WP..sW
W....W
WWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]";
        let err = parse_bdcff(text).unwrap_err();
        assert_eq!(
            err,
            CoreError::Unsupported {
                name: "SLIME".into()
            }
        );
    }

    #[test]
    fn rejects_missing_bdcff_header() {
        let err = parse_bdcff("[game]\n[/game]\n").unwrap_err();
        assert!(matches!(err, CoreError::Cave { .. }));
    }

    #[test]
    fn rejects_cave_without_map_or_objects() {
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 4
[/cave]
[/game]
[/BDCFF]";
        let err = parse_bdcff(text).unwrap_err();
        assert!(matches!(err, CoreError::Cave { .. }));
    }

    #[test]
    fn mapcodes_override_defaults() {
        let text = "\
[BDCFF]
Version=0.32
[game]
[mapcodes]
Length=1
X=DIAMOND
[/mapcodes]
[cave]
Size=6 4
DiamondsRequired=1
CaveTime=100
[map]
WWWWWW
WPX..W
W....W
WWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]";
        let caves = parse_bdcff(text).unwrap();
        // 'X' is remapped from OUTBOX to DIAMOND (row `WPX..W`, x=2).
        assert_eq!(tile(&caves[0].grid, 2, 1), Tile::Diamond);
    }

    #[test]
    fn decimal_chances_parse() {
        assert_eq!(parse_chance_decimal("0.03"), Some(Chance::new(3, 100)));
        assert_eq!(parse_chance_decimal("0.25"), Some(Chance::new(1, 4)));
        assert_eq!(parse_chance_decimal("0.227"), Some(Chance::new(227, 1000)));
        assert_eq!(parse_chance_decimal("0.5"), Some(Chance::new(1, 2)));
        assert_eq!(parse_chance_decimal("1"), Some(Chance::new(1, 1)));
        assert_eq!(parse_chance_decimal("0"), Some(Chance::new(0, 1)));
    }

    #[test]
    fn random_fill_places_elements() {
        // An object cave whose random fill should scatter boulders.
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=40 22
DiamondsRequired=5
CaveTime=150
InitialFill=DIRT
RandSeed=10
RandomFill=BOULDER 0.25
[objects]
Point=1 1 INBOX
[/objects]
[/cave]
[/game]
[/BDCFF]";
        let caves = parse_bdcff(text).unwrap();
        let cave = &caves[0];
        // With a 1/4 boulder fill over a dirt field, some cells are boulders.
        let boulders = cave
            .grid
            .tiles()
            .iter()
            .filter(|&&t| t == Tile::Boulder)
            .count();
        assert!(boulders > 0, "random fill placed no boulders");
        // The inbox still marks the start.
        assert_eq!(cave.player_start, Point::new(1, 1));
    }

    #[test]
    fn fill_rect_and_raster_place_elements() {
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 6
DiamondsRequired=1
CaveTime=100
[objects]
Point=0 0 INBOX
FillRect=2 2 4 4 WALL DIAMOND
[/objects]
[/cave]
[/game]
[/BDCFF]";
        let caves = parse_bdcff(text).unwrap();
        let cave = &caves[0];
        // The filled rect has a wall border and a diamond interior.
        assert_eq!(tile(&cave.grid, 2, 2), Tile::Brick);
        assert_eq!(tile(&cave.grid, 4, 4), Tile::Brick);
        assert_eq!(tile(&cave.grid, 3, 3), Tile::Diamond);
    }

    #[test]
    fn all_space_map_rows_are_preserved() {
        // A `[map]` row may be entirely spaces; it is content (a row of space
        // map codes), not a blank line to skip. Losing it would shift every
        // later row up.
        let text = "\
[BDCFF]
Version=0.32
[game]
[cave]
Size=6 5
DiamondsRequired=1
CaveTime=100
[map]
WWWWWW
W....W
      
WP..dW
WWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]";
        let cave = &parse_bdcff(text).unwrap()[0];
        assert_eq!(tile(&cave.grid, 1, 1), Tile::Dirt);
        // The all-space row stays empty...
        assert_eq!(tile(&cave.grid, 1, 2), Tile::Empty);
        // ...so the rows below it are not shifted up.
        assert_eq!(tile(&cave.grid, 4, 3), Tile::Diamond);
        assert_eq!(cave.player_start, Point::new(1, 3));
    }
}
