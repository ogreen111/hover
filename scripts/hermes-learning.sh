#!/bin/bash
# Optional Phase 22B check. Each invocation starts a new process.
set -euo pipefail
cd "$(dirname "$0")/../src-rust"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
work=$(cd "$work" && pwd -P)
revision=c98e35b56dda6fa0adb2e53a305ca515446567bd
mkdir "$work"/{hermes,owner,other,hover,client}
curl -fsSL "https://github.com/NousResearch/hermes-agent/archive/$revision.tar.gz" |
    tar -xz -C "$work/hermes" --strip-components=1
uv venv --python 3.14 "$work/venv"
python="$work/venv/bin/python"
uv pip install -q --python "$python" -e "$work/hermes"

script="$PWD/../scripts/hermes-learning.py"
skill() (
    cd "$work/$1"
    env -i HOME="$PWD" HERMES_HOME="$PWD/profile" PATH=/usr/bin:/bin \
        "$python" -I "$script" "$2"
)
delivery() {
    LEARNING_DIR="$work/$1" LEARNING_STAGE="$2" LEARNING_GOAL="${3:-}" \
        cargo test --locked --no-default-features --test hermes_learning -- --ignored --nocapture
}

delivery hover save
skill owner create < "$work/hover/example"
skill other absent
delivery hover workflow
goal=$(skill owner recall)
delivery client skill "$goal"
skill owner delete
skill owner absent
echo "Passed: workflow and skill replay, local review, profile isolation and deletion."
