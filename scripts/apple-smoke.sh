#!/usr/bin/env bash
# Compile and run a tiny Swift program against the generated UniFFI bindings and
# the macOS slice of the Rust core. Run scripts/build-apple-core.sh first.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BIND="$ROOT/build/bindings/swift"
LIB="$ROOT/target/aarch64-apple-darwin/release/libtrove_ffi.a"
XCF="$ROOT/build/apple/TroveCore.xcframework"
[ -f "$BIND/trove_ffi.swift" ] || { echo "missing Swift bindings; run scripts/build-apple-core.sh" >&2; exit 1; }
[ -f "$LIB" ] || { echo "missing macOS static library; run scripts/build-apple-core.sh" >&2; exit 1; }
[ -f "$XCF/Info.plist" ] || { echo "missing XCFramework; run scripts/build-apple-core.sh" >&2; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/vault"

cat > "$TMP/main.swift" <<'SWIFT'
import Foundation

let dataDir = CommandLine.arguments[1]
let vault = try TroveVault.create(
    dataDir: dataDir,
    vaultName: "Swift Probe",
    deviceName: "Swift Smoke Mac",
    platform: "macos"
)
let pngName = "Screenshot 2026-12-30 at 10.42.18.png"
let summary = try vault.importBytes(
    displayName: pngName,
    data: Data("swift-ffi-bytes".utf8),
    platform: "macos",
    options: IngestOptions(
        mime: "image/png",
        width: 1179,
        height: 2556,
        hasCameraExif: false,
        durationMs: nil,
        capturedAt: nil
    )
)
guard summary.category == .screenshots else {
    fatalError("expected screenshots, got \(summary.category)")
}
guard summary.tags.contains("screenshot") else {
    fatalError("missing screenshot auto tag: \(summary.tags)")
}
try vault.setTag(contentHash: summary.contentHash, tag: "Design", present: true)
try vault.renameFile(contentHash: summary.contentHash, name: "Renamed by Swift.png")
let reopened = try TroveVault.open(dataDir: dataDir)
guard let file = try reopened.getFile(contentHash: summary.contentHash) else {
    fatalError("file missing after reopen")
}
guard file.name == "Renamed by Swift.png" else { fatalError("rename did not persist") }
guard file.tags.contains("design") else { fatalError("tag did not persist: \(file.tags)") }
guard reopened.listFiles(includeTrashed: false).count == 1 else { fatalError("wrong file count") }
guard reopened.devices().count == 1 else { fatalError("wrong device count") }
print("SWIFT_FFI_OK core=\(vault.coreVersion()) category=\(file.category) tags=\(file.tags.joined(separator: ","))")
SWIFT

# The XCFramework headers folder contains module.modulemap, which lets swiftc
# resolve `import trove_ffiFFI` for the generated Swift wrapper.
swiftc -O \
  -I "$ROOT/build/apple/headers" \
  "$BIND/trove_ffi.swift" "$TMP/main.swift" "$LIB" \
  -o "$TMP/swift-smoke"

"$TMP/swift-smoke" "$TMP/vault"

# Static sanity check on the XCFramework slices.
SLICES="$(ls "$XCF" | tr '\n' ' ')"
echo "XCFRAMEWORK_OK $SLICES"
