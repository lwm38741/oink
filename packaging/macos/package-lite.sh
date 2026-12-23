#!/bin/bash
# Assemble already-built native binaries. Never installs, grants privileges, or signs with a personal certificate.
set -euo pipefail
cd "$(dirname "$0")/../.."
out="${1:?Pass a fresh output directory}"
binaries="${CARGO_TARGET_DIR:-target}/release"
app="$out/KVM Lite.app"
helper="$app/Contents/Helpers/Oink.app"
"${PYTHON:-python3}" packaging/macos/bundle-lite.py "$binaries" "$out"
for bundle in "$helper" "$app"; do
    plutil -lint "$bundle/Contents/Info.plist"
    codesign --force --sign - --timestamp=none "$bundle"
done
codesign --verify --deep --strict --verbose=2 "$app"
ditto -c -k --keepParent "$app" "$out/KVM-Lite-macOS-arm64.zip"
