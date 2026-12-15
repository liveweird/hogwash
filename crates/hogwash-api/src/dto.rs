//! The wire format: the camelCase JSON types of `contracts/openapi.yaml`.
//!
//! The core domain ([`hogwash_core`]) is snake_case and pure; these DTOs are
//! the API's projection of it — the only place the two worlds meet. Every type
//! here derives [`utoipa::ToSchema`] so the generated OpenAPI document (see
//! [`crate::openapi`]) can be drift-tested against the contract.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

// --------------------------------------------------------------------- caves

/// `GET /api/v1/caves` response.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaveListResponse {
    /// Every cave pack.
    pub packs: Vec<CavePack>,
    /// Every cave, or the ones from the filtered pack.
    pub caves: Vec<CaveSummary>,
}

/// A cave pack.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CavePack {
    /// Stable pack slug.
    pub pack_id: String,
    /// Human-readable pack name.
    pub name: String,
    /// Optional pack blurb.
    pub description: Option<String>,
    /// Number of caves in the pack.
    pub cave_count: u32,
}

/// The catalog projection of a cave (the list endpoint).
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaveSummary {
    /// Stable cave slug.
    pub cave_id: String,
    /// Display name.
    pub name: String,
    /// The pack this cave belongs to.
    pub pack_id: String,
    /// Human-readable pack name.
    pub pack_name: String,
    /// Difficulty classification.
    pub difficulty: Difficulty,
    /// How the cave was authored.
    pub source: CaveSourceFormat,
    /// Grid width in columns.
    pub width: u16,
    /// Grid height in rows.
    pub height: u16,
    /// Diamonds that open the exit.
    pub diamonds_required: u16,
    /// Total run time in logic ticks (par time).
    pub par_time_ticks: u32,
}

/// The full cave definition the engine runs from.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cave {
    /// Stable cave slug.
    pub cave_id: String,
    /// Display name.
    pub name: String,
    /// The pack this cave belongs to.
    pub pack_id: String,
    /// Human-readable pack name.
    pub pack_name: String,
    /// Difficulty classification.
    pub difficulty: Difficulty,
    /// Grid width in columns.
    pub width: u16,
    /// Grid height in rows.
    pub height: u16,
    /// Diamonds that open the exit.
    pub diamonds_required: u16,
    /// Total run time in logic ticks.
    pub cave_time_ticks: u32,
    /// Deterministic seed the in-run PRNG is derived from.
    pub seed: u16,
    /// The cave's source payload.
    pub source: CaveSourceInfo,
    /// Physics and rules tuning the engine runs the cave with.
    pub physics: PhysicsParams,
    /// Renderer colour hints.
    pub palette: PaletteHints,
}

/// The cave's source: how it was authored and its original bytes.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaveSourceInfo {
    /// How the cave was authored.
    pub format: CaveSourceFormat,
    /// How the payload is encoded on the wire.
    pub encoding: SourceEncoding,
    /// The original cave source (BDCFF text or base64 C64 bytes).
    pub payload: String,
}

/// Classification of a cave's difficulty.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    /// Gentle, forgiving layouts.
    Easy,
    /// The classic default.
    Normal,
    /// Demanding layouts.
    Hard,
    /// Expert-only layouts.
    Expert,
}

/// How the cave was authored.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum CaveSourceFormat {
    /// The Boulder Dash Common File Format (text).
    Bdcff,
    /// The original C64 procedural cave byte definition.
    C64,
}

/// How the cave payload is encoded on the wire.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SourceEncoding {
    /// UTF-8 text (BDCFF).
    Utf8,
    /// Base64 (raw C64 cave bytes).
    Base64,
}

/// A deterministic rational probability.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Chance {
    /// Successful outcomes.
    pub numerator: u16,
    /// Total equally-likely outcomes.
    pub denominator: u16,
}

/// Amoeba colony growth tuning.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AmoebaParams {
    /// Probability a colony cell grows slowly.
    pub slow_growth_prob: Chance,
    /// Probability a colony cell grows fast.
    pub fast_growth_prob: Chance,
    /// Tick at which the colony switches to fast growth.
    pub fast_growth_after_ticks: u32,
    /// Probability an enclosed colony dissolves.
    pub threshold: Chance,
}

/// Scoring tuning.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScoringParams {
    /// Points per diamond collected within the quota.
    pub diamond_value: u32,
    /// Points per diamond collected after the quota is met.
    pub extra_diamond_value: u32,
    /// Points awarded per remaining tick on completion.
    pub time_bonus_per_tick: u32,
}

/// Physics and rules tuning the engine runs a cave with.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PhysicsParams {
    /// Milliseconds of wall-clock time per logic tick.
    pub tick_ms: u32,
    /// Probability a pushed boulder actually moves.
    pub push_success: Chance,
    /// Ticks a magic wall stays active for; 0 disables it.
    pub magic_wall_time_ticks: u32,
    /// Amoeba colony growth tuning.
    pub amoeba: AmoebaParams,
    /// Scoring tuning.
    pub scoring: ScoringParams,
}

/// Renderer colour hints (`#rrggbb`).
#[derive(Serialize, ToSchema, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PaletteHints {
    /// Diggable earth.
    pub dirt: String,
    /// Diamonds / gems.
    pub gem: String,
    /// Walls (brick / steel / magic).
    pub wall: String,
    /// The miner.
    pub player: String,
    /// Fireflies.
    pub firefly: String,
    /// Butterflies.
    pub butterfly: String,
    /// The amoeba colony.
    pub amoeba: String,
    /// The exit.
    pub exit: String,
    /// Background / void.
    pub background: String,
}

// -------------------------------------------------------------------- scores

/// `POST /api/v1/scores` request body.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScoreSubmission {
    /// The cave the run was played on.
    pub cave_id: String,
    /// The miner's name.
    pub player_name: String,
    /// The recorded run.
    pub replay: Replay,
}

/// A complete run recording: inputs in tick order.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    /// The recorded inputs, in tick order.
    pub inputs: Vec<ReplayInput>,
}

/// One recorded input, applied at exactly `tick`.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplayInput {
    /// The 0-based logic tick this input applies to.
    pub tick: u32,
    /// The input held on that tick.
    pub input: InputFlags,
}

/// One tick's worth of player input.
///
/// The contract fixes `additionalProperties: false`, so unknown fields are
/// rejected ([`serde(deny_unknown_fields)`]) rather than ignored.
#[derive(Deserialize, ToSchema, Default, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct InputFlags {
    /// Move up.
    pub up: bool,
    /// Move down.
    pub down: bool,
    /// Move left.
    pub left: bool,
    /// Move right.
    pub right: bool,
    /// The action / fire button: enables snapping with a direction.
    pub action: bool,
    /// The abort button: the manual self-destruct — the miner detonates in
    /// place and the run ends, whatever else the tick holds.
    pub self_destruct: bool,
}

/// `POST /api/v1/scores` response.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScoreReceipt {
    /// The persisted score's id.
    pub score_id: uuid::Uuid,
    /// The cave the run was played on.
    pub cave_id: String,
    /// Always `true` — unverified runs are rejected and never persisted.
    pub verified: bool,
    /// The authoritative score the server computed.
    pub score: u32,
    /// Whether the miner reached the open exit (always `true` here).
    pub completed: bool,
    /// Diamonds collected.
    pub gems_collected: u16,
    /// Logic ticks the run lasted.
    pub ticks_used: u32,
    /// Logic ticks remaining when the run ended.
    pub time_remaining_ticks: u32,
    /// When the score was persisted (RFC 3339).
    pub submitted_at: chrono::DateTime<chrono::Utc>,
}

/// `GET /api/v1/scores/{caveId}` response.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardResponse {
    /// The cave the leaderboard belongs to.
    pub cave_id: String,
    /// The verified entries, best first.
    pub entries: Vec<LeaderboardEntry>,
}

/// One verified leaderboard entry.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardEntry {
    /// 1-based rank.
    pub rank: u32,
    /// The miner's name.
    pub player_name: String,
    /// The authoritative score.
    pub score: u32,
    /// Whether the miner reached the open exit.
    pub completed: bool,
    /// Diamonds collected.
    pub gems_collected: u16,
    /// When the score was submitted (RFC 3339).
    pub submitted_at: chrono::DateTime<chrono::Utc>,
}

/// `GET /api/v1/scores` response — the global high score board.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HighScoresResponse {
    /// The verified entries, best first, across every cave.
    pub entries: Vec<HighScoreEntry>,
}

/// One verified completion on the global high score board.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HighScoreEntry {
    /// 1-based rank.
    pub rank: u32,
    /// The score's id — the client highlights the row of the run that just
    /// ended with it.
    pub score_id: uuid::Uuid,
    /// The cave the run was played on.
    pub cave_id: String,
    /// The cave's display name; the cave id when the cave is gone.
    pub cave_name: String,
    /// The miner's name (arcade initials on the client).
    pub player_name: String,
    /// The authoritative score.
    pub score: u32,
    /// Diamonds collected.
    pub gems_collected: u16,
    /// When the score was submitted (RFC 3339).
    pub submitted_at: chrono::DateTime<chrono::Utc>,
}

// -------------------------------------------------------------------- errors

/// A stable machine-readable error code.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request was malformed or a parameter was invalid.
    BadRequest,
    /// The referenced cave does not exist.
    NotFound,
    /// The replay was well-formed but failed verification.
    ReplayInvalid,
    /// Unexpected server error.
    Internal,
}

/// The wire error body.
///
/// Registered as the `ApiError` component so the generated OpenAPI matches the
/// contract (the Rust enum in [`crate::error`] is the internal counterpart and
/// is never serialised directly).
#[derive(Serialize, ToSchema)]
#[schema(as = ApiError)]
pub struct ApiErrorBody {
    /// The error detail.
    pub error: ErrorDetail,
}

/// The error detail inside [`ApiErrorBody`].
#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    /// The stable machine-readable error code.
    pub code: ErrorCode,
    /// Human-readable explanation (never leaks internals).
    pub message: String,
    /// Optional structured context (e.g. which tick diverged).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Object)]
    pub details: Option<serde_json::Value>,
}
