//! # hogwash-wasm (Phase 4 — stub)
//!
//! Thin `wasm-bindgen` bridge over [`hogwash_core`]. It will expose a
//! `GameSession` to the browser with:
//!
//! - `step()` — advance one logic tick,
//! - `apply_input(InputFlags)` — queue the next tick's input,
//! - `snapshot()` — export a full [`hogwash_core::event::Snapshot`],
//! - `delta_events()` — export the per-tick [`hogwash_core::event::DeltaEvent`]
//!   stream for the renderer.
//!
//! The bridge is intentionally thin: all physics, cave decoding and replay
//! logic stay in `hogwash-core` (the single source of truth). The Three.js
//! client in `web/` consumes the WASM module.
//!
//! This crate is a placeholder in Phase 1 so the Cargo workspace resolves; the
//! implementation lands in Phase 4 alongside the `web/` client and Playwright
//! E2E tests.

/// Re-export the deterministic core. The bridge forwards to these types and
/// the JS client consumes the same domain through the WASM boundary, so a
/// single `hogwash_wasm::hogwash_core` import gets the full domain model.
pub use hogwash_core;
