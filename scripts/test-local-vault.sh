#!/bin/bash
# Exercise two app updates and a rejected client with a disposable Keychain item.
set -euo pipefail
cd "$(dirname "$0")/.."
signer="$(python3 scripts/macos-signing.py select)"
[[ "$signer" != "-" ]] || { echo "Vault tests require a signing identity." >&2; exit 1; }
d=$(mktemp -d /private/tmp/hover-vault.XXXXXXXX)
trap 'rm -rf "$d"' EXIT
name="org.hover.fixture.xpc$(uuidgen)"
app="$d/Fixture.app"
mkdir -p "$app/Contents/MacOS"
cat > "$app/Contents/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>HoverVaultClient</key><string>1</string>
<key>CFBundleIdentifier</key><string>$name</string>
<key>CFBundleExecutable</key><string>test</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
cat > "$d/test.c" <<'C'
#include <string.h>
int hover_local_vault(const char *, const char *, char **);
int main(void) {
    char *out = NULL;
    int status = hover_local_vault("fake", BUILD == 1 ? "fake" : BUILD == 3 ? "" : NULL, &out);
    return status != 0 || (BUILD == 2 && (!out || strcmp(out, "fake")));
}
C
for version in 1 2 3; do
  bash scripts/embed-local-vault.sh "$app" "$signer" "$name"
  clang -fobjc-arc -fblocks -framework Security -framework Foundation \
    "-DVAULT_APP=\"$name\"" "-DVAULT_SIGNER=\"$signer\"" -DBUILD=$version \
    src-rust/native/local-vault.m "$d/test.c" -o "$app/Contents/MacOS/test"
  codesign -f --timestamp=none --options runtime -s "$signer" "$app"
  if [[ $version = 2 ]]; then
    plutil -remove HoverVaultClient "$app/Contents/Info.plist"
    codesign -f --timestamp=none --options runtime -s "$signer" "$app"
    if "$app/Contents/MacOS/test"; then echo "Unauthorized read succeeded"; exit 1; fi
    plutil -insert HoverVaultClient -string 1 "$app/Contents/Info.plist"
    codesign -f --timestamp=none --options runtime -s "$signer" "$app"
  fi
  "$app/Contents/MacOS/test"
done
echo "Verified creation, client rejection, cross-build read and deletion."
