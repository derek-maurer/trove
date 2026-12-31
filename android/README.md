# Trove for Android

Native Kotlin + Jetpack Compose (Material 3) client. Package `dev.trove.app`, minSdk 31, compile/target SDK 37.

## What works

- **Onboarding / pairing:** tap **Scan QR code** and point the camera at the QR on Hub → Devices → Create pairing code (or paste the `trove-pair:v3:…` text code); approve the phone in the Hub's **Waiting for approval** list. Hub-less: on another device open **Devices → Pair nearby device (no Hub)** and scan/paste its `trove-pair:v4:…` LAN code — both sides show a 6-digit safety code, the inviter approves the request, and the phone joins the vault, receives the signed trust bundle, and syncs directly over LAN. Scanner uses CameraX + ZXing (no Play Services), handles rotated frames, and accepts legacy `v2` hex codes too.
- **Library:** syncs the ledger + allowed blobs from the Hub via the shared Rust core (`syncVaultWithHub`), shows the 2-column card grid with real image thumbnails (for local images), category badges, tags, stars, and "On Hub" markers for metadata-only files.
- **Devices:** Hub connection + sync status, Sync now, vault/device info, trusted-device list, Nearby (LAN) card.
- **Settings:** storage/backup note, sharing hint, version/core info.
- **File detail sheet:** large content-first preview (images with EXIF orientation; inline text for `.txt`/`.md` notes), collapsed Details, Rename, Category picker (Auto/manual), Pin/Unpin, No auto-fetch toggle, Remove local copy, Share / Open in… via FileProvider, Star/Trash. The share target accepts files, images, movies, plain text and links (links become Markdown link notes, other text `.txt` notes).
- **Background sync:** WorkManager unique periodic sync (~15 min, network-connected, exponential backoff) scheduled after pairing/adoption and cancelled on re-pair; foreground refresh reopens the vault to show changes.
- **Nearby (LAN) sync:** Devices tab card with Discoverable switch (`NsdManager` advertisement `_trove._tcp.` + FFI listener on port 47820 + Noise TCP sync), discovered trusted same-vault peers with Sync buttons, and manual device + `ip:port` fallback. Declares and requests `ACCESS_LOCAL_NETWORK` on Android 17+ before mDNS/TCP use.
- Data lives in the app-private `files/trove` directory; Android cloud backup/device transfer is disabled/excluded.

## Build

```sh
# from repo root: builds Rust core for arm64-v8a + x86_64, 16 KB aligned,
# generates Kotlin bindings and copies .so + .kt into the app
bash scripts/build-android-core.sh

cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

The debug APK is ~73 MB because Compose debug tooling and JNA include all ABIs; release/minified builds will be much smaller.

## Architecture

- `TroveRepository` wraps the UniFFI-generated `TroveVault` (local vault ops) and the top-level async functions `pairWithHub` / `syncVaultWithHub` / `vaultExists` / `hubUrlForVault`.
- `TroveViewModel` owns a `TroveVault` handle. Sync runs in its own Rust session against the same data directory, so `refresh()` reopens the vault before listing files/devices (otherwise the in-memory handle is stale). A `reload()`/subscription API in `TroveVault` would remove this workaround.
- `TroveApp.kt` holds the Compose screens; `ShareActivity` handles incoming share intents.
- JNA (`net.java.dev.jna:jna:5.19.1@aar`) loads `libtrove_ffi.so` from `jniLibs`.

## Verified on emulator (2026-12-30)

- `emulator-5556` (arm64, API 35): installed, launched, paired with live `https://hub.example.com` via code + admin approval, synced the two Hub test screenshots, showed real thumbnails/tags, and imported `nui-demo.png` through the share target with "Saved and synced to your Hub."
- QR scanner opens with CameraX preview, scan frame, and hint; `QrScannerTest` decodes a dense `trove-pair:v3:` QR (780 chars) in 0/90/180/270-degree frames and returns null for blanks.
- Logcat showed no crashes or `UnsatisfiedLinkError`.

## Physical phone status

- APK installed on the Android test phone (Android 17 / API 37) over wireless adb. App data was cleared so the phone sits on the QR onboarding screen; camera permission was pre-granted. Unlock the phone, open Hub → Devices → **Create pairing code**, tap **Scan QR code** in Trove, scan the QR, then approve “Samsung the Android test phone” on the Hub.
- Note: the prior test pairing of this phone (before data clear) remains in the Hub device list until revocation UI exists; the new scan pairs a fresh device identity with the same model name.

## Not yet built

- Direct Share targets / Quick Settings tile; manual pin/on-demand controls; rename/manual-category editing in the UI.
- Background WorkManager sync and foreground-service handling for large shares.
- Release signing, minify rules verification, and Play packaging; physical-device install (`SM_F976U` was not connected to adb at build time).
- Existing-standalone-vault adoption into a Hub.
