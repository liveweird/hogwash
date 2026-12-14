#!/usr/bin/env bash
# Brings up the full stack for the Playwright E2E smoke tests:
#
#   - hogwash-api on 127.0.0.1:3000 with a *fresh in-memory* database, so
#     every E2E run starts with an empty leaderboard;
#   - the Vite dev server on 127.0.0.1:5173 (its /api proxy points at the API).
#
# Playwright runs this as its `webServer` command and tears it down again;
# the trap makes sure neither server outlives the other.
set -euo pipefail

cd "$(dirname "$0")/.."

API_PID=""
VITE_PID=""

cleanup() {
  if [ -n "$VITE_PID" ]; then kill "$VITE_PID" 2>/dev/null || true; fi
  if [ -n "$API_PID" ]; then kill "$API_PID" 2>/dev/null || true; fi
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

HOGWASH_DATABASE_URL="sqlite::memory:" cargo run -p hogwash-api &
API_PID=$!

# Wait for the API to answer (the first run may still compile).
for _ in $(seq 1 240); do
  if curl -sf http://127.0.0.1:3000/api/v1/caves >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

cd web
npm run dev -- --host 127.0.0.1 --port 5173 --strictPort &
VITE_PID=$!
wait "$VITE_PID"