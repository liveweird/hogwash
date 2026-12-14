# Hogwash — task runner.
#
# `just --list` shows every target. Targets marked (Phase N) become available
# when that phase lands; running them early will fail by design.

default: help

# Show this help.
help:
    @just --list --unsorted

# Format all Rust code.
fmt:
    cargo fmt --all

# Lint all Rust code; warnings are errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings
    cargo fmt --all -- --check

# Run the full Rust test suite (unit + integration).
test:
    cargo test --workspace

# Run only the deterministic core's unit tests.
test-core:
    cargo test -p hogwash-core

# Validate contracts/openapi.yaml (requires Node.js).
contract-lint:
    npx -y @redocly/cli@latest lint contracts/openapi.yaml

# Build the WASM bridge into web/src/wasm (Phase 4; requires wasm-pack).
wasm-build:
    wasm-pack build crates/hogwash-wasm --target web --out-dir ../../web/src/wasm

# Run the API server locally (Phase 3).
serve:
    cargo run -p hogwash-api

# Start the Vite dev server for the web client (Phase 4).
web-dev:
    cd web && npm run dev

# Run the Playwright E2E smoke tests (Phase 4).
e2e:
    cd web && npm run test:e2e

# Run every quality gate the CI runs (.github/workflows/ci.yml).
ci:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cd web && npm run ci
