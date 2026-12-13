//! # hogwash-api (Phase 3 — stub)
//!
//! Rust HTTP backend (Axum + Tokio + SQLx/SQLite) that enforces
//! `contracts/openapi.yaml`:
//!
//! - `GET  /api/v1/caves`        — list cave packs and caves,
//! - `GET  /api/v1/caves/{id}`   — full cave definition (payload, physics, palette),
//! - `POST /api/v1/scores`       — submit a run; the server replays `replayInputs`
//!   through `hogwash-core` and verifies the score before persisting,
//! - `GET  /api/v1/scores/{id}`  — top verified leaderboard entries for a cave.
//!
//! The server links `hogwash-core` natively so replay verification runs the
//! exact same deterministic physics as the browser WASM build.
//!
//! This crate is a placeholder in Phase 1 so the Cargo workspace resolves; the
//! implementation lands in Phase 3 with integration tests.

/// Re-export the deterministic core. Handlers replay submitted runs through
/// these types and integration tests consume them, so the server and the
/// client share one domain model.
pub use hogwash_core;
