//! Static triage of a catalog cave — a development tool, not part of the
//! shipped server.
//!
//! The beam solver (`solve_cave`) proves a cave is completable and emits the
//! winning run. This tool answers the question upstream of that: *can the cave
//! produce gems at all?* It inventories the engine's three gem sources — grid
//! diamonds, butterflies the amoeba can detonate, and magic walls a falling
//! boulder can strike — and runs a conservative static reachability check on
//! each, splitting the unproven caves into:
//!
//! - **impossible** — no gem source exists, or the only source is walled off,
//!   so the quota can never be met at any beam width (like cave N);
//! - **plausible** — a source exists that the beam has not yet learned to use.
//!
//! ```sh
//! cargo run --release -p hogwash-api --example triage_cave -- c64-cave-14-level-1
//! cargo run --release -p hogwash-api --example triage_cave -- --all
//! ```
//!
//! # Limits of the static check
//!
//! The reachability scan freezes the initial grid: it treats every boulder and
//! diamond as a fixed wall and never simulates the miner. An *unreachable*
//! verdict is therefore a strong signal, not a formal proof — a boulder the
//! miner pushes, or a butterfly a blast relocates, could open a path the scan
//! does not see. A *plausible* verdict only says the source is not walled off
//! at tick 0; exploiting it (steering the amoeba, dropping a boulder onto a
//! wall) is the solver's job. The one verdict that needs no reachability
//! reasoning — a cave with no gem source at all — is airtight.

use std::{collections::VecDeque, env, path::PathBuf};

use hogwash_api::catalog::CaveCatalog;
use hogwash_core::{CaveDefinition, EnemyKind, Point, Tile};

/// The four neighbour offsets the scan walks (up, left, right, down).
const NEIGHBOURS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];

/// Whether the amoeba colony can grow into `tile` — the tile half of the
/// engine's `cell_growable`. The entity half (the miner and enemies) only ever
/// blocks *more*, so the scan ignores it and stays conservative.
fn growable(tile: Tile) -> bool {
    matches!(tile, Tile::Empty | Tile::Dirt)
}

/// The gem sources a cave carries, counted from the decoded definition.
#[derive(Default)]
struct Sources {
    diamonds: usize,
    amoeba: usize,
    butterflies: usize,
    fireflies: usize,
    magic: usize,
    boulders: usize,
    magic_window: u32,
}

fn count_sources(cave: &CaveDefinition) -> Sources {
    let mut sources = Sources {
        magic_window: cave.physics.magic_wall_time_ticks,
        ..Sources::default()
    };
    for tile in cave.grid.tiles() {
        match tile {
            Tile::Diamond => sources.diamonds += 1,
            Tile::Boulder => sources.boulders += 1,
            Tile::Magic => sources.magic += 1,
            _ => {}
        }
    }
    for enemy in &cave.enemy_spawns {
        match enemy.kind {
            EnemyKind::Butterfly => sources.butterflies += 1,
            EnemyKind::Firefly => sources.fireflies += 1,
        }
    }
    sources.amoeba = cave.amoeba_spawns.len();
    sources
}

/// The cells the amoeba colony can grow into: a breadth-first walk over the
/// growable tiles connected to every spawn. Boulders, diamonds, walls and the
/// exit block the walk (they are not growable); the scan never moves them.
fn amoeba_component(cave: &CaveDefinition) -> Vec<Point> {
    let width = usize::from(cave.grid.width());
    let mut seen = vec![false; cave.grid.len()];
    let mut component = Vec::new();
    let mut queue = VecDeque::new();
    for spawn in &cave.amoeba_spawns {
        let index = usize::from(spawn.pos.y) * width + usize::from(spawn.pos.x);
        if !seen[index] {
            seen[index] = true;
            queue.push_back(spawn.pos);
        }
    }
    while let Some(pos) = queue.pop_front() {
        component.push(pos);
        for (dx, dy) in NEIGHBOURS {
            let Some(next) = pos.translate(dx, dy) else {
                continue;
            };
            let Some(tile) = cave.grid.get(next) else {
                continue;
            };
            if !growable(tile) {
                continue;
            }
            let index = usize::from(next.y) * width + usize::from(next.x);
            if !seen[index] {
                seen[index] = true;
                queue.push_back(next);
            }
        }
    }
    component
}

/// Whether any butterfly sits in one of the four neighbours of a cell the
/// colony can grow into — the amoeba contact that detonates it into diamonds.
fn amoeba_reaches_butterfly(cave: &CaveDefinition) -> bool {
    let component = amoeba_component(cave);
    for enemy in &cave.enemy_spawns {
        if enemy.kind != EnemyKind::Butterfly {
            continue;
        }
        for (dx, dy) in NEIGHBOURS {
            let Some(next) = enemy.pos.translate(dx, dy) else {
                continue;
            };
            if component.contains(&next) {
                return true;
            }
        }
    }
    false
}

/// One magic wall and whether a resting boulder sits somewhere in the column
/// above it — the fuel a transformation needs.
fn magic_wall_report(cave: &CaveDefinition) -> Vec<(Point, bool)> {
    let mut walls = Vec::new();
    for y in 0..cave.grid.height() {
        for x in 0..cave.grid.width() {
            let pos = Point::new(x, y);
            if cave.grid.get(pos) != Some(Tile::Magic) {
                continue;
            }
            let boulder_above =
                (0..y).any(|ky| cave.grid.get(Point::new(x, ky)) == Some(Tile::Boulder));
            walls.push((pos, boulder_above));
        }
    }
    walls
}

/// Prints the triage report for one cave and returns its verdict
/// (`"impossible"` / `"plausible"`).
fn analyze(cave: &CaveDefinition, cave_id: &str) -> &'static str {
    let sources = count_sources(cave);
    println!("cave:   {cave_id}");
    println!(
        "quota:  {}   time: {} ticks",
        cave.quota, cave.time_limit_ticks
    );
    println!("sources:");
    println!("  diamonds:     {:>3}", sources.diamonds);
    println!(
        "  amoeba:       {:>3} cell(s)   butterflies: {:>2}   fireflies: {:>2}",
        sources.amoeba, sources.butterflies, sources.fireflies
    );
    println!(
        "  magic walls:  {:>3}   window: {} ticks",
        sources.magic, sources.magic_window
    );
    println!("  boulders:     {:>3}", sources.boulders);

    // The gem sources. Diamonds are collected by the miner. Butterflies
    // detonate — by amoeba contact *or* by a falling object — into diamonds,
    // so they are a source whenever any are present. The amoeba also converts
    // to diamonds when enclosed. Magic walls transform a falling boulder into
    // a falling diamond, but only with a non-zero window. Whether the beam can
    // actually reach or detonate a source is a planning question; the static
    // scan checks only that a source exists and is not walled off.
    let has_diamonds = sources.diamonds > 0;
    let has_butterflies = sources.butterflies > 0;
    let has_amoeba = sources.amoeba > 0;
    let has_magic = sources.magic > 0 && sources.magic_window > 0;

    if !has_diamonds && !has_butterflies && !has_amoeba && !has_magic {
        println!("verdict: IMPOSSIBLE — the cave carries no gem source at all;");
        println!("         its quota can never be met, at any beam width.");
        return "impossible";
    }

    // Diamonds and butterflies are sources in their own right.
    let mut plausible = has_diamonds || has_butterflies;
    let mut blockers: Vec<&str> = Vec::new();

    if has_amoeba {
        if sources.butterflies > 0 {
            let reaches = amoeba_reaches_butterfly(cave);
            println!(
                "  amoeba -> butterfly: {}",
                if reaches {
                    "reachable"
                } else {
                    "NO STATIC PATH"
                }
            );
            // A butterfly the amoeba cannot reach can still fall onto a
            // boulder, so this signal never vetoes the butterfly source.
        } else {
            println!("  amoeba: no butterflies — only the enclosed-colony path remains");
            if !plausible {
                blockers.push("the amoeba has no butterfly to detonate");
            }
        }
    }

    if sources.magic > 0 {
        if sources.magic_window == 0 {
            println!("  magic walls: window is 0 — they can never transform");
            if !plausible {
                blockers.push("the magic walls have a zero window");
            }
        } else {
            let walls = magic_wall_report(cave);
            let fueled = walls.iter().filter(|(_, b)| *b).count();
            println!(
                "  magic walls: {} wall(s), {} with a boulder resting above",
                walls.len(),
                fueled
            );
            if fueled > 0 {
                plausible = true;
            } else if !plausible {
                blockers.push(if sources.boulders == 0 {
                    "no boulder exists to fuel the magic walls"
                } else {
                    "no boulder rests above any magic wall"
                });
            }
        }
    }

    if plausible {
        println!("verdict: PLAUSIBLE — a gem source exists the beam has not yet used.");
        "plausible"
    } else {
        println!("verdict: IMPOSSIBLE (static) — {}.", blockers.join("; "));
        println!("         (boulders are frozen; a pushed rock could reopen the path)");
        "impossible"
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let caves_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../caves");
    let catalog = CaveCatalog::load(&caves_dir).expect("the shipped cave catalog must load");

    if args.len() == 1 && args[0] == "--all" {
        let mut plausible = 0;
        for entry in catalog.entries(None) {
            let cave_id = &entry.definition.meta.id;
            // The classic set at the difficulty the solver proves and the
            // test suite pins: the sixteen A–P caves at level 1.
            if !(cave_id.starts_with("c64-cave-") && cave_id.ends_with("-level-1")) {
                continue;
            }
            if analyze(&entry.definition, cave_id) == "plausible" {
                plausible += 1;
            }
            println!();
        }
        println!("--- {plausible} plausible cave(s) among the classic level-1 set");
    } else if args.len() == 1 {
        let cave_id = &args[0];
        let Some(entry) = catalog.get(cave_id) else {
            eprintln!("the catalog does not serve {cave_id}");
            std::process::exit(2);
        };
        analyze(&entry.definition, cave_id);
    } else {
        eprintln!("usage: triage_cave <cave-id> | --all");
        std::process::exit(2);
    }
}
