//! Integration tests: drive the router in-process against the real cave
//! catalog and an in-memory SQLite database.
//!
//! These are the ~20% tier of the testing pyramid: every endpoint, every error
//! code, and the completed-runs-only persistence policy of
//! `contracts/openapi.yaml`.

use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    response::Response,
    Router,
};
use base64::Engine as _;
use hogwash_api::{
    catalog::CaveCatalog,
    db::{self, ScoreRow},
    router, AppState,
};
use serde_json::{json, Value};
use sqlx::sqlite::SqlitePoolOptions;
use tower::Service;
use uuid::Uuid;

/// The repo's shipped cave catalog — the same one `hogwash-api` serves.
fn caves_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../caves")
}

/// A fresh in-memory database, migrated. One connection keeps a single
/// in-memory database alive for the whole pool.
async fn fresh_pool() -> sqlx::sqlite::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory sqlite");
    db::migrate(&pool).await.expect("migrations");
    pool
}

/// Builds a fresh app: the real catalog + an in-memory database.
async fn app() -> Router {
    let catalog = CaveCatalog::load(&caves_dir()).expect("the shipped cave catalog must load");
    router(AppState {
        catalog: Arc::new(catalog),
        db: fresh_pool().await,
    })
}

/// Builds an app around an existing pool (for tests that seed the database).
async fn app_with_pool(pool: sqlx::sqlite::SqlitePool) -> Router {
    let catalog = CaveCatalog::load(&caves_dir()).expect("the shipped cave catalog must load");
    router(AppState {
        catalog: Arc::new(catalog),
        db: pool,
    })
}

/// Sends a request through the router.
async fn send(app: &mut Router, request: Request<Body>) -> Response {
    Service::call(app, request)
        .await
        .expect("the router must not fail")
}

/// Reads a JSON response body.
async fn json_of(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a readable body");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

/// A GET request.
fn get(uri: &str) -> Request<Body> {
    Request::get(uri)
        .body(Body::empty())
        .expect("a valid request")
}

/// A POST request with a JSON body.
fn post_json(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("a valid request")
}

/// The cave ids the shipped catalog serves.
const SAMPLE_CAVE: &str = "bdcff-sample-cave";
const C64_CAVE: &str = "c64-cave-01-level-1";

// ------------------------------------------------------------- GET /caves --

#[tokio::test]
async fn lists_packs_and_caves() {
    let mut app = app().await;
    let response = send(&mut app, get("/api/v1/caves")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    // The shipped catalog: the BDCFF samples + the set-one caves + the classic
    // C64 cave, sorted.
    let pack_ids: Vec<&str> = body["packs"]
        .as_array()
        .expect("packs")
        .iter()
        .map(|pack| pack["packId"].as_str().expect("packId"))
        .collect();
    assert_eq!(pack_ids, ["bdcff", "c64-classic"]);
    // 2 BDCFF samples + 5 BDCFF set-one caves + 16 classic C64 caves at five
    // difficulty levels each.
    assert_eq!(body["caves"].as_array().expect("caves").len(), 87);
}

#[tokio::test]
async fn filters_caves_by_pack() {
    let mut app = app().await;
    // The C64 pack: the sixteen classic caves at five difficulty levels each.
    let response = send(&mut app, get("/api/v1/caves?pack=c64-classic")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["caves"].as_array().expect("caves").len(), 80);
    // The BDCFF pack: the two samples plus the five set-one caves.
    let response = send(&mut app, get("/api/v1/caves?pack=bdcff")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["caves"].as_array().expect("caves").len(), 7);
    // Packs are always listed in full; only the caves are filtered.
    assert_eq!(body["packs"].as_array().expect("packs").len(), 2);
}

#[tokio::test]
async fn rejects_unknown_pack() {
    let mut app = app().await;
    let response = send(&mut app, get("/api/v1/caves?pack=nope")).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
}

// ---------------------------------------------------- GET /caves/{caveId} --

#[tokio::test]
async fn serves_a_full_c64_cave() {
    let mut app = app().await;
    let response = send(&mut app, get(&format!("/api/v1/caves/{C64_CAVE}"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["caveId"], C64_CAVE);
    assert_eq!(body["name"], "Cave A level 1");
    assert_eq!(body["packId"], "c64-classic");
    assert_eq!(body["difficulty"], "easy");
    assert_eq!(body["width"], 40);
    assert_eq!(body["height"], 22);
    assert_eq!(body["diamondsRequired"], 12);
    assert_eq!(body["caveTimeTicks"], 1000);
    assert_eq!(body["seed"], 10);
    assert_eq!(body["source"]["format"], "c64");
    assert_eq!(body["source"]["encoding"], "base64");
    // The payload is the original cave bytes, base64-encoded.
    let bytes = std::fs::read(caves_dir().join("cave-a.c64")).expect("the C64 sample");
    let expected = base64::engine::general_purpose::STANDARD.encode(bytes);
    assert_eq!(body["source"]["payload"], expected);
    assert_eq!(body["physics"]["tickMs"], 150);
    assert_eq!(body["physics"]["pushSuccess"]["numerator"], 7);
    assert_eq!(body["physics"]["pushSuccess"]["denominator"], 8);
    assert_eq!(body["physics"]["magicWallTimeTicks"], 133);
    assert_eq!(body["physics"]["amoeba"]["threshold"]["numerator"], 227);
    assert_eq!(body["physics"]["scoring"]["diamondValue"], 10);
    assert_eq!(body["physics"]["scoring"]["timeBonusPerTick"], 0);
    assert_eq!(body["palette"]["dirt"], "#c06020");
    assert_eq!(body["palette"]["background"], "#101010");
}

#[tokio::test]
async fn serves_a_full_bdcff_cave() {
    let mut app = app().await;
    let response = send(&mut app, get(&format!("/api/v1/caves/{SAMPLE_CAVE}"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["caveId"], SAMPLE_CAVE);
    assert_eq!(body["difficulty"], "normal");
    assert_eq!(body["diamondsRequired"], 1);
    assert_eq!(body["source"]["format"], "bdcff");
    assert_eq!(body["source"]["encoding"], "utf8");
    // The payload is the original BDCFF text, served verbatim.
    let text =
        std::fs::read_to_string(caves_dir().join("bdcff-samples.bdcff")).expect("the BDCFF sample");
    assert_eq!(body["source"]["payload"], text);
}

#[tokio::test]
async fn the_new_set_is_listed_with_expected_metadata() {
    // Pins the set-one caves' ids (derived from their names), difficulties and
    // quotas — a rename would change the id and orphan every saved replay.
    let mut app = app().await;
    let body = json_of(send(&mut app, get("/api/v1/caves")).await).await;
    let caves = body["caves"].as_array().expect("caves");
    let expected = [
        ("bdcff-first-descent", "First Descent", "easy", 3),
        ("bdcff-boulder-alley", "Boulder Alley", "normal", 4),
        ("bdcff-firefly-flats", "Firefly Flats", "hard", 3),
        ("bdcff-shifting-sands", "Shifting Sands", "hard", 4),
        ("bdcff-amoeba-grotto", "Amoeba Grotto", "expert", 4),
    ];
    for (cave_id, name, difficulty, quota) in expected {
        let entry = caves
            .iter()
            .find(|cave| cave["caveId"] == cave_id)
            .unwrap_or_else(|| panic!("the catalog must serve {cave_id}"));
        assert_eq!(entry["name"], name, "{cave_id}");
        assert_eq!(entry["difficulty"], difficulty, "{cave_id}");
        assert_eq!(entry["diamondsRequired"], quota, "{cave_id}");
        assert_eq!(entry["packId"], "bdcff", "{cave_id}");
    }
}

#[tokio::test]
async fn cave_not_found() {
    let mut app = app().await;
    let response = send(&mut app, get("/api/v1/caves/does-not-exist")).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn rejects_oversized_cave_id() {
    let mut app = app().await;
    let id = "x".repeat(129);
    let response = send(&mut app, get(&format!("/api/v1/caves/{id}"))).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

// ------------------------------------------------------------ POST /scores --

/// A replay that completes the sample cave: collect the diamond (tick 0), dig
/// through the dirt (tick 1), step onto the open exit (tick 2).
fn completed_submission() -> Value {
    json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "Rockford",
        "replay": {
            "inputs": [
                {"tick": 0, "input": {"right": true}},
                {"tick": 1, "input": {"right": true}},
                {"tick": 2, "input": {"right": true}},
            ]
        }
    })
}

#[tokio::test]
async fn persists_a_completed_run() {
    let mut app = app().await;
    let response = send(
        &mut app,
        post_json("/api/v1/scores", completed_submission()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = json_of(response).await;
    assert_eq!(body["verified"], true);
    assert_eq!(body["completed"], true);
    assert_eq!(body["caveId"], SAMPLE_CAVE);
    // 10 points for the diamond; the C64/BDCFF caves award no time bonus.
    assert_eq!(body["score"], 10);
    assert_eq!(body["gemsCollected"], 1);
    assert_eq!(body["ticksUsed"], 3);
    // CaveTime 100 s => 666 ticks; 3 used.
    assert_eq!(body["timeRemainingTicks"], 663);
    assert!(Uuid::parse_str(body["scoreId"].as_str().expect("scoreId")).is_ok());
    assert!(chrono::DateTime::parse_from_rfc3339(
        body["submittedAt"].as_str().expect("submittedAt")
    )
    .is_ok());
}

#[tokio::test]
async fn a_submitted_run_reaches_the_leaderboard() {
    let mut app = app().await;
    let submitted = send(
        &mut app,
        post_json("/api/v1/scores", completed_submission()),
    )
    .await;
    assert_eq!(submitted.status(), StatusCode::CREATED);
    let board = json_of(send(&mut app, get(&format!("/api/v1/scores/{SAMPLE_CAVE}"))).await).await;
    let entries = board["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["playerName"], "Rockford");
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[0]["score"], 10);
    assert_eq!(entries[0]["completed"], true);
}

/// The direction flag for one replay input.
fn dir_flag(dir: &str) -> Value {
    match dir {
        "up" => json!({"up": true}),
        "down" => json!({"down": true}),
        "left" => json!({"left": true}),
        "right" => json!({"right": true}),
        _ => panic!("unknown direction {dir}"),
    }
}

/// The inputs for holding one direction from `from` to `to`, inclusive.
fn hold(dir: &'static str, from: u32, to: u32) -> Vec<(u32, &'static str)> {
    (from..=to).map(|tick| (tick, dir)).collect()
}

/// The input flags for one character of the solver's compact run encoding.
fn input_json(ch: char) -> Value {
    match ch {
        'u' => json!({"up": true}),
        'd' => json!({"down": true}),
        'l' => json!({"left": true}),
        'r' => json!({"right": true}),
        'U' => json!({"up": true, "action": true}),
        'D' => json!({"down": true, "action": true}),
        'L' => json!({"left": true, "action": true}),
        'R' => json!({"right": true, "action": true}),
        _ => panic!("unknown run character {ch:?}"),
    }
}

/// Decodes the solver's compact run encoding (see
/// `crates/hogwash-api/examples/solve_cave.rs`) into replay inputs: one
/// character per tick — `u d l r` moves, `U D L R` move+action snaps — with
/// `-` (a wait) omitted, since ticks with no entry hold no input.
fn parse_run(encoding: &str) -> Vec<Value> {
    encoding
        .chars()
        .enumerate()
        .filter(|(_, ch)| *ch != '-')
        .map(|(tick, ch)| json!({"tick": tick, "input": input_json(ch)}))
        .collect()
}

/// One recorded winning run of the shipped BDCFF set: the cave, the inputs,
/// and the outcome the server must compute.
struct SetOneRun {
    cave_id: &'static str,
    inputs: Vec<(u32, &'static str)>,
    score: u32,
    gems: u16,
    ticks: u32,
}

#[tokio::test]
async fn every_cave_in_the_new_set_is_completable() {
    // The playability proof for `caves/bdcff-set-one.bdcff`: every cave in the
    // set is completable through the real, replay-verifying endpoint.
    let runs = [
        SetOneRun {
            cave_id: "bdcff-first-descent",
            inputs: [
                hold("right", 0, 28),
                hold("down", 29, 46),
                hold("right", 47, 54),
            ]
            .concat(),
            score: 30,
            gems: 3,
            ticks: 55,
        },
        SetOneRun {
            cave_id: "bdcff-boulder-alley",
            inputs: hold("right", 0, 36),
            score: 40,
            gems: 4,
            ticks: 37,
        },
        SetOneRun {
            cave_id: "bdcff-firefly-flats",
            inputs: hold("right", 0, 36),
            score: 30,
            gems: 3,
            ticks: 37,
        },
        SetOneRun {
            cave_id: "bdcff-shifting-sands",
            inputs: [hold("down", 0, 17), hold("right", 18, 53)].concat(),
            score: 70,
            gems: 6,
            ticks: 54,
        },
        SetOneRun {
            cave_id: "bdcff-amoeba-grotto",
            inputs: hold("right", 0, 36),
            score: 40,
            gems: 4,
            ticks: 37,
        },
    ];
    let mut app = app().await;
    for run in &runs {
        let body = json!({
            "caveId": run.cave_id,
            "playerName": "Set One",
            "replay": {
                "inputs": run.inputs
                    .iter()
                    .map(|(tick, dir)| json!({"tick": tick, "input": dir_flag(dir)}))
                    .collect::<Vec<_>>()
            }
        });
        let response = send(&mut app, post_json("/api/v1/scores", body)).await;
        assert_eq!(response.status(), StatusCode::CREATED, "{}", run.cave_id);
        let receipt = json_of(response).await;
        assert_eq!(receipt["verified"], true, "{}", run.cave_id);
        assert_eq!(receipt["completed"], true, "{}", run.cave_id);
        assert_eq!(receipt["score"], run.score, "{}", run.cave_id);
        assert_eq!(receipt["gemsCollected"], run.gems, "{}", run.cave_id);
        assert_eq!(receipt["ticksUsed"], run.ticks, "{}", run.cave_id);
        // CaveTime 30 s => 200 ticks; the rest is reported back.
        assert_eq!(
            receipt["timeRemainingTicks"],
            200 - run.ticks,
            "{}",
            run.cave_id
        );
    }
}

/// One recorded winning run of a classic C64 cave, as emitted by
/// the sweeping solver (`crates/hogwash-api/examples/solve_cave.rs`):
/// the cave, the compact run encoding, and the outcome the server
/// must recompute.
struct C64Run {
    cave_id: &'static str,
    encoding: &'static str,
    time_limit: u32,
    score: u32,
    gems: u16,
    ticks: u32,
}

#[tokio::test]
async fn c64_classic_caves_are_completable() {
    // The playability proof for the faithful physics across the
    // C64 catalog: eight classic caves — A, B, C, D, E, F, I, and
    // J — complete through the real, replay-verifying endpoint.
    // Each input sequence was found by the solver's beam search (a
    // sweep over widths, first completion wins) on the fixed
    // engine; the server must recompute the same outcome. The
    // other eight caves ship byte-exact from the original
    // disassembly but are not yet solver-proven — see README.
    let runs = [
        C64Run {
            cave_id: "c64-cave-01-level-1",
            encoding: "urrrrrrrddrrrrrdrrrrdrrruruLddrrrdrrrrrdddLddrrdrRdlllllllullllllLurrrrruRulllllllllllllullllldlllllddllddrDl-rddrrrrrrrrrrrrrrrdrrrrrdrrrrrrdrrrrruuurdrrrr",
            time_limit: 1000,
            score: 165,
            gems: 15,
            ticks: 156,
        },
        C64Run {
            cave_id: "c64-cave-02-level-1",
            encoding: "ruuulllllldlDlLulllllldlllLdDurrurrrrrrrrrrrrrrrrrrrrrurRRldlluullluuuuurrrrrdrrrrrruuudududdddduuluuuddduudllluudddduuluuldudduddduulluluddduuudulluuuurrrrrurrdrdrruuudududddlduuluudddudulluudddulduudlluududdlduululdudddddduddddddddddudddluddduuuuuududddddluluuuudduddddurudruuuuruuuuuuuuuuuuududuldddrddddddddddududdddddlluuuuuddududdrdrrruuuulluuuuuuuuuuuddlruudlllrullluLLdrrrdrdrdddddddddddddlldd",
            time_limit: 1000,
            score: 200,
            gems: 10,
            ticks: 401,
        },
        C64Run {
            cave_id: "c64-cave-03-level-1",
            encoding: "dldLurrddrrdrddrrrrrrrdrdrruuuurrrurrrrrddrrdDurrrddrrdrruurR-luuuurruuuRdddllulllllDLrlullulldlDlldddddDuurdrrrdrddddrdddlDrrrrddrrddrDrurruuRRddlluuluulllllllllulldldlllDLrUrddlDLrrrdrdrrrrddrRuluullluullluulullluuullllluuulluuulLddlldddrd----ddrddrddrrrrddddDuulldlldllllluuullluuudldududururururuuuruururuullLLrrdrrrrrdrddddrrddrdrdrrrrrrrrrrrrdddrrrrdrrdrr",
            time_limit: 1000,
            score: 360,
            gems: 24,
            ticks: 361,
        },
        C64Run {
            cave_id: "c64-cave-04-level-1",
            encoding: "ddrddrdrdrrrrdrluddrrdllrrdrrrrrrdurlluu-dDlddrrururrrrurrrullrdRdrurdrDrrrurdruudruuuuullulluludRddrurdrdddddddddddddddrdrrrrrrr",
            time_limit: 800,
            score: 180,
            gems: 36,
            ticks: 129,
        },
        C64Run {
            cave_id: "c64-cave-05-level-1",
            encoding: "dddddddddrrrrrrrRdddrrdddLDrrrurdrrrluuuurUUddddddddrrrrrrrrrrrrrrrrrrrrrr",
            time_limit: 1000,
            score: 200,
            gems: 4,
            ticks: 74,
        },
        C64Run {
            cave_id: "c64-cave-06-level-1",
            encoding: "rDrrurrruurruuullllurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlu-durdrduRlllrdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurd-urdurruuuuuuRuulll-lurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlullldudrrrrrrrURddlll-dlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlullldudlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdrrrrrrrddRu-------------------------------------------------------------------------uRddllldlurd-rrrRuu-----------------------------------------------------------urRdl----------rdRllldlu-dlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlullldudrrrrrrrdddDlluldlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlulldludlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdlurdrrrrrrrrrrddrrrdddrRurrrrrrdrrrrrrrurrrdrrrrdr",
            time_limit: 1000,
            score: 160,
            gems: 4,
            ticks: 888,
        },
        C64Run {
            cave_id: "c64-cave-09-level-1",
            encoding: "urrrrruuLLrruLRllURllDLruRuuRulllulldllrullllddRuurrrrrrrrrrrrrrdddrDrrddrrDuurLRluurrrdrrddduu-uLrrdrlDuururrRlldllllllllllddlllldldldldddddddrdrdrdrrrdrurrrrrdddlLulLuulllllluuuuuuullllllll",
            time_limit: 1000,
            score: 375,
            gems: 75,
            ticks: 191,
        },
        C64Run {
            cave_id: "c64-cave-10-level-1",
            encoding: "ddddddrrRllllLrruullllLrrrrrrrrRlllluullllllLrrrrrrrrrrrrrlllllllddddllldurrruurrrrrDlllllddlllddddddrrrrrRllllluuuuuududurrruuudllllldududududdduuurrrrruuuurrllddduuudududurrrrrrrrrddrruullllllllllldududurrrrrrrrrdddrrrruulullllllllllllrrrrrrrrrddddduuurruulllllllllllLddddlllllddddddddddrrrrrrrrrRllllllllluuuuuuuuuudududududududududududududududududududurrrrruuuududududududududududududududududududududududududududulllllllrrrrrrrrrrrlllldududududdduuudududdlllllllllrrrrrrrrrddddllldurrruuuullllllllldddddddddddDuuuuuuuuuuudududududududurrrrrrrrruul-lr-----rrrrrrrr-lrrrdddddddrddddddddddddrrrrrrrrrrrrrrrr",
            time_limit: 1000,
            score: 300,
            gems: 12,
            ticks: 608,
        },
    ];
    let mut app = app().await;
    for run in &runs {
        let body = json!({
            "caveId": run.cave_id,
            "playerName": "Beam Solver",
            "replay": {"inputs": parse_run(run.encoding)}
        });
        let response = send(&mut app, post_json("/api/v1/scores", body)).await;
        assert_eq!(response.status(), StatusCode::CREATED, "{}", run.cave_id);
        let receipt = json_of(response).await;
        assert_eq!(receipt["verified"], true, "{}", run.cave_id);
        assert_eq!(receipt["completed"], true, "{}", run.cave_id);
        assert_eq!(receipt["score"], run.score, "{}", run.cave_id);
        assert_eq!(receipt["gemsCollected"], run.gems, "{}", run.cave_id);
        assert_eq!(receipt["ticksUsed"], run.ticks, "{}", run.cave_id);
        // C64 caves award no per-tick time bonus; the rest of
        // the time limit is reported back.
        assert_eq!(
            receipt["timeRemainingTicks"],
            run.time_limit - run.ticks,
            "{}",
            run.cave_id
        );
    }
}

#[tokio::test]
async fn rejects_an_incomplete_run_and_persists_nothing() {
    let mut app = app().await;
    // An empty replay never reaches the exit: the run times out uncompleted.
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "Slowpoke",
        "replay": {"inputs": []}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "replay_invalid");
    // Nothing was persisted: the leaderboard is empty.
    let board = json_of(send(&mut app, get(&format!("/api/v1/scores/{SAMPLE_CAVE}"))).await).await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 0);
}

#[tokio::test]
async fn a_self_destruct_replay_is_rejected_as_incomplete() {
    let mut app = app().await;
    // The abort input detonates the miner on the spot: the run ends
    // uncompleted, so the submission is rejected like any other failed run
    // and nothing is persisted. The flag itself flows through the wire —
    // the server understood `selfDestruct` and replayed the detonation.
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "Abort",
        "replay": {"inputs": [
            {"tick": 0, "input": {"selfDestruct": true}},
        ]}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "replay_invalid");
    let board = json_of(send(&mut app, get(&format!("/api/v1/scores/{SAMPLE_CAVE}"))).await).await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 0);
}

#[tokio::test]
async fn rejects_an_unsorted_replay() {
    let mut app = app().await;
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "Sloppy",
        "replay": {"inputs": [
            {"tick": 5, "input": {"right": true}},
            {"tick": 2, "input": {"right": true}},
        ]}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "replay_invalid");
}

#[tokio::test]
async fn rejects_malformed_json() {
    let mut app = app().await;
    let request = Request::post("/api/v1/scores")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{not json"))
        .expect("a valid request");
    let response = send(&mut app, request).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
}

#[tokio::test]
async fn submit_to_unknown_cave_is_not_found() {
    let mut app = app().await;
    let body = json!({
        "caveId": "no-such-cave",
        "playerName": "Nobody",
        "replay": {"inputs": []}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejects_bad_player_names() {
    let mut app = app().await;
    // Empty name.
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "",
        "replay": {"inputs": []}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    // Name longer than 32 characters.
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "x".repeat(33),
        "replay": {"inputs": []}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_unknown_input_flags() {
    let mut app = app().await;
    // The contract fixes `additionalProperties: false` on InputFlags.
    let body = json!({
        "caveId": SAMPLE_CAVE,
        "playerName": "Strict",
        "replay": {"inputs": [{"tick": 0, "input": {"up": true, "bogus": true}}]}
    });
    let response = send(&mut app, post_json("/api/v1/scores", body)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_wrong_content_type() {
    let mut app = app().await;
    let request = Request::post("/api/v1/scores")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("{}"))
        .expect("a valid request");
    let response = send(&mut app, request).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
}

// -------------------------------------------------- GET /scores/{caveId} --

/// Seeds the database with one score per player on the sample cave.
async fn seed(pool: &sqlx::sqlite::SqlitePool, players: &[(&str, u32)]) {
    seed_cave(pool, SAMPLE_CAVE, players).await;
}

/// Seeds the database with one score per player on one cave.
async fn seed_cave(pool: &sqlx::sqlite::SqlitePool, cave_id: &str, players: &[(&str, u32)]) {
    for (player, score) in players {
        db::insert_score(
            pool,
            &ScoreRow {
                id: Uuid::new_v4().to_string(),
                cave_id: cave_id.to_string(),
                player_name: (*player).to_string(),
                score: *score,
                completed: true,
                gems_collected: 1,
                ticks_used: 3,
                time_remaining_ticks: 663,
                submitted_at: chrono::Utc::now().to_rfc3339(),
            },
        )
        .await
        .expect("seeding the leaderboard");
    }
}

#[tokio::test]
async fn ranks_leaderboard_by_score() {
    let pool = fresh_pool().await;
    seed(&pool, &[("Low", 10), ("High", 999)]).await;
    let mut app = app_with_pool(pool).await;
    let board = json_of(send(&mut app, get(&format!("/api/v1/scores/{SAMPLE_CAVE}"))).await).await;
    let entries = board["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["playerName"], "High");
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[1]["playerName"], "Low");
    assert_eq!(entries[1]["rank"], 2);
}

#[tokio::test]
async fn leaderboard_respects_limit() {
    let pool = fresh_pool().await;
    let players: Vec<(String, u32)> = (0..12).map(|i| (format!("P{i}"), i)).collect();
    let refs: Vec<(&str, u32)> = players.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    seed(&pool, &refs).await;
    let mut app = app_with_pool(pool).await;
    // The default limit is 10.
    let board = json_of(send(&mut app, get(&format!("/api/v1/scores/{SAMPLE_CAVE}"))).await).await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 10);
    // An explicit limit.
    let board = json_of(
        send(
            &mut app,
            get(&format!("/api/v1/scores/{SAMPLE_CAVE}?limit=3")),
        )
        .await,
    )
    .await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 3);
    // Out-of-range and malformed limits are bad requests.
    for bad in ["0", "101", "abc", "-5"] {
        let uri = format!("/api/v1/scores/{SAMPLE_CAVE}?limit={bad}");
        let response = send(&mut app, get(&uri)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "limit={bad}");
    }
}

#[tokio::test]
async fn leaderboard_unknown_cave_is_not_found() {
    let mut app = app().await;
    let response = send(&mut app, get("/api/v1/scores/no-such-cave")).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_of(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

// ------------------------------------------------------- GET /scores (global) --

#[tokio::test]
async fn high_scores_lists_the_global_board() {
    // Scores on two caves: the board spans the whole catalog, best first.
    let pool = fresh_pool().await;
    seed(&pool, &[("Low", 10), ("High", 999)]).await;
    seed_cave(&pool, C64_CAVE, &[("C64 Miner", 500)]).await;
    let mut app = app_with_pool(pool).await;
    let board = json_of(send(&mut app, get("/api/v1/scores")).await).await;
    let entries = board["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[0]["playerName"], "High");
    assert_eq!(entries[0]["score"], 999);
    assert_eq!(entries[0]["caveId"], SAMPLE_CAVE);
    assert_eq!(entries[0]["caveName"], "Sample Cave");
    assert!(
        Uuid::parse_str(entries[0]["scoreId"].as_str().expect("scoreId")).is_ok(),
        "the board carries the score ids so the client can highlight its own row"
    );
    assert_eq!(entries[1]["playerName"], "C64 Miner");
    assert_eq!(entries[1]["caveName"], "Cave A level 1");
    assert_eq!(entries[2]["playerName"], "Low");
    assert_eq!(entries[2]["rank"], 3);
}

#[tokio::test]
async fn high_scores_respects_limit() {
    let pool = fresh_pool().await;
    let players: Vec<(String, u32)> = (0..12).map(|i| (format!("P{i}"), i)).collect();
    let refs: Vec<(&str, u32)> = players.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    seed(&pool, &refs).await;
    let mut app = app_with_pool(pool).await;
    // The default limit is 10.
    let board = json_of(send(&mut app, get("/api/v1/scores")).await).await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 10);
    // An explicit limit.
    let board = json_of(send(&mut app, get("/api/v1/scores?limit=3")).await).await;
    assert_eq!(board["entries"].as_array().expect("entries").len(), 3);
    // Out-of-range and malformed limits are bad requests.
    for bad in ["0", "101", "abc", "-5"] {
        let response = send(&mut app, get(&format!("/api/v1/scores?limit={bad}"))).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "limit={bad}");
    }
}

#[tokio::test]
async fn high_scores_on_an_empty_database_is_an_empty_board() {
    let mut app = app().await;
    let response = send(&mut app, get("/api/v1/scores")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["entries"].as_array().expect("entries").len(), 0);
}

#[tokio::test]
async fn a_high_score_outliving_its_cave_names_itself() {
    // A persisted score whose cave is no longer in the catalog still serves:
    // the cave id is the honest fallback for the name.
    let pool = fresh_pool().await;
    seed_cave(&pool, "gone-cave", &[("Ghost", 42)]).await;
    let mut app = app_with_pool(pool).await;
    let board = json_of(send(&mut app, get("/api/v1/scores")).await).await;
    let entries = board["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["caveId"], "gone-cave");
    assert_eq!(entries[0]["caveName"], "gone-cave");
}
