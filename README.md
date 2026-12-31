# Trove

**Trove gets files to all of your devices — directly.**

Save a file, photo, link, or note from any app on your phone or computer, and it lands on your other devices in one private, automatically organized library. No Trove account, no Trove-operated cloud, and no central server required: paired devices talk to each other over your local network, and any paired device can pass files along to the others.

A self-hosted **Trove Hub** is optional — useful as an always-on relay for remote sync and a web library — but it is just another trusted peer, not the thing Trove is built around.

## Why Trove

- **Send anything from anywhere.** iOS and Android share sheets accept files, photos, videos, PDFs, plain text, and links; macOS accepts drag-and-drop, file picker, and clipboard text/links, and its menu bar lets you drag real files straight into Finder, Mail, or OpenCode.
- **Devices first, server optional.** Pair two devices directly with a QR code and a 6-digit safety code — no Hub needed. A local-only vault works with zero infrastructure, and paired LAN devices sync directly with each other.
- **A mesh, not just a hub.** Every paired device keeps the signed library ledger and the files it has, and can hand them on to other trusted devices when they connect. An always-on Mac can carry new files between devices that are never online at the same time; the Hub is simply a convenient always-on peer.
- **Reach remote devices when you need to.** When devices aren't on the same network, the optional self-hosted Hub bridges them over HTTPS/WSS (or put devices on a VPN/overlay). No Trove-run relay.
- **Organized automatically.** On-device rules sort files into Screenshots, Photos, Documents, Media, Archives, and Other with editable tags; manual edits always win over automation.
- **Yours, private by default.** Everything is end-to-end encrypted with Noise XX between paired devices, the ledger is signed and hash-chained, there is no analytics, and vaults are excluded from iCloud/Google device backups.

## How sync works

```text
  same Wi-Fi / LAN — direct, Noise-encrypted, peer-to-peer

   ┌────────┐   ◄──────────────►   ┌────────┐   ◄──────────────►   ┌────────┐
   │ iPhone │                      │  Mac   │                      │ Pixel  │
   └───┬────┘                      └───┬────┘                      └───┬────┘
       │                               │                               │
       └───────────────►  optional Hub  ◄──────────────────────────────┘
                  (remote sync + web library)
```

- **Hub-less pairing** — any vault, local-only or Hub-paired, can show a one-time `trove-pair:v4:` QR/code in **Devices → Pair nearby device (no Hub)**. The joining device scans or pastes it, both show a matching 6-digit safety code, and the inviter approves the device by name. The signed trust bundle and files move over Noise-sealed TCP — no Hub is involved.
- **LAN direct sync** — paired devices discover each other over Bonjour/mDNS (`_trove._tcp`), sync over Noise-encrypted TCP, and announce new files with signed, hash-only UDP broadcasts. This works for local-only vaults and Hub-paired vaults alike.
- **Store-and-forward mesh** — any trusted device that has a file can serve it to another trusted device. A Mac paired with your phone and laptop relays files between them even if they never meet directly; a Hub does the same job for devices that aren't on a shared LAN.
- **Remote sync** — when devices aren't on the same network, sync goes through the optional self-hosted Hub (or a VPN). v1 does not do STUN/TURN NAT traversal for direct internet peer-to-peer connections.
- **Selective sync** — the ledger metadata (names, tags, categories) is everywhere; file bytes follow per-device policy. Phones default to auto-fetching small, non-media files; you can pin files, exclude them from auto-fetch, or remove a local copy while other peers keep it.

## Screenshots

| Trove Hub (web, optional) | macOS app |
| --- | --- |
| ![Trove Hub web library](docs/screenshots/hub-library.png) | ![Trove macOS library with inspector](docs/screenshots/macos-library.png) |

| iOS app | Android app |
| --- | --- |
| <img src="docs/screenshots/ios-library.png" width="300" alt="Trove iOS library"> | <img src="docs/screenshots/android-library.png" width="300" alt="Trove Android library"> |

| Hub file detail | Android file detail |
| --- | --- |
| ![Trove Hub file detail](docs/screenshots/hub-file.png) | <img src="docs/screenshots/android-detail.png" width="300" alt="Trove Android file detail"> |

<sub>Screenshots use a synthetic demo vault; no personal files are shown.</sub>

## What's built

| Area | State |
| --- | --- |
| [`core/trove-core`](core/trove-core) | Signed hash-chained ledger, HLC + LWW convergence, pairing invites + trust bundles + revocation, content-addressed 4 MiB chunk blob store, Noise XX handshake/sealing, sync wire protocol, auto-classification, selective-sync policies, persistence, tests. |
| [`core/trove-ffi`](core/trove-ffi) | UniFFI 0.33 `TroveVault` plus Hub sync, LAN peer sync, announcements, and Hub-less LAN pairing (`lan_pairing_start` / `LanPairingSession`) for all apps. |
| [`core/trove-cli`](core/trove-cli) | `demo` (offline encrypted three-peer simulation) and `init` / `import` / `pair` / `sync` / `list` for pairing with a Hub. |
| [`hub/trove-hub`](hub/trove-hub) | Optional Rust Axum server + web library: password login, uploads, previews, download, organize/search, device pairing/approval, webhooks, encrypted `/ws/sync`, persistence. |
| [`apple/`](apple) | macOS 26 app (`TroveMac`: library, inspector, Hub & Sync, Nearby LAN, menu-bar popover with drop-to-import and real file drag-out) and iOS 26 app (`TroveiOS` + `TroveShare` Share Extension for files/images/videos/text/links). |
| [`android/`](android) | Kotlin + Jetpack Compose app (`dev.trove.app`): library, file detail sheet, Devices/sync, Nearby LAN, share target for files/text/links, WorkManager background sync. |
| [`Dockerfile`](Dockerfile) + [`docker-compose.yml`](docker-compose.yml) | Optional Hub image; Caddy TLS profile for HTTPS/remote access. |

## Quick start

### LAN only — no Hub, no server

1. Install the apps on your devices (build steps below; debug builds are fine).
2. On the first device, choose **Use Trove without a Hub** if it has no vault yet, or open **Devices → Pair nearby device (no Hub)** → **Create pairing code**.
3. On the second device, open onboarding, **Scan QR code** (or paste the `trove-pair:v4:…` code), confirm the **6-digit safety code** matches, and tap **Approve** on the first device.
4. Keep **Nearby (LAN) → Discoverable** on for both devices. Share files, photos, links, or text into Trove from any app — paired devices announce and sync directly over your local network.

### Optional Hub (remote sync + web library)

```sh
cp .env.example .env    # set a long unique TROVE_HUB_PASSWORD
docker compose up -d --build
# open http://127.0.0.1:8080
```

For HTTPS / remote access, set `TROVE_DOMAIN` and `TROVE_COOKIE_SECURE=true` in `.env` and run `docker compose --profile tls up -d --build` (or put your own TLS proxy in front). See [`hub/README.md`](hub/README.md) and [`deploy/HOME_SERVER.md`](deploy/HOME_SERVER.md).

### Try the core demo

```sh
cargo run -p trove-cli -- demo
```

It prints `DEMO OK` after pairing three simulated devices, auto-filing a screenshot, keeping a 2 MB video off the "phone" while other devices keep it, fetching/removing bytes on demand, converging concurrent edits, and exchanging an encrypted Noise XX message.

### Remote sync with the Hub (CLI reference client)

1. Start the Hub, sign in, and open **Devices → Create pairing code**.
2. On a device:
   ```sh
   cargo run -p trove-cli -- pair --dir ~/trove-phone --code-file pairing-code.txt \
     --name "CLI Phone" --platform cli
   ```
   Approve the request under **Waiting for approval** on the Hub.
3. Sync over the encrypted WebSocket:
   ```sh
   cargo run -p trove-cli -- sync --dir ~/trove-phone
   ```

## Build and test

Requirements: Rust (stable, tested on 1.101), Xcode 27 for Apple targets, Android NDK r28+ for Android targets, Docker for the Hub image. Design renders need Node + Playwright.

```sh
cargo test --workspace                 # core + FFI + Hub tests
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

[`GATES.md`](GATES.md) records acceptance gates and handoffs; [`docs/IMPLEMENTATION_PLAN.md`](docs/IMPLEMENTATION_PLAN.md) has the full design and trust model.

## Architecture in one minute

- **Native UIs:** SwiftUI + AppKit on macOS (main window + menu-bar popover), SwiftUI + Share Extension on iOS, Kotlin + Jetpack Compose + Material 3 on Android. No Electron/React Native/Flutter/web view in the native apps.
- **Shared core:** one Rust library (`trove-core`) linked into all apps via UniFFI; the Hub uses the same crate.
- **Ledger + blobs:** every change is a signed, hash-chained op ordered by a hybrid logical clock; files are content-addressed (SHA-256, 4 MiB chunks) and deduped. Metadata syncs everywhere; bytes move only where a device's policy asks.
- **Pairing & trust:** Hub-less LAN pairing uses a signed, expiring invite with explicit device approval, a matching safety code, a Noise XX channel pinned to the inviter's key, and a signed trust bundle. Hub pairing uses a one-time signed invite + admin approval. Unpaired or revoked devices are rejected before any ledger data flows.
- **LAN transport:** Bonjour/mDNS (`_trove._tcp`) + Noise XX over TCP (`lan_sync_with_peer` / `lan_serve_peer`), plus Ed25519-signed hash-only UDP announcements (port 47821) so paired devices sync new files immediately.
- **Hub:** another trusted peer with its own keys, ledger, and blob store, reachable over HTTPS/WSS (Noise-sealed), with a web library and optional `files.added` webhooks.
- **Share targets & drag-out:** iOS Share Extension and Android `ACTION_SEND` import files, images, movies, text, and links; macOS accepts drops/picker/clipboard and exports originals as real `public.file-url` drags. Shared text/link notes are stored as regular `.txt` / `.md` files so they sync and preview everywhere; single URLs are Markdown link notes (auto-tag `link`), and clicking a link note opens your default browser.
- **No Trove cloud:** no accounts, analytics, or cloud backups; vaults are excluded from device backups.

## Repository layout

```
trove/
├── docs/IMPLEMENTATION_PLAN.md    design + Hub/selective-sync addendum
├── docs/screenshots/              README screenshots
├── design/                        mockups, icon, renders (HTML/CSS is design-only)
├── core/
│   ├── trove-core/                ledger, blobs, policy, Noise, classification, pairing
│   ├── trove-ffi/                 UniFFI bindings, Hub client, LAN sync/pairing
│   └── trove-cli/                 headless demo / harness
├── hub/trove-hub/                 optional Hub server + embedded web UI + tests
├── scripts/                       build + smoke scripts
├── Dockerfile, docker-compose.yml, deploy/Caddyfile
├── GATES.md                       slice gates + handoffs
├── apple/                         XcodeGen project: TroveMac, TroveiOS, TroveShare + XCFramework
└── android/                       Compose app (Gradle project)
```

## Current limits (v1)

- **No direct internet NAT traversal.** Devices on the same LAN sync peer-to-peer; across networks, use the optional self-hosted Hub or a VPN/overlay. There is no Trove-operated relay.
- **No public share links, accounts, or multi-user vaults.** The Hub web library requires a logged-in session.
- **No cloud backup or recovery phrase.** Vaults are excluded from iCloud/Google backups; losing all devices loses the vault unless you export/back it up.
- **Existing vaults can't merge.** Joining a device's existing vault starts a fresh vault on the joining device; to switch a local-only device to another vault, clear it first via Settings → Pairing and pair again.
- **Platform minimums:** macOS 26, iOS 26, Android 12+ (targets API 37; Android native libs support 16 KB pages). No Windows or Linux native client in v1.
- **Release work remaining:** physical two-device camera/QR tap-through on real Wi-Fi, macOS drag-out matrix verification, Developer ID signing/notarization, Android release signing, and "Trove" name clearance.

## Platform docs

- [`apple/README.md`](apple/README.md) — macOS/iOS app structure, Share Extension, build notes.
- [`android/README.md`](android/README.md) — Android app details, share target, LAN/permissions, known limits.
- [`hub/README.md`](hub/README.md) — optional Hub setup, API, security notes, and deploy guide.
- [`design/README.md`](design/README.md) — design direction, mockups, and renders.
- [`GATES.md`](GATES.md) — acceptance gates and remaining handoffs.
