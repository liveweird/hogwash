//! The OpenAPI document generated from the handlers and DTOs.
//!
//! This is *not* served at runtime — `contracts/openapi.yaml` is the source of
//! truth. The generated document exists so the contract-drift test can prove
//! the Rust server types still agree with the contract.

use utoipa::OpenApi;

use crate::{dto, handlers};

/// The OpenAPI document generated from the handlers and DTOs.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Hogwash API",
        version = "0.4.0",
        description = "Deterministic Boulder Dash re-creation \u{2014} cave catalog and replay-verified leaderboards.",
        license(name = "MIT OR Apache-2.0"),
    ),
    servers((
        url = "http://localhost:3000",
        description = "Local development (hogwash-api)",
    )),
    tags(
        (name = "caves", description = "Cave catalog and full cave definitions."),
        (name = "scores", description = "Replay submission and verified leaderboards."),
    ),
    paths(
        handlers::list_caves,
        handlers::get_cave,
        handlers::submit_score,
        handlers::get_high_scores,
        handlers::get_leaderboard,
    ),
    components(schemas(
        dto::CaveListResponse,
        dto::CavePack,
        dto::CaveSummary,
        dto::Cave,
        dto::CaveSourceInfo,
        dto::Difficulty,
        dto::CaveSourceFormat,
        dto::SourceEncoding,
        dto::Chance,
        dto::AmoebaParams,
        dto::ScoringParams,
        dto::PhysicsParams,
        dto::PaletteHints,
        dto::ScoreSubmission,
        dto::Replay,
        dto::ReplayInput,
        dto::InputFlags,
        dto::ScoreReceipt,
        dto::LeaderboardResponse,
        dto::LeaderboardEntry,
        dto::HighScoresResponse,
        dto::HighScoreEntry,
        dto::ErrorCode,
        dto::ApiErrorBody,
    )),
)]
pub struct ApiDoc;
