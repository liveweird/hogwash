//! The five HTTP handlers of `contracts/openapi.yaml`.
//!
//! Each handler is the API layer's projection of the core domain: it validates
//! the request, calls into [`hogwash_core`], and maps the result (or the
//! failure) onto the contract's wire shapes.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, Request, State},
    http::{header::CONTENT_TYPE, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use hogwash_core::{run_replay, Replay as CoreReplay};
use uuid::Uuid;

use crate::{
    catalog::{CaveEntry, PackInfo},
    db,
    dto::{
        AmoebaParams, Cave, CaveListResponse, CavePack, CaveSourceInfo, CaveSummary, Chance,
        Difficulty, HighScoreEntry, HighScoresResponse, InputFlags, LeaderboardEntry,
        LeaderboardResponse, PaletteHints, PhysicsParams, Replay, ScoreReceipt, ScoreSubmission,
        ScoringParams,
    },
    error::ApiError,
    AppState,
};

/// The maximum accepted submission body size (64 KiB).
const MAX_SUBMISSION_BYTES: usize = 64 * 1024;

/// `GET /api/v1/caves` — list cave packs and caves.
#[utoipa::path(
    get,
    path = "/api/v1/caves",
    tag = "caves",
    operation_id = "listCaves",
    params((
        "pack" = Option<String>, Query,
        description = "Only return caves from this pack id.",
    )),
    responses(
        (status = 200, description = "The cave packs and caves.", body = crate::dto::CaveListResponse),
        (status = 400, description = "The request was malformed or a parameter was invalid.", body = crate::dto::ApiErrorBody),
        (status = 500, description = "Unexpected server error.", body = crate::dto::ApiErrorBody),
    ),
)]
pub async fn list_caves(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<CaveListResponse>, ApiError> {
    let pack = query.get("pack").map(String::as_str);
    if let Some(pack_id) = pack {
        if !state.catalog.has_pack(pack_id) {
            return Err(ApiError::BadRequest(format!("unknown pack: {pack_id}")));
        }
    }
    let caves = state
        .catalog
        .entries(pack)
        .into_iter()
        .map(summary_of)
        .collect();
    let packs = state.catalog.packs().iter().map(pack_of).collect();
    Ok(Json(CaveListResponse { packs, caves }))
}

/// `GET /api/v1/caves/{caveId}` — fetch a full cave definition.
#[utoipa::path(
    get,
    path = "/api/v1/caves/{caveId}",
    tag = "caves",
    operation_id = "getCave",
    params((
        "caveId" = String, Path,
        description = "Stable cave slug, e.g. `c64-cave-a`.",
    )),
    responses(
        (status = 200, description = "The full cave definition.", body = crate::dto::Cave),
        (status = 404, description = "The referenced cave does not exist.", body = crate::dto::ApiErrorBody),
        (status = 500, description = "Unexpected server error.", body = crate::dto::ApiErrorBody),
    ),
)]
pub async fn get_cave(
    State(state): State<AppState>,
    Path(cave_id): Path<String>,
) -> Result<Json<Cave>, ApiError> {
    validate_cave_id(&cave_id)?;
    let entry = state
        .catalog
        .get(&cave_id)
        .ok_or_else(|| ApiError::NotFound(format!("cave not found: {cave_id}")))?;
    Ok(Json(cave_of(entry)))
}

/// `POST /api/v1/scores` — submit a completed run for verification.
///
/// The body is read manually (rather than with the `Json` extractor) so every
/// failure — wrong content type, oversized body, malformed JSON — maps onto
/// the contract's `400`/`ApiError` shape instead of axum's default rejections.
#[utoipa::path(
    post,
    path = "/api/v1/scores",
    tag = "scores",
    operation_id = "submitScore",
    request_body = crate::dto::ScoreSubmission,
    responses(
        (status = 201, description = "Replay verified and persisted.", body = crate::dto::ScoreReceipt),
        (status = 400, description = "The request was malformed or a parameter was invalid.", body = crate::dto::ApiErrorBody),
        (status = 404, description = "The referenced cave does not exist.", body = crate::dto::ApiErrorBody),
        (status = 422, description = "The replay was well-formed but failed verification.", body = crate::dto::ApiErrorBody),
        (status = 500, description = "Unexpected server error.", body = crate::dto::ApiErrorBody),
    ),
)]
pub async fn submit_score(State(state): State<AppState>, request: Request) -> Response {
    // The contract fixes the request body to application/json.
    if !is_json(request.headers()) {
        return ApiError::BadRequest("expected an application/json request body".into())
            .into_response();
    }
    // Read the body with a hard size cap.
    let bytes = match axum::body::to_bytes(request.into_body(), MAX_SUBMISSION_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return ApiError::BadRequest("request body is too large or unreadable".into())
                .into_response();
        }
    };
    // Parse the submission (camelCase; unknown input flags are rejected).
    let submission: ScoreSubmission = match serde_json::from_slice(&bytes) {
        Ok(submission) => submission,
        Err(err) => {
            return ApiError::BadRequest(format!("malformed request body: {err}")).into_response();
        }
    };
    // Validate the fields the contract constrains.
    if let Err(err) = validate_submission(&submission) {
        return err.into_response();
    }
    // The cave must exist.
    let Some(entry) = state.catalog.get(&submission.cave_id) else {
        return ApiError::NotFound(format!("cave not found: {}", submission.cave_id))
            .into_response();
    };
    // Re-run the replay through the deterministic engine.
    let outcome = match run_replay(&entry.definition, &core_replay_of(&submission.replay)) {
        Ok(outcome) => outcome,
        // Structural replay problems (e.g. non-increasing ticks) are
        // verification failures, not malformed requests.
        Err(err) => return ApiError::ReplayInvalid(err.to_string()).into_response(),
    };
    // Only completed runs are persisted.
    if !outcome.completed {
        return ApiError::ReplayInvalid(
            "the replay did not complete the cave (the miner did not reach the open exit)".into(),
        )
        .into_response();
    }
    // Persist the authoritative result.
    let score_id = Uuid::new_v4();
    let now = chrono::Utc::now();
    let row = db::ScoreRow {
        id: score_id.to_string(),
        cave_id: submission.cave_id.clone(),
        player_name: submission.player_name.clone(),
        score: outcome.score,
        completed: true,
        gems_collected: outcome.gems_collected,
        ticks_used: outcome.ticks,
        time_remaining_ticks: entry
            .definition
            .time_limit_ticks
            .saturating_sub(outcome.ticks),
        submitted_at: now.to_rfc3339(),
    };
    if let Err(err) = db::insert_score(&state.db, &row).await {
        // Log the real cause; the wire never leaks internals.
        eprintln!("hogwash-api: failed to persist score: {err}");
        return ApiError::Internal("failed to persist score".into()).into_response();
    }
    let receipt = ScoreReceipt {
        score_id,
        cave_id: row.cave_id,
        verified: true,
        score: row.score,
        completed: row.completed,
        gems_collected: row.gems_collected,
        ticks_used: row.ticks_used,
        time_remaining_ticks: row.time_remaining_ticks,
        submitted_at: now,
    };
    (StatusCode::CREATED, Json(receipt)).into_response()
}

/// `GET /api/v1/scores` — the global high score board.
#[utoipa::path(
    get,
    path = "/api/v1/scores",
    tag = "scores",
    operation_id = "getHighScores",
    params((
        "limit" = Option<u32>, Query,
        description = "Maximum number of entries to return (1-100).",
    )),
    responses(
        (status = 200, description = "The global high score board.", body = crate::dto::HighScoresResponse),
        (status = 400, description = "The request was malformed or a parameter was invalid.", body = crate::dto::ApiErrorBody),
        (status = 500, description = "Unexpected server error.", body = crate::dto::ApiErrorBody),
    ),
)]
pub async fn get_high_scores(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<HighScoresResponse>, ApiError> {
    let limit = limit_from(&query)?;
    let rows = db::top_scores_global(&state.db, limit)
        .await
        .map_err(|err| {
            eprintln!("hogwash-api: high score query failed: {err}");
            ApiError::Internal("failed to read the high score board".into())
        })?;
    let entries = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            // A score that outlived its cave still names itself: the cave id
            // is the honest fallback.
            let cave_name = state
                .catalog
                .get(&row.cave_id)
                .map(|entry| entry.definition.meta.name.clone())
                .unwrap_or_else(|| row.cave_id.clone());
            HighScoreEntry {
                rank: (index + 1) as u32,
                score_id: Uuid::parse_str(&row.id).unwrap_or_default(),
                cave_id: row.cave_id,
                cave_name,
                player_name: row.player_name,
                score: row.score,
                gems_collected: row.gems_collected,
                submitted_at: parse_timestamp(&row.submitted_at),
            }
        })
        .collect();
    Ok(Json(HighScoresResponse { entries }))
}

/// `GET /api/v1/scores/{caveId}` — top verified leaderboard entries.
#[utoipa::path(
    get,
    path = "/api/v1/scores/{caveId}",
    tag = "scores",
    operation_id = "getLeaderboard",
    params(
        (
            "caveId" = String, Path,
            description = "Stable cave slug, e.g. `c64-cave-a`.",
        ),
        (
            "limit" = Option<u32>, Query,
            description = "Maximum number of entries to return (1-100).",
        ),
    ),
    responses(
        (status = 200, description = "The verified leaderboard for the cave.", body = crate::dto::LeaderboardResponse),
        (status = 400, description = "The request was malformed or a parameter was invalid.", body = crate::dto::ApiErrorBody),
        (status = 404, description = "The referenced cave does not exist.", body = crate::dto::ApiErrorBody),
        (status = 500, description = "Unexpected server error.", body = crate::dto::ApiErrorBody),
    ),
)]
pub async fn get_leaderboard(
    State(state): State<AppState>,
    Path(cave_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<LeaderboardResponse>, ApiError> {
    let limit = limit_from(&query)?;
    validate_cave_id(&cave_id)?;
    if state.catalog.get(&cave_id).is_none() {
        return Err(ApiError::NotFound(format!("cave not found: {cave_id}")));
    }
    let rows = db::top_scores(&state.db, &cave_id, limit)
        .await
        .map_err(|err| {
            eprintln!("hogwash-api: leaderboard query failed: {err}");
            ApiError::Internal("failed to read the leaderboard".into())
        })?;
    let entries = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| LeaderboardEntry {
            rank: (index + 1) as u32,
            player_name: row.player_name,
            score: row.score,
            completed: row.completed,
            gems_collected: row.gems_collected,
            submitted_at: parse_timestamp(&row.submitted_at),
        })
        .collect();
    Ok(Json(LeaderboardResponse { cave_id, entries }))
}

// ------------------------------------------------------------- validation --

/// The `limit` query parameter both board endpoints share: 1-100, default 10
/// (the contract's bounds).
fn limit_from(query: &HashMap<String, String>) -> Result<i64, ApiError> {
    match query.get("limit") {
        Some(raw) => {
            let parsed = raw.parse::<i64>().map_err(|_| {
                ApiError::BadRequest(format!("limit must be an integer, got {raw:?}"))
            })?;
            if !(1..=100).contains(&parsed) {
                return Err(ApiError::BadRequest(format!(
                    "limit must be 1-100, got {parsed}"
                )));
            }
            Ok(parsed)
        }
        None => Ok(10),
    }
}

/// The cave id must be 1-128 characters (the contract's `CaveId` parameter).
fn validate_cave_id(cave_id: &str) -> Result<(), ApiError> {
    let length = cave_id.chars().count();
    if !(1..=128).contains(&length) {
        return Err(ApiError::BadRequest(format!(
            "caveId must be 1-128 characters, got {length}"
        )));
    }
    Ok(())
}

/// The submission's constrained fields: caveId (1-128) and playerName (1-32).
fn validate_submission(submission: &ScoreSubmission) -> Result<(), ApiError> {
    validate_cave_id(&submission.cave_id)?;
    let name_length = submission.player_name.chars().count();
    if !(1..=32).contains(&name_length) {
        return Err(ApiError::BadRequest(format!(
            "playerName must be 1-32 characters, got {name_length}"
        )));
    }
    Ok(())
}

/// Whether the request declares an `application/json` content type.
fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        })
}

// ------------------------------------------------------------- projection --

/// The catalog projection of a cave (the list endpoint).
fn summary_of(entry: &CaveEntry) -> CaveSummary {
    let meta = &entry.definition.meta;
    CaveSummary {
        cave_id: meta.id.clone(),
        name: meta.name.clone(),
        pack_id: meta.pack_id.clone(),
        pack_name: meta.pack_name.clone(),
        difficulty: difficulty_of(meta.difficulty),
        source: entry.format,
        width: meta.width,
        height: meta.height,
        diamonds_required: entry.definition.quota,
        par_time_ticks: entry.definition.time_limit_ticks,
    }
}

/// The full cave definition (the detail endpoint).
fn cave_of(entry: &CaveEntry) -> Cave {
    let meta = &entry.definition.meta;
    let physics = &entry.definition.physics;
    let palette = &entry.definition.palette;
    Cave {
        cave_id: meta.id.clone(),
        name: meta.name.clone(),
        pack_id: meta.pack_id.clone(),
        pack_name: meta.pack_name.clone(),
        difficulty: difficulty_of(meta.difficulty),
        width: meta.width,
        height: meta.height,
        diamonds_required: entry.definition.quota,
        cave_time_ticks: entry.definition.time_limit_ticks,
        seed: entry.definition.seed,
        source: CaveSourceInfo {
            format: entry.format,
            encoding: entry.encoding,
            payload: entry.payload.clone(),
        },
        physics: PhysicsParams {
            tick_ms: physics.tick_ms,
            push_success: chance_of(physics.push_success),
            magic_wall_time_ticks: physics.magic_wall_time_ticks,
            amoeba: AmoebaParams {
                slow_growth_prob: chance_of(physics.amoeba.slow_growth_prob),
                fast_growth_prob: chance_of(physics.amoeba.fast_growth_prob),
                fast_growth_after_ticks: physics.amoeba.fast_growth_after_ticks,
                threshold: chance_of(physics.amoeba.threshold),
            },
            scoring: ScoringParams {
                diamond_value: physics.scoring.diamond_value,
                extra_diamond_value: physics.scoring.extra_diamond_value,
                time_bonus_per_tick: physics.scoring.time_bonus_per_tick,
            },
        },
        palette: PaletteHints {
            dirt: palette.dirt.to_hex(),
            gem: palette.gem.to_hex(),
            wall: palette.wall.to_hex(),
            player: palette.player.to_hex(),
            firefly: palette.firefly.to_hex(),
            butterfly: palette.butterfly.to_hex(),
            amoeba: palette.amoeba.to_hex(),
            exit: palette.exit.to_hex(),
            background: palette.background.to_hex(),
        },
    }
}

/// A pack projection.
fn pack_of(pack: &PackInfo) -> CavePack {
    CavePack {
        pack_id: pack.pack_id.clone(),
        name: pack.name.clone(),
        description: pack.description.clone(),
        cave_count: pack.cave_count,
    }
}

/// Maps a core difficulty onto the wire enum.
fn difficulty_of(difficulty: hogwash_core::Difficulty) -> Difficulty {
    match difficulty {
        hogwash_core::Difficulty::Easy => Difficulty::Easy,
        hogwash_core::Difficulty::Normal => Difficulty::Normal,
        hogwash_core::Difficulty::Hard => Difficulty::Hard,
        hogwash_core::Difficulty::Expert => Difficulty::Expert,
    }
}

/// Maps a core chance onto the wire struct.
fn chance_of(chance: hogwash_core::Chance) -> Chance {
    Chance {
        numerator: chance.numerator,
        denominator: chance.denominator,
    }
}

/// Converts a wire replay into the core's replay record.
fn core_replay_of(replay: &Replay) -> CoreReplay {
    CoreReplay::new(
        replay
            .inputs
            .iter()
            .map(|input| hogwash_core::ReplayInput::new(input.tick, core_input_of(&input.input)))
            .collect(),
    )
}

/// Converts wire input flags into the core's input record.
fn core_input_of(input: &InputFlags) -> hogwash_core::InputFlags {
    hogwash_core::InputFlags {
        up: input.up,
        down: input.down,
        left: input.left,
        right: input.right,
        action: input.action,
        self_destruct: input.self_destruct,
    }
}

/// Parses a stored RFC 3339 timestamp; falls back to the epoch if malformed
/// (the database only ever holds what this server wrote).
fn parse_timestamp(text: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|parsed| parsed.with_timezone(&chrono::Utc))
        .unwrap_or_default()
}
