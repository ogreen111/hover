#!/bin/bash
# Optional integration check. Keep Hermes and its dependencies outside Hover.
set -euo pipefail
cd "$(dirname "$0")/../src-rust"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
revision=c98e35b56dda6fa0adb2e53a305ca515446567bd
mkdir "$work/hermes"
curl -fsSL "https://github.com/NousResearch/hermes-agent/archive/$revision.tar.gz" |
    tar -xz -C "$work/hermes" --strip-components=1
uv venv --python 3.14 "$work/venv"
export HERMES_TEST_PYTHON="$work/venv/bin/python"
uv pip install --python "$HERMES_TEST_PYTHON" -e "$work/hermes[mcp]"
cargo test --locked --no-default-features --test loop hermes::safety_review -- --ignored --exact --nocapture
