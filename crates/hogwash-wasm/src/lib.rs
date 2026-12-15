//! # hogwash-wasm
//!
//! A thin `wasm-bindgen` bridge over [`hogwash_core`]. The browser client
//! ([`web/`](../../web)) gets one object, [`GameSession`]:
//!
//! - `new(caveJson)` — builds a session from the JSON body of
//!   `GET /api/v1/caves/{caveId}` (the contract's `Cave` schema). The bridge
//!   reconstructs the runnable [`hogwash_core::CaveDefinition`] from the cave's
//!   `source` payload — BDCFF text (matched by `caveId`) or base64 C64 bytes
//!   (the difficulty level is the cave id's `-level-N` suffix).
//! - `applyInput(inputJson)` — queues the next tick's [`InputFlags`].
//! - `step()` — advances one logic tick with the queued input and returns the
//!   tick's [`DeltaEvent`] stream as a JSON array string.
//! - `snapshot()` — a full [`hogwash_core::Snapshot`] as a JSON string.
//! - `tick()`, `isRunning()`, `caveId()` — run state.
//!
//! All physics, cave decoding and replay logic stay in `hogwash-core` (the
//! single source of truth); the bridge only forwards calls across the WASM
//! boundary and serialises the results. Events and snapshots travel as JSON
//! strings because the core's domain types are serde types, not
//! wasm-bindgen types — the client `JSON.parse`s them once per tick. The wire
//! shape is the core's own serde format (snake_case field names; the contract's
//! camelCase applies to the HTTP API, not to this boundary).

use hogwash_core::{decode_cave, parse_bdcff, CaveDefinition, CoreError, Engine, InputFlags};
use wasm_bindgen::prelude::*;

/// Re-export the deterministic core: the bridge forwards to these types, and
/// the JS client consumes the same domain through the WASM boundary, so a
/// single `hogwash_wasm::hogwash_core` import gets the full domain model.
pub use hogwash_core;

// ------------------------------------------------------------- wire shapes --

/// The contract's `Cave` schema, projected to what the bridge needs to build a
/// runnable cave. Field names mirror `contracts/openapi.yaml` (camelCase);
/// fields the bridge does not need are ignored.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaveJson {
    /// Stable cave slug (`caveId`).
    cave_id: String,
    /// The cave's source (`source`).
    source: SourceJson,
}

/// The contract's inline `source` object (`format`, `encoding`, `payload`).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceJson {
    /// `bdcff` or `c64`.
    format: String,
    /// `utf8` or `base64`.
    encoding: String,
    /// The original cave source.
    payload: String,
}

/// One tick's input, as the client sends it (the contract's `InputFlags`).
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct InputJson {
    /// Move up.
    up: bool,
    /// Move down.
    down: bool,
    /// Move left.
    left: bool,
    /// Move right.
    right: bool,
    /// The action / fire button.
    action: bool,
    /// The abort / self-destruct button.
    self_destruct: bool,
}

// ---------------------------------------------------------------- session --

/// A browser-side run of one cave: the deterministic [`Engine`] plus the input
/// queued for the next tick.
///
/// Construct with [`GameSession::new`] from the contract's `Cave` JSON; then
/// `apply_input` / `step` once per logic tick (the client drives the 150 ms
/// cadence) and read `snapshot` / the `step` events to render.
///
/// [`GameSession::try_new`] and [`GameSession::try_apply_input`] are the
/// host-safe counterparts of the two fallible methods: they fail with
/// [`CoreError`] instead of a JS error, so the bridge's logic is
/// unit-testable off-WASM (constructing a `JsValue` panics on non-wasm
/// targets). The `#[wasm_bindgen]` methods are thin wrappers over them.
#[derive(Clone, Debug)]
#[wasm_bindgen]
pub struct GameSession {
    engine: Engine,
    cave_id: String,
    queued: InputFlags,
}

impl GameSession {
    /// Host-safe constructor: see [`GameSession::new`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] when the JSON does not match the contract's `Cave`
    /// shape, or when the cave's source payload cannot be ingested.
    pub fn try_new(cave_json: &str) -> Result<GameSession, CoreError> {
        let definition = reconstruct_cave(cave_json)?;
        Ok(Self {
            engine: Engine::new(&definition),
            cave_id: definition.meta.id.clone(),
            queued: InputFlags::NONE,
        })
    }

    /// Host-safe [`GameSession::apply_input`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] when the JSON is not a valid input object.
    pub fn try_apply_input(&mut self, input_json: &str) -> Result<(), CoreError> {
        let input: InputJson = serde_json::from_str(input_json).map_err(|err| CoreError::Cave {
            message: format!("the input JSON is not valid: {err}"),
        })?;
        self.queued = InputFlags {
            up: input.up,
            down: input.down,
            left: input.left,
            right: input.right,
            action: input.action,
            self_destruct: input.self_destruct,
        };
        Ok(())
    }
}

#[wasm_bindgen]
impl GameSession {
    /// Builds a session from the JSON body of `GET /api/v1/caves/{caveId}`.
    ///
    /// # Errors
    ///
    /// Returns a JS error when the JSON does not match the contract's `Cave`
    /// shape, or when the cave's source payload cannot be ingested (unknown
    /// format/encoding pair, unknown cave id, undecodable bytes).
    #[wasm_bindgen(constructor)]
    pub fn new(cave_json: &str) -> Result<GameSession, JsValue> {
        Self::try_new(cave_json).map_err(js_error)
    }

    /// Queues the input for the next [`GameSession::step`] (the contract's
    /// `InputFlags`, as a JSON object; missing flags mean `false`).
    ///
    /// # Errors
    ///
    /// Returns a JS error when the JSON is not a valid input object.
    pub fn apply_input(&mut self, input_json: &str) -> Result<(), JsValue> {
        self.try_apply_input(input_json).map_err(js_error)
    }

    /// Advances the simulation by one logic tick with the queued input and
    /// returns the tick's [`DeltaEvent`](hogwash_core::DeltaEvent) stream as a
    /// JSON array string. A no-op (empty array) once the run has ended.
    pub fn step(&mut self) -> String {
        let input = std::mem::replace(&mut self.queued, InputFlags::NONE);
        let events = self.engine.step(input);
        // The core's event types always serialise; a failure here would be a
        // bug in the core, not in user input.
        serde_json::to_string(&events).expect("delta events always serialise")
    }

    /// A full renderable [`Snapshot`](hogwash_core::Snapshot) of the current
    /// state, as a JSON string.
    pub fn snapshot(&self) -> String {
        let snapshot = self.engine.snapshot();
        serde_json::to_string(&snapshot).expect("snapshots always serialise")
    }

    /// The 0-based logic tick the session has reached.
    pub fn tick(&self) -> u32 {
        self.engine.world().ticks_elapsed
    }

    /// Whether the run is still in progress.
    pub fn is_running(&self) -> bool {
        self.engine.is_running()
    }

    /// The stable cave slug this session runs.
    pub fn cave_id(&self) -> String {
        self.cave_id.clone()
    }
}

// ------------------------------------------------------------- reconstruction --

/// Rebuilds the runnable cave from the contract's `Cave` JSON.
///
/// BDCFF sources are parsed and matched by cave id (one file may hold several
/// caves); C64 sources are base64-decoded and decoded at the difficulty level
/// encoded in the cave id's `-level-N` suffix.
fn reconstruct_cave(json: &str) -> Result<CaveDefinition, CoreError> {
    let cave: CaveJson = serde_json::from_str(json).map_err(|err| CoreError::Cave {
        message: format!("the cave JSON does not match the contract: {err}"),
    })?;
    match (cave.source.format.as_str(), cave.source.encoding.as_str()) {
        ("bdcff", "utf8") => {
            let caves = parse_bdcff(&cave.source.payload)?;
            caves
                .into_iter()
                .find(|definition| definition.meta.id == cave.cave_id)
                .ok_or_else(|| CoreError::Cave {
                    message: format!("cave '{}' is not in the BDCFF source payload", cave.cave_id),
                })
        }
        ("c64", "base64") => {
            use base64::{engine::general_purpose::STANDARD, Engine as _};
            let bytes = STANDARD
                .decode(&cave.source.payload)
                .map_err(|err| CoreError::Cave {
                    message: format!("the C64 payload is not valid base64: {err}"),
                })?;
            let level = c64_level_of(&cave.cave_id)?;
            decode_cave(&bytes, level)
        }
        (format, encoding) => Err(CoreError::Cave {
            message: format!("unsupported source format/encoding: {format}/{encoding}"),
        }),
    }
}

/// The difficulty level a `-level-N` cave id suffix encodes (N is 1-5; the
/// decoder's levels are 0-4).
fn c64_level_of(cave_id: &str) -> Result<u8, CoreError> {
    let (_, suffix) = cave_id
        .rsplit_once("-level-")
        .ok_or_else(|| CoreError::Cave {
            message: format!("cave id '{cave_id}' does not carry a -level-N suffix"),
        })?;
    let level: u16 = suffix.parse().map_err(|_| CoreError::Cave {
        message: format!("cave id '{cave_id}' has a non-numeric level suffix"),
    })?;
    if !(1..=5).contains(&level) {
        return Err(CoreError::Cave {
            message: format!("difficulty level must be 1-5, got {level}"),
        });
    }
    Ok((level - 1) as u8)
}

/// Maps a core error onto a JS error.
fn js_error(err: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&err.to_string())
}

// ------------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use hogwash_core::{parse_bdcff, CaveDefinition};

    /// The repo's shipped cave catalog.
    fn caves_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../caves")
    }

    /// Builds the contract's `Cave` JSON for a decoded cave (the shape
    /// `GET /api/v1/caves/{caveId}` serves, camelCase).
    fn contract_cave_json(definition: &CaveDefinition, format: &str, payload: String) -> String {
        serde_json::json!({
            "caveId": definition.meta.id,
            "name": definition.meta.name,
            "source": {
                "format": format,
                "encoding": if format == "bdcff" { "utf8" } else { "base64" },
                "payload": payload,
            },
        })
        .to_string()
    }

    #[test]
    fn reconstructs_a_bdcff_cave_and_runs_it() {
        let text = std::fs::read_to_string(caves_dir().join("bdcff-samples.bdcff")).unwrap();
        let caves = parse_bdcff(&text).unwrap();
        let sample = caves
            .iter()
            .find(|cave| cave.meta.id == "bdcff-sample-cave")
            .expect("the shipped catalog holds the sample cave");
        let json = contract_cave_json(sample, "bdcff", text);

        let mut session = GameSession::try_new(&json).unwrap();
        assert_eq!(session.cave_id(), "bdcff-sample-cave");
        assert!(session.is_running());
        assert_eq!(session.tick(), 0);

        // The completed sample run: collect, step, exit — three ticks.
        session.try_apply_input(r#"{"right":true}"#).unwrap();
        let first: serde_json::Value = serde_json::from_str(&session.step()).unwrap();
        assert!(first.is_array());
        session.try_apply_input(r#"{"right":true}"#).unwrap();
        session.step();
        session.try_apply_input(r#"{"right":true}"#).unwrap();
        session.step();
        assert!(!session.is_running());
        assert_eq!(session.tick(), 3);

        let snapshot: serde_json::Value = serde_json::from_str(&session.snapshot()).unwrap();
        assert_eq!(snapshot["status"], "Completed");
        assert_eq!(snapshot["score"], 10);
        assert_eq!(snapshot["gems_collected"], 1);
        assert_eq!(snapshot["exit_open"], true);
    }

    #[test]
    fn reconstructs_a_c64_cave_from_base64() {
        let bytes = std::fs::read(caves_dir().join("cave-a.c64")).unwrap();
        let definition = hogwash_core::decode_cave(&bytes, 0).unwrap();
        assert_eq!(definition.meta.id, "c64-cave-01-level-1");
        let json = contract_cave_json(&definition, "c64", STANDARD.encode(&bytes));

        let session = GameSession::try_new(&json).unwrap();
        assert_eq!(session.cave_id(), "c64-cave-01-level-1");
        assert!(session.is_running());

        // The snapshot carries the full grid (40x22 = 880 tiles).
        let snapshot: serde_json::Value = serde_json::from_str(&session.snapshot()).unwrap();
        assert_eq!(snapshot["grid"].as_array().unwrap().len(), 880);
        assert_eq!(snapshot["quota"], 12);
        assert_eq!(snapshot["status"], "Running");
    }

    #[test]
    fn the_same_inputs_produce_the_same_snapshot() {
        let bytes = std::fs::read(caves_dir().join("cave-a.c64")).unwrap();
        let definition = hogwash_core::decode_cave(&bytes, 2).unwrap();
        let json = contract_cave_json(&definition, "c64", STANDARD.encode(&bytes));

        let run = || {
            let mut session = GameSession::try_new(&json).unwrap();
            for _ in 0..25 {
                session
                    .try_apply_input(r#"{"right":true,"action":true}"#)
                    .unwrap();
                session.step();
            }
            session.snapshot()
        };
        assert_eq!(run(), run(), "the engine is deterministic");
    }

    #[test]
    fn rejects_a_malformed_cave_json() {
        assert!(GameSession::try_new("{}").is_err());
        assert!(GameSession::try_new("not json").is_err());
    }

    #[test]
    fn rejects_an_unknown_bdcff_cave_id() {
        let text = std::fs::read_to_string(caves_dir().join("bdcff-samples.bdcff")).unwrap();
        let caves = parse_bdcff(&text).unwrap();
        let mut wrong = serde_json::from_str::<serde_json::Value>(&contract_cave_json(
            &caves[0], "bdcff", text,
        ))
        .unwrap();
        wrong["caveId"] = serde_json::json!("bdcff-no-such-cave");
        assert!(GameSession::try_new(&wrong.to_string()).is_err());
    }

    #[test]
    fn rejects_an_unsupported_source_pair() {
        let json = serde_json::json!({
            "caveId": "x",
            "source": {"format": "sms", "encoding": "utf8", "payload": ""},
        })
        .to_string();
        assert!(GameSession::try_new(&json).is_err());
    }

    #[test]
    fn rejects_a_malformed_input_json() {
        let bytes = std::fs::read(caves_dir().join("cave-a.c64")).unwrap();
        let definition = hogwash_core::decode_cave(&bytes, 0).unwrap();
        let json = contract_cave_json(&definition, "c64", STANDARD.encode(&bytes));
        let mut session = GameSession::try_new(&json).unwrap();
        session
            .try_apply_input(r#"{"up":true,"action":true}"#)
            .unwrap();
        assert!(session.try_apply_input("{oops").is_err());
    }

    #[test]
    fn steps_after_the_run_ended_are_no_ops() {
        let text = std::fs::read_to_string(caves_dir().join("bdcff-samples.bdcff")).unwrap();
        let caves = parse_bdcff(&text).unwrap();
        let sample = caves
            .iter()
            .find(|cave| cave.meta.id == "bdcff-sample-cave")
            .unwrap();
        let mut session = GameSession::try_new(&contract_cave_json(sample, "bdcff", text)).unwrap();
        for _ in 0..3 {
            session.try_apply_input(r#"{"right":true}"#).unwrap();
            session.step();
        }
        assert!(!session.is_running());
        // Extra steps after completion return an empty event stream.
        assert_eq!(session.step(), "[]");
        assert_eq!(session.tick(), 3);
    }

    #[test]
    fn self_destruct_input_ends_the_run() {
        let text = std::fs::read_to_string(caves_dir().join("bdcff-samples.bdcff")).unwrap();
        let caves = parse_bdcff(&text).unwrap();
        let sample = caves
            .iter()
            .find(|cave| cave.meta.id == "bdcff-sample-cave")
            .unwrap();
        let mut session = GameSession::try_new(&contract_cave_json(sample, "bdcff", text)).unwrap();
        // The contract's camelCase `selfDestruct` flag ends the run on the
        // spot: the miner detonates and the snapshot reports the failure.
        session.try_apply_input(r#"{"selfDestruct":true}"#).unwrap();
        session.step();
        assert!(!session.is_running());
        assert_eq!(session.tick(), 1);
        let snapshot: serde_json::Value = serde_json::from_str(&session.snapshot()).unwrap();
        assert_eq!(snapshot["status"], "Failed");
    }
}
