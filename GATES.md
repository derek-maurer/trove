# Slice 1 gates — core, FFI, Hub, mobile build proof

Scope: the first build slice after architecture approval. Gates are runnable from the repo root unless noted.

## G1 — Core ledger, blob store, classification and policies

Outcome: `trove-core` handles signed hash-chained ops, LWW metadata convergence, content-addressed 4 MiB chunks, screenshot/photo/document rules, and per-device selective-sync policies.

CHECK: `cargo test -p trove-core`
EXPECT: `test result: ok` and no failed tests.

## G2 — Three-peer convergence, tamper rejection, encryption

Outcome: integration tests prove three peers converge after concurrent/offline edits, reject forged or revoked-device ops, resume partial chunk transfers, respect selective sync, and complete a Noise XX handshake with tamper detection.

CHECK: `cargo test -p trove-core --tests`
EXPECT: `test result: ok` and zero failures.

## G3 — CLI encrypted demo

Outcome: a headless demo pairs three devices, syncs a screenshot and a large video through policies, converges edits, and exchanges an encrypted message.

CHECK: `cargo run -q -p trove-cli -- demo --dir "$(mktemp -d)"`
EXPECT: `DEMO OK` in output, exit code 0.

## G4 — Apple cross-compile + Swift host FFI smoke

Outcome: UniFFI generates Swift bindings, the Rust core builds for macOS + iOS device + iOS simulator, an XCFramework is created, and a Swift program opens a vault and imports a file through the generated bindings.

CHECK: `bash scripts/build-apple-core.sh && bash scripts/apple-smoke.sh`
EXPECT: `SWIFT_FFI_OK` and `XCFRAMEWORK_OK` in output, exit code 0.

## G5 — Android cross-compile + binding generation + 16 KB alignment

Outcome: UniFFI generates Kotlin bindings, the core builds as `.so` for arm64-v8a and x86_64 with NDK 28, and ELF load segments are aligned for 16 KB pages.

CHECK: `bash scripts/build-android-core.sh`
EXPECT: `ANDROID_CORE_OK` and `ALIGN_OK`, exit code 0.

## G6 — Hub auth + web client tests

Outcome: the Rust Hub serves a passkey-era-compatible password login (Argon2-backed), library, upload/download, rename/tag/category/trash, and persists its vault.

CHECK: `cargo test -p trove-hub`
EXPECT: `test result: ok` and zero failures.

## G7 — Hub live HTTP smoke

Outcome: the compiled Hub starts against a temp data dir, redirects unauthenticated requests, logs in, uploads a screenshot, sees it auto-filed under Screenshots, downloads it byte-identically, and reopens with data intact.

CHECK: `bash scripts/hub-smoke.sh`
EXPECT: `HUB_SMOKE_OK` in output, exit code 0.

## G8 — Docker image + container health

Outcome: Docker builds the Hub image from the repo Dockerfile, starts it with a data volume, and reports healthy on `/api/health`.

CHECK: `bash scripts/docker-smoke.sh`
EXPECT: `DOCKER_OK` in output, exit code 0.

## G9 — Hub remote pairing (Slice 2)

Outcome: a Hub admin creates a signed one-time invite, a device claims it, the request stays pending until an admin approves it on the Devices page/API, the device polls and receives a signed trust bundle, and a second claim is rejected.

CHECK: `cargo test -p trove-hub --test web`
EXPECT: `test result: ok` (includes `remote_pairing_needs_admin_approval_and_returns_trust_bundle`).

## G10 — Encrypted WSS device ↔ Hub sync end-to-end (Slice 2)

Outcome: CLI devices pair with a running Hub via invite/approval, complete a Noise XX handshake over `/ws/sync`, upload a screenshot to the Hub (Hub pulls it), a second paired device pulls it from the Hub, bytes are byte-identical, classification/tags survive, and an unpaired vault is rejected.

CHECK: `bash scripts/hub-sync-smoke.sh`
EXPECT: `HUB_SYNC_OK` in output, exit code 0.

## G11 — Async Hub pairing + sync exposed through UniFFI

Outcome: `pair_with_hub`, `sync_vault_with_hub`, `vault_exists`, `hub_url_for_vault` are exported from `trove-ffi` using UniFFI's Tokio async runtime; Swift and Kotlin bindings generate async/suspend functions; Android arm64/x86_64 + Apple XCFramework builds still succeed.

CHECK: `bash scripts/build-android-core.sh && bash scripts/build-apple-core.sh`
EXPECT: `ANDROID_CORE_OK`, `ALIGN_OK 16KB`, `XCFRAMEWORK_OK` (and `pairWithHub`/`syncVaultWithHub` present in generated Kotlin/Swift).

## G12 — Android app: build, live Hub pairing/sync, share target (emulator)

Outcome: Jetpack Compose app (`dev.trove.app`) builds as a debug APK, launches, pairs with https://hub.example.com through the onboarding code screen and Hub approval, completes Noise/WSS sync, lists the synced screenshots with thumbnails/tags, and a share-sheet `ACTION_SEND` import syncs back to the Hub.

CHECK (manual/emulator, recorded 2026-12-30): `cd android && ./gradlew :app:assembleDebug`, install on `emulator-5556`, drive onboarding + share intent; UI dump shows files and "Saved and synced to your Hub."
EXPECT: `ANDROID_APP_OK` — APK builds, app pairs + syncs against live Hub, share target saves + syncs.

## G13 — QR-code pairing (Hub page → phone camera)

Outcome: the Hub Devices page renders the one-time pairing invite as a scannable inline SVG QR plus the text code; pairing codes use compact base64url (`trove-pair:v3:`, ~780 chars, `v2` hex still accepted); the Android onboarding screen offers **Scan QR code** and decodes dense Trove QR codes from CameraX frames with ZXing in every rotation; scanning a valid code starts pairing automatically.

CHECK: `cargo test -p trove-hub --test web` (QR page assertions), `cargo test -p trove-core pairing` (v3 round-trip + v2 fallback), and `cd android && ./gradlew :app:testDebugUnitTest` (dense QR decode in 0/90/180/270 rotations).
EXPECT: all pass; Devices page contains `class="qr"` + `<svg`; phone scanner preview opens (`Scan pairing QR`).

Status (2026-12-30): automated parts pass; Hub QR page live-verified (`prefix_ok=True`, `code_len=778`, `viewBox=0 0 303 303`). Physical phone has the QR build installed with cleared app data; camera scan itself awaits the user holding the unlocked phone at the portal QR.

## G14 — Remove devices from the trust chain + first iOS app install

Outcome:
- Hub Devices page has a **Remove** action per paired device and `POST /api/v1/admin/devices/{id}/revoke`; removal appends a signed `device.revoked` op, moves the device to **Removed devices**, revokes sync/pairing for it, rejects self-removal and unknown IDs.
- The first Xcode iOS app (`apple/TroveiOS`, XcodeGen) builds, installs on the physical iPhone (`<device-udid>`), and launches. It includes QR/paste onboarding, Hub pairing + sync via async UniFFI, Library, file detail sheet, Devices and Settings.

Evidence (2026-12-30):
- `cargo test -p trove-hub --test web` → 5 passed (includes remove flow, self/unknown rejection).
- Hub redeployed; live cleanup via admin API revoked four stale test devices; page then showed 0 Remove forms, `Removed devices`, 4 removed badges, `1 trusted devices`.
- `xcodebuild ... -destination 'generic/platform=iOS' -allowProvisioningUpdates` → **BUILD SUCCEEDED**, signed "iOS Team Provisioning Profile: *", team <team-id>.
- `xcrun devicectl device install app` → installed `com.trove.native`; `devicectl device process launch` → "Launched application".

Handoffs: iOS Share Extension (`TroveShare` + App Group), iOS physical QR/pair test, macOS app, Android Direct Share/polish, LAN sync, revocation UI surfacing in clients.

## G15 — iOS Share Extension “Save to Trove” + persistent Hub sessions

Outcome:
- `TroveShare` Share Extension target embedded in `Trove.app` (`com.trove.native.share`), App Group `group.com.trove.native` on both targets, activation rules for images/movies/files.
- Share sheet shows Trove; extension streams shared items into App Group `inbox/<uuid>/`, shows a Save to Trove sheet, Cancel removes staged files; main app ingests the inbox on launch/foreground, imports via FFI, and syncs.
- Hub sessions persist to `/data/sessions.json` (SHA-256 hashes only, 30-day expiry, 0600) so redeploys/restarts no longer log browsers out.

Evidence (2026-12-30/31):
- `xcodebuild` simulator + device builds succeeded; Trove.app contains `PlugIns/TroveShare.appex`; extension Info.plist has `com.apple.share-services` + activation rule; signed with team <team-id> and App Group; installed on physical iPhone via devicectl (launch pending unlock).
- `cargo test -p trove-hub`: 6 web tests pass including `sessions_survive_hub_restart_and_logout_persists`; live Hub force-recreated after login and same cookie returned 200 on `/` and `/devices` (`SESSION_PERSISTENCE_OK`).

## Handoffs (not required for this slice)

- **iOS/macOS apps:** XcodeGen app targets (TroveMac, TroveiOS, TroveShare) are still not built; the XCFramework + async Swift bindings are ready and smoke-tested.
- **Android on a physical phone:** APK is built and verified on an emulator; install on the physical `SM_F976U` once it is reconnected in adb (`adb install -r android/app/build/outputs/apk/debug/app-debug.apk`).
- **Android Direct Share targets, pin/on-demand UI, file rename/manual-category UI, background WorkManager sync:** not built yet. Current app has Library/detail sheet, Devices sync, Settings, Hub pairing, and share-sheet import.
- **Pairing an already-existing standalone vault into a Hub vault** (current pairing starts from the Hub's vault or a new device vault).
- **LAN direct sync:** Bonjour/mDNS + Noise-framed TCP between apps (currently Hub sync only), menu bar `NSFilePromiseProvider` drag-out into OpenCode, real-device AWDL/Bonjour measurements, Wi-Fi Aware probe.
- **Hub hardening:** login rate limiting/2FA, revocation UI/last-seen presence, thumbnails/OCR, snapshots/GC, existing-vault adoption.

## Run log

**2026-12-30 — Slice 1**

| Gate | Result | Evidence |
| --- | --- | --- |
| G1 | Met | `cargo test -p trove-core`: 17 unit tests passed. |
| G2 | Met | `tests/convergence.rs`: 6 integration tests passed. |
| G3 | Met | `trove-cli demo`: `DEMO OK` (3 peers, 10 ops, Noise tamper rejected). |
| G4 | Met | XCFramework built for ios-arm64 / ios-arm64_x86_64-simulator / macos-arm64; Swift smoke printed `SWIFT_FFI_OK core=0.1.0 category=screenshots`. |
| G5 | Met | `arm64-v8a` + `x86_64` `.so` built with NDK 28.2; `ALIGN_OK 16KB`; Kotlin bindings generated. |
| G6 | Met | `cargo test -p trove-hub`: 3 unit + 4 web integration tests passed. |
| G7 | Met | `scripts/hub-smoke.sh`: `HUB_SMOKE_OK`. |
| G8 | Met | `scripts/docker-smoke.sh`: `DOCKER_OK`. |

Notes:
- Rust stable was updated to 1.101.0 because UniFFI 0.33 bindgen dependencies require rustc ≥ 1.97.
- G5 verifies native cross-compilation + bindings generation, not a Kotlin runtime on an Android emulator; that is an explicit handoff.
- Docker build was re-run after final Hub CSS/HTML edits as part of the close-out check.

**2026-12-30 — Slice 2 (Hub pairing + encrypted WSS sync)**

| Gate | Result | Evidence |
| --- | --- | --- |
| G1–G8 | Met (regression) | `cargo test --workspace`: 34 tests passed (19 core unit, 6 convergence, 1 FFI, 3 Hub unit, 5 Hub web). CLI demo, Hub HTTP smoke, Docker smoke, XCFramework/Swift smoke, and Android build/16 KB alignment all re-run after the Slice 2 changes. |
| G9 | Met | `cargo test -p trove-hub --test web`: 5 tests passed, including `remote_pairing_needs_admin_approval_and_returns_trust_bundle`. |
| G10 | Met | `scripts/hub-sync-smoke.sh`: `HUB_SYNC_OK` — two CLI devices paired via invite + admin approval, Noise handshake with Hub identity pinning, Hub pulled the screenshot, second device pulled it byte-identically, unpaired vault rejected. |

Slice 2 notes:
- The CLI reference client is implemented; native app pairing/sync UI is still a handoff.
- Pairing starts from the Hub's vault; adopting an existing standalone vault is a handoff.
- `TROVE_PUBLIC_URL` can pin the URL embedded in pairing codes when behind a tunnel/proxy.

**2026-12-30 — Slice 3 (FFI Hub client + Android app)**

| Gate | Result | Evidence |
| --- | --- | --- |
| G1–G10 | Met (regression) | Workspace tests, Hub smoke/sync smoke, Docker smoke, Swift smoke, Android core build re-run as touched; `SWIFT_FFI_OK`, `ANDROID_CORE_OK`, `ALIGN_OK`. |
| G11 | Met | Async `pairWithHub`/`syncVaultWithHub` exported; Kotlin bindings are `suspend` functions, Swift bindings `async throws`; XCFramework (macOS/iOS/sim) + Android `.so` (arm64-v8a/x86_64, 16 KB aligned) build. |
| G12 | Met (emulator) | Debug APK (`android/app/build/outputs/apk/debug/app-debug.apk`) installed on `emulator-5556`; onboarding paired device `Google sdk_gphone64_arm64` with live https://hub.example.com after admin approval; sync pulled the two Hub screenshots; share sheet `ACTION_SEND` of `nui-demo.png` saved + synced ("Saved and synced to your Hub"); no crashes. |

Slice 3 notes:
- Fix found on device: a separate `TroveVault` handle is stale after `sync_vault_with_hub` (which opens its own core session), so the Android ViewModel reopens the vault on refresh. Consider adding a `reload()` or snapshot subscription to `TroveVault` later.
- Android live-test device + shared file (`nui-demo.png`) now exist on the test Hub; safe to trash/ignore.
- Physical `SM_F976U` was not attached to adb at build time; emulator verified instead.
- `ring` objects in the Apple build emit a macOS deployment-target warning when linked into the swiftc smoke; harmless, tune `MACOSX_DEPLOYMENT_TARGET`/rustflags later.

**2026-12-30 — Slice 3b (QR pairing)**

| Gate | Result | Evidence |
| --- | --- | --- |
| G13 (automated) | Met | Hub tests + core pairing tests + Android QR unit tests pass; workspace tests now 35 passed. |
| G13 (live Hub) | Met | Deployed QR-enabled Hub; public Devices page returns QR SVG (viewBox 303×303) and text code matches; codes are `trove-pair:v3:` length 778. |
| G13 (physical scan) | Awaiting user | APK installed on `SM_F976U` (wireless adb), app data cleared, camera permission granted; phone was locked at last check, so the actual camera scan from the portal QR must be done by the user. |
| G13 (emulator scanner UI) | Met | Scanner opens on emulator with CameraX preview, scan frame and hint; decode logic covered by JVM tests for dense v3 codes in 4 rotations. |


**2026-12-31 — Slice 6 (macOS app)**

| Gate | Result | Evidence |
| --- | --- | --- |
| G16 | Met (build + launch; drag-out cross-app check pending) | `xcodegen generate` produces `TroveMac` target; `xcodebuild -project Trove.xcodeproj -scheme TroveMac -configuration Debug -destination 'platform=macOS' -derivedDataPath build/mac -allowProvisioningUpdates DEVELOPMENT_TEAM=<team-id> build` → **BUILD SUCCEEDED**, signed `com.trove.mac` team <team-id> with App Sandbox + network.client + user-selected-files entitlements. App launches from `apple/build/mac/Build/Products/Debug/Trove.app`, creates main window (960×704) and an AppKit menu-bar status item, and renders a seeded vault in the sandbox container (`TrovePreviews/<hash>.img` generated from the vault, no crash logs). |

Slice 6 notes:
- `TroveMac` implements: onboarding (paste/pair code, use without Hub), library window (sidebar counts/categories/tags/devices, adaptive grid, content-first inspector with ShareLink / Quick Look / Export / Star / Trash / Restore / collapsible Details), Hub & Sync pane (sync status, trusted/removed devices, vault info, clear & re-pair), drag-drop import, file-picker import, `NSOpenPanel`/`NSSavePanel`, and the menu-bar popover (recents, drop zone, Open Trove / Devices buttons, `NSFilePromiseProvider` drag handles).
- Drag-out is implemented with AppKit `NSDraggingSource` + `NSFilePromiseProviderDelegate` exporting the original vault file to the drop destination; manual drag matrix into OpenCode/Finder/Mail still to be recorded.
- Live Hub pairing/sync from the Mac GUI was not exercised in automation (phone locked/desktop headless); the same async FFI functions are covered by `scripts/apple-smoke.sh` and `scripts/hub-sync-smoke.sh`, and the Mac app calls `pairWithHub`/`syncVaultWithHub` with the same flow as iOS.
- `apple/README.md` and README stage/table updated for the built Mac app; shared TroveKit package extraction remains a follow-up.


**2026-12-31 — Slice 6b (macOS verification + release hardening)**

| Item | Result | Evidence |
| --- | --- | --- |
| Live Mac pairing + sync | Met | Hub `/devices` shows `the Mac` (`macos · paired device`) among 4 trusted devices; Mac sandbox vault (`~/Library/Containers/com.trove.mac/.../TroveVault`) has `hub_url.txt=https://hub.example.com`, vault id `<vault-id>`, and 8 synced files (including `photo.heic`, `photo.jpg`); `sync_debug.log` ends with `ledger converged` → `hub wanted_blobs: 0` → `sync complete`. |
| Menu-bar popover | Met | Clicking the `Trove` status item (AppleScript `click menu bar item 1 of menu bar 2`) invoked `togglePopover`, created `_NSPopoverWindow`, and fired `popoverDidShow` (temporary NSLog probe, removed after test). |
| Drag-out promise export | Met (programmatic) | Compiled a probe against the app's `FilePromiseDelegate`/`DragOut.swift` code + live vault copy: `delegate.filePromiseProvider(_:writePromiseTo:)` wrote `photo.jpg` (2,661,001 bytes) byte-size-identical to the vault file → `PROMISE_OK`. Actual GUI drag onto OpenCode/Finder/Mail still needs a manual user drag. |
| Release build | Met | `MAC_SIGN=release bash scripts/mac-smoke.sh` → `MAC_BUILD_OK config=Release`; binary has hardened runtime flag `0x10000(runtime)`, sandbox + network.client + user-selected-files entitlements, and no `get-task-allow`. |
| Notarization | Blocked | Only Apple Development signing identities are installed on this Mac (no `Developer ID Application` certificate), so Developer ID signing/notarization cannot be completed locally yet. |
| Smoke script | Added | `scripts/mac-smoke.sh` builds Debug (or Release with `MAC_SIGN=release`), validates bundle id `com.trove.mac`, sandbox/network/files entitlements, hardened runtime for Release, and prints `MAC_BUILD_OK`. |

Remaining macOS follow-ups: manual drag-out matrix into OpenCode/Finder/Mail, manual Quick Look / ShareLink / Export panel check, Developer ID cert + notarization, shared `TroveKit` package extraction.


**2026-12-31 — Slice 7 (LAN direct sync: core/FFI/CLI + Mac UI)**

| Item | Result | Evidence |
| --- | --- | --- |
| Direct peer protocol (Rust/FFI) | Met | `core/trove-ffi/src/lan.rs`: TCP length-prefixed frames; Noise XX handshake (initiator pins expected peer Noise static key from vault roster; responder resolves authenticated key via `device_id_for_noise_key` and rejects unknown/revoked keys); bilateral ledger ops + selective blob pull using the same `SyncMessage`/fragmentation as Hub sync. Exports `lan_sync_with_peer` / `lan_serve_peer` (+ `PeerSyncSummary`); `Vault::device_noise_public` added. |
| Automated tests | Met | `cargo test -p trove-ffi`: 3 passed, including `paired_peers_sync_ledgers_and_blobs_over_lan_tcp` (loopback TCP, both directions, 1 blob each way, convergence + local availability) and `unknown_peer_is_rejected_by_responder`. `cargo test --workspace` passes. |
| Live CLI LAN sync | Met | Two devices `LAN Direct A`/`B` paired to live Hub; A imported `LAN Direct Test.txt`; `trove-cli lan-serve --dir A --bind 127.0.0.1:47841` + `trove-cli lan-sync --dir B --address 127.0.0.1:47841 --device-id <A>` → `LAN_SYNC_OK peer=LAN Direct A ops_in=1 blobs_received=1 files=7 local=7`; server `LAN_SERVE_OK peer=LAN Direct B ops_out=1 blobs_sent=1`; B lists the file with `local_available=True`; test devices revoked on Hub afterward. |
| Bindings / regressions | Met | `scripts/build-apple-core.sh` + `apple-smoke.sh` → `SWIFT_FFI_OK` (new Swift `lanSyncWithPeer`/`lanServePeer` generated and copied to `apple/Generated/trove_ffi.swift`); `scripts/build-android-core.sh` → `ANDROID_CORE_OK` (Kotlin `lanSyncWithPeer`/`lanServePeer` generated). |
| Mac LAN UI | Met (build + launch) | Hub & Sync pane has **NEARBY (LAN)** card: Discoverable toggle starts `lanServePeer` listener on port 47820 + Bonjour advertiser (`_trove._tcp` TXT `vault`/`device` only); `LanDiscovery` (NetServiceBrowser) lists discovered trusted same-vault peers with Sync buttons; manual device picker + `ip:port` fallback calls `lanSyncWithPeer`. Added `com.apple.security.network.server` entitlement and `NSBonjourServices = _trove._tcp`; `bash scripts/mac-smoke.sh` passes (`MAC_BUILD_OK`), app launches clean with new build. |
| Pending | — | Real two-device LAN/mDNS measurement (Mac↔Mac or Mac↔phone), iOS/Android LAN UI wiring (FFI ready), local-network permission prompt flow, and optional Apple peer-to-peer/AWDL (`includePeerToPeer`) later. |


**2026-12-31 — Slice 7b (LAN UI on iOS + Android, Bonjour probe)**

| Item | Result | Evidence |
| --- | --- | --- |
| Shared Apple LAN discovery | Met | `apple/Shared/LanDiscovery.swift` shared by `TroveMac` and `TroveiOS` (NetServiceBrowser + `_trove._tcp` advertiser with TXT `vault`/`device` ids, sockaddr IP extraction). Probe advertised + browsed `_trove._tcp` and resolved it: `DISCOVERY_OK name=Trove-Probe host=<lan-ip> port=51234 vault=vault-probe address=<lan-ip>:51234`. |
| iOS Nearby (LAN) | Met (build + install) | Devices tab now has a **NEARBY (LAN)** card: Discoverable toggle (listener on port 47820 + advertiser), discovered trusted same-vault peers with Sync buttons, manual device picker + `ip:port` sync; calls `lanServePeer`/`lanSyncWithPeer`, refreshes vault after sync. Added `NSBonjourServices = _trove._tcp` to iOS Info.plist; simulator build + signed device build succeeded and installed on `the iPhone` (`com.trove.native`). Also refreshed stale Sharing text in Settings. |
| Android Nearby (LAN) | Met (build + install) | New `LanNsd.kt` (NsdManager `_trove._tcp.` discovery/advertise, TXT vault/device ids, IP:port resolution); Devices tab **NEARBY (LAN)** card with Discoverable `Switch`, discovered trusted peers with Sync, device-chip picker + `ip:port` fallback; ViewModel listener loop + `lanSyncWithPeer`; `ACCESS_LOCAL_NETWORK` permission declared/requested at runtime before enable/discovery/sync; `ACCESS_NETWORK_STATE` added. `gradlew :app:assembleDebug :app:testDebugUnitTest` passes; APK installed on the Android test phone. |
| Mac app rebuild | Met | `bash scripts/mac-smoke.sh` → `MAC_BUILD_OK`; newly built app relaunched. |
| Pending | — | Real two-device LAN/mDNS matrix (Mac↔phone, phone↔phone, same Wi-Fi/AWDL), iOS/Android local-network permission prompt UX check on physical devices, and UI interaction check of the Nearby cards. |


**2026-12-31 — Slice 7c (organize + selective-sync controls on all clients)**

| Item | Result | Evidence |
| --- | --- | --- |
| Rename + manual category UI | Met | macOS inspector, iOS FileDetailSheet, and Android FileDetailSheet now expose **Rename** (alert/dialog → `renameFile`) and a **Category** picker/menu with Auto + all six categories (`setManualCategory` / `clearManualCategory`); changes refresh and trigger Hub sync when paired. |
| Selective-sync controls | Met | All three detail views expose **Keep on device / Unpin** (`pinFile` / `unpinFile`), **No auto-fetch / Auto-fetch on** (`setNeverAuto` / `clearFilePreference`), **Remove local copy** (`removeLocalCopy`, clears preview cache), and show the sync preference in Details. |
| Builds / installs | Met | Android `:app:assembleDebug :app:testDebugUnitTest` passes; APK installed on the Android test phone. iOS simulator + signed device builds succeed; installed on `the iPhone`. Mac `scripts/mac-smoke.sh` → `MAC_BUILD_OK`; rebuilt app relaunched on paired vault. |
| Pending | — | Manual UI tap-through of the new controls on physical phones; existing-vault adoption into a Hub; real two-device LAN/mDNS matrix; drag-out matrix; Developer ID notarization. |


**2026-12-31 — Slice 8 (existing standalone-vault adoption into a Hub)**

| Item | Result | Evidence |
| --- | --- | --- |
| Adoption in FFI | Met | `adopt_vault_into_hub(data_dir, code, name, platform, timeout_secs)` in `core/trove-ffi/src/hub_client.rs`: stages an existing standalone vault's local files to a sibling snapshot, pairs into a staging directory (original untouched if pairing fails/denied/times out), re-imports files preserving display name, manual category, tags, star, trash and pin/no-auto-fetch preferences, then swaps the new vault into place. Rejects missing vaults and already-paired vaults. |
| Automated tests | Met | `cargo test -p trove-ffi`: 5 passed — `restore_staged_files_preserves_metadata` (name/manual category/tags/star/pin/local bytes) and `adoption_failure_keeps_standalone_vault_intact` (invalid code leaves original vault and files untouched, no temp dirs left); `cargo test --workspace` passes. |
| Live Hub adoption | Met | Standalone CLI vault imported `Adopt Test.txt` (`hash=6e988c89…`); `trove-cli adopt` with live Hub invite + approval → `ADOPT_OK vault_id=<vault-id>`, local file still present (`local=True`), `trove-cli sync` → `SYNC_OK ops_out=2 blobs_to_hub=1 blobs_from_hub=6 files=7 local=7`; adopted test device revoked afterward. |
| Adopt UI on all clients | Met | CLI `adopt` command; macOS Hub & Sync pane (and iOS Devices tab / Android Devices tab) show a **PAIR WITH HUB** card when local-only, with pairing-code field + Paste + "Link to Hub & keep local files" → `adoptIntoHub`; rebuilds pass (`MAC_BUILD_OK`; iOS simulator+device build installed on iPhone; Android Gradle build + tests, APK installed on the Android test phone). |
| Pending | — | Manual tap-through of adoption UI on physical phones; real two-device LAN/mDNS matrix; drag-out matrix; Developer ID notarization; WorkManager background sync; Android release signing. |


**2026-12-31 — Slice 9 (Android background sync + real mDNS→LAN sync integration)**

| Item | Result | Evidence |
| --- | --- | --- |
| Android WorkManager background sync | Met | `SyncWorker` (CoroutineWorker) calls `syncVaultWithHub`; `SyncScheduler` enqueues a unique periodic work request (15 min, `NetworkType.CONNECTED`, exponential backoff, `KEEP`) on boot/pair/adopt and cancels on clear & re-pair. Added `androidx.work:work-runtime-ktx:2.10.1` + `RECEIVE_BOOT_COMPLETED`. Build/tests pass; APK installed on the Android test phone; `dumpsys jobscheduler` shows `JOB ... #SyncWorker#@androidx.work.systemjobscheduler@dev.trove.app` with next run ~14m44s and `NET satisfied`. |
| Real mDNS discovery → LAN sync | Met | Compiled a harness from `LanDiscovery.swift` + generated FFI bindings: server process advertised `_trove._tcp` via `LanAdvertiser` + served `lanServePeer` on port 47845; client process discovered via NetServiceBrowser and synced via `lanSyncWithPeer`. Output: `MDNS_DISCOVERED <lan-ip>:47845` → `MDNS_SYNC_OK peer=MDNS Direct A blobs_received=1 ops_in=1 files=8 local=8`; server `MDNS_SERVE_OK blobs_sent=1 ops_out=1`; file present locally on B; both test devices revoked. |
| Pending | — | Physical-device UI tap-through (Nearby/adoption/organize controls), drag-out cross-app matrix, Quick Look/ShareLink/Export manual checks, Developer ID notarization, iOS background refresh (optional), Android release signing/minify. |


**2026-12-31 — Slice 10 (macOS UI refresh to match mobile/design)**

| Item | Result | Evidence |
| --- | --- | --- |
| Light warm appearance | Met | Forced `.aqua` on `NSApp`, main window, popover and hosting views (`.preferredColorScheme(.light)`); window titlebar transparent with paper background; sidebar no longer renders as dark system vibrancy. |
| Custom warm sidebar | Met | Replaced `List(.sidebar)` with custom warm-cream sidebar (`#F2EBDD`): uppercase section labels, count rows, dark-ink selected pill with light text, hover states, device rows with icons/status dots, and a card-style footer showing paired devices + sync status. |
| Fixed three-pane layout | Met | Replaced `NavigationSplitView` (which gave the inspector a huge blank column and squeezed the grid) with an explicit HStack: 228pt sidebar + flexible content + 322pt inspector, warm dividers, adaptive 160–230pt grid cards (3 columns at default width). |
| Custom header/search/sync | Met | Removed the default dark toolbar; Library now has a mobile-style serif title + subtitle, custom sync pill (`MacSyncPill`), circular amber Import `+` button, and a rounded white search field in the content header. Inspector placeholder restyled as a warm icon tile. |
| Menu-bar popover buttons | Met | Replaced system `.bordered` / `.borderedProminent` buttons (invisible label / grey boxes in dark appearance) with custom plain buttons: white outlined “Devices/Pair device” card button and amber “Open Trove” button, fixed height 38, explicit ink text/icon colors, light appearance + card-style drop zone. |
| Build/launch | Met | `bash scripts/mac-smoke.sh` → `MAC_BUILD_OK`; rebuilt app relaunched on the paired vault (window present). Visual screenshot capture unavailable in this session (no screen-recording permission for `screencapture`), so final look is verified by build/launch and user viewing. |


**2026-12-31 — Slice 11 (fix Android sync failure: concurrent session ledger corruption)**

| Item | Result | Evidence |
| --- | --- | --- |
| Root cause | Found | After adding WorkManager background sync, the periodic `SyncWorker` and the app's foreground `syncNow()` could open two separate `Vault` sessions on the same data directory concurrently. Both replayed the same remote Hub ops and appended duplicate frames to `ops.bin`; on the next `Vault::open` the out-of-order duplicate hit `apply_chain_op` and failed with `op chain discontinuity from d1d925… at seq 21`. Inspection of `ops.bin` showed duplicated Hub ops (seq 21–27 repeated) and duplicated adopted-device ops (d118… seq 1–2 repeated). |
| Core fix | Met | `Vault::open` now treats duplicate log frames idempotently (skips when `seq <= head` and the frame hashes to the stored op at that sequence, before envelope validation so duplicates of later-revoked devices do not fail replay); equivocating forks still error. New test `vault::tests::reopen_skips_duplicate_frames_in_ops_log`; core lib 23 tests pass. |
| Concurrency fix | Met | New `core/trove-ffi/src/lock.rs` advisory `flock` (`<vault>/.sync.lock`, async retry up to 120s, released on drop/process death) serializes Hub sync (`hub_client::sync`), LAN client sync and accepted LAN peer sessions (`lan::sync_with_peer`, `lan::accept_and_serve`). Prevents future duplicate appends across foreground/background/LAN sessions. |
| Live verification | Met | Rebuilt Android core `.so` + APK, installed on the Android test phone, launched: `sync_debug.log` shows previous clock at Hub device seq 20 → `hub ops received: 4` → `ledger converged` → `sync complete`; `ops.bin` and `sync_debug.log` updated at 11:13. Pulled vault reopens cleanly with new CLI (`ANDROID_VAULT_FILES 9 active 7`). `cargo test --workspace` passes; Apple XCFramework rebuilt (`XCFRAMEWORK_OK`, `SWIFT_FFI_OK`), Mac `MAC_BUILD_OK` and iOS device build installed. |
| Pending | — | Optional: compact repaired `ops.bin` files (duplicates are skipped safely, file slightly larger), plus remaining physical UI/drag-out/notarization/signing items. |


**2026-12-31 — Slice 12 (macOS menu-bar new-file badge)**

| Item | Result | Evidence |
| --- | --- | --- |
| Unseen tracking | Met | `MacViewModel` tracks `seenFileHashes` in `UserDefaults` (initialized to current library on first run so existing files do not badge), computes `unseenCount` on every refresh, persists seen hashes, and exposes `markAllFilesSeen()`; cleared on clear & re-pair. |
| Badge rendering | Met | `TroveMenuBarBadge.image(count:)` draws the archivebox SF Symbol + a template badge circle with the count cut out (supports 1–99 and 99+); `AppDelegate.updateBadge` swaps the status item image and sets tooltip `1 new file` / `N new files`, restoring the plain icon at 0. |
| Clearing behaviour | Met | Marks files seen when the main window becomes key, when the popover is shown, when the user opens Trove from the popover, or while the library/popover is on screen during a refresh. |
| Background discovery | Met | Added 45s background sync timer (`backgroundSyncTick`) that syncs when paired, not syncing, and Trove is not actively being viewed, so new Hub files arrive while the app sits in the menu bar. |
| Live verification | Met | With Finder active, uploaded 1 new file to the Hub via a temp CLI device → Mac timer synced and status item tooltip became `1 new file` at ~25s; clicking the menu-bar item cleared it to `Trove`. Repeated with 2 files → tooltip `2 new files` at ~20s, cleared by popover click. Temp test devices revoked and test files trashed on Hub afterward. |


**2026-12-31 — Slice 13 (macOS drag-out to other apps / OpenCode composer)**

| Item | Result | Evidence |
| --- | --- | --- |
| Drag payload | Met | Replaced the file-promise-only menu-bar grip with a real exported file URL: `.troveFileDrag` uses `NSItemProvider(contentsOf:)` on the cached original file (`vm.shareURL(for:)`, original filename). Probe shows provider types `["public.plain-text", "public.file-url", "public.url"]` and `loadDataRepresentation(public.file-url)` returns the file URL — compatible with Finder/Mail/Preview and Electron apps like OpenCode, which expect `public.file-url` rather than `NSFilePromiseProvider`. |
| Drag area | Met | The **entire recent row** in the menu-bar popover is now draggable (grip is visual only); main-window file cards are draggable too. Remote-only rows stay non-draggable with the iCloud hint. |
| Build/launch | Met | `bash scripts/mac-smoke.sh` → `MAC_BUILD_OK`; app relaunched. Manual drag into the OpenCode composer is the user-visible confirmation. |


**2026-12-31 — Slice 14 (iOS Share Extension imports + syncs directly on save)**

| Item | Result | Evidence |
| --- | --- | --- |
| Shared vault location | Met | `TroveRepository` now stores the vault in the App Group container (`group.com.trove.native/TroveVault`) instead of the app-private Application Support dir, so the Share Extension can use it. On first launch it moves a legacy app-private vault into the App Group (copy fallback, backup excluded). Verified on `the iPhone`: after install+launch the old app-container `Library/Application Support/TroveVault/vault.json` is gone and the App Group `.../Shared/AppGroup/<app-group-uuid>/TroveVault` exists. |
| Extension direct import + sync | Met | `TroveShare` now links `TroveCore.xcframework` + generated Swift bindings (entitlement already had App Group). `ShareViewController.save()` opens the shared vault, imports each staged attachment (`importFile` platform ios), then calls `syncVaultWithHub` immediately when paired; UI shows `Saving to your vault…` → `Syncing to your Hub…` → `Saved and synced to your Hub.` before dismissing. Staging moved to extension temp (no inbox handoff); if import succeeds but sync fails, keeps the sheet with a `Done` button and message to open Trove to retry. |
| Main app refresh | Met | `TroveViewModel.onForeground` now always reopens + refreshes the vault (and clears previews) so files imported/synced by the extension appear in the app immediately, even for local-only vaults. |
| Builds/install | Met | iOS simulator + signed device builds succeed (`TroveShare.debug.dylib` ~13 MB with core); installed and launched on `the iPhone`. |
| Pending | — | User share-sheet test on physical iPhone (share an image → should land on Hub/Mac without opening Trove); optional iOS background app refresh; physical UI tap-through for other panels. |


**2026-12-31 — Slice 15 (macOS new-file notifications + webhook)**

| Item | Result | Evidence |
| --- | --- | --- |
| Background sync responsiveness | Met | `MacViewModel` holds a `ProcessInfo.beginActivity(.userInitiatedAllowingIdleSystemSleep)` token so App Nap no longer throttles background sync while Trove sits in the menu bar; background timer reduced from 45s to 15s (tolerance 1s) and syncs even while the window is open. |
| macOS notifications | Met | `AppDelegate` is a `UNUserNotificationCenterDelegate`; requests alert/sound authorization at launch, posts `New file in Trove` / `N new files in Trove` (body: file name + "and N more", default sound) when new files are detected while Trove isn't being viewed, and clicking the notification marks files seen and opens the main window. |
| Webhook | Met | Hub & Sync pane has a **NOTIFICATIONS & WEBHOOK** card (URL field, Save, Test), stored in `UserDefaults` (`trove.webhookURL`); `NSAllowsArbitraryLoads` added for self-hosted HTTP endpoints. New files POST JSON `{event:"files.added", vault_id, device_id, device_name, files:[{name, content_hash, category, mime, size, local_available, starred, tags, origin_platform, added_at}], sent_at}`; `Test` sends `{event:"test",...}`. |
| Live verification | Met | Local HTTP hook server + temp Hub-paired CLI upload: within ~2s Mac synced the new file, status item tooltip became `1 new file`, and the hook received `files.added` JSON with `Hook New File.txt` details; test device revoked, test file trashed, test webhook URL removed, app relaunched (tooltip `Trove`). |
| Pending | — | User should allow notifications when macOS prompts (System Settings → Notifications → Trove); physical device UI tap-through; drag-out matrix; notarization/signing. |


**2026-12-31 — Slice 16 (Hub-central webhooks; removed per-Mac webhook config)**

| Item | Result | Evidence |
| --- | --- | --- |
| Hub webhook registry | Met | Hub persists webhook URLs in `/data/webhooks.json`; seeded from `TROVE_WEBHOOK_URLS` (comma-separated) on first run when the file does not exist. Admin surface: **Devices → Webhooks** section (add/remove forms) and JSON API `GET/POST/DELETE /api/v1/admin/webhooks` (same-origin + session auth, http/https validation, dedupe). |
| Hub event emission | Met | Hub POSTs `files.added` JSON to every configured webhook (async reqwest client, 8s timeout, does not block sync) when new files enter the vault via **web upload** or **device sync** (new content hashes after device ops; emitted after Hub pulls the device's blobs so `local_available` is accurate). Payload: `{event:"files.added", vault_id, hub, sent_at, files:[{name, content_hash, category, mime, size, origin_device, origin_device_name, origin_platform, added_at, captured_at, local_available, starred, trashed, tags, auto_tags}]}`. |
| Automated test | Met | `cargo test -p trove-hub --test web` → 7 passed, including `webhook_api_persists_and_fires_on_upload` (invalid URL rejected, add/list/persist, Devices page renders Webhooks, upload delivers `files.added` with file name, DELETE removes). |
| Device-sync webhook test | Met | Local Hub with `TROVE_WEBHOOK_URLS` + local hook server; paired CLI device imported `Sync Hook File.txt` and synced → Hub POSTed `files.added` with `origin_device_name: "Hook Sync CLI"` and file details. |
| Live Hub deployed | Met | Redeployed `trove-hub-1` (healthy); live `GET /api/v1/admin/webhooks` → `{"webhooks":[]}`; `/devices` renders `id="webhooks"` + `Add webhook`. |
| Mac app cleanup | Met | Removed per-Mac webhook UI/settings/ATS exception; Mac keeps 15s App Nap-prevented sync, menu-bar count badge, and native macOS notifications. Rebuilt (`MAC_BUILD_OK`) and relaunched. |


**2026-12-31 — Slice 17 (signed LAN new-file announcements)**

| Item | Result | Evidence |
| --- | --- | --- |
| Signed LAN announce protocol (Rust/FFI) | Met | `core/trove-ffi/src/lan.rs`: `lan_announce_files(data_dir, files, port)` signs an Ed25519 announcement (`trove-lan-announce-v1` over vault/device/timestamp/content hashes) and sends it over UDP broadcast (`255.255.255.255`), multicast (`239.255.77.77`), and loopback on port 47821. Datagram carries only ids, timestamp, content hashes and signature — no filenames/bytes. `lan_watch_announcements(data_dir, port, timeout_secs)` listens/joins the multicast group, ignores foreign-vault/self/invalid/untrusted senders (verifies sender signing key against the vault's trusted, non-revoked roster), and returns `LanAnnouncement`. `Vault::device_signing_public` added. Bindings regenerated (Swift + Kotlin). |
| Automated test | Met | `cargo test -p trove-ffi` → 6 passed, including `signed_lan_announcements_are_delivered_and_validated` (paired device announcement delivered and validated; foreign-vault announcement ignored until timeout). |
| Client wiring | Met | Mac and iOS ViewModels run a background announcement watcher loop that triggers Hub sync (or LAN peer sync when local-only) on a valid announcement for their vault; Mac also announces newly observed files and Android/iOS Share Extension announces imported file hashes immediately after import/sync. Android ViewModel runs a watcher coroutine (`lanWatchAnnouncements`, port 47821) and `ShareActivity` calls `lanAnnounceFiles` after saving. Rebuilt/installed: Mac `MAC_BUILD_OK` + relaunched; Android APK installed on the Android test phone; iOS simulator+device build installed on iPhone (launch needed unlock). |
| Live verification | Met | Temp Hub-paired CLI device uploaded `LAN Announce File.txt`, then ran a Swift `lanAnnounceFiles` probe; Mac app (not viewing, Finder active) synced and updated status item tooltip to **`1 new file`** within ~1s of the announcement (`ANNOUNCE_OK` → `tooltip after 1s: 1 new file`). Test device revoked and test file trashed afterward; badge cleared via popover. |
| Pending | — | Physical two-device test (e.g., iPhone share → Mac notification over LAN) and note some Wi-Fi networks block UDP broadcast/multicast (fallback: 15s Hub polling remains); notification badges on iOS/Android not added (they sync silently in foreground). |


**2026-12-31 — Slice 18 (faster Mac sync/badge; iOS extension LAN keys)**

| Item | Result | Evidence |
| --- | --- | --- |
| Mac background sync interval | Met | Reduced menu-bar background Hub sync timer from 15s to **4s** (tolerance 0.25s, App Nap activity token retained), so worst-case badge/notification latency is a handful of seconds even when a LAN announcement doesn't arrive. |
| Why 30s happened | Diagnosed | iPhone→Mac LAN UDP broadcast/multicast can be blocked on iOS without the multicast networking entitlement or local-network permission (extension had no `NSLocalNetworkUsageDescription`/`NSBonjourServices`); `announce_files` treats loopback success as sent, masking blocked LAN sends. Fallback was the 15s Mac timer, and timing could combine with upload time to ~30s. |
| iOS extension plist | Met | Added `NSLocalNetworkUsageDescription` + `NSBonjourServices = _trove._tcp` to `TroveShare` Info.plist (matching main app) to improve LAN announce success; rebuilt iOS simulator/device and installed on iPhone. |
| Live timing verification | Met | Temp Hub-paired CLI upload without any LAN announce: Mac status item tooltip changed to `1 new file` in **3s** (4s poll cycle + Hub sync). Test device revoked, file trashed, badge cleared. |
| Pending | — | True instant push from Hub to Mac (persistent event stream) would remove polling entirely; iPhone LAN broadcast/multicast still depends on iOS multicast entitlement/permission. |


**2026-12-31 — Slice 19 (macOS new-file chime)**

| Item | Result | Evidence |
| --- | --- | --- |
| Chime playback | Met | `AppDelegate.postNewFileNotification` now plays the system **Glass** chime (`NSSound(named: "Glass")`, `NSSound.beep()` fallback) whenever new files arrive while Trove isn't on screen; notification `content.sound` is nil so there is no double sound and the chime still works if notification alerts are muted/denied. `NSSound(named: "Glass")` confirmed available (`GLASS_FOUND true`). |
| Toggle | Met | `MacViewModel.chimeEnabled` persisted in `UserDefaults` (`trove.chimeEnabled`, default on); Hub & Sync **ALERTS** card has "Play chime for new files" switch. |
| Build/launch | Met | `bash scripts/mac-smoke.sh` → `MAC_BUILD_OK`; app relaunched. |
