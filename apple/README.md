# Apple apps

Implemented so far:
- `Shared/` — `LanDiscovery.swift` (Bonjour `_trove._tcp` browser + advertiser shared by Mac and iOS) and `QRCode.swift` (CoreImage QR rendering for LAN pairing codes).
- `TroveMac/` — macOS 26 SwiftUI + AppKit app: 15s background Hub sync (App Nap-prevented) + signed LAN announcement watcher/broadcaster, new-file menu-bar count badge + macOS notifications + Glass chime (toggle in Hub & Sync → Alerts), native macOS notifications + menu-bar badge (webhooks are handled centrally by the Hub's Devices → Webhooks), main library window (sidebar with Library/Smart Collections/Tags/Devices, adaptive file grid with thumbnails, content-first inspector with ShareLink/Quick Look/Export/Star/Trash, collapsible Details), Hub onboarding/pairing + sync, Hub & Sync pane with trusted/removed devices and re-pair, drop-to-import, and AppKit `NSStatusItem`/`NSPopover` menu bar with recents, drop zone and real file-URL drag-out. Bundle `com.trove.mac`, App Sandbox + network client + user-selected files entitlements.
- `TroveiOS/` — SwiftUI app (QR scan/paste onboarding, Hub pair + sync via async UniFFI, Library, file detail, Devices + Nearby (LAN) card, Settings, Re-pair flow, App Group inbox ingestion).
- `TroveShare/` — Share Extension `com.trove.native.share` ("Save to Trove"): links the Rust core + generated bindings, imports staged attachments plus shared plain text and web links (text → `.txt` note, single URL → Markdown link note) into the shared App Group vault (`group.com.trove.native/TroveVault`) and syncs straight to the Hub from the share sheet; compact SwiftUI confirm sheet with saving/syncing status. Legacy app-private vaults migrate into the App Group on first main-app launch.
- Build: `xcodegen generate`; simulator/device xcodebuild with your Apple Development team ID (set `DEVELOPMENT_TEAM` in Xcode or pass it to `xcodebuild`); bundle `com.trove.native`. macOS: `bash scripts/mac-smoke.sh` (Debug) or `MAC_SIGN=release bash scripts/mac-smoke.sh` (Release + hardened runtime, no get-task-allow); bundle `com.trove.mac`.
- Still planned: shared `TroveKit` Swift package (currently Mac/iOS share design tokens and patterns by copy).

Original plan:

- `TroveMac/` — SwiftUI library window + AppKit `NSStatusItem`/`NSPopover` menu bar popover with real file-URL drag-out.
- `TroveiOS/` — SwiftUI Library, File Detail, Nearby/Devices, Settings.
- `TroveShare/` — Share Extension that streams items into the App Group inbox.
- `Packages/TroveKit/` — shared Swift views/design tokens and the `TroveCore.xcframework` binary target.

Already working from the core side:

- `scripts/build-apple-core.sh` builds `build/apple/TroveCore.xcframework` (macOS arm64, iOS arm64, iOS simulator arm64+x86_64) and generates Swift bindings in `build/bindings/swift/`.
- `scripts/apple-smoke.sh` compiles and runs a Swift program that creates/opens a vault, imports a screenshot, renames/tags it, and verifies persistence. It prints `SWIFT_FFI_OK`.
- The generated Swift bindings now include async Hub functions: `pairWithHub(dataDir:code:name:platform:timeoutSecs:)`, `syncVaultWithHub(dataDir:)`, `vaultExists(dataDir:)`, and `hubUrlForVault(dataDir:)` (same flow as the Android app).
