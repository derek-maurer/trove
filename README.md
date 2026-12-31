# Trove

A private file trove for macOS, iOS, and Android — with an optional self-hosted **Trove Hub**. Save files from any app, let Trove organize them automatically, drag them straight out of the Mac menu bar, and sync between paired devices directly or through your own Docker-hosted Hub. No Trove account, no Trove-operated cloud.

> **Stage:** Slice 19 built (December 31, 2026). **Android** (Compose, QR scanning, Hub sync, share target, EXIF-correct previews, Share/Open in…) and **iOS** (SwiftUI app with QR/paste onboarding, Hub sync, Library, Devices, Settings, **Save to Trove Share Extension**, content-first file viewer with share) are installed on the physical phones. **macOS** app built: library window with sidebar/grid/inspector, Hub pair/sync, onboarding, Hub & Sync pane, and an AppKit menu-bar popover with recent files, drop-to-import and file drag-out. Hub Devices supports **Remove** (signed revocation), auto-refreshes pairing requests live, and persists sessions across deploys. LAN direct sync core/FFI/CLI is built and Mac/iOS/Android all have Nearby (LAN) panels (Bonjour/`_trove._tcp` + Noise-TCP, manual address fallback); existing standalone vaults can be adopted into a Hub vault (files + metadata preserved) from CLI/Mac/iOS/Android; Android now has WorkManager background sync; real mDNS discovery→Noise-TCP LAN sync verified end-to-end (harness); macOS UI refreshed to match the mobile/design system (warm custom sidebar, light appearance, fixed sidebar/content/inspector layout, custom header/search/sync/import controls, restyled menu-bar buttons); fixed Android sync failure caused by concurrent WorkManager/foreground sync sessions appending duplicate ledger frames (idempotent ops.bin replay + cross-session `.sync.lock` flock); macOS menu-bar icon now shows a template count badge (`1 new file`, `2 new files`, …) for files synced while Trove isn't being viewed, cleared when the window/popover is opened; Mac menu-bar recent rows and main-window cards are real `public.file-url` drag sources (exported original file, compatible with Finder/Mail/OpenCode); iOS Share Extension now imports + syncs straight to the Hub from the share sheet (vault in App Group, extension links core), so shared files reach the Mac/Hub without opening Trove; share sheets on iOS and Android also accept shared text and links — a single URL is saved as a Markdown link note (`*.md`, auto-tag `link`) and other text as a `*.txt` note — synced like any file and previewed inline on Mac/iOS/Android/Hub; the Mac can also save clipboard text/links with the link button; Hub now owns webhooks centrally (`Devices → Webhooks`, `/api/v1/admin/webhooks`, `TROVE_WEBHOOK_URLS`): every new file from upload or device sync POSTs a `files.added` JSON event to all listeners; paired devices also broadcast signed hash-only new-file announcements over LAN UDP broadcast/multicast (port 47821); Mac background Hub sync now runs every 4s as a fast fallback (verified badge in ~3s from a Hub upload); Mac plays a Glass chime (toggle in Hub & Sync → Alerts) alongside notifications/badge for new files; **Hub-less LAN pairing**: any vault (local-only or Hub-paired) can start a one-time `trove-pair:v4:` QR/code session in Devices → Pair nearby device (ephemeral LAN port + alternate addresses) — another device scans/pastes it, both show the same 6-digit safety code, the inviter approves/declines the request by device name, and the joiner receives the signed trust bundle and initial sync over Noise-sealed TCP; cancel/restart supported; Nearby/LAN sync and announcements now work for local-only vaults too; next: physical-device UI tap-through, remaining drag destination checks, and release signing/notarization.

## Screenshots

| Trove Hub (web) | macOS app |
| --- | --- |
| ![Trove Hub web library](docs/screenshots/hub-library.png) | ![Trove macOS library with inspector](docs/screenshots/macos-library.png) |

| iOS app | Android app |
| --- | --- |
| <img src="docs/screenshots/ios-library.png" width="300" alt="Trove iOS library"> | <img src="docs/screenshots/android-library.png" width="300" alt="Trove Android library"> |

| Hub file detail | Android file detail |
| --- | --- |
| ![Trove Hub file detail](docs/screenshots/hub-file.png) | <img src="docs/screenshots/android-detail.png" width="300" alt="Trove Android file detail"> |

<sub>Screenshots use a synthetic demo vault; no personal files are shown.</sub>

## What works right now

| Area | State |
| --- | --- |
| [`core/trove-core`](core/trove-core) | Signed hash-chained ledger, HLC + LWW convergence, pairing invites + Hub pairing codes + trust bundles, revocation, content-addressed blob store (SHA-256, 4 MiB chunks, resumable partials), Noise XX handshake/sealing (step + in-memory), sync wire protocol (`SyncMessage`, `BlobReceiver`), screenshot/photo/document/media/archive classification, selective-sync policies, persistence, tests. |
| [`core/trove-ffi`](core/trove-ffi) | UniFFI 0.33 `TroveVault` object (create/open, import, list/get, tag, rename, category, star, trash, pin/never-auto/remove local copy, export, policy). |
| [`core/trove-cli`](core/trove-cli) | `demo` (offline three-peer encrypted demo) plus `init`, `import`, `pair`, `sync`, `list` for real pairing/sync against a running Hub. |
| [`hub/trove-hub`](hub/trove-hub) | Rust Axum server: password login (Argon2id), library/search/category filters, uploads, previews, download, rename/tag/category/star/trash, devices page with one-time pairing codes + approve/deny, encrypted `/ws/sync` (Noise XX + ledger + blob pull/push), persistence. |
| [`Dockerfile`](Dockerfile) + [`docker-compose.yml`](docker-compose.yml) | Multi-stage Hub image; optional Caddy TLS profile. |
| [`apple/`](apple) | **Built.** XcodeGen project with `TroveMac`/iOS + Share Extension sharing `build/apple/TroveCore.xcframework` and async Swift bindings. `TroveMac` (macOS 26): library window, Hub onboarding/pair/sync, Hub & Sync pane, AppKit `NSStatusItem`/`NSPopover` menu bar with recents, drop-to-import, and real file-URL drag-out. `TroveiOS` + `TroveShare`: installed on the physical iPhone. |
| [`android/`](android) | **Built (emulator-tested).** Compose app `dev.trove.app`: onboarding + Hub pairing code, Library, file detail sheet, Devices/sync, Settings, and share-sheet “Save to Trove” import. Debug APK at `android/app/build/outputs/apk/debug/app-debug.apk`. `.so` libraries + bindings are generated by `scripts/build-android-core.sh` and copied into the app. |

### Quick start — Hub

```sh
cp .env.example .env    # set a long unique TROVE_HUB_PASSWORD
docker compose up -d --build
# open http://127.0.0.1:8080
```

For HTTPS / remote access, set `TROVE_DOMAIN` and `TROVE_COOKIE_SECURE=true` in `.env` and run `docker compose --profile tls up -d --build` (or put your own TLS proxy / private overlay in front). See [`hub/README.md`](hub/README.md), [`deploy/HOME_SERVER.md`](deploy/HOME_SERVER.md) for the home-server deployment guide, and [`docs/IMPLEMENTATION_PLAN.md`](docs/IMPLEMENTATION_PLAN.md) for the trust model.

### Try the core demo

```sh
cargo run -p trove-cli -- demo
```

It prints `DEMO OK` after pairing three simulated devices, auto-filing a screenshot, keeping a 2 MB video off the "phone" (metadata only) while the other devices keep it, fetching/removing bytes on demand, converging concurrent edits, and exchanging an encrypted Noise XX message.

### Remote sync with the Hub

1. Start the Hub (`docker compose up -d --build`), sign in, and open **Devices → Create pairing code**.
2. On a device (the CLI is the reference client for now):
   ```sh
   cargo run -p trove-cli -- pair --dir ~/trove-phone --code-file pairing-code.txt \
     --name "CLI Phone" --platform cli
   ```
   The request appears under **Waiting for approval**; click **Approve**.
3. Sync over the encrypted WebSocket:
   ```sh
   cargo run -p trove-cli -- sync --dir ~/trove-phone
   ```
   The Hub pulls missing blobs from the device and serves blobs the device's policy wants. `scripts/hub-sync-smoke.sh` proves the whole flow with two devices and byte-identical files.

## Build and test

Requirements: Rust (stable, tested on 1.101), Xcode 27 for Apple targets, Android NDK r28+ for Android targets, Docker for the image. Design renders need Node + Playwright.

```sh
cargo test --workspace                 # core + FFI + Hub tests (34 tests)
bash scripts/hub-smoke.sh              # live Hub HTTP smoke
bash scripts/hub-sync-smoke.sh         # pairing + Noise/WSS sync + Hub blob transfer
bash scripts/docker-smoke.sh           # build + run container, wait for health
bash scripts/build-apple-core.sh       # XCFramework + Swift + Kotlin bindings
bash scripts/apple-smoke.sh            # Swift program against generated bindings
bash scripts/mac-smoke.sh              # build + verify TroveMac bundle/entitlements (MAC_SIGN=release for hardened runtime)
bash scripts/build-android-core.sh     # Android .so + Kotlin bindings + 16 KB check (syncs into app)
(cd android && ./gradlew :app:assembleDebug)   # build the Android debug APK
node design/render.mjs                 # regenerate design renders
```

[`GATES.md`](GATES.md) records the acceptance gates for this slice and the remaining handoffs.

## Architecture in one minute

- **Native UIs:** SwiftUI + AppKit on macOS (main window + menu bar popover), SwiftUI + Share Extension on iOS, Kotlin + Jetpack Compose + Material 3 on Android. No Electron/React Native/Flutter/web view in the native apps.
- **Shared core:** one Rust library (`trove-core`) linked into all three apps via UniFFI. The Hub uses the same crate on the server.
- **Ledger:** each change is a signed, hash-chained op with a hybrid logical clock. Content is content-addressed and deduped; auto classification and manual overrides are separate registers so automation never clobbers human edits.
- **Selective sync:** the ledger entry (name, size, tags, category) syncs everywhere; file bytes only go where a device asks. Phones default to `Auto` (Wi-Fi, small files, non-media); users can pin, exclude from auto-fetch, or remove a local copy while the Hub/other peers keep it.
- **LAN announcements:** new files are announced with an Ed25519-signed, hash-only UDP broadcast/multicast (port 47821); paired listeners verify the sender against their trusted roster, then sync immediately.
- **Hub webhooks:** the Hub POSTs a `files.added` JSON event to configured listener URLs whenever a new file arrives via web upload or device sync (Devices → Webhooks or `TROVE_WEBHOOK_URLS`).
- **No Trove cloud:** LAN sync via Bonjour/mDNS (`_trove._tcp`) + Noise XX over length-prefixed TCP (`lan_sync_with_peer`/`lan_serve_peer`, CLI + Mac Nearby panel; iOS/Android UI next); remote sync through the optional self-hosted Hub over HTTPS/WSS (Noise-sealed). No analytics or cloud backups.
- **Hub pairing:** one-time signed invite code + admin approval in the Devices page; approved devices receive a signed trust bundle. Unpaired/revoked devices are rejected before any ledger data flows.
- **Menu bar drag-out (implemented on macOS):** each recent row (and main-window card) is draggable; the original file is exported to cache and dragged as a `public.file-url` item provider, so dropping into OpenCode, Finder, Mail, etc. delivers a real file.
- **Share targets (implemented):** iOS Share Extension ("Save to Trove") and Android `ACTION_SEND` import — files, images, movies, plain text and links; macOS accepts drops, file picker import, clipboard text/link import, export, ShareLink and Quick Look. Shared text and links are stored as small note files (`*.txt`, or `*.md` Markdown link notes for a single http(s) URL; auto-tag `link`) so they sync, preview, and re-share like any file. The system share sheet is the native quick action because neither OS allows injecting buttons into arbitrary apps.
- **Hub-less pairing (implemented):** a trusted device can start a signed, expiring LAN pairing session (`trove-pair:v4:<base64url cbor>` with an ephemeral LAN port and alternate interface addresses) shown as a QR code and copyable text; a new device scans/pastes it, both sides show the same 6-digit safety code, and the inviter explicitly approves or declines by device name/platform. On approval the joiner receives the signed trust bundle and an initial peer sync over the same Noise-sealed TCP connection (keys pinned via the signed invite) — no Hub required. Pairing is cancellable/restartable, and local-only vaults can enable Nearby (LAN) discovery/listening, receive signed announcements, and sync peer-to-peer with their trusted devices.
- **Hub trust model (v1):** trusted vault member — HTTPS in transit, Argon2id web login, encrypted host disk at rest. Zero-knowledge/envelope encryption is a later option.

## Repository layout

```
trove/
├── docs/IMPLEMENTATION_PLAN.md    plan + Hub/selective-sync addendum
├── design/                        mockups, icon, renders (HTML/CSS is design-only)
├── core/
│   ├── trove-core/                ledger, blobs, policy, Noise, classification
│   ├── trove-ffi/                 UniFFI bindings
│   └── trove-cli/                 headless demo / harness
├── hub/trove-hub/                 Hub server + embedded web UI + tests
├── scripts/                       build + smoke scripts
├── Dockerfile, docker-compose.yml, deploy/Caddyfile
├── GATES.md                       slice gates + handoffs
├── apple/                         XcodeGen Xcode project: TroveMac, TroveiOS, TroveShare + XCFramework
└── android/                       Compose app (built; Gradle project, share target, tests next)
```

## Open defaults (locked for the build)

1. Shared Rust core with 100% native UIs; UniFFI for binding generation.
2. Optional self-hosted Hub as a trusted vault member + web client; no Trove-operated cloud; no public share links in v1.
3. LAN sync + Apple peer-to-peer; remote sync via the Hub. No STUN/TURN/NAT traversal between devices in v1.
4. Minimums: macOS 26, iOS 26, Android 12+ targeting API 37. Android native libs support 16 KB pages.
5. v1 share scope: files, images, PDFs, audio/video, plus shared text and links (stored as `*.txt` notes and Markdown link notes for single URLs). Hub-less pairing uses a signed one-time LAN invite (`trove-pair:v4:`) with a matching 6-digit safety code, explicit inviter approval, Noise-pinned key exchange, and a signed trust bundle.
6. Vault excluded from device cloud backups; no recovery phrase. Trash retention ~30 days.
7. "Trove" trademark/store-name clearance still needed before public release.

## Android app

- On first launch, tap **Scan QR code** and scan the QR shown at **Hub → Devices → Create pairing code** (or paste the text code), then approve the phone in **Waiting for approval**. The QR page is live; pairing codes are compact `trove-pair:v3:` base64url (legacy v2 hex still accepted).
- The app syncs the library, shows thumbnails/categories/tags, and syncs changes from the Devices tab or on return to foreground.
- From any app, **Share → Trove / Save to Trove** stages the file, link, or text, imports it into the vault, and syncs it to the Hub (links become Markdown link notes; other text becomes `.txt` notes).
- Install on a connected phone: `adb install -r android/app/build/outputs/apk/debug/app-debug.apk` (debug signing, 73 MB).
- Details and known limits: [`android/README.md`](android/README.md).

## Next slice

1. **macOS verification polish:** manually test menu bar drag-out into OpenCode/Finder/Mail, Quick Look, ShareLink targets, export panel; Developer ID signing/notarization and release packaging.
2. **Mobile/mac polish:** organize + selective-sync controls, adoption, and Android WorkManager background sync are done; next: Android release signing/minify, iOS background refresh (optional), manual UI tap-through.
3. **LAN transport:** core/FFI/CLI + Nearby panels done on macOS/iOS/Android (Bonjour/mDNS + Noise-TCP, manual `ip:port` fallback); next: real two-device mDNS/permission matrix and optional AWDL.
4. **Remaining hardening:** real two-device LAN/mDNS matrix, Mac drag-out matrix, Developer ID/notarization, WorkManager background sync, Android release signing.
