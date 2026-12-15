//! Beam-search cave solver — a development tool, not part of the shipped
//! server.
//!
//! It proves a catalog cave is completable and emits the winning input run as
//! a compact string, ready to be pinned in the API test suite:
//!
//! ```sh
//! cargo run --release -p hogwash-api --example solve_cave -- c64-cave-02-level-1
//! cargo run --release -p hogwash-api --example solve_cave -- c64-cave-02-level-1 2000
//! cargo run --release -p hogwash-api --example solve_cave -- --dump c64-cave-04-level-1
//! ```
//!
//! An optional second argument is the beam width. With no width the search
//! sweeps [`SWEEP_BEAMS`] and returns the first completion, so a bare
//! invocation reproduces every solvable cave. `--dump <cave-id>`
//! prints the decoded cave — grid, entities and run parameters — instead of
//! searching, for eyeballing what a cave contains. The search is a plain
//! beam walk over the deterministic engine: every tick branches into the nine
//! possible inputs (wait, four moves, four move+action snaps), dead ends are
//! dropped, and the beam keeps the `beam` most promising states. Ranking is
//! gem-first — diamond progress dominates, then a capped enemy-proximity
//! penalty, then the true digging distance to the next goal (a BFS that
//! treats walls as impassable and falls back to butterflies in the
//! diamond-free butterfly caves) — with a no-progress penalty and a small
//! per-tick cost that prefers short solutions. States that collapse onto an
//! already-kept state (same miner, gems, enemies, amoeba, grid, generator
//! phase and magic wall) are dropped, so the beam spends its slots on
//! genuinely different futures.
//!
//! Set `HOGWASH_SOLVE_DEBUG=1` for per-tick progress on stderr.
//!
//! The emitted string is one character per tick: `u d l r` moves, `U D L R`
//! are move+action snaps, `-` waits. Before printing, the run is re-verified
//! through the real replay runner ([`hogwash_core::run_replay`]), so anything
//! this tool prints is a proven completion.

use std::{cmp::Ordering, collections::HashSet, env, path::PathBuf};

use hogwash_api::catalog::CaveCatalog;
use hogwash_core::{
    run_replay, CaveDefinition, Engine, InputFlags, Replay, ReplayInput, RunStatus, Tile,
};

/// The nine inputs the search branches on each tick. `action` combined with a
/// direction snaps (digs or collects) without moving; a bare `action` would
/// only repeat the snap in the facing direction, so it is redundant.
const ACTIONS: [InputFlags; 9] = [
    InputFlags::NONE,
    InputFlags {
        up: true,
        ..InputFlags::NONE
    },
    InputFlags {
        down: true,
        ..InputFlags::NONE
    },
    InputFlags {
        left: true,
        ..InputFlags::NONE
    },
    InputFlags {
        right: true,
        ..InputFlags::NONE
    },
    InputFlags {
        up: true,
        action: true,
        ..InputFlags::NONE
    },
    InputFlags {
        down: true,
        action: true,
        ..InputFlags::NONE
    },
    InputFlags {
        left: true,
        action: true,
        ..InputFlags::NONE
    },
    InputFlags {
        right: true,
        action: true,
        ..InputFlags::NONE
    },
];

/// One beam state: the engine plus the input run that produced it, in the
/// compact character encoding (see the module docs).
struct Node {
    engine: Engine,
    path: String,
}

/// Mixes one byte into an FNV-1a hash.
fn mix(h: &mut u64, byte: u8) {
    *h ^= u64::from(byte);
    *h = h.wrapping_mul(0x100000001b3);
}

/// Mixes one 16-bit word into an FNV-1a hash.
fn mix_u16(h: &mut u64, word: u16) {
    mix(h, word as u8);
    mix(h, (word >> 8) as u8);
}

/// Mixes one 64-bit word into an FNV-1a hash.
fn mix_u64(h: &mut u64, word: u64) {
    for shift in (0..64).step_by(8) {
        mix(h, (word >> shift) as u8);
    }
}

/// A deterministic hash of everything that decides a state's future: the
/// miner, gems, the exit, the enemies, the amoeba, the whole grid — and the
/// hidden engine state, the generator phase and the magic-wall activation.
/// The phase matters because the amoeba grows from it: two runs at the same
/// visible state but different phases draw — and so grow, push — differently
/// from here on, and dropping one as a duplicate would lose a genuinely
/// different future. The hash stands in for the state itself so the seen-set
/// stays small; a 64-bit collision would only cost the search one branch,
/// and any emitted run is re-verified before it is printed.
fn state_hash(engine: &Engine) -> u64 {
    let world = engine.world();
    let mut h = 0xcbf29ce484222325u64;
    mix_u16(&mut h, world.player.pos.x);
    mix_u16(&mut h, world.player.pos.y);
    mix(&mut h, world.player.facing as u8);
    mix_u16(&mut h, world.gems_collected);
    mix(&mut h, u8::from(world.exit_open));
    for enemy in &world.enemies {
        mix(&mut h, enemy.kind as u8);
        mix_u16(&mut h, enemy.pos.x);
        mix_u16(&mut h, enemy.pos.y);
        mix(&mut h, enemy.facing as u8);
    }
    for cell in &world.amoeba {
        mix_u16(&mut h, cell.pos.x);
        mix_u16(&mut h, cell.pos.y);
        mix_u16(&mut h, cell.timer);
    }
    for tile in world.grid.tiles() {
        mix(&mut h, *tile as u8);
    }
    // The hidden engine state: the generator phase (the amoeba's growth draws
    // from it) and the magic wall's activation — both decide futures the
    // visible grid cannot show.
    mix_u64(&mut h, engine.rng_phase());
    match engine.magic_wall_state() {
        None => mix(&mut h, 0),
        Some(started) => {
            mix(&mut h, 1);
            mix_u16(&mut h, started as u16);
            mix_u16(&mut h, (started >> 16) as u16);
        }
    }
    h
}

/// The compact encoding of one input.
fn encode(input: InputFlags) -> char {
    if input.up {
        return pick('u', input);
    }
    if input.down {
        return pick('d', input);
    }
    if input.left {
        return pick('l', input);
    }
    if input.right {
        return pick('r', input);
    }
    '-'
}

fn pick(dir: char, input: InputFlags) -> char {
    if input.action {
        dir.to_ascii_uppercase()
    } else {
        dir
    }
}

/// Decodes one compact-encoding character back into an input.
fn decode(ch: char) -> InputFlags {
    match ch {
        '-' => InputFlags::NONE,
        'u' => InputFlags {
            up: true,
            ..InputFlags::NONE
        },
        'd' => InputFlags {
            down: true,
            ..InputFlags::NONE
        },
        'l' => InputFlags {
            left: true,
            ..InputFlags::NONE
        },
        'r' => InputFlags {
            right: true,
            ..InputFlags::NONE
        },
        'U' => InputFlags {
            up: true,
            action: true,
            ..InputFlags::NONE
        },
        'D' => InputFlags {
            down: true,
            action: true,
            ..InputFlags::NONE
        },
        'L' => InputFlags {
            left: true,
            action: true,
            ..InputFlags::NONE
        },
        'R' => InputFlags {
            right: true,
            action: true,
            ..InputFlags::NONE
        },
        _ => panic!("unknown input character {ch:?}"),
    }
}

/// Whether the miner's path may cross `tile` (the BFS obstacle model): dirt
/// is diggable, space is open, gems are walkable (stepping in collects them),
/// and the exit counts only once open. Boulders, bricks, steel and magic are
/// impassable.
fn passable(tile: Tile, exit_phase: bool) -> bool {
    match tile {
        Tile::Empty | Tile::Dirt | Tile::Diamond | Tile::FallingDiamond => true,
        Tile::Exit => exit_phase,
        Tile::Boulder | Tile::FallingBoulder | Tile::Brick | Tile::Steel | Tile::Magic => false,
    }
}

/// The true walking/digging distance (in ticks) from the miner to the nearest
/// goal by a breadth-first flood that treats walls as impassable and enemy
/// cells as blocked. The goal is a diamond while any remain, the open exit
/// once the quota is met, and — in the butterfly caves, which start with no
/// diamonds at all — the nearest butterfly, the only remaining source of gems.
/// `f64::from(60)` when no goal is reachable, so an unreachable goal reads as
/// "very far" rather than poisoning the ranking.
fn goal_distance(world: &hogwash_core::World) -> f64 {
    use hogwash_core::EnemyKind;
    use std::collections::VecDeque;

    let width = world.grid.width() as usize;
    let height = world.grid.height() as usize;
    let tiles = world.grid.tiles();
    let exit_phase = world.exit_open;

    // The goal sources: diamonds while any remain, the exit once open, else
    // butterflies (the butterfly caves have no diamonds to begin with).
    let has_diamonds = tiles
        .iter()
        .any(|t| matches!(t, Tile::Diamond | Tile::FallingDiamond));
    let butterflies: Vec<usize> = if !exit_phase && !has_diamonds {
        world
            .enemies
            .iter()
            .filter(|e| e.kind == EnemyKind::Butterfly)
            .map(|e| usize::from(e.pos.y) * width + usize::from(e.pos.x))
            .collect()
    } else {
        Vec::new()
    };

    let mut dist = vec![u16::MAX; width * height];
    let mut queue: VecDeque<usize> = VecDeque::new();
    if !butterflies.is_empty() {
        for &index in &butterflies {
            if dist[index] == u16::MAX {
                dist[index] = 0;
                queue.push_back(index);
            }
        }
    } else {
        for (index, tile) in tiles.iter().enumerate() {
            let is_source = if exit_phase {
                *tile == Tile::Exit
            } else {
                matches!(tile, Tile::Diamond | Tile::FallingDiamond)
            };
            if is_source {
                dist[index] = 0;
                queue.push_back(index);
            }
        }
    }

    while let Some(index) = queue.pop_front() {
        let next = dist[index] + 1;
        let x = index % width;
        let y = index / width;
        // Four neighbours, in bound-checked i64 space.
        for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let nx = x as i64 + dx;
            let ny = y as i64 + dy;
            if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
                continue;
            }
            let ni = ny as usize * width + nx as usize;
            if dist[ni] != u16::MAX {
                continue;
            }
            if !passable(tiles[ni], exit_phase) {
                continue;
            }
            // Enemies stand on space cells and block the path (the miner
            // cannot step into an occupied cell).
            if world
                .enemies
                .iter()
                .any(|e| usize::from(e.pos.y) * width + usize::from(e.pos.x) == ni)
            {
                continue;
            }
            dist[ni] = next;
            queue.push_back(ni);
        }
    }

    let player = world.player.pos;
    let index = usize::from(player.y) * width + usize::from(player.x);
    f64::from(dist[index].min(60))
}

/// The heuristic ranking of one state: lower is better. The terms are ordered
/// so the beam can never settle into a dead pattern:
///
/// 1. **Gem progress** — every diamond collected up to the quota is worth 1000,
///    more than any safety or distance term can outweigh, so "collect and move
///    on" always outranks "hover near the gem you are on" — and entering a
///    firefly-guarded room for a gem always outranks staying in the corridor.
/// 2. **Safety** — an enemy within two cells is penalised, but the total is
///    capped at 900: safety is a tie-breaker between equal-gem states, never a
///    barrier that keeps the beam out of a gem room. (A state whose enemy is
///    truly adjacent is already dead and pruned by the engine.)
/// 3. **Boulder danger** — standing in a boulder's clear fall column is a
///    death sentence within two ticks, penalised above a single gem.
/// 4. **Goal distance** — the true digging/walking distance to the next goal
///    (a diamond, the open exit, or a butterfly), capped so one gem dominates.
/// 5. **Momentum** — a small no-progress penalty and a per-tick cost that
///    prefers short solutions.
///
/// `previous` is the miner's cell before the state's last tick.
fn heuristic(engine: &Engine, previous: hogwash_core::Point) -> f64 {
    let world = engine.world();
    let player = world.player.pos;

    // Gem progress dominates everything else.
    let mut score = -f64::from(world.gems_collected.min(world.quota)) * 1000.0;

    // Enemies wall-hug one cell per tick; proximity is risky but capped so it
    // can never outweigh a single gem.
    let mut safety = 0.0;
    for enemy in &world.enemies {
        let distance = (enemy.pos.x as i32 - player.x as i32).abs()
            + (enemy.pos.y as i32 - player.y as i32).abs();
        if distance <= 2 {
            safety += (3 - distance) as f64 * 300.0;
        }
    }
    score += safety.min(900.0);

    // Boulder awareness: a boulder in the miner's column with clear space all
    // the way down will fall and crush the miner — by far the top cause of beam
    // deaths. A boulder resting directly overhead is supported by the miner and
    // is safe; a clear column above it is a death sentence, so it is penalised
    // above a single gem (the beam would rather give up a gem than be crushed).
    let mut boulder_danger = 0.0;
    let mut scan = player.y as i32 - 1;
    let mut clear = 0u32;
    while scan >= 0 {
        match world
            .grid
            .get(hogwash_core::Point::new(player.x, scan as u16))
        {
            Some(Tile::Empty) => {
                clear += 1;
                scan -= 1;
            }
            Some(Tile::FallingBoulder) => {
                boulder_danger = 2000.0;
                break;
            }
            Some(Tile::Boulder) => {
                if clear > 0 {
                    boulder_danger = 2000.0;
                }
                break;
            }
            _ => break,
        }
    }
    score += boulder_danger;

    score += goal_distance(world) * 10.0;

    // A tick that went nowhere (bumped a wall, or waited) is a wasted slot.
    if player == previous {
        score += 4.0;
    }

    score + world.ticks_elapsed as f64 * 0.01
}

/// Beam-searches `cave` for a completing input run. Returns the winning run in
/// the compact encoding, or `None` when the whole beam died within the time
/// limit. The search is deterministic: fixed action order, stable sort, and
/// the first completion found wins.
fn solve(cave: &CaveDefinition, beam: usize) -> Option<String> {
    let debug = env::var("HOGWASH_SOLVE_DEBUG").is_ok();
    let start = Engine::new(cave);
    let mut states = vec![Node {
        engine: start,
        path: String::new(),
    }];
    let mut seen: HashSet<u64> = HashSet::new();
    seen.insert(state_hash(&states[0].engine));
    // Debug-only tally of why expanded states died, to expose the killer when
    // the whole beam is wiped on one tick.
    let mut deaths: std::collections::HashMap<hogwash_core::FailureCause, usize> =
        Default::default();

    for tick in 0..cave.time_limit_ticks {
        let mut next: Vec<(f64, Node)> = Vec::new();
        for state in &states {
            if !state.engine.is_running() {
                continue;
            }
            for &input in &ACTIONS {
                let mut engine = state.engine.clone();
                engine.step(input);
                if engine.world().status == RunStatus::Completed {
                    let mut path = state.path.clone();
                    path.push(encode(input));
                    if debug {
                        eprintln!("tick {tick}: completed");
                    }
                    return Some(path);
                }
                if !engine.is_running() {
                    if debug {
                        if let Some(cause) = engine.world().failure {
                            *deaths.entry(cause).or_default() += 1;
                        }
                    }
                    continue;
                }
                let hash = state_hash(&engine);
                if seen.contains(&hash) {
                    continue;
                }
                seen.insert(hash);
                let previous = state.engine.world().player.pos;
                let mut path = state.path.clone();
                path.push(encode(input));
                next.push((heuristic(&engine, previous), Node { engine, path }));
            }
        }
        if next.is_empty() {
            if debug {
                if let Some(cause) = deaths.iter().max_by_key(|(_, n)| *n) {
                    eprintln!(
                        "DIED at tick {tick}: {} expansions died, top cause {cause:?}",
                        deaths.values().sum::<usize>()
                    );
                }
                // The whole beam died this tick: dump the best state of the
                // beam that was about to be wiped so the killer is visible.
                if let Some(node) = states.first() {
                    let world = node.engine.world();
                    eprintln!(
                        "last beam gems={} open={} pos=({},{})",
                        world.gems_collected,
                        world.exit_open,
                        world.player.pos.x,
                        world.player.pos.y
                    );
                    dump_world(world);
                }
            }
            return None;
        }
        next.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        if debug && tick % 100 == 0 {
            let (best_score, best_node) = &next[0];
            let world = best_node.engine.world();
            eprintln!(
                "tick {tick}: {} live, best {best_score:.1} pos=({},{}) gems={} open={}",
                next.len(),
                world.player.pos.x,
                world.player.pos.y,
                world.gems_collected,
                world.exit_open
            );
        }
        states = next.into_iter().take(beam).map(|(_, node)| node).collect();
    }
    if debug {
        // The beam survived but never completed: dump its best state so the
        // stuck pattern (an unreachable last gem, a self-dug trap) is visible.
        if let Some(node) = states.first() {
            let world = node.engine.world();
            eprintln!(
                "TIMEOUT after {} ticks — best state gems={} open={} pos=({},{})",
                cave.time_limit_ticks,
                world.gems_collected,
                world.exit_open,
                world.player.pos.x,
                world.player.pos.y
            );
            dump_world(world);
        }
    }
    None
}

/// Prints a world — grid tiles with the live entities overlaid — for
/// eyeballing. `@` miner, `f` firefly, `b` butterfly, `a` amoeba.
fn dump_world(world: &hogwash_core::World) {
    use hogwash_core::{EnemyKind, Tile};

    let width = world.grid.width() as usize;
    let height = world.grid.height() as usize;

    let mut overlay = vec![' '; width * height];
    for (index, tile) in world.grid.tiles().iter().enumerate() {
        overlay[index] = match tile {
            Tile::Empty => '.',
            Tile::Dirt => ',',
            Tile::Diamond => '*',
            Tile::FallingDiamond => '%',
            Tile::Exit => 'E',
            Tile::Boulder => 'O',
            Tile::FallingBoulder => 'o',
            Tile::Brick => 'B',
            Tile::Steel => 'S',
            Tile::Magic => 'M',
        };
    }
    for cell in &world.amoeba {
        overlay[usize::from(cell.pos.y) * width + usize::from(cell.pos.x)] = 'a';
    }
    for enemy in &world.enemies {
        let ch = match enemy.kind {
            EnemyKind::Firefly => 'f',
            EnemyKind::Butterfly => 'b',
        };
        overlay[usize::from(enemy.pos.y) * width + usize::from(enemy.pos.x)] = ch;
    }
    overlay[usize::from(world.player.pos.y) * width + usize::from(world.player.pos.x)] = '@';

    println!("grid ({width}x{height}):");
    for y in 0..height {
        let row: String = overlay[y * width..(y + 1) * width].iter().collect();
        println!("  {row}");
    }
}

/// Prints the decoded cave — run parameters, grid and entity overlay — for
/// eyeballing.
fn dump(cave: &CaveDefinition, cave_id: &str) {
    let world = Engine::new(cave).world().clone();

    println!("cave:   {cave_id}");
    println!(
        "quota:  {}   time: {} ticks   push: {:?}",
        world.quota, cave.time_limit_ticks, world.config.push_success
    );
    println!(
        "enemies: {}   amoeba: {} cells",
        world.enemies.len(),
        world.amoeba.len()
    );
    for enemy in &world.enemies {
        println!(
            "  {:?} at ({}, {}) facing {:?}",
            enemy.kind, enemy.pos.x, enemy.pos.y, enemy.facing
        );
    }

    dump_world(&world);
}

/// The beam widths a bare invocation sweeps, in order. Search success is not
/// monotonic in beam width — a wider beam can rank the winning state out of the
/// beam — so no single width solves every cave. The sweep tries each width in
/// turn and returns the first completion, keeping a bare `solve_cave <cave-id>`
/// reproducible for every solvable cave.
///
/// 5000 is there because of the sound state hash: a boulder-heavy cave (B)
/// draws the push chance on nearly every tick, so its states differ by
/// generator phase alone and the seen-set can no longer collapse them — the
/// 2000 beam fills with near-duplicates of one future, and only the wider
/// beam still reaches the completion.
const SWEEP_BEAMS: [usize; 3] = [400, 2000, 5000];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let (dump_mode, cave_id, width): (bool, String, Option<String>) = match args.as_slice() {
        [flag, id] if flag == "--dump" => (true, id.clone(), None),
        [flag, id, w] if flag == "--dump" => (true, id.clone(), Some(w.clone())),
        [id] => (false, id.clone(), None),
        [id, w] => (false, id.clone(), Some(w.clone())),
        _ => {
            eprintln!("usage: solve_cave <cave-id> [beam-width] | --dump <cave-id>");
            std::process::exit(2);
        }
    };

    let caves_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../caves");
    let catalog = CaveCatalog::load(&caves_dir).expect("the shipped cave catalog must load");
    let Some(entry) = catalog.get(&cave_id) else {
        eprintln!("the catalog does not serve {cave_id}");
        std::process::exit(2);
    };
    let cave = &entry.definition;

    if dump_mode {
        dump(cave, &cave_id);
        return;
    }

    // A given width is used as-is; a bare invocation sweeps the proven widths.
    let beams: Vec<usize> = match &width {
        Some(w) => vec![w.parse().unwrap_or(400)],
        None => SWEEP_BEAMS.to_vec(),
    };

    for &beam in &beams {
        if let Some(path) = solve(cave, beam) {
            // Prove it before printing: re-run the emitted inputs through the
            // real replay runner.
            let replay = Replay::new(
                path.chars()
                    .enumerate()
                    .map(|(tick, ch)| ReplayInput::new(tick as u32, decode(ch)))
                    .collect(),
            );
            let outcome = run_replay(cave, &replay).expect("the emitted run must replay");
            assert!(outcome.completed, "the emitted run must complete");
            println!("cave:   {cave_id}");
            println!(
                "ticks:  {}   gems: {}   score: {}",
                outcome.ticks, outcome.gems_collected, outcome.score
            );
            println!("inputs: {path}");
            return;
        }
    }

    println!(
        "cave:   {cave_id}\nno completion found within {} ticks (beams {beams:?})",
        cave.time_limit_ticks
    );
    std::process::exit(1);
}
