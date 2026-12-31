#!/usr/bin/env bash
# Build the macOS app and verify its bundle, signature, and sandbox entitlements.
# Optional: MAC_SIGN=release builds the Release configuration with hardened runtime.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CONFIG="Debug"
DERIVED="build/mac"
if [ "${MAC_SIGN:-debug}" = "release" ]; then
  CONFIG="Release"
  DERIVED="build/mac-release"
fi

if [ ! -d apple/Trove.xcodeproj ]; then
  (cd apple && xcodegen generate)
fi

TEAM_ARGS=()
if [ -n "${DEVELOPMENT_TEAM:-}" ]; then
  TEAM_ARGS=(-allowProvisioningUpdates "DEVELOPMENT_TEAM=$DEVELOPMENT_TEAM")
fi
(cd apple && xcodebuild \
  -project Trove.xcodeproj \
  -scheme TroveMac \
  -configuration "$CONFIG" \
  -destination 'platform=macOS' \
  -derivedDataPath "$DERIVED" \
  "${TEAM_ARGS[@]}" \
  build >/dev/null)

APP="$ROOT/apple/$DERIVED/Build/Products/$CONFIG/Trove.app"
[ -d "$APP" ] || { echo "missing built app at $APP" >&2; exit 1; }
[ -f "$APP/Contents/Info.plist" ] || { echo "missing Info.plist" >&2; exit 1; }

BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")"
[ "$BUNDLE_ID" = "com.trove.mac" ] || { echo "unexpected bundle id: $BUNDLE_ID" >&2; exit 1; }

ENTITLEMENTS="$(codesign -d --entitlements :- "$APP" 2>/dev/null || true)"
echo "$ENTITLEMENTS" | grep -q "com.apple.security.app-sandbox" || { echo "missing app-sandbox entitlement" >&2; exit 1; }
echo "$ENTITLEMENTS" | grep -q "com.apple.security.network.client" || { echo "missing network.client entitlement" >&2; exit 1; }
echo "$ENTITLEMENTS" | grep -q "com.apple.security.network.server" || { echo "missing network.server entitlement" >&2; exit 1; }
echo "$ENTITLEMENTS" | grep -q "com.apple.security.files.user-selected.read-write" || { echo "missing user-selected files entitlement" >&2; exit 1; }

if [ "$CONFIG" = "Release" ]; then
  CODESIGN_INFO="$(codesign -dv --verbose=2 "$APP" 2>&1 || true)"
  echo "$CODESIGN_INFO" | grep -q "runtime" || { echo "release build missing hardened runtime" >&2; exit 1; }
  if echo "$ENTITLEMENTS" | grep -q "get-task-allow"; then
    echo "release build should not include get-task-allow" >&2
    exit 1
  fi
fi

echo "MAC_BUILD_OK config=$CONFIG bundle=$BUNDLE_ID app=$APP"
