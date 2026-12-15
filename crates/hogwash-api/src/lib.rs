//! # hogwash-api
//!
//! The Rust HTTP backend (Axum + Tokio + SQLx/SQLite) that enforces
//! `contracts/openapi.yaml`:
//!
//! - `GET  /api/v1/caves`        — list cave packs and caves,
//! - `GET  /api/v1/caves/{id}`   — full cave definition (payload, physics, palette),
//! - `POST /api/v1/scores`       — submit a run; the server replays it through
//!   `hogwash-core` and persists **only completed runs** (verified
//!   completions reach the leaderboard),
//! - `GET  /api/v1/scores`       — the global high score board: top verified
//!   completions across every cave,
//! - `GET  /api/v1/scores/{id}`  — top verified leaderboard entries for a cave.
//!
//! The server links `hogwash-core` natively so replay verification runs the
//! exact same deterministic physics as the browser WASM build.
//!
//! ## Modules
//!
//! - [`catalog`] — the cave catalog, loaded from source files at startup.
//! - [`db`] — SQLite persistence for verified scores.
//! - [`dto`] — the camelCase wire format (the API's projection of the core).
//! - [`error`] — the API's error surface.
//! - [`handlers`] — the five HTTP handlers.
//! - [`openapi`] — the generated OpenAPI document (drift-tested against the
//!   contract).

pub mod catalog;
pub mod db;
pub mod dto;
pub mod error;
pub mod handlers;
pub mod openapi;

use std::sync::Arc;

use axum::{routing::get, Router};
use sqlx::sqlite::SqlitePool;

use crate::catalog::CaveCatalog;

/// Re-export the deterministic core: the handlers replay submitted runs
/// through these types, and integration tests consume them, so the server and
/// the client share one domain model.
pub use hogwash_core;

/// The shared server state.
#[derive(Clone)]
pub struct AppState {
    /// The cave catalog, loaded once at startup.
    pub catalog: Arc<CaveCatalog>,
    /// The leaderboard database.
    pub db: SqlitePool,
}

/// Builds the router serving `contracts/openapi.yaml`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/caves", get(handlers::list_caves))
        .route("/api/v1/caves/{cave_id}", get(handlers::get_cave))
        .route(
            "/api/v1/scores",
            get(handlers::get_high_scores).post(handlers::submit_score),
        )
        .route("/api/v1/scores/{cave_id}", get(handlers::get_leaderboard))
        .with_state(state)
}
