#!/bin/bash
set -euo pipefail
app=$1
signer=$2
name=$3
shift 3
service="$name.vault"
bundle="$app/Contents/XPCServices/$service.xpc"
mkdir -p "$bundle/Contents/MacOS"
cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$service</string>
<key>CFBundleExecutable</key><string>Hover Local Vault</string>
<key>CFBundlePackageType</key><string>XPC!</string>
<key>CFBundleVersion</key><string>1</string>
<key>XPCService</key><dict><key>JoinExistingSession</key><true/><key>ServiceType</key><string>Application</string></dict>
</dict></plist>
PLIST
clang -O2 -mmacosx-version-min=14.0 -fobjc-arc -fblocks "$@" -framework Foundation -framework Security \
    "-DVAULT_SIGNER=\"$signer\"" "-DVAULT_APP=\"$name\"" -DVAULT_SERVICE \
    "$(dirname "$0")/../src-rust/native/local-vault.m" -o "$bundle/Contents/MacOS/Hover Local Vault"
codesign --force --options runtime --timestamp=none --sign "$signer" "$bundle"
