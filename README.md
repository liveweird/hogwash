# Hogwash

[![ci](https://github.com/liveweird/hogwash/actions/workflows/ci.yml/badge.svg)](https://github.com/liveweird/hogwash/actions/workflows/ci.yml)

A modern, 3D browser-based re-creation of the classic 1984 **Boulder Dash**
(First Star Software, 1984 — single player), with the *exact* deterministic grid
physics and the original cave data, rendered from a fixed side-on 3D viewpoint
with smooth camera scrolling.

The simulation is a **pure, deterministic Rust engine** (`hogwash-core`) that is
compiled **twice from one source of truth**:

- to **WebAssembly** for the browser (`hogwash-wasm` + a Three.js client), and
- natively into the **Rust backend** (`hogwash-api`) so the server can re-run a
  submitted replay and verify the score before it reaches the leaderboard.

![The classic C64 cave mid-run: PBR tile relief, dynamic lighting and a
smoothly scrolling camera](./docs/screenshot.png)

*The classic C64 cave, mid-run in headless Chromium (`cd web && npm run
screenshot` re-captures it).*

---

## Architecture

```
                contracts/openapi.yaml        (contract-first: source of truth)
                        │
        ┌───────────────┴────────────────┐
        ▼                                ▼
  crates/hogwash-api                                  crates/hogwash-wasm
  Axum + Tokio + SQLx/SQLite                          wasm-bindgen bridge
  · cave catalog                                       · step / apply_input
  · full cave definitions                              · snapshot / delta events
  · POST /scores → replay-verify                       │
  · GET /scores → high score board                     │
        │                                              ▼
        │                                     crates/hogwash-core   ◄── single
        └────────────── native link ───────────────       source of truth
                                             pure, deterministic, zero I/O
                                             · grid physics (tick engine)
                                             · BDCFF parser
                                             · C64 procedural cave decoder
                                             · replay runner
```

- **`hogwash-core`** is pure and side-effect-free: no WASM bindings, no
  Three.js, no HTTP, no database. Given the same `CaveDefinition` and the same
  ordered `InputFlags`, a `World` evolves identically on every platform — that
  is what makes server-side replay verification possible.
- **`hogwash-wasm`** is a thin bridge: it forwards calls across the WASM
  boundary and exports `Snapshot` / `DeltaEvent` records for the renderer. All
  logic stays in the core.
- **`hogwash-api`** links the core natively and enforces
  `contracts/openapi.yaml`. `POST /api/v1/scores` accepts a **replay** (not a
  score), re-runs it through the core, and persists **only completed runs** —
  every leaderboard entry is a verified completion.
- **`web/`** is a vanilla-TypeScript + Three.js client: PBR materials,
  particle bursts, glowing amoeba shaders, smooth per-tick interpolation, and a
  Web Audio retro SFX synthesizer. It consumes the WASM bridge and the HTTP
  API through typed clients that mirror the contract.

### Design principles

- **SOLID / DRY / SRP** — concerns are separated ruthlessly; the deterministic
  engine never leaks into the transport or rendering layers.
- **Contract-first** — every client-server interaction is defined in
  `contracts/openapi.yaml` *before* handlers or API clients are written; Rust
  server types and the TypeScript client are generated/validated from it.
- **Testing pyramid** — fast `cargo test` unit suites in the core (~70%),
  Axum/SQLx integration tests for the API (~20%), and headless Playwright E2E
  smoke tests (~10%).
- **Classic fidelity** — the physics reproduce the 1984 scan order and rules;
  the C64 cave generator is pinned by reference vectors taken from the original
  game's disassembly (see `crates/hogwash-core/src/c64.rs`).

---

## Repository layout

```
hogwash/
├── Cargo.toml                     # Cargo workspace (members: crates/*)
├── caves/                         # Shipped cave catalog (*.bdcff, *.c64)
├── contracts/
│   └── openapi.yaml               # Contract-first API — the source of truth
├── crates/
│   ├── hogwash-core/              # Pure deterministic engine + parsers
│   │   └── src/
│   │       ├── bdcff.rs           # BDCFF v0.32 text parser
│   │       ├── c64.rs             # C64 cave decoder + pinned generator + cell codes
│   │       ├── cave.rs            # CaveDefinition, CaveMeta, Palette, Difficulty
│   │       ├── config.rs          # PhysicsConfig, Chance, Amoeba/Scoring tuning
│   │       ├── direction.rs       # Direction (+ C64 facing encoding)
│   │       ├── engine.rs          # The tick engine (per-tick simulation)
│   │       ├── entity.rs          # Player, Enemy, AmoebaCell
│   │       ├── error.rs           # CoreError
│   │       ├── event.rs           # DeltaEvent, Snapshot (rendering contract)
│   │       ├── grid.rs            # Grid container
│   │       ├── input.rs           # InputFlags
│   │       ├── point.rs           # Point
│   │       ├── replay.rs          # Replay, ReplayInput, run_replay
│   │       ├── rng.rs             # RunRandom (deterministic in-run PRNG)
│   │       ├── tile.rs            # Tile
│   │       └── world.rs           # World state container
│   ├── hogwash-wasm/              # wasm-bindgen bridge              (Phase 4 ✅)
│   │   └── src/lib.rs             # GameSession: step / input / snapshot / events
│   └── hogwash-api/               # Axum + SQLite backend          (Phase 3 ✅)
│       ├── migrations/            # SQLx migrations (scores table)
│       ├── src/
│       │   ├── catalog.rs         # Cave catalog loaded from caves/ at startup
│       │   ├── db.rs              # SQLite persistence (runtime queries)
│       │   ├── dto.rs             # CamelCase wire format (ToSchema'd)
│       │   ├── error.rs           # ApiError → contract error shape
│       │   ├── handlers.rs        # The five HTTP handlers
│       │   ├── openapi.rs         # Generated OpenAPI doc (drift-tested)
│       │   ├── lib.rs             # AppState + router
│       │   └── main.rs            # Server binary + env config
│       └── tests/                 # api.rs (endpoints) + contract.rs (drift)
├── .github/workflows/
│   └── ci.yml                     # every quality gate, on push + PR      (Phase 5 ✅)
├── docs/
│   └── screenshot.png             # hero shot (npm run screenshot)
├── scripts/
│   └── e2e-up.sh                  # API + Vite bring-up for Playwright
└── web/                           # Three.js client                (Phase 4 ✅)
    ├── scripts/
    │   └── screenshot.mjs         # captures docs/screenshot.png
    ├── src/
    │   ├── api.ts                 # Typed API client (the contract)
    │   ├── types.ts               # Contract + core wire types
    │   ├── session.ts             # Run driver: tick loop, input, replay recording
    │   ├── renderer.ts            # Three.js scene: PBR, particles, interpolation
    │   ├── audio.ts               # Web Audio SFX synthesizer
    │   ├── hud.ts                 # Menu / HUD / run-end DOM
    │   ├── progress.ts            # Local progression: verified best scores
    │   ├── main.ts                # Client entry point
    │   └── wasm/                  # wasm-pack output (gitignored; just wasm-build)
    └── tests/
        ├── unit/                  # Vitest (api, session, hud, progress, synth)
        └── e2e/                   # Playwright smoke tests (incl. touch)
```

---

## Phased execution

| Phase | Scope | Status |
|-------|-------|--------|
| **1** | Workspace architecture, `contracts/openapi.yaml`, core domain structs/enums, C64 generator primitive | ✅ done (v0.1.0) |
| **2** | Pure Rust core: tick engine, BDCFF parser, C64 command decoder, replay runner + unit tests | ✅ done (v0.2.0) |
| **3** | Rust backend: Axum + SQLx/SQLite, OpenAPI enforcement, replay-verified leaderboards + integration tests | ✅ done (v0.3.0) |
| **4** | WASM bridge + Three.js 3D client (PBR, particles, interpolation, Web Audio) + Playwright E2E | ✅ done (v0.4.0) |
| **5** | Playability & CI: pause, touch controls, persisted mute preference, GitHub Actions gates | ✅ done (v0.5.0) |
| **6** | More caves: five new original BDCFF caves — boulders, fireflies, a seeded random fill and an amoeba — each pinned by a verified completion replay | ✅ done (v0.6.0) |
| — | Cave-selection & progression polish: locally-tracked verified completions (best-score badges on the menu), arrow-key menu navigation | ✅ done (v0.6.1) |
| — | Faithful physics: the 1984 crush rule (only a *falling* rock kills; a resting rock on the miner is supported), falling rock/diamond states, unified 3×3 blasts — Cave A level 1 pinned as a verified completion | ✅ done (v0.7.0) |
| — | Manual self-destruct (the abort input): the miner detonates in place and the run ends — contract, engine, WASM bridge, client keybind, replay recording | ✅ done (v0.8.0) |
| — | Landing SFX (the spec's landing cue, via a new `TileLanded` event) + an on-screen abort button for touch screens | ✅ done (v0.8.1) |
| — | Input smoothing (sub-tick taps are latched, never dropped) + the butterfly strike now blasts to diamonds, per the original's `check_hit_enemy` | ✅ done (v0.8.2) |
| — | Sprite-atlas pipeline: an artist-editable sheet (`web/art/sprites.png` + a manifest of stable frame IDs, placeholder art generated deterministically) replaces the renderer's coloured boxes with lit textured quads | ✅ done (v0.9.0) |
| — | Artist artwork: the placeholder atlas replaced with hand-drawn modern-retro pixel art; freestanding sprites are alpha cutouts (the renderer cuts at 50% alpha) | ✅ done (v0.9.1) |
| — | Miner orientation and walk animation: twelve atlas frames (idle + two-phase walk per facing); the miner faces his last move and strides while moving | ✅ done (v0.10.0) |
| — | Artist artwork for the miner's walk cycle + a fix: frame UVs are remapped from the base attribute, so repeated pose changes no longer compound | ✅ done (v0.10.1) |
| — | C64 catalog deepening: the original's remaining fifteen caves (B–P), imported byte-exact from the disassembly listing — completing the sixteen-cave classic set (A–P); six caves pinned by verified completion replays, the other ten documented as imported-but-not-solver-proven; the four intermissions are documented and excluded | ✅ done (v0.11.0) |
| — | High score list: the global arcade board — `GET /api/v1/scores`, the top verified completions across every cave; arcade-initials entry (three A–Z letters); the board greets the cave menu and the just-submitted run is highlighted at run end | ✅ done (v0.12.0) |
| — | Modern retro UI restyle: a pixel display face for the title, pack headings, the high-score board and the run-end verdicts, deliberate gem-gold / verified-cyan / danger accents on the dark cave chrome, one CRT scanline pass over the cave, and a modern floor — visible focus rings, reduced-motion honoured, phone layout | ✅ done (v0.12.1) |
| — | Solver: the classic set's proving push — cave F pinned by a verified completion replay (eight of sixteen proven); the beam taught rolling-boulder danger and a mechanics-aware goal field; the remaining eight parked with their full per-cave diagnostic | ✅ done (v0.12.2) |

Each phase is committed, tagged and released before the next begins.

---

## Getting started

Requires a recent stable Rust toolchain; Node.js and `wasm-pack` for the web
client.

```sh
# Run the full Rust test suite (core unit + API integration + bridge tests).
cargo test --workspace

# Run just the deterministic core's tests.
cargo test -p hogwash-core

# Format / lint (if a `justfile` runner is unavailable, use the cargo commands).
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

A [`justfile`](./justfile) wraps these (`just --list` to see all targets).

### Playing locally

```sh
just wasm-build   # 1. build the WASM bridge into web/src/wasm (needs wasm-pack)
just serve        # 2. run the API server (caves/ catalog, SQLite leaderboard)
just web-dev      # 3. run the Vite dev server — open http://127.0.0.1:5173
```

The API reads its configuration from the environment: `HOGWASH_CAVES_DIR`
(default `caves/`), `HOGWASH_DATABASE_URL` (default
`crates/hogwash-api/hogwash.db`) and `HOGWASH_BIND` (default `127.0.0.1:3000`).
The database is created and migrated on first run.

Controls: arrows / WASD move, Z or space action (dig, snap), **P pause**,
Esc quit; on touch screens an on-screen d-pad and dig button appear instead.
The mute preference survives sessions.

### Web tests

```sh
cd web
npm install
npm test          # Vitest unit tests (API client, run driver, HUD, synth)
npm run test:e2e  # Playwright E2E: real stack, real browser (scripts/e2e-up.sh
                  # brings up the API with a fresh in-memory database + Vite)
npm run ci        # all of the above plus the type check — what CI runs
```

### Continuous integration

[`.github/workflows/ci.yml`](./.github/workflows/ci.yml) runs every gate on
push and pull request — Rust format check, clippy (`-D warnings`), the full
Rust test suite, then the web client's type check, Vitest units and the
Playwright E2E smoke tests. `just ci` mirrors it locally.

---

## Cave data & fidelity references

- **BDCFF** — the Boulder Dash Common File Format, Tim Stridmann's text proposal
  (v0.32). Map-coded (`.`, `W`, `P`, `X`, …) and object-coded (`Point` / `Line`
  / `Rectangle` / `FillRect` / `Raster`) caves; parsed by
  `crates/hogwash-core/src/bdcff.rs`. `SLIME`, `HIDDENOUTBOX` and the expanding
  walls are recognised but rejected with `CoreError::Unsupported`.
- **Set one** — five original caves authored for this re-creation
  (`caves/bdcff-set-one.bdcff`): *First Descent* (a safe starter), *Boulder
  Alley* (boulders guarding a greed pocket), *Firefly Flats* (a sealed firefly
  patrol over bonus gems), *Shifting Sands* (an object-coded cave with a seeded
  random fill) and *Amoeba Grotto* (a growing colony under the route). Each is
  proven completable: the API test suite re-verifies recorded winning replays
  through the real replay-verifying endpoint.
- **C64 procedural caves** — the original 1984 byte format: a 32-byte header, a
  seeded random fill, and point/line/box drawing commands. The generator
  (`crates/hogwash-core/src/c64.rs`) is a faithful reproduction of
  `next_cave_random` (`$6CED`) from the original disassembly, including the
  6502 `ADC` carry semantics, and is pinned by reference vectors from the
  worked example in the disassembly documentation. `decode_cave` reproduces the
  full cave (fill → steel border → object commands → runnable
  `CaveDefinition`), verified against the documented worked example.
- **The classic set** — all sixteen original caves (A–P) ship as
  `caves/cave-*.c64`, byte-exact from the disassembly listing (sizes
  cross-checked against its `cave_data_offsets` table), each served at its five
  difficulty levels. The four intermissions (cave numbers 17–20) are excluded
  by design: they are the original's transitional bonus screens, and two of
  them contain no reachable diamonds at all — their quota can never be met —
  so they do not fit the catalog's pick-a-cave, complete-it, reach-the-
  leaderboard model. Eight of the sixteen (A, B, C, D, E, F, I, and J) are
  solver-proven: the API test suite re-verifies recorded winning replays —
  found by the beam-search solver in
  `crates/hogwash-api/examples/solve_cave.rs` — through the real
  replay-verifying endpoint. The other eight (G, H, K–P) are imported
  byte-exact but not yet solver-proven: static triage finds a gem source in
  every one, but their winning plans — multi-step boulder releases inside a
  one-shot magic-wall window, butterfly detonations, amoeba guidance under
  crush pressure — exceed the beam's planning depth; the per-cave evidence
  and the parked search extensions live in `BACKLOG.md`. The amoeba caves
  were once structurally blocked too — the hidden RNG phase that drives
  amoeba growth was excluded from the solver's state hash — but the hash now
  carries the generator phase and the magic-wall state, so that structural
  obstacle is resolved.

## License

Licensed under either of MIT or Apache-2.0 at your option, as declared in
[`Cargo.toml`](./Cargo.toml).

*Boulder Dash* is a trademark of its respective owners; this is an independent
re-creation for educational and archival purposes and is not affiliated with or
endorsed by the original publishers.
