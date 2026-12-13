//! The deterministic tick engine.
//!
//! # What this is
//!
//! [`Engine`] owns a [`World`] plus the two pieces of run state the plain-data
//! `World` deliberately does not carry: the in-run [`RunRandom`] generator and
//! the magic-wall activation state. [`Engine::step`] advances the simulation by
//! exactly one logic tick and returns the ordered [`DeltaEvent`] stream the
//! renderer consumes.
//!
//! It layers onto the Phase 1 domain types without changing them: the `World`
//! stays pure, serialisable data, and every rule below is expressed as plain
//! integer arithmetic so two runs of the same cave with the same inputs evolve
//! identically (the replay-verification contract).
//!
//! # The tick, phase by phase
//!
//! The original C64 ran a single scan over the map, dispatching on each cell's
//! code. This re-creation keeps the observable mechanics but processes a tick
//! in a fixed, documented phase order instead of one interleaved scan, because
//! the miner, enemies and amoeba are entities here rather than map codes:
//!
//! 1. **player** — apply this tick's [`InputFlags`]: move, dig, collect, push,
//!    or snap; entering the open exit completes the run.
//! 2. **enemies** — each firefly/butterfly detonates when the miner or amoeba
//!    touches it, else wall-hugs one cell.
//! 3. **physics** — a top-to-bottom, left-to-right grid scan moves falling and
//!    rolling boulders/diamonds, each at most once per tick (the `has_moved`
//!    guard reproduces the C64's "scanned code" rule), and applies magic walls
//!    and crushing.
//! 4. **amoeba** — the colony grows, or converts to diamonds (enclosed) or
//!    boulders (over threshold).
//! 5. **quota/exit/time** — open the exit when the quota is met; expire the run
//!    on timeout; emit [`DeltaEvent::RunFinished`] when the run ends.
//!
//! # Documented simplifications vs. the 1984 original
//!
//! - **Phase order vs. one scan.** The C64 interleaves everything by cell
//!   position; this engine uses the fixed phase order above. Macro mechanics
//!   (gravity, rolling, crushing, wall-hugging, explosions, growth) are
//!   faithful; tick-level interleaving can differ.
//! - **Push chance.** The config's `push_success` (classic `7/8`) is honoured
//!   exactly as configured; the disassembly notes the original drew the push
//!   from the CIA timer at roughly 1-in-4. The value is a config knob, not a
//!   constant, so either is reachable.
//! - **Magic wall.** Modelled as dormant → active (first falling object lands)
//!   → expired after `magic_wall_time_ticks`, collapsing the C64's four-state
//!   machine (dropping the transient "expiring" state) to two.
//! - **Amoeba.** Growth is colony-level (one draw per tick) rather than
//!   per-cell; "enclosed → diamonds" is level-triggered rather than the C64's
//!   edge-triggered rule.
//! - **Explosions.** The C64 animates a 3x3 blast over ~4 ticks via stage
//!   codes; here the 3x3 converts immediately and the renderer animates the
//!   [`DeltaEvent::Explosion`].

use serde::{Deserialize, Serialize};

use crate::{
    AmoebaCell, CaveDefinition, DeltaEvent, Direction, Enemy, ExplosionKind, FailureCause,
    InputFlags, Point, RunRandom, RunStatus, Snapshot, Tile, World,
};

/// What an enemy's pre-move contact scan found next to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EnemyContact {
    /// The miner is adjacent: the blast is fatal.
    Miner,
    /// Only the amoeba is adjacent: the blast is harmless to the run.
    Amoeba,
}

/// The state of the cave's magic wall.
///
/// The C64 tracked one `magic_wall_state` for the whole cave; so does this
/// engine (on [`Engine`], not the plain-data `World`). `None` is *dormant*;
/// `Some(tick)` is *active* until `magic_wall_time_ticks` elapse, then
/// *expired*.
type MagicWallState = Option<u32>;

/// The deterministic simulation driver: a [`World`] plus its in-run random
/// generator and magic-wall state.
///
/// Construct one with [`Engine::new`] from a decoded [`CaveDefinition`], then
/// call [`Engine::step`] once per logic tick. The same cave plus the same
/// ordered inputs always produce the same run.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Engine {
    world: World,
    rng: RunRandom,
    magic_wall: MagicWallState,
}

impl Engine {
    /// Builds the engine for `cave`: the initial [`World`] plus an in-run
    /// generator seeded deterministically from the cave's seed. Pure — no
    /// draws, no side effects.
    pub fn new(cave: &CaveDefinition) -> Self {
        Self {
            world: World::new(cave),
            rng: RunRandom::new(cave.seed),
            magic_wall: None,
        }
    }

    /// The underlying world state.
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// Whether the run is still in progress.
    pub fn is_running(&self) -> bool {
        self.world.is_running()
    }

    /// A full renderable snapshot of the current state.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            tick: self.world.ticks_elapsed,
            grid: self.world.grid.tiles().to_vec(),
            player: self.world.player,
            enemies: self.world.enemies.clone(),
            amoeba: self.world.amoeba.clone(),
            gems_collected: self.world.gems_collected,
            quota: self.world.quota,
            exit_open: self.world.exit_open,
            time_remaining_ticks: self.world.time_remaining_ticks(),
            score: self.world.score,
            status: self.world.status,
        }
    }

    /// Advances the simulation by one logic tick with `input` and returns the
    /// ordered events the tick produced. A no-op (empty event list) once the
    /// run has ended.
    pub fn step(&mut self, input: InputFlags) -> Vec<DeltaEvent> {
        if !self.world.is_running() {
            return Vec::new();
        }

        let mut events = Vec::new();
        self.world.ticks_elapsed = self.world.ticks_elapsed.saturating_add(1);

        self.step_player(input, &mut events);
        self.step_enemies(&mut events);
        self.step_physics(&mut events);
        self.step_amoeba(&mut events);
        self.step_quota_and_time(&mut events);

        if !self.world.is_running() {
            events.push(DeltaEvent::RunFinished {
                completed: self.world.status == RunStatus::Completed,
            });
        }

        events
    }

    // ------------------------------------------------------------- player --

    fn step_player(&mut self, input: InputFlags, events: &mut Vec<DeltaEvent>) {
        // Held direction priority: up, down, left, right (first held wins).
        let mut dir = None;
        if input.up {
            dir = Some(Direction::Up);
        } else if input.down {
            dir = Some(Direction::Down);
        } else if input.left {
            dir = Some(Direction::Left);
        } else if input.right {
            dir = Some(Direction::Right);
        }

        // Holding action snaps: clear the adjacent cell without moving. The
        // snap direction is the held direction, else the way the miner faces.
        if input.action {
            let snap = dir.unwrap_or(self.world.player.facing);
            self.world.player.facing = snap;
            if let Some(target) = self.adjacent(snap) {
                self.snap_at(target, events);
            }
            return;
        }

        let Some(dir) = dir else { return };
        self.world.player.facing = dir;

        let Some(target) = self.adjacent(dir) else {
            return;
        };
        if !self.world.grid.contains(target) {
            return;
        }
        // The miner cannot step onto a cell a living enemy occupies (the
        // original's enemy cell codes are solid to the miner; contact instead
        // detonates the enemy on its own scan, next phase).
        if self.world.enemies.iter().any(|e| e.pos == target) {
            return;
        }

        match self.world.grid.get(target) {
            Some(Tile::Empty) => {
                let from = self.world.player.pos;
                self.world.player.pos = target;
                events.push(DeltaEvent::PlayerMoved { from, to: target });
            }
            Some(Tile::Dirt) => {
                self.dig_at(target, events);
                let from = self.world.player.pos;
                self.world.player.pos = target;
                events.push(DeltaEvent::PlayerMoved { from, to: target });
            }
            Some(Tile::Diamond) => {
                self.collect_at(target, events);
                let from = self.world.player.pos;
                self.world.player.pos = target;
                events.push(DeltaEvent::PlayerMoved { from, to: target });
            }
            Some(Tile::Boulder) => {
                // Pushing is horizontal only (the classic constraint), and only
                // when the cell beyond the boulder is empty and the push
                // connects.
                if matches!(dir, Direction::Left | Direction::Right) {
                    self.try_push_boulder(target, dir, events);
                }
            }
            // An open exit completes the run; a sealed one is solid.
            Some(Tile::Exit) if self.world.exit_open => {
                let from = self.world.player.pos;
                self.world.player.pos = target;
                events.push(DeltaEvent::PlayerMoved { from, to: target });
                self.complete_run();
            }
            // Walls, steel, magic (and a sealed exit): solid, no move.
            _ => {}
        }
    }

    /// The cell one step from the miner in `dir`, if it stays in the `u16`
    /// coordinate space.
    fn adjacent(&self, dir: Direction) -> Option<Point> {
        self.world
            .player
            .pos
            .translate(dir.delta().0 as i16, dir.delta().1 as i16)
    }

    /// Snap: clear the dirt or collect the diamond at `at`, without moving.
    fn snap_at(&mut self, at: Point, events: &mut Vec<DeltaEvent>) {
        match self.world.grid.get(at) {
            Some(Tile::Dirt) => self.dig_at(at, events),
            Some(Tile::Diamond) => self.collect_at(at, events),
            _ => {}
        }
    }

    /// Dig the dirt at `at` into empty space.
    fn dig_at(&mut self, at: Point, events: &mut Vec<DeltaEvent>) {
        if self.world.grid.get(at) == Some(Tile::Dirt) {
            let _ = self.world.grid.set(at, Tile::Empty);
            events.push(DeltaEvent::DirtDug { at });
        }
    }

    /// Collect the diamond at `at`, scoring it and bumping the gem count.
    fn collect_at(&mut self, at: Point, events: &mut Vec<DeltaEvent>) {
        if self.world.grid.get(at) == Some(Tile::Diamond) {
            let _ = self.world.grid.set(at, Tile::Empty);
            let scoring = self.world.config.scoring;
            let value = if self.world.quota_met() {
                scoring.extra_diamond_value
            } else {
                scoring.diamond_value
            };
            self.world.score = self.world.score.saturating_add(value);
            self.world.gems_collected = self.world.gems_collected.saturating_add(1);
            events.push(DeltaEvent::GemCollected { at });
        }
    }

    /// Try to push the boulder at `from` horizontally in `dir`.
    fn try_push_boulder(&mut self, from: Point, dir: Direction, events: &mut Vec<DeltaEvent>) {
        let Some(beyond) = from.translate(dir.delta().0 as i16, dir.delta().1 as i16) else {
            return;
        };
        if !self.world.grid.contains(beyond) || self.world.grid.get(beyond) != Some(Tile::Empty) {
            return;
        }
        if !self.rng.chance(self.world.config.push_success) {
            return;
        }
        let _ = self.world.grid.set(beyond, Tile::Boulder);
        let _ = self.world.grid.set(from, Tile::Empty);
        events.push(DeltaEvent::TileMoved {
            from,
            to: beyond,
            tile: Tile::Boulder,
        });
        let player_from = self.world.player.pos;
        self.world.player.pos = from;
        events.push(DeltaEvent::PlayerMoved {
            from: player_from,
            to: from,
        });
    }

    /// The miner reached the open exit: the run completes and remaining time
    /// becomes bonus score.
    fn complete_run(&mut self) {
        let remaining = self.world.time_remaining_ticks();
        let bonus = self
            .world
            .config
            .scoring
            .time_bonus_per_tick
            .saturating_mul(remaining);
        self.world.score = self.world.score.saturating_add(bonus);
        self.world.status = RunStatus::Completed;
    }

    // ------------------------------------------------------------ enemies --

    fn step_enemies(&mut self, events: &mut Vec<DeltaEvent>) {
        // Detonate enemies touching the miner or amoeba, in index order so the
        // event stream stays deterministic.
        let mut detonated: Vec<(usize, EnemyContact)> = Vec::new();
        for (i, enemy) in self.world.enemies.iter().enumerate() {
            if let Some(contact) = self.enemy_contact(enemy.pos) {
                detonated.push((i, contact));
            }
        }
        for &(i, contact) in &detonated {
            let enemy = self.world.enemies[i];
            let fatal = contact == EnemyContact::Miner;
            self.detonate_enemy(enemy, fatal, events);
        }
        // Remove detonated enemies (highest index first to keep indices valid).
        for &(i, _) in detonated.iter().rev() {
            self.world.enemies.remove(i);
        }

        // Survivors wall-hug one cell.
        for i in 0..self.world.enemies.len() {
            self.move_enemy(i, events);
        }
    }

    /// What the classic contact scan found next to `pos`: the miner (fatal) or
    /// the amoeba (harmless), in one of the four neighbours.
    fn enemy_contact(&self, pos: Point) -> Option<EnemyContact> {
        for dir in Direction::ALL {
            if let Some(n) = pos.translate(dir.delta().0 as i16, dir.delta().1 as i16) {
                if n == self.world.player.pos {
                    return Some(EnemyContact::Miner);
                }
            }
        }
        for dir in Direction::ALL {
            if let Some(n) = pos.translate(dir.delta().0 as i16, dir.delta().1 as i16) {
                if self.world.amoeba.iter().any(|a| a.pos == n) {
                    return Some(EnemyContact::Amoeba);
                }
            }
        }
        None
    }

    /// Detonate an enemy: a 3x3 blast to empty (firefly) or diamonds
    /// (butterfly), skipping steel. A blast caused by miner contact fails the
    /// run.
    fn detonate_enemy(&mut self, enemy: Enemy, fatal: bool, events: &mut Vec<DeltaEvent>) {
        let (kind, result) = if enemy.kind.follows_left_hand() {
            (ExplosionKind::ToEmpty, Tile::Empty)
        } else {
            (ExplosionKind::ToDiamonds, Tile::Diamond)
        };
        for dy in -1i16..=1 {
            for dx in -1i16..=1 {
                if let Some(cell) = enemy.pos.translate(dx, dy) {
                    if self.world.grid.contains(cell)
                        && self.world.grid.get(cell) != Some(Tile::Steel)
                    {
                        let _ = self.world.grid.set(cell, result);
                    }
                }
            }
        }
        if fatal {
            self.world.status = RunStatus::Failed;
            self.world.failure = Some(FailureCause::Enemy(enemy.kind));
        }
        events.push(DeltaEvent::Explosion {
            at: enemy.pos,
            kind,
        });
    }

    /// Move enemy `i` one cell, wall-hugging. Fireflies keep their left hand on
    /// the wall; butterflies mirror it with their right.
    fn move_enemy(&mut self, i: usize, events: &mut Vec<DeltaEvent>) {
        let enemy = self.world.enemies[i];
        let left_hand = enemy.kind.follows_left_hand();

        // Preferred turn: left for a firefly, right for a butterfly. If that is
        // blocked, go straight; if that is blocked too, turn away and stay.
        let prefer = if left_hand {
            enemy.facing.turn_left()
        } else {
            enemy.facing.turn_right()
        };
        let fallback = prefer.opposite();

        for candidate in [prefer, enemy.facing, fallback] {
            let Some(next) = enemy
                .pos
                .translate(candidate.delta().0 as i16, candidate.delta().1 as i16)
            else {
                continue;
            };
            // Only true space is walkable: not a solid tile, not the amoeba
            // colony (whose cells are not space in the original), not the exit.
            if !self.world.grid.contains(next)
                || self.world.grid.get(next) != Some(Tile::Empty)
                || self.world.amoeba.iter().any(|a| a.pos == next)
            {
                continue;
            }
            self.world.enemies[i].facing = candidate;
            let from = self.world.enemies[i].pos;
            self.world.enemies[i].pos = next;
            events.push(DeltaEvent::EnemyMoved {
                kind: enemy.kind,
                from,
                to: next,
            });
            return;
        }
        // Nowhere to go: turn away from the wall and stay put.
        self.world.enemies[i].facing = fallback;
    }

    // ------------------------------------------------------------ physics --

    fn step_physics(&mut self, events: &mut Vec<DeltaEvent>) {
        let width = self.world.grid.width();
        let height = self.world.grid.height();
        let mut has_moved = vec![false; (width * height) as usize];

        for y in 0..height {
            for x in 0..width {
                let cell = Point::new(x, y);
                let idx = usize::from(y) * usize::from(width) + usize::from(x);
                if has_moved[idx] {
                    continue;
                }
                if let Some(tile) = self.world.grid.get(cell) {
                    if tile.is_falling() {
                        self.process_falling(cell, tile, events, &mut has_moved);
                    }
                }
            }
        }
    }

    /// Resolve one falling boulder/diamond at `cell`.
    fn process_falling(
        &mut self,
        cell: Point,
        tile: Tile,
        events: &mut Vec<DeltaEvent>,
        has_moved: &mut [bool],
    ) {
        let Some(below) = cell.translate(0, 1) else {
            return;
        };
        if !self.world.grid.contains(below) {
            return;
        }

        // A falling object landing on the miner crushes them.
        if below == self.world.player.pos {
            self.world.status = RunStatus::Failed;
            self.world.failure = Some(FailureCause::Crushed);
            return;
        }

        // A falling object landing on an enemy detonates it (harmlessly: the
        // miner is not involved).
        if let Some(ei) = self.world.enemies.iter().position(|e| e.pos == below) {
            let enemy = self.world.enemies[ei];
            self.detonate_enemy(enemy, false, events);
            self.world.enemies.remove(ei);
            return;
        }

        match self.world.grid.get(below) {
            Some(Tile::Empty) => {
                let _ = self.world.grid.set(below, tile);
                let _ = self.world.grid.set(cell, Tile::Empty);
                if let Some(bi) = self.world.grid.index(below) {
                    has_moved[bi] = true;
                }
                events.push(DeltaEvent::TileMoved {
                    from: cell,
                    to: below,
                    tile,
                });
            }
            Some(Tile::Magic) => self.try_magic_wall(cell, below, tile, events, has_moved),
            below_tile if below_tile.map(Tile::is_rounded).unwrap_or(false) => {
                self.try_roll(cell, tile, events, has_moved);
            }
            _ => {}
        }
    }

    /// Try to roll a resting object on a rounded surface: left first, then
    /// right, each requiring the side cell and the cell below it to be empty.
    fn try_roll(
        &mut self,
        cell: Point,
        tile: Tile,
        events: &mut Vec<DeltaEvent>,
        has_moved: &mut [bool],
    ) {
        for dir in [Direction::Left, Direction::Right] {
            let Some(side) = cell.translate(dir.delta().0 as i16, dir.delta().1 as i16) else {
                continue;
            };
            let Some(diagonal) = side.translate(0, 1) else {
                continue;
            };
            if !self.world.grid.contains(side) || !self.world.grid.contains(diagonal) {
                continue;
            }
            if self.world.grid.get(side) == Some(Tile::Empty)
                && self.world.grid.get(diagonal) == Some(Tile::Empty)
            {
                let _ = self.world.grid.set(side, tile);
                let _ = self.world.grid.set(cell, Tile::Empty);
                if let Some(si) = self.world.grid.index(side) {
                    has_moved[si] = true;
                }
                events.push(DeltaEvent::TileMoved {
                    from: cell,
                    to: side,
                    tile,
                });
                return;
            }
        }
    }

    /// The magic-wall transformation: a falling object striking an *active*
    /// magic wall with empty space below it swaps its kind and reappears below
    /// the wall; otherwise the object is lost. Either way it leaves its cell.
    fn try_magic_wall(
        &mut self,
        cell: Point,
        wall: Point,
        tile: Tile,
        events: &mut Vec<DeltaEvent>,
        has_moved: &mut [bool],
    ) {
        let time = self.world.config.magic_wall_time_ticks;
        // The falling object always leaves its cell.
        let _ = self.world.grid.set(cell, Tile::Empty);

        if time == 0 {
            return;
        }
        // Dormant wall: the first falling object activates it.
        if self.magic_wall.is_none() {
            self.magic_wall = Some(self.world.ticks_elapsed);
        }
        let active = self
            .magic_wall
            .is_some_and(|started| self.world.ticks_elapsed < started.saturating_add(time));
        if !active {
            return;
        }

        let Some(below_wall) = wall.translate(0, 1) else {
            return;
        };
        if !self.world.grid.contains(below_wall)
            || self.world.grid.get(below_wall) != Some(Tile::Empty)
        {
            return;
        }
        let transformed = if matches!(tile, Tile::Boulder) {
            Tile::Diamond
        } else {
            Tile::Boulder
        };
        let _ = self.world.grid.set(below_wall, transformed);
        // The transformed object appeared this tick; do not re-process it.
        if let Some(bi) = self.world.grid.index(below_wall) {
            has_moved[bi] = true;
        }
        events.push(DeltaEvent::MagicWallTransformed {
            at: wall,
            from: tile,
            to: transformed,
        });
    }

    // ------------------------------------------------------------- amoeba --

    fn step_amoeba(&mut self, events: &mut Vec<DeltaEvent>) {
        if self.world.amoeba.is_empty() {
            return;
        }

        // Grow: one colony-level draw per tick, slow then fast.
        let cfg = self.world.config.amoeba;
        let prob = if self.world.ticks_elapsed < cfg.fast_growth_after_ticks {
            cfg.slow_growth_prob
        } else {
            cfg.fast_growth_prob
        };
        if self.rng.chance(prob) {
            self.grow_amoeba(events);
        }
        if self.world.amoeba.is_empty() {
            return;
        }

        // Convert: over threshold → boulders; else enclosed → diamonds.
        let area = u32::from(self.world.grid.width()) * u32::from(self.world.grid.height());
        let colony = self.world.amoeba.len() as u32;
        let over_threshold = colony.saturating_mul(u32::from(cfg.threshold.denominator))
            > u32::from(cfg.threshold.numerator).saturating_mul(area);
        if over_threshold {
            self.convert_amoeba(Tile::Boulder, events);
        } else if self.amoeba_enclosed() {
            self.convert_amoeba(Tile::Diamond, events);
        }
    }

    /// Grow the colony into one random adjacent empty/dirt cell.
    fn grow_amoeba(&mut self, events: &mut Vec<DeltaEvent>) {
        // C64 neighbour order for the 0-3 pick: up, left, right, down.
        const ORDER: [Direction; 4] = [
            Direction::Up,
            Direction::Left,
            Direction::Right,
            Direction::Down,
        ];
        let seed_idx = self.rng.below(self.world.amoeba.len() as u32) as usize;
        let dir = ORDER[self.rng.below(4) as usize];
        let origin = self.world.amoeba[seed_idx].pos;
        let Some(target) = origin.translate(dir.delta().0 as i16, dir.delta().1 as i16) else {
            return;
        };
        if !self.world.grid.contains(target) || !self.cell_growable(target) {
            return;
        }
        // Grow into the cell: the tile becomes empty and the colony gains it.
        let _ = self.world.grid.set(target, Tile::Empty);
        // A freshly grown cell carries a zero per-cell timer; growth itself is
        // colony-level in this re-creation (see the module docs).
        self.world.amoeba.push(AmoebaCell::new(target, 0));
        events.push(DeltaEvent::AmoebaGrew { at: target });
    }

    /// Whether the amoeba can grow into `p`: an empty or dirt cell that nothing
    /// occupies. The miner and enemies sit on cells the original would not treat
    /// as space, so the colony never grows over them.
    fn cell_growable(&self, p: Point) -> bool {
        if p == self.world.player.pos {
            return false;
        }
        if self.world.enemies.iter().any(|e| e.pos == p) {
            return false;
        }
        matches!(self.world.grid.get(p), Some(Tile::Empty) | Some(Tile::Dirt))
    }

    /// Whether no amoeba cell has an adjacent cell the colony could grow into.
    fn amoeba_enclosed(&self) -> bool {
        for cell in &self.world.amoeba {
            for dir in Direction::ALL {
                if let Some(n) = cell
                    .pos
                    .translate(dir.delta().0 as i16, dir.delta().1 as i16)
                {
                    if !self.world.amoeba.iter().any(|a| a.pos == n) && self.cell_growable(n) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Convert the whole colony into `into` (diamonds or boulders).
    fn convert_amoeba(&mut self, into: Tile, events: &mut Vec<DeltaEvent>) {
        let cells: Vec<Point> = self.world.amoeba.iter().map(|a| a.pos).collect();
        for cell in &cells {
            if self.world.grid.get(*cell) != Some(Tile::Steel) {
                let _ = self.world.grid.set(*cell, into);
            }
        }
        self.world.amoeba.clear();
        events.push(DeltaEvent::AmoebaConverted { cells, into });
    }

    // ------------------------------------------------- quota / exit / time --

    fn step_quota_and_time(&mut self, events: &mut Vec<DeltaEvent>) {
        if self.world.quota_met() && !self.world.exit_open {
            self.world.exit_open = true;
            events.push(DeltaEvent::ExitOpened);
        }
        if self.world.is_running() && self.world.time_remaining_ticks() == 0 {
            self.world.status = RunStatus::Failed;
            self.world.failure = Some(FailureCause::Timeout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AmoebaConfig, CaveMeta, CaveSource, Chance, Difficulty, EnemyKind, Grid, Palette,
        PhysicsConfig, ScoringConfig,
    };

    /// A cave of `width x height` with a steel border, mostly empty, for
    /// focused tests. The miner spawns at (1, 1).
    fn base_cave(width: u16, height: u16, build: impl FnOnce(&mut Grid)) -> CaveDefinition {
        let mut grid = Grid::new(width, height, Tile::Empty).unwrap();
        for x in 0..width {
            grid.set(Point::new(x, 0), Tile::Steel).unwrap();
            grid.set(Point::new(x, height - 1), Tile::Steel).unwrap();
        }
        for y in 0..height {
            grid.set(Point::new(0, y), Tile::Steel).unwrap();
            grid.set(Point::new(width - 1, y), Tile::Steel).unwrap();
        }
        build(&mut grid);
        CaveDefinition {
            meta: CaveMeta {
                id: "test".into(),
                name: "Test".into(),
                pack_id: "test".into(),
                pack_name: "Test".into(),
                difficulty: Difficulty::Normal,
                source: CaveSource::Bdcff,
                width,
                height,
            },
            grid,
            player_start: Point::new(1, 1),
            enemy_spawns: vec![],
            amoeba_spawns: vec![],
            quota: 1,
            time_limit_ticks: 100,
            physics: PhysicsConfig {
                tick_ms: 150,
                push_success: Chance::CERTAIN,
                magic_wall_time_ticks: 0,
                amoeba: AmoebaConfig::classic(),
                scoring: ScoringConfig {
                    diamond_value: 10,
                    extra_diamond_value: 15,
                    time_bonus_per_tick: 1,
                },
            },
            palette: Palette::classic(),
            seed: 7,
        }
    }

    /// The standard 6x4 test cave.
    fn test_cave(build: impl FnOnce(&mut Grid)) -> CaveDefinition {
        base_cave(6, 4, build)
    }

    fn tile_at(grid: &Grid, x: u16, y: u16) -> Tile {
        grid.get(Point::new(x, y)).unwrap()
    }

    fn right() -> InputFlags {
        InputFlags {
            right: true,
            ..InputFlags::NONE
        }
    }

    // ------------------------------------------------------------- player --

    #[test]
    fn player_moves_into_empty() {
        let cave = test_cave(|_| {});
        let mut engine = Engine::new(&cave);
        let events = engine.step(right());
        assert_eq!(engine.world().player.pos, Point::new(2, 1));
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::PlayerMoved { .. })));
    }

    #[test]
    fn player_moved_event_reports_the_old_cell_as_origin() {
        let cave = test_cave(|_| {});
        let mut engine = Engine::new(&cave);
        let events = engine.step(right());
        assert!(events.iter().any(
            |e| matches!(e, DeltaEvent::PlayerMoved { from, to } if *from == Point::new(1, 1) && *to == Point::new(2, 1))
        ));
    }

    #[test]
    fn player_digs_dirt_by_moving_into_it() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Dirt).unwrap();
        });
        let mut engine = Engine::new(&cave);
        let events = engine.step(right());
        assert_eq!(engine.world().player.pos, Point::new(2, 1));
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::DirtDug { .. })));
    }

    #[test]
    fn player_snap_digs_without_moving() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Dirt).unwrap();
        });
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags {
            right: true,
            action: true,
            ..InputFlags::NONE
        });
        // Snapped the dirt but stayed put.
        assert_eq!(engine.world().player.pos, Point::new(1, 1));
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::DirtDug { .. })));
        assert!(!events
            .iter()
            .any(|e| matches!(e, DeltaEvent::PlayerMoved { .. })));
    }

    #[test]
    fn player_snap_collects_diamond_without_moving() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Diamond).unwrap();
        });
        let mut engine = Engine::new(&cave);
        engine.step(InputFlags {
            right: true,
            action: true,
            ..InputFlags::NONE
        });
        assert_eq!(engine.world().player.pos, Point::new(1, 1));
        assert_eq!(engine.world().gems_collected, 1);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
    }

    #[test]
    fn player_collects_diamond_and_scores() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Diamond).unwrap();
        });
        let mut engine = Engine::new(&cave);
        engine.step(right());
        assert_eq!(engine.world().gems_collected, 1);
        assert_eq!(engine.world().score, 10);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
    }

    #[test]
    fn player_cannot_step_onto_a_living_enemy() {
        let mut cave = test_cave(|_| {});
        cave.enemy_spawns = vec![Enemy::new(
            EnemyKind::Firefly,
            Point::new(2, 1),
            Direction::Right,
        )];
        let mut engine = Engine::new(&cave);
        // The firefly is adjacent to the miner, so it detonates (and kills)
        // before the miner could ever step onto its cell.
        engine.step(right());
        assert_eq!(engine.world().status, RunStatus::Failed);
        assert_eq!(
            engine.world().failure,
            Some(FailureCause::Enemy(EnemyKind::Firefly))
        );
    }

    // ------------------------------------------------------------- physics --

    #[test]
    fn boulder_falls_into_empty_below() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
        });
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        assert_eq!(tile_at(&engine.world().grid, 2, 2), Tile::Boulder);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert!(events.iter().any(|e| matches!(
            e,
            DeltaEvent::TileMoved {
                tile: Tile::Boulder,
                ..
            }
        )));
    }

    #[test]
    fn boulder_rolls_off_rounded_surface() {
        // Boulder at (2,1); brick at (2,2) is rounded; (1,1) and (1,2) empty.
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
            g.set(Point::new(2, 2), Tile::Brick).unwrap();
        });
        let mut engine = Engine::new(&cave);
        engine.step(InputFlags::NONE);
        assert_eq!(tile_at(&engine.world().grid, 1, 1), Tile::Boulder);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
    }

    #[test]
    fn falling_boulder_crushes_player() {
        let mut cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
        });
        // Spawn the miner directly beneath the boulder.
        cave.player_start = Point::new(2, 2);
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        assert_eq!(engine.world().status, RunStatus::Failed);
        assert_eq!(engine.world().failure, Some(FailureCause::Crushed));
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::RunFinished { completed: false })));
    }

    #[test]
    fn push_moves_boulder_when_certain() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
            // Floor under the push destination so the pushed boulder stays put
            // instead of falling in the same tick's physics phase.
            g.set(Point::new(3, 2), Tile::Steel).unwrap();
        });
        let mut engine = Engine::new(&cave);
        // push_success is CERTAIN in the test cave.
        engine.step(right());
        assert_eq!(tile_at(&engine.world().grid, 3, 1), Tile::Boulder);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert_eq!(engine.world().player.pos, Point::new(2, 1));
    }

    #[test]
    fn push_fails_when_chance_is_zero() {
        let mut cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
            // Floor under the boulder so a failed push leaves it resting.
            g.set(Point::new(2, 2), Tile::Steel).unwrap();
        });
        cave.physics.push_success = Chance::ZERO;
        let mut engine = Engine::new(&cave);
        engine.step(right());
        // The push stuck: nothing moved.
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Boulder);
        assert_eq!(tile_at(&engine.world().grid, 3, 1), Tile::Empty);
        assert_eq!(engine.world().player.pos, Point::new(1, 1));
    }

    // ------------------------------------------------------- quota / exit --

    #[test]
    fn exit_opens_at_quota_and_completes_run() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Diamond).unwrap();
            g.set(Point::new(3, 1), Tile::Exit).unwrap();
        });
        let mut engine = Engine::new(&cave);
        // quota = 1: collect the diamond.
        engine.step(right());
        assert!(engine.world().exit_open);
        // Now step onto the open exit.
        let events = engine.step(right());
        assert_eq!(engine.world().status, RunStatus::Completed);
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::RunFinished { completed: true })));
    }

    #[test]
    fn completion_awards_time_bonus() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Diamond).unwrap();
            g.set(Point::new(3, 1), Tile::Exit).unwrap();
        });
        let mut engine = Engine::new(&cave);
        engine.step(right()); // collect, tick 1
        engine.step(right()); // exit, tick 2; remaining = 98, bonus 98
                              // 10 (diamond) + 98 (time bonus at 1/tick).
        assert_eq!(engine.world().score, 108);
    }

    #[test]
    fn timeout_fails_the_run() {
        let cave = test_cave(|_| {});
        let mut engine = Engine::new(&cave);
        for _ in 0..100 {
            engine.step(InputFlags::NONE);
        }
        assert_eq!(engine.world().status, RunStatus::Failed);
        assert_eq!(engine.world().failure, Some(FailureCause::Timeout));
    }

    // ------------------------------------------------------------- enemies --

    #[test]
    fn firefly_explodes_to_empty_on_miner_contact() {
        let mut cave = test_cave(|_| {});
        cave.enemy_spawns = vec![Enemy::new(
            EnemyKind::Firefly,
            Point::new(2, 1),
            Direction::Right,
        )];
        let mut engine = Engine::new(&cave);
        let events = engine.step(right());
        // The 3x3 around (2,1) cleared to empty, run failed by firefly.
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert_eq!(tile_at(&engine.world().grid, 1, 1), Tile::Empty);
        assert_eq!(engine.world().status, RunStatus::Failed);
        assert_eq!(
            engine.world().failure,
            Some(FailureCause::Enemy(EnemyKind::Firefly))
        );
        assert!(events.iter().any(|e| matches!(
            e,
            DeltaEvent::Explosion {
                kind: ExplosionKind::ToEmpty,
                ..
            }
        )));
    }

    #[test]
    fn butterfly_explodes_to_diamonds_on_miner_contact() {
        let mut cave = test_cave(|_| {});
        cave.enemy_spawns = vec![Enemy::new(
            EnemyKind::Butterfly,
            Point::new(2, 1),
            Direction::Right,
        )];
        let mut engine = Engine::new(&cave);
        let events = engine.step(right());
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Diamond);
        assert_eq!(engine.world().status, RunStatus::Failed);
        assert_eq!(
            engine.world().failure,
            Some(FailureCause::Enemy(EnemyKind::Butterfly))
        );
        assert!(events.iter().any(|e| matches!(
            e,
            DeltaEvent::Explosion {
                kind: ExplosionKind::ToDiamonds,
                ..
            }
        )));
    }

    #[test]
    fn falling_boulder_detonates_enemy_without_failing() {
        // Wall the firefly in at (2,2) so it cannot hug away before the
        // boulder at (2,1) reaches it; the miner stays clear at (1,1).
        let mut cave = test_cave(|g| {
            g.set(Point::new(1, 2), Tile::Brick).unwrap();
            g.set(Point::new(3, 2), Tile::Brick).unwrap();
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
        });
        cave.enemy_spawns = vec![Enemy::new(
            EnemyKind::Firefly,
            Point::new(2, 2),
            Direction::Right,
        )];
        let mut engine = Engine::new(&cave);
        engine.step(InputFlags::NONE);
        assert_eq!(engine.world().enemies.len(), 0);
        assert_eq!(engine.world().status, RunStatus::Running);
    }

    #[test]
    fn firefly_wall_hugs_one_cell_per_tick() {
        let mut cave = test_cave(|_| {});
        // Firefly at (3,1) facing right with open space ahead: it moves right.
        cave.enemy_spawns = vec![Enemy::new(
            EnemyKind::Firefly,
            Point::new(3, 1),
            Direction::Right,
        )];
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        assert_eq!(engine.world().enemies[0].pos, Point::new(4, 1));
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::EnemyMoved { .. })));
    }

    // -------------------------------------------------------------- amoeba --

    #[test]
    fn amoeba_grows_into_adjacent_cell() {
        let mut cave = base_cave(8, 6, |_| {});
        cave.amoeba_spawns = vec![AmoebaCell::new(Point::new(3, 3), 0)];
        cave.physics.amoeba.slow_growth_prob = Chance::CERTAIN;
        cave.physics.amoeba.fast_growth_prob = Chance::CERTAIN;
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        // Grew by exactly one cell in the open interior.
        assert_eq!(engine.world().amoeba.len(), 2);
        assert!(events
            .iter()
            .any(|e| matches!(e, DeltaEvent::AmoebaGrew { .. })));
    }

    #[test]
    fn amoeba_enclosed_becomes_diamonds() {
        let mut cave = test_cave(|g| {
            // Wall off every growable neighbour of the amoeba at (2,2).
            g.set(Point::new(2, 1), Tile::Brick).unwrap();
            g.set(Point::new(1, 2), Tile::Brick).unwrap();
            g.set(Point::new(3, 2), Tile::Brick).unwrap();
        });
        cave.amoeba_spawns = vec![AmoebaCell::new(Point::new(2, 2), 0)];
        cave.physics.amoeba.slow_growth_prob = Chance::CERTAIN;
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        assert!(engine.world().amoeba.is_empty());
        assert_eq!(tile_at(&engine.world().grid, 2, 2), Tile::Diamond);
        assert!(events.iter().any(|e| matches!(
            e,
            DeltaEvent::AmoebaConverted {
                into: Tile::Diamond,
                ..
            }
        )));
    }

    #[test]
    fn amoeba_over_threshold_becomes_boulders() {
        let mut cave = base_cave(8, 6, |_| {});
        cave.amoeba_spawns = vec![AmoebaCell::new(Point::new(3, 3), 0)];
        cave.physics.amoeba.slow_growth_prob = Chance::CERTAIN;
        cave.physics.amoeba.fast_growth_prob = Chance::CERTAIN;
        // Threshold 1/10 of an 8x6 (48) area: the colony converts at 5 cells.
        cave.physics.amoeba.threshold = Chance::new(1, 10);
        let mut engine = Engine::new(&cave);
        for _ in 0..6 {
            engine.step(InputFlags::NONE);
            if engine.world().amoeba.is_empty() {
                break;
            }
        }
        assert!(engine.world().amoeba.is_empty());
        // The colony cells became boulders.
        assert_eq!(tile_at(&engine.world().grid, 3, 3), Tile::Boulder);
    }

    // ---------------------------------------------------------- magic wall --

    #[test]
    fn magic_wall_transforms_falling_boulder() {
        // 6x5: boulder at (2,1), magic wall at (2,2), empty at (2,3).
        let mut cave = base_cave(6, 5, |g| {
            g.set(Point::new(2, 1), Tile::Boulder).unwrap();
            g.set(Point::new(2, 2), Tile::Magic).unwrap();
        });
        cave.physics.magic_wall_time_ticks = 10;
        let mut engine = Engine::new(&cave);
        let events = engine.step(InputFlags::NONE);
        // The boulder became a diamond below the wall and left its cell.
        assert_eq!(tile_at(&engine.world().grid, 2, 3), Tile::Diamond);
        assert_eq!(tile_at(&engine.world().grid, 2, 1), Tile::Empty);
        assert!(events.iter().any(|e| matches!(
            e,
            DeltaEvent::MagicWallTransformed {
                from: Tile::Boulder,
                to: Tile::Diamond,
                ..
            }
        )));
    }

    // --------------------------------------------------------- determinism --

    #[test]
    fn determinism_same_inputs_same_result() {
        let cave = test_cave(|g| {
            g.set(Point::new(2, 1), Tile::Dirt).unwrap();
            g.set(Point::new(3, 1), Tile::Diamond).unwrap();
        });
        let mut a = Engine::new(&cave);
        let mut b = Engine::new(&cave);
        for _ in 0..20 {
            a.step(right());
            b.step(right());
        }
        assert_eq!(a.world(), b.world());
        assert_eq!(a.snapshot(), b.snapshot());
    }

    #[test]
    fn snapshot_reflects_world() {
        let cave = test_cave(|_| {});
        let engine = Engine::new(&cave);
        let snap = engine.snapshot();
        assert_eq!(snap.tick, 0);
        assert_eq!(snap.grid.len(), 6 * 4);
        assert_eq!(snap.quota, 1);
        assert_eq!(snap.status, RunStatus::Running);
        assert!(!snap.exit_open);
    }
}
