#!/bin/sh
# Sign a local Quickwatch build with the app's own certificate, like CI does,
# so macOS treats it as the same app (no keychain password prompt).
#   scripts/sign-local.sh path/to/Quickwatch.app
# The signing keychain is added to the search list only for the signing,
# then removed again.
set -eu
APP="$1"
KC="$HOME/Library/Keychains/quickwatch-signing.keychain-db"
ID="62ECC72980A24F84C37C62578C89B5FD8DD0B31A"
KCPW=$(security find-generic-password -l "Quickwatch signing keychain password" -w)
ORIG=$(security list-keychains -d user | tr -d '"' | xargs)
cleanup() { security list-keychains -d user -s $ORIG; }
trap cleanup EXIT
security unlock-keychain -p "$KCPW" "$KC"
security list-keychains -d user -s $ORIG "$KC"
codesign --force --deep --options runtime --timestamp=none --keychain "$KC" -s "$ID" "$APP"
codesign -dv "$APP" 2>&1 | grep -E "Authority|Identifier=" || true
