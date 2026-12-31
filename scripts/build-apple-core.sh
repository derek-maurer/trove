#!/usr/bin/env bash
# Build TroveCore XCFramework (macOS + iOS device + iOS simulator) and generate
# UniFFI Swift bindings. Requires Xcode + rustup.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGETS=(aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios aarch64-apple-darwin)
rustup target add "${TARGETS[@]}" >/dev/null

OUT="$ROOT/build/apple"
BIND="$ROOT/build/bindings/swift"
rm -rf "$OUT" "$BIND"
mkdir -p "$OUT/headers" "$BIND"

echo "Building host library for bindgen..."
cargo build --release -p trove-ffi --locked >/dev/null

echo "Generating Swift bindings..."
cargo run -q -p trove-ffi --features cli --bin uniffi-bindgen --locked -- \
  generate --language swift --out-dir "$BIND" "$ROOT/target/release/libtrove_ffi.dylib" >/dev/null
cp "$BIND/trove_ffiFFI.h" "$OUT/headers/trove_ffiFFI.h"
cp "$BIND/trove_ffiFFI.modulemap" "$OUT/headers/module.modulemap"

for target in "${TARGETS[@]}"; do
  echo "Building trove-ffi for $target..."
  cargo build --release -p trove-ffi --locked --target "$target" >/dev/null
done

echo "Creating XCFramework..."
# An XCFramework takes one library per platform variant, so lipo the arm64 and
# x86_64 simulator slices into one universal simulator archive first.
mkdir -p "$OUT/sim"
lipo -create \
  "$ROOT/target/aarch64-apple-ios-sim/release/libtrove_ffi.a" \
  "$ROOT/target/x86_64-apple-ios/release/libtrove_ffi.a" \
  -output "$OUT/sim/libtrove_ffi.a"
xcodebuild -create-xcframework \
  -library "$ROOT/target/aarch64-apple-ios/release/libtrove_ffi.a" -headers "$OUT/headers" \
  -library "$OUT/sim/libtrove_ffi.a" -headers "$OUT/headers" \
  -library "$ROOT/target/aarch64-apple-darwin/release/libtrove_ffi.a" -headers "$OUT/headers" \
  -output "$OUT/TroveCore.xcframework" >/dev/null

# Also generate Kotlin bindings for convenience (Android build script regenerates them).
mkdir -p "$ROOT/build/bindings/kotlin"
cargo run -q -p trove-ffi --features cli --bin uniffi-bindgen --locked -- \
  generate --no-format --language kotlin --out-dir "$ROOT/build/bindings/kotlin" "$ROOT/target/release/libtrove_ffi.dylib" >/dev/null

if [ ! -f "$OUT/TroveCore.xcframework/Info.plist" ]; then
  echo "XCFramework was not created" >&2
  exit 1
fi
grep -q 'ios-arm64' "$OUT/TroveCore.xcframework/Info.plist"
grep -q 'ios-arm64_x86_64-simulator' "$OUT/TroveCore.xcframework/Info.plist"
grep -q 'macos-arm64' "$OUT/TroveCore.xcframework/Info.plist"

echo "Swift bindings: $BIND/trove_ffi.swift"
echo "Kotlin bindings: $ROOT/build/bindings/kotlin/uniffi/trove_ffi/trove_ffi.kt"
echo "XCFRAMEWORK_OK $OUT/TroveCore.xcframework"
