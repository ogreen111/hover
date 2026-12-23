#!/bin/bash
# Compare the exact production commit with the newest stable upstream release.
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(git remote get-url origin)" = https://github.com/promptadvisers/hover.git
test "$(git remote get-url fork)" = https://github.com/ogreen111/hover.git
tag=$(gh api repos/promptadvisers/hover/releases/latest --jq .tag_name)
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
git fetch --no-tags origin refs/heads/main:refs/remotes/origin/main "refs/tags/$tag:refs/tags/$tag"
git fetch --no-tags fork main
release=$(git rev-parse "$tag^{commit}")
git merge-base --is-ancestor "$release" origin/main
git merge-base --is-ancestor fork/main origin/main
if [[ ${1:-} == --verify-development ]]; then
  base=$(git rev-parse development)
else
  git fetch --no-tags fork custom development upstream-test
  base=$(git rev-parse fork/custom)
  test "$(git rev-parse custom)" = "$base" || { echo 'Local custom differs from fork. Review first.'; exit 1; }
fi
echo "Release $tag $release against custom $base"
if git merge-base --is-ancestor "$release" "$base" && [[ -z ${1:-} ]]; then
  echo 'Release already included.'
  exit 0
fi
# Refuse conflicts. No checkout, index changes, publication or installation.
tree=$(git merge-tree --write-tree "$base" "$release") || { echo "$tree"; exit 1; }
candidate=$base
if [[ $(git rev-parse "$base^{tree}") != "$tree" ]]; then
  if [[ $(git show -s --format='%T %P' upstream-test) == "$tree $base $release" ]]; then
    candidate=$(git rev-parse upstream-test)
  else
    candidate=$(git commit-tree "$tree" -p "$base" -p "$release" -m "Test Hover $tag with custom integrations")
  fi
fi
if [[ ${1:-} != --verify-development ]]; then
  git merge-base --is-ancestor upstream-test "$candidate" || { echo 'Review existing test branch first.'; exit 1; }
  git branch -f upstream-test "$candidate"
fi
echo "Testing candidate $candidate"
work=$(mktemp -d "${TMPDIR:-/tmp}/hover-test.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
git archive "$candidate" | tar -xf - -C "$work"
cd "$work"
unset HOVER_WEATHER_PLACE HOVER_WEATHER_LAT HOVER_WEATHER_LON HOVER_READONLY_MCP_URL HOVER_READONLY_MCP_TOOLS
# The CLI fixtures provide their own temporary HOME and derive their data directory from it.
unset HOVER_DATA_DIR HOVER_ENV_FILE
npm ci --ignore-scripts --no-audit --no-fund
npm run build
npm test
cargo fmt --manifest-path src-rust/Cargo.toml --check
cargo test --offline --locked --manifest-path src-rust/Cargo.toml
cargo build --offline --locked --manifest-path src-rust/Cargo.toml
echo "Candidate passed $tag $candidate"
