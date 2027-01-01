#!/bin/bash
# Run the in-process listener and offscreen blur fixtures. No permission dialogs or desktop input.
set -euo pipefail
cd "$(dirname "$0")/.."
stage=$(mktemp -d "${TMPDIR:-/tmp}/hover-listener.XXXXXXXX")
trap 'rm -f -- "$stage/test"; rmdir "$stage"' EXIT
frameworks=()
for name in AppKit CoreGraphics QuartzCore Foundation ApplicationServices Vision ImageIO \
    ScreenCaptureKit CoreMedia CoreVideo VideoToolbox AVFoundation CoreAudio AudioToolbox; do
  frameworks+=(-framework "$name")
done
/usr/bin/clang -fobjc-arc -fblocks -Wall -Wextra -Werror -Wno-deprecated-declarations \
  -mmacosx-version-min=14 "${frameworks[@]}" scripts/input-monitor-test.m -o "$stage/test"
"$stage/test"
/usr/bin/clang -fobjc-arc -framework Cocoa -DHOVER_TEST_DRIFT scripts/fixture-window.m -o "$stage/test"
drift=$("$stage/test" --drift-on-blur 0.03)
test "$drift" = '{"drift":true}'
echo "Offscreen blur removed Downloads once."
