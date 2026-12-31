#!/usr/bin/env bash
# Build trove-ffi .so libraries for Android (arm64-v8a + x86_64), generate Kotlin
# bindings, and verify 16 KB page alignment. Requires Android NDK r28+.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
  if [ -d "$SDK/ndk/28.2.13676358" ]; then
    NDK="$SDK/ndk/28.2.13676358"
  else
    NDK="$(ls -d "$SDK"/ndk/28.* 2>/dev/null | sort -V | tail -1 || true)"
  fi
fi
[ -n "$NDK" ] && [ -d "$NDK" ] || { echo "Android NDK 28+ not found. Set ANDROID_NDK_HOME." >&2; exit 1; }

case "$(uname -s)" in
  Darwin) HOST_TAG="darwin-x86_64" ;;
  Linux) HOST_TAG="linux-x86_64" ;;
  *) echo "Unsupported host platform $(uname -s)" >&2; exit 1 ;;
esac
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin"
READELF="$TOOLCHAIN/llvm-readelf"
[ -x "$READELF" ] || { echo "llvm-readelf not found in $TOOLCHAIN" >&2; exit 1; }

rustup target add aarch64-linux-android x86_64-linux-android >/dev/null

OUT="$ROOT/build/android"
rm -rf "$OUT"
mkdir -p "$OUT/jniLibs/arm64-v8a" "$OUT/jniLibs/x86_64" "$OUT/kotlin"

build_android() {
  local triple="$1" api="$2" abi="$3" linker="$4"
  local upper
  upper="$(echo "$triple" | tr '[:lower:]-' '[:upper:]_')"
  local clang="$TOOLCHAIN/${linker}-clang"
  [ -x "$clang" ] || { echo "missing NDK linker $clang" >&2; exit 1; }
  echo "Building trove-ffi for $triple ($abi)..."
  env \
    "CARGO_TARGET_${upper}_LINKER=$clang" \
    "CARGO_TARGET_${upper}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384" \
    "CC_${triple//-/_}=$clang" \
    "CXX_${triple//-/_}=$TOOLCHAIN/${linker}-clang++" \
    "AR_${triple//-/_}=$TOOLCHAIN/llvm-ar" \
    "RANLIB_${triple//-/_}=$TOOLCHAIN/llvm-ranlib" \
    cargo build --release -p trove-ffi --locked --target "$triple" >/dev/null
  cp "$ROOT/target/$triple/release/libtrove_ffi.so" "$OUT/jniLibs/$abi/libtrove_ffi.so"
}

build_android aarch64-linux-android 31 arm64-v8a aarch64-linux-android31
build_android x86_64-linux-android 31 x86_64 x86_64-linux-android31

# Generate Kotlin bindings from the host build (bindings are architecture-neutral).
cargo build --release -p trove-ffi --locked >/dev/null
cargo run -q -p trove-ffi --features cli --bin uniffi-bindgen --locked -- \
  generate --no-format --language kotlin --out-dir "$OUT/kotlin" "$ROOT/target/release/libtrove_ffi.dylib" >/dev/null
[ -f "$OUT/kotlin/uniffi/trove_ffi/trove_ffi.kt" ] || { echo "Kotlin bindings missing" >&2; exit 1; }

# Every PT_LOAD segment must be aligned to at least 16 KB (0x4000) for Android
# 15+ 16 KB page-size devices / Play requirements.
for so in "$OUT"/jniLibs/*/libtrove_ffi.so; do
  if "$READELF" -h "$so" | grep -q 'AArch64'; then
    :
  fi
  aligns="$("$READELF" -lW "$so" | awk '$1 == "LOAD" { print $NF }' | sort -u)"
  [ -n "$aligns" ] || { echo "no LOAD segments in $so" >&2; exit 1; }
  for align in $aligns; do
    value=$((align))
    if [ "$value" -lt 16384 ]; then
      echo "16 KB alignment check failed for $so: segment align $align" >&2
      exit 1
    fi
  done
  echo "$(basename "$(dirname "$so")") LOAD alignments: $(echo $aligns | tr '\n' ' ')"
done

# If the Android app exists, drop the fresh bindings and native libraries into it.
APP_SRC="$ROOT/android/app/src/main"
if [ -d "$APP_SRC/java" ]; then
  mkdir -p "$APP_SRC/java/uniffi/trove_ffi" "$APP_SRC/jniLibs/arm64-v8a" "$APP_SRC/jniLibs/x86_64"
  cp "$OUT/kotlin/uniffi/trove_ffi/trove_ffi.kt" "$APP_SRC/java/uniffi/trove_ffi/trove_ffi.kt"
  cp "$OUT/jniLibs/arm64-v8a/libtrove_ffi.so" "$APP_SRC/jniLibs/arm64-v8a/libtrove_ffi.so"
  cp "$OUT/jniLibs/x86_64/libtrove_ffi.so" "$APP_SRC/jniLibs/x86_64/libtrove_ffi.so"
  echo "Synced bindings + jniLibs into android/app/src/main"
fi

echo "Kotlin bindings: $OUT/kotlin/uniffi/trove_ffi/trove_ffi.kt"
echo "ALIGN_OK 16KB"
echo "ANDROID_CORE_OK $OUT"
