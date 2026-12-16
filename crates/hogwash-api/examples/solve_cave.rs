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
//! gem-first — diamond progress dominates, then a capped safety penalty, then
//! the true digging distance to the next goal (a BFS that treats walls as
//! impassable and targets the open exit, the remaining diamonds, or — when no
//! diamond is left — the cave's indirect gem sources: butterflies, magic walls
//! and the amoeba colony) — with a no-progress penalty and a small per-tick
//! cost that prefers short solutions. Diversity-preserving selection (on by
//! default) keeps the beam spread across the map instead of collapsing onto a
//! single local optimum. States that collapse onto an already-kept state
//! (same miner, gems, enemies, amoeba, grid, generator phase and magic wall)
//! are dropped, so the beam spends its slots on genuinely different futures.
//!
//! Tuning knobs, all read from the environment: `HOGWASH_SOLVE_DEBUG=1` for
//! per-tick progress on stderr; `HOGWASH_DIVERSITY=0` to fall back to plain
//! top-K selection; `HOGWASH_ROLLOUT=<ticks>` and `HOGWASH_THREAT=<ticks>` to
//! add a planning rollout or enemy-path prediction (both off by default).
//!
//! The emitted string is one character per tick: `u d l r` moves, `U D L R`
//! are move+action snaps, `-` waits. Before printing, the run is re-verified
//! through the real replay runner ([`hogwash_core::run_replay`]), so anything
//! this tool prints is a proven completion.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    env,
    path::PathBuf,
};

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

/// The ranking penalty for a state whose rollout dies — set above a single
/// gem so a death sentence always outranks gem greed.
const ROLLOUT_DEATH_PENALTY: f64 = 2000.0;

/// The ranking bonus per gem the rollout banks — deliberately well under the
/// static heuristic's 1000-per-gem term, since a rollout's gems are a
/// projection, not a collection.
const ROLLOUT_GEM_BONUS: f64 = 100.0;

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

/// The breadth-first goal-distance field: for every cell, the true
/// walking/digging distance (in ticks) to the nearest goal, or `u16::MAX`
/// when the goal cannot be reached. The goal is the open exit once the quota
/// is met, a diamond while any remain, and — when no diamond is on the map —
/// the cave's *indirect* gem sources: butterflies (a falling object detonates
/// them into diamonds), magic walls (a falling object striking them spawns
/// the opposite kind two cells below) and the amoeba colony (enclosed, it
/// converts to diamonds). Walls are impassable and enemy and amoeba cells
/// block the walk.
///
/// The field is the shared substrate of the ranking: the heuristic reads the
/// miner's own cell out of it, and the rollout policy ([`base_policy`])
/// follows its gradient.
fn goal_field(world: &hogwash_core::World) -> Vec<u16> {
    use hogwash_core::EnemyKind;
    use std::collections::VecDeque;

    let width = world.grid.width() as usize;
    let height = world.grid.height() as usize;
    let tiles = world.grid.tiles();
    let exit_phase = world.exit_open;

    // The goal sources, in priority order: the open exit once the quota is
    // met; otherwise diamonds while any remain; otherwise the indirect gem
    // sources. The last case is what the timeout caves need: once their
    // initial diamonds are all collected, a field that only knows diamonds,
    // the exit and butterflies has no source left, saturates, and the beam
    // wanders until the clock runs out.
    let has_diamonds = tiles
        .iter()
        .any(|t| matches!(t, Tile::Diamond | Tile::FallingDiamond));
    let sources: Vec<usize> = if exit_phase {
        tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| **tile == Tile::Exit)
            .map(|(index, _)| index)
            .collect()
    } else if has_diamonds {
        tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| matches!(tile, Tile::Diamond | Tile::FallingDiamond))
            .map(|(index, _)| index)
            .collect()
    } else {
        let mut sources: Vec<usize> = world
            .enemies
            .iter()
            .filter(|e| e.kind == EnemyKind::Butterfly)
            .map(|e| usize::from(e.pos.y) * width + usize::from(e.pos.x))
            .collect();
        sources.extend(
            tiles
                .iter()
                .enumerate()
                .filter(|(_, tile)| **tile == Tile::Magic)
                .map(|(index, _)| index),
        );
        sources.extend(
            world
                .amoeba
                .iter()
                .map(|a| usize::from(a.pos.y) * width + usize::from(a.pos.x)),
        );
        sources
    };

    let mut dist = vec![u16::MAX; width * height];
    let mut queue: VecDeque<usize> = VecDeque::new();
    for &index in &sources {
        if dist[index] == u16::MAX {
            dist[index] = 0;
            queue.push_back(index);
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
            // Enemies and the amoeba stand on space cells and block the path
            // (the miner cannot step into an occupied cell).
            if world
                .enemies
                .iter()
                .any(|e| usize::from(e.pos.y) * width + usize::from(e.pos.x) == ni)
                || world
                    .amoeba
                    .iter()
                    .any(|a| usize::from(a.pos.y) * width + usize::from(a.pos.x) == ni)
            {
                continue;
            }
            dist[ni] = next;
            queue.push_back(ni);
        }
    }

    dist
}

/// The true walking/digging distance (in ticks) from the miner to the nearest
/// goal, capped at 60 so an unreachable goal reads as "very far" rather than
/// poisoning the ranking.
fn goal_distance(world: &hogwash_core::World) -> f64 {
    let field = goal_field(world);
    let width = world.grid.width() as usize;
    let player = world.player.pos;
    let index = usize::from(player.y) * width + usize::from(player.x);
    f64::from(field[index].min(60))
}

/// Whether a boulder will fall onto `p`: a falling boulder in `p`'s column,
/// a resting one with clear space all the way between it and `p`, or a
/// resting boulder in an adjacent column that can roll into `p`'s column —
/// the side cell and the cell below it are both free, exactly the engine's
/// [`try_roll`] precondition — and so drops into `p`'s column above the
/// miner. The same deaths the heuristic penalises for the miner's own cell,
/// lifted to an arbitrary cell so the rollout policy can steer clear of them.
fn boulder_will_fall_onto(world: &hogwash_core::World, p: hogwash_core::Point) -> bool {
    // Straight-down fall: a boulder in p's column with clear space between.
    let mut scan = p.y as i32 - 1;
    let mut clear = 0u32;
    while scan >= 0 {
        match world.grid.get(hogwash_core::Point::new(p.x, scan as u16)) {
            Some(Tile::Empty) => {
                clear += 1;
                scan -= 1;
            }
            Some(Tile::FallingBoulder) => return true,
            Some(Tile::Boulder) => return clear > 0,
            _ => return false,
        }
    }
    // Rolling fall: a resting boulder in an adjacent column that can roll
    // into p's column drops in above the miner and falls toward them.
    let width = i32::from(world.grid.width());
    let height = i32::from(world.grid.height());
    for dx in [-1i32, 1] {
        let col = i32::from(p.x) + dx;
        if col < 0 || col >= width {
            continue;
        }
        let mut rscan = i32::from(p.y) - 1;
        while rscan >= 0 {
            match world
                .grid
                .get(hogwash_core::Point::new(col as u16, rscan as u16))
            {
                Some(Tile::Empty) => rscan -= 1,
                Some(Tile::Boulder) => {
                    // The boulder rolls toward p's column if the cell in
                    // p's column at this row and the cell below it are both
                    // free space.
                    let into_free = world.grid.get(hogwash_core::Point::new(p.x, rscan as u16))
                        == Some(Tile::Empty);
                    let below_free = rscan + 1 < height
                        && world
                            .grid
                            .get(hogwash_core::Point::new(p.x, (rscan + 1) as u16))
                            == Some(Tile::Empty);
                    if into_free && below_free {
                        return true;
                    }
                    break;
                }
                _ => break,
            }
        }
    }
    false
}

/// Whether `p` is a cell the rollout policy must treat as lethal: an enemy
/// detonates on contact with it (a blast that always reaches the miner), or a
/// boulder will fall onto it.
fn cell_is_lethal(world: &hogwash_core::World, p: hogwash_core::Point) -> bool {
    if world.enemies.iter().any(|e| {
        (i32::from(e.pos.x) - i32::from(p.x)).abs() + (i32::from(e.pos.y) - i32::from(p.y)).abs()
            <= 1
    }) {
        return true;
    }
    boulder_will_fall_onto(world, p)
}

/// The base rollout policy's next action: the first step — in the engine's
/// held-direction priority (up, down, left, right) — that closes on the
/// nearest goal without stepping into a lethal cell, and a wait when every
/// improving step is lethal. It is deliberately cheap and fixed: the rollout
/// uses it only to estimate a state's future, never to play optimally.
fn base_policy(world: &hogwash_core::World, field: &[u16]) -> InputFlags {
    use hogwash_core::Direction;

    let width = world.grid.width() as usize;
    let player = world.player.pos;
    let here = field[usize::from(player.y) * width + usize::from(player.x)];
    for dir in Direction::ALL {
        let Some(target) = player.translate(dir.delta().0 as i16, dir.delta().1 as i16) else {
            continue;
        };
        let Some(&next) = field.get(usize::from(target.y) * width + usize::from(target.x)) else {
            continue;
        };
        if next >= here || cell_is_lethal(world, target) {
            continue;
        }
        return match dir {
            Direction::Up => InputFlags {
                up: true,
                ..InputFlags::NONE
            },
            Direction::Down => InputFlags {
                down: true,
                ..InputFlags::NONE
            },
            Direction::Left => InputFlags {
                left: true,
                ..InputFlags::NONE
            },
            Direction::Right => InputFlags {
                right: true,
                ..InputFlags::NONE
            },
        };
    }
    InputFlags::NONE
}

/// The outcome of a base-policy rollout from one state.
struct Rollout {
    /// Whether the miner was still alive when the horizon ran out.
    survived: bool,
    /// Diamonds the base policy banked during the rollout.
    gems_delta: u16,
}

/// Simulates `horizon` ticks from `engine` with [`base_policy`] and reports
/// the outcome. The rollout is the beam's planning horizon: a state whose
/// rollout dies carries a death sentence the static, one-tick heuristic
/// cannot see, and one whose rollout banks gems is on a productive line. The
/// search stays deterministic — the policy is a fixed function of the state.
fn rollout(engine: &Engine, horizon: usize) -> Rollout {
    let mut engine = engine.clone();
    let start_gems = engine.world().gems_collected;
    let field = goal_field(engine.world());
    for _ in 0..horizon {
        if !engine.is_running() {
            break;
        }
        let action = base_policy(engine.world(), &field);
        engine.step(action);
    }
    Rollout {
        survived: engine.is_running(),
        gems_delta: engine.world().gems_collected.saturating_sub(start_gems),
    }
}

/// The planning adjustment one state's [`Rollout`] contributes to its ranking:
/// a rollout that dies is penalised above a single gem (the state is a death
/// sentence the static heuristic ranks too highly), and gems the rollout
/// banks are a modest bonus. The static heuristic remains the primary signal;
/// the rollout only adds the multi-tick horizon it lacks.
fn rollout_adjustment(rollout: &Rollout) -> f64 {
    if !rollout.survived {
        ROLLOUT_DEATH_PENALTY
    } else {
        -f64::from(rollout.gems_delta) * ROLLOUT_GEM_BONUS
    }
}

/// The ranking weight of one urgency level of an enemy's predicted path: a
/// cell an enemy stands on (or beside) `s` ticks from now costs
/// `ENEMY_THREAT_WEIGHT * (horizon + 1 - s)`. The weight is tuned so the most
/// urgent level (step 0, urgency `horizon + 1`) stays just under a single
/// gem's 1000 — the same "tie-breaker, never a barrier" invariant the static
/// safety cap enforces — so the beam still walks into a firefly-guarded room
/// for its diamond, but always prefers the cell the enemy reaches last.
const ENEMY_THREAT_WEIGHT: f64 = 130.0;

/// One deterministic wall-hugging step of an enemy, mirroring the engine's
/// `move_enemy`: a firefly prefers its left turn, a butterfly its right;
/// straight ahead is the fallback, then away; only true space (an empty grid
/// cell that is not part of the amoeba colony) is walkable. When nowhere is
/// walkable the enemy turns away and stays put, exactly like the engine.
fn enemy_step(
    world: &hogwash_core::World,
    pos: hogwash_core::Point,
    facing: hogwash_core::Direction,
    left_hand: bool,
) -> (hogwash_core::Point, hogwash_core::Direction) {
    let prefer = if left_hand {
        facing.turn_left()
    } else {
        facing.turn_right()
    };
    let fallback = prefer.opposite();
    for candidate in [prefer, facing, fallback] {
        let Some(next) = pos.translate(candidate.delta().0 as i16, candidate.delta().1 as i16)
        else {
            continue;
        };
        if !world.grid.contains(next)
            || world.grid.get(next) != Some(Tile::Empty)
            || world.amoeba.iter().any(|a| a.pos == next)
        {
            continue;
        }
        return (next, candidate);
    }
    (pos, fallback)
}

/// The ranking penalty for a state standing in the path of a wall-hugging
/// enemy. The path is deterministic given the grid — an enemy wall-hugs one
/// cell per tick with no randomness — so it can be predicted forward exactly
/// (until a blast or a falling rock changes the grid). For each enemy, the
/// earliest step at which it stands on or beside the miner sets the urgency:
/// an arrival cell is a death sentence, a cell six ticks away is a caution.
fn enemy_threat_penalty(world: &hogwash_core::World, horizon: usize) -> f64 {
    let player = world.player.pos;
    let mut penalty = 0.0;
    for enemy in &world.enemies {
        let left_hand = enemy.kind.follows_left_hand();
        let mut pos = enemy.pos;
        let mut facing = enemy.facing;
        for step in 0..=horizon {
            // The enemy kills the miner standing on its cell or any neighbour.
            let threatens = pos == player
                || hogwash_core::Direction::ALL.iter().any(|dir| {
                    pos.translate(dir.delta().0 as i16, dir.delta().1 as i16) == Some(player)
                });
            if threatens {
                penalty += ENEMY_THREAT_WEIGHT * (horizon as f64 + 1.0 - step as f64);
                break;
            }
            if step == horizon {
                break;
            }
            (pos, facing) = enemy_step(world, pos, facing, left_hand);
        }
    }
    penalty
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
/// 3. **Enemy paths** — the dynamic half of safety: each enemy's
///    wall-hugging path is predicted forward and the miner's cell is
///    penalised by how soon an enemy will stand on or beside it
///    ([`enemy_threat_penalty`]). This is what breaks the beam's oscillation
///    in the firefly caves — the static term cannot see a firefly that is
///    two cells away but closing.
/// 4. **Boulder danger** — standing in a boulder's clear fall column is a
///    death sentence within two ticks, penalised above a single gem.
/// 5. **Goal distance** — the true digging/walking distance to the next goal
///    (a diamond, the open exit, or a butterfly), capped so one gem dominates.
/// 6. **Momentum** — a small no-progress penalty and a per-tick cost that
///    prefers short solutions.
///
/// `previous` is the miner's cell before the state's last tick;
/// `threat_horizon` is the number of ticks ahead enemy paths are predicted
/// (0 disables the prediction).
fn heuristic(engine: &Engine, previous: hogwash_core::Point, threat_horizon: usize) -> f64 {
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

    // The dynamic half of safety: a firefly two cells away but closing is
    // invisible to static proximity, so predict each enemy's deterministic
    // path forward and price the miner's cell by how soon it is in the way.
    if threat_horizon > 0 {
        score += enemy_threat_penalty(world, threat_horizon);
    }

    // Boulder awareness: a boulder that will fall onto the miner is by far
    // the top cause of beam deaths. A boulder resting directly overhead is
    // supported by the miner and is safe; a clear column above it — or a
    // neighbouring boulder that can roll into this column — is a death
    // sentence, so it is penalised above a single gem (the beam would rather
    // give up a gem than be crushed).
    let boulder_danger = if boulder_will_fall_onto(world, player) {
        2000.0
    } else {
        0.0
    };
    score += boulder_danger;

    score += goal_distance(world) * 10.0;

    // A tick that went nowhere (bumped a wall, or waited) is a wasted slot.
    if player == previous {
        score += 4.0;
    }

    score + world.ticks_elapsed as f64 * 0.01
}

/// The positional bucket size of a diversity niche: the map is divided into
/// `width/NICHE` × `height/NICHE` regions, so the beam is kept spread across
/// the cave instead of collapsing onto the best few cells.
const NICHE: u16 = 8;

/// The share of the beam any single diversity niche may claim. A niche holds
/// at most `beam / DIVERSITY_MAX_PER_NICHE` states, so no one region of the
/// map can monopolise the search and settle it into a dead pattern.
const DIVERSITY_MAX_PER_NICHE: usize = 8;

/// A state's diversity niche: the diamonds collected so far and a coarse cell
/// of the miner's position. States sharing a niche are "the same kind of
/// future"; the beam keeps only a few of each so it cannot collapse.
fn niche_of(engine: &Engine) -> (u16, u16, u16) {
    let world = engine.world();
    (
        world.gems_collected,
        world.player.pos.x / NICHE,
        world.player.pos.y / NICHE,
    )
}

/// Selects up to `beam` nodes from the tick's scored candidates while keeping
/// the search spread across the map — the structural fix for the beam
/// collapsing onto a single local optimum. Candidates are ordered by score,
/// each niche contributes at most `beam / DIVERSITY_MAX_PER_NICHE` of them,
/// and any slots the niche cap leaves unfilled go to the best remaining
/// candidates, so the beam is never smaller than the candidates allow. The
/// selection is deterministic (stable score order, fixed niche cap).
fn select_diverse(candidates: Vec<(f64, Node)>, beam: usize) -> Vec<Node> {
    if candidates.len() <= beam {
        return candidates.into_iter().map(|(_, node)| node).collect();
    }
    let mut candidates = candidates;
    candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    let cap = (beam / DIVERSITY_MAX_PER_NICHE).max(1);
    let mut per_niche: HashMap<(u16, u16, u16), usize> = HashMap::new();
    let mut selected: Vec<Node> = Vec::with_capacity(beam);
    let mut overflow: Vec<Node> = Vec::new();
    for (_, node) in candidates {
        if selected.len() < beam {
            let count = per_niche.entry(niche_of(&node.engine)).or_default();
            if *count < cap {
                *count += 1;
                selected.push(node);
                continue;
            }
        }
        overflow.push(node);
    }
    selected.extend(overflow.into_iter().take(beam - selected.len()));
    selected
}

/// Beam-searches `cave` for a completing input run. Returns the winning run in
/// the compact encoding, or `None` when the whole beam died within the time
/// limit. The search is deterministic: fixed action order, stable sort, and
/// the first completion found wins.
fn solve(cave: &CaveDefinition, beam: usize) -> Option<String> {
    let debug = env::var("HOGWASH_SOLVE_DEBUG").is_ok();
    // The rollout is an opt-in planning horizon: off by default, because its
    // greedy base policy can re-rank a winning path out of the beam on caves
    // the static heuristic already solves. `HOGWASH_ROLLOUT=<ticks>` enables
    // it (0 disables).
    let horizon = env::var("HOGWASH_ROLLOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    // Diversity-preserving selection is on by default; `HOGWASH_DIVERSITY=0`
    // falls back to the original take-the-top-K beam for A/B comparison.
    let diversity = env::var("HOGWASH_DIVERSITY")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v != 0)
        .unwrap_or(true);
    // Enemy path prediction is opt-in: off by default, because on the
    // firefly-alcove caves it re-ranks the diamond-guarding cell out of the
    // beam (the enemy is always "closing" on the gem) and reshapes the whole
    // trajectory for the worse. `HOGWASH_THREAT=<ticks>` enables it for A/B
    // comparison against the static-proximity safety term.
    let threat_horizon = env::var("HOGWASH_THREAT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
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
                let mut score = heuristic(&engine, previous, threat_horizon);
                if horizon > 0 {
                    score += rollout_adjustment(&rollout(&engine, horizon));
                }
                next.push((score, Node { engine, path }));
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
        states = if diversity {
            select_diverse(next, beam)
        } else {
            next.into_iter().take(beam).map(|(_, node)| node).collect()
        };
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
