#!/bin/bash
# Test the floating review or highlight surface using fresh assets and a separate app identity.
set -euo pipefail
cd "$(dirname "$0")/.."
stage=$(mktemp -d "${TMPDIR:-/tmp}/hover-review.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
node scripts/build.mjs --stage "$stage"
TAURI_CONFIG=$(node -e 'console.log(JSON.stringify({
  identifier: "app.reflexdesk.reviewcheck",
  build: { frontendDist: require("node:path").resolve(process.argv[1], "dist") }
}))' "$stage")
export TAURI_CONFIG
cd src-rust
if [[ "${1:-}" == --live-overlay ]]; then
    cargo build --offline --locked --features custom-protocol --example overlay_check \
        --message-format=json-render-diagnostics > "$stage/build.jsonl"
    HOVER_LIVE_OVERLAY_CHECK=$(node -e '
      const lines = require("node:fs").readFileSync(process.argv[1], "utf8").trim().split("\n")
      console.log(lines.map(JSON.parse).find(m => m.target?.name === "overlay_check" && m.executable).executable)
    ' "$stage/build.jsonl")
    export HOVER_LIVE_OVERLAY_CHECK
    cargo test --offline --locked --test desktop_control phase13_live_vision -- --ignored --exact --nocapture | tee "$stage/result"
    grep -qx 'Native overlay checks passed' "$stage/result"
    grep -qx 'Live recognition and overlay passed' "$stage/result"
    exit
fi
if [[ "${1:-}" == --overlay ]]; then
    cargo run --offline --locked --features custom-protocol --example overlay_check | tee "$stage/result"
    grep -qx 'Native overlay checks passed' "$stage/result"
    exit
fi
cargo run --offline --locked --features custom-protocol --example review_check -- "$@" | tee "$stage/result"
grep -qx 'Native review checks passed' "$stage/result"
if [[ "${1:-}" == --chrome ]]; then
    grep -qx 'Chrome focus handoff passed' "$stage/result"
fi
