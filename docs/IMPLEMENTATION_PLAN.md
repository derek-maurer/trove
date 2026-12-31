# Trove — Implementation Plan

**Status:** Draft v0.2 — build started (Slice 1) · **Date:** December 30, 2026
**Design mockups:** [`design/mockups.html`](../design/mockups.html) · renders in [`design/renders/`](../design/renders/) · **Slice 1 gates:** [`GATES.md`](../GATES.md)

> **v0.2 addendum:** the approved scope now includes an optional self-hosted **Trove Hub** (Docker + web client) and **selective sync**. Section 14 records the final Hub/selective-sync design; where earlier sections say "no server", "no web client", or "local-only", section 14 supersedes them. Section 1 has been updated to match; the rest of the document remains the original design record.

---

## 1. What we are building

Trove is a private file trove for one person's own devices: **macOS, iOS, and Android**, plus an optional self-hosted **Trove Hub** that runs in Docker and serves a web client. Save a file from any app, and it lands in a shared, automatically organized library. Paired devices sync directly on a local network; the optional Hub adds remote sync, an always-on storage peer, and browser access. There is no Trove account, no Trove-operated cloud, and no telemetry.

The product promise, in six sentences:

1. **Save from anywhere.** iOS Share Extension and Android share target ("Save to Trove"); drag-and-drop, file picker, and a menu bar drop zone on the Mac.
2. **Find it automatically.** On-device rules classify files into smart collections — starting with Screenshots, Photos, Documents, Media, and Archives — and add editable tags.
3. **Drag it out.** The macOS menu bar popover lists recent files and each row is a real drag source for OpenCode, Finder, Mail, or any app that accepts files.
4. **Sync without a cloud.** Devices are paired once with a QR code, authenticate every connection, and exchange a signed ledger of metadata plus content-addressed file bytes. On a LAN they sync directly; across networks they sync through your own Hub over HTTPS/WSS.
5. **Choose what lives where.** Ledger metadata is everywhere; bytes follow per-device policies. A phone can keep a large video on the Hub and fetch it only when asked.
6. **Work offline.** Every device keeps the full metadata ledger; edits converge when devices meet again. Any always-on Mac or the Hub can carry files between devices that are never online at the same time.

### Non-goals for v1

- No Trove accounts, Trove-operated cloud, third-party analytics, or telemetry. A user-hosted Hub is optional and self-managed; there is no Trove-run relay.
- No device-to-device NAT traversal (STUN/TURN) in v1. Remote sync goes through the Hub; direct LAN sync and Apple peer-to-peer/Wi-Fi Aware (nearby Apple devices) remain for local networks. A user-managed VPN that puts devices on one LAN also works.
- No multi-user or shared vaults. Every paired device sees the whole vault. This is one person's trusted-device mesh.
- No automatic photo-library backup or background camera-roll sync. Files are saved explicitly.
- No file-content editing, public share links, Windows, or Linux client in v1. The Hub's browser UI is the one web surface; native apps stay SwiftUI/AppKit and Compose.
- No cloud backup of Trove data by Trove: vault data is excluded from iCloud and Google device backups. Backing up the Hub's `/data` volume is the user's responsibility.
- No zero-knowledge Hub in v1: the Hub is a trusted vault member. Envelope encryption is a designed-for later option.

### Definition of done for v1

- Mac, iPhone, and Pixel can pair in any order and all end up with the same ledger.
- A screenshot shared from Safari/Photos on iPhone appears in the Mac menu bar popover within seconds on the same Wi-Fi, already in **Screenshots** with sensible tags.
- Dragging that row from the menu bar into OpenCode produces a real PNG file.
- Renaming, tagging, starring, trashing, and manual category changes converge across all three devices, including after offline edits and interrupted transfers.
- A remote phone can pair with the user's Hub and sync through it; the Hub web client can browse, search, upload, download, organize, and pair devices.
- A large file on the Hub can stay off the phone: metadata visible, bytes on demand, pin/remove/exclude controls working.
- No network request leaves the peer group or the user's own Hub; the app works with no account and no Trove-operated service.

---

## 2. Recommended architecture at a glance

| Layer | Choice | Why |
| --- | --- | --- |
| macOS UI | **SwiftUI + AppKit bridges** (status item, popover, drag source, Quick Look) | Native window/menu-bar behavior; AppKit for `NSStatusItem`, `NSPasteboard`, `NSFilePromiseProvider`. |
| iOS UI | **SwiftUI + Share Extension** | Native library and share-sheet experience; no injected buttons. |
| Android UI | **Kotlin + Jetpack Compose + Material 3** | Native Android look and lifecycle; share target in the system Sharesheet. |
| Shared core | **Rust workspace (`trove-core`)** exposed with **UniFFI** | One implementation of ledger, CRDT merge rules, protocol, crypto, chunking, and classification rules across all three apps. UIs stay 100% native. |
| Local storage | **SQLite** materialized view + append-only ledger + content-addressed blob/chunk store | Fast queries, deterministic rebuild, dedupe, resumable transfers. SQLite lives inside `trove-core`. |
| Discovery | **Bonjour/mDNS** on Apple and Android (`_trove._tcp`) | Only cross-platform zero-config local discovery that is native on both. |
| Transport | **Reliable ordered byte stream** — TCP on a shared LAN; Apple peer-to-peer (AWDL) for Apple↔Apple; optional Wi-Fi Aware fast path later | Same protocol over any stream; no router required for Apple-only pairs. |
| Security | **Noise XX** handshake using per-device X25519 keys; **Ed25519**-signed ledger ops; pinned paired devices | Mutual authentication and encryption without a PKI or cloud. |
| Content identity | **SHA-256** whole-file hash; fixed **4 MiB chunks**; per-file chunk manifest | Built-in crypto, dedupe, resumable transfers, easy verification. |
| Classification | Versioned rules in `trove-core` + platform signals (UTI/MIME, EXIF, dimensions, filename, on-device OCR/labels later) | Consistent results, no network models, manual overrides always win. |

### Why a shared Rust core is compatible with "native apps"

The user-facing apps are native SwiftUI/AppKit and Jetpack Compose. The core is a native static library linked into each app — not a JavaScript runtime, web view, or cross-platform UI toolkit. It removes the highest-risk duplication: three separate implementations of signed-op verification, conflict resolution, and chunk sync **will** drift and corrupt a shared ledger.

This is the one decision worth a short Phase 0 gate (see §10). If a Rust core is rejected, the fallback is a written protocol spec plus separate Swift and Kotlin cores with a shared conformance suite; expect meaningfully more work and higher divergence risk.

### Alternatives considered and rejected

- **CloudKit / Google Drive / Firebase:** violates the no-cloud requirement.
- **Syncthing-style folder sync:** syncs bytes but does not give a unified mobile "Save to Trove" inbox, on-device classification, a recent-files drag shelf, or a simple per-file metadata ledger.
- **MultipeerConnectivity / Nearby Connections:** excellent on their own platform, but not a cross-platform pair. They cannot be the baseline transport.
- **Automerge/Yjs-style CRDT document:** more general than needed for file metadata, heavier to embed and audit, and often pulls in a JS/wasm runtime. A signed op log with precise LWW registers is enough and easier to reason about.
- **Three independent platform cores:** tempting for purity, but the divergence risk is concentrated in exactly the code that must never disagree.

---

## 3. System architecture

```mermaid
flowchart TB
  subgraph MAC["macOS app — SwiftUI + AppKit"]
    MUI["Main window<br/>Menu bar popover + drag-out"]
  end
  subgraph IOS["iOS app — SwiftUI + Share Extension"]
    IUI["Library UI<br/>Save to Trove extension"]
  end
  subgraph AND["Android app — Kotlin + Compose"]
    AUI["Library UI<br/>Share target + Direct Share"]
  end

  MUI --> MSH["Platform shell<br/>Network.framework, AWDL, drag, Quick Look"]
  IUI --> ISH["Platform shell<br/>Network.framework, App Group, Vision"]
  AUI --> ASH["Platform shell<br/>NsdManager, sockets, FGS, ML Kit"]

  MSH <-->|"Noise-framed stream<br/>LAN or AWDL"| ISH
  ISH <-->|"LAN"| ASH
  ASH <-->|"LAN"| MSH

  MSH --> CORE["trove-core (Rust, UniFFI)"]
  ISH --> CORE
  ASH --> CORE
  CORE --> DB[("Ledger + SQLite view")]
  CORE --> BLOB[("Content-addressed blob store")]
```

### 3.1 Responsibility split

**Platform shell (native, thin):**
- Discover peers and open reliable byte streams.
- Tell the user why local-network access is needed; request OS permissions.
- Handle app lifecycle, background limits, notifications, share targets, file pickers, drag-and-drop, and thumbnails.
- Extract local signals for classification (UTI/MIME, image dimensions, EXIF, duration, OCR text presence, labels) and hand them to the core.
- Render UI from core state.

**`trove-core` (Rust, shared):**
- Device identity, trust store, pairing state machine, vault ID.
- Ledger ops, signatures, HLC timestamps, merge/materialization, snapshots.
- Sync engine: handshake, vector-clock diff, op replication, blob manifests, chunk requests, resume.
- Content-addressed chunk store, hashing, verification, garbage collection.
- Classification rules and tag normalization.
- SQLite schema, queries (search, smart collections), change notifications across FFI.
- The core is transport-agnostic: the platform shell supplies byte streams and lifecycle ticks; the sync state machine itself is deterministic and testable in memory.

### 3.2 Repository shape

```
trove/
├── README.md
├── docs/
│   └── IMPLEMENTATION_PLAN.md
├── design/
│   ├── mockups.html / mockups.css
│   ├── app-icon.svg
│   ├── render.mjs
│   └── renders/
├── core/                       # Rust workspace (from Phase 0)
│   ├── trove-core/             # ledger, store, sync, classification rules
│   ├── trove-ffi/              # UniFFI surface
│   └── trove-cli/              # headless peer / protocol test harness
├── apple/
│   ├── project.yml             # XcodeGen
│   ├── Packages/TroveKit/      # Swift package: design system, core wrapper, shared views
│   ├── TroveMac/               # macOS app target
│   ├── TroveiOS/               # iOS app target
│   └── TroveShare/             # iOS Share Extension
└── android/
    ├── app/                    # Compose app, share target activity, FGS
    └── core-bridge/            # generated UniFFI bindings + JNI packaging
```

`design/` is already populated. HTML/CSS is only the mockup medium; nothing in the shipped apps uses JavaScript or a web view.

---

## 4. Data model: the ledger

### 4.1 Identity and trust

- Each installation generates an **Ed25519 signing key** and an **X25519 static key** for Noise. Private keys are generated/stored through Keychain on Apple and Keystore-backed encrypted storage on Android; the key material itself never leaves the device. (Apple's Secure Enclave does not natively hold Ed25519 keys, so the goal is hardware-wrapped storage, not hardware-native Ed25519; this is called out explicitly to avoid overclaiming.)
- `device_id = SHA-256(signing_public_key)` truncated/encoded as a stable fingerprint.
- A **vault** is identified by a random 128-bit `vault_id` created by the first device. There is no central owner; any currently trusted device can pair or revoke another device.
- Pairing is transitive trust: every trusted device stores the same `device.paired` and `device.revoked` ops in the ledger.

**Pairing flow**

1. Existing device shows a QR valid for a short window (e.g. 2 minutes) containing a **signed pairing invite**: `vault_id`, inviter `device_id`, inviter signing public key, inviter X25519 static public key, a one-time nonce, expiry, and protocol version, signed by the inviter's Ed25519 key. The QR is not a bearer secret by itself.
2. New device verifies the invite signature and that the signing key hashes to the inviter's `device_id`, pins the inviter's X25519 static key from the invite, connects on the local network, and runs the Noise XX handshake. This binds the QR identity to the Noise peer and blocks a swapped-key MITM during pairing.
3. Both display a short matching code derived from the handshake transcript; inviter confirms the new device's name and platform; new device accepts.
4. Inviter appends a signed `device.paired` op with the new device's public keys. Both store each other as trusted. The new device then pulls the ledger, snapshot, and blobs.
5. No camera? Both devices on the same LAN can show a short code and pair by confirmation.
6. **Implemented LAN (no-Hub) variant:** the inviter creates a signed, expiring `trove-pair:v4:<base64url cbor>` invite (signed `PairingInvite` + ephemeral LAN `ip:port` and alternate interface addresses) shown as QR/code. The joiner connects over Noise XX pinning the inviter key from the signed invite, sends its `DevicePublic`; both display the same 6-digit safety code (derived from the invite nonce); the inviter explicitly approves/declines; approval appends `device.paired`, sends the signed `TrustBundle`, and runs the initial peer sync over the same connection. Pending invites are persisted (`pending_invites.json`) and sessions are cancellable.

**Revocation:** a trusted device appends `device.revoked` for a lost device. Other trusted devices refuse new handshakes with it and ignore its ops after the revocation point. Already-downloaded data cannot be un-learned from a stolen device; optional vault re-keying / remote wipe is a later enhancement, not a v1 claim.

### 4.2 Op envelope

Every change is one signed, immutable op in its origin device's log:

```
LedgerOp {
  v:        1,
  vault:    vault_id,
  device:   device_id,
  seq:      u64,            // 1, 2, 3… per device, no gaps
  prev:     hash | null,    // hash of previous op from this device
  hlc:      (unix_ms, counter, device_id),
  kind:     op kind,
  payload:  canonical CBOR,
  sig:      Ed25519(device_key, canonical CBOR of fields above)
}
```

- **Canonical CBOR** makes signatures reproducible across languages/platforms.
- `prev` chains each device's log; a missing or altered op is immediately detectable.
- `hlc` is a hybrid logical clock. When a device receives an op with a higher HLC, its clock advances, so causal edits sort after what was seen. Skewed wall clocks only affect tie-breaking, never correctness.
- Global order: sort by `(hlc, device_id)` for deterministic LWW resolution.

### 4.3 Op kinds for v1

| Op | Payload | Merge rule |
| --- | --- | --- |
| `file.added` | `content_hash`, `size`, `manifest_hash`, `chunk_size`, `display_name`, `mime`, `captured_at`, `origin_platform`, `signals`, `auto_category`, `auto_tags` | Idempotent by `content_hash`. First valid add defines immutable metadata; later adds for the same content are recorded as additional origins/aliases. |
| `file.renamed` | `content_hash`, `name` | LWW register on display name. |
| `file.tag.set` | `content_hash`, `tag`, `present: bool` | LWW boolean per `(file, tag)`; newer op wins. |
| `file.category.set` | `content_hash`, `category` or `null` | LWW manual override; `null` clears the manual override. Auto category is a separate register. Effective category = `manual ?? auto`. |
| `file.reclassified` | `content_hash`, `auto_category`, `auto_tags[]`, `ruleset_version` | LWW auto registers only; never touches manual category or manual tags. |
| `file.star.set` | `content_hash`, `starred: bool` | LWW boolean. |
| `file.trashed` | `content_hash`, `trashed: bool`, `at` | LWW boolean; `at` drives retention/GC. |
| `device.paired` | device id, signing key, static key, name, platform | Trust set; signed by an already-trusted device. |
| `device.revoked` | device id, reason, at | Trust set; signed by an already-trusted device. |
| `file.availability` | `content_hash`, device id, `have: bool` | Optional/ephemeral hint; not a truth claim about another device's disk. Prefer live peer advertisements when connected; keep last-known for offline UI. |

**Classification provenance is explicit.** Auto category and auto-tag suggestions are written by the device that ingests the file; a later `file.reclassified` can update the auto registers when rules improve. A human manual category or manual tag is never overwritten by auto updates. The UI shows a sparkle/“auto” marker so the user knows why a file was filed somewhere. Auto tags and manual tags render as one combined set in the UI, with manual tags taking precedence on name collisions.

**Deletion and GC:** trash is a synced, LWW flag. The UI hides trashed files everywhere as soon as the op arrives. Bytes stay locally for a default 30-day retention window, then become eligible for GC once no live record references them and no known peer still advertises them. An offline device longer than the window simply deletes them when it learns the tombstone. `Empty Trash` can shorten the window locally with a clear warning that other devices may still hold copies.

### 4.4 Materialized view

SQLite inside the app's private store, rebuilt deterministically from ops (and snapshots):

- `devices`, `trust`
- `files` — content hash (PK), effective category, auto/manual category, name, size, mime, origin, captured/added timestamps, star, trashed, local blob state, manifest info
- `tags` + `file_tags` — normalized lowercase, display-cased as entered
- `peers` / `peer_inventory` — last-known advertised availability
- `sync_queue`, `transfer_progress`
- FTS5 virtual table over file name, tags, category, and (later) OCR text

Snapshots (signed state summaries) let a new or long-offline device join without replaying every op. v1 can replay the full log; snapshot/compaction lands before the log gets large (Phase 3).

---

## 5. Blob store and transfer

### 5.1 Storage layout

```
<app-private data dir>/trove/   (macOS Application Support; iOS Application Support/App Group; Android filesDir)
  identity/                     device keys (wrapped), trust metadata
  ledger/                       ops log + snapshots
  blobs/
    sha256/<prefix>/<content-hash>        assembled file (only after verify)
    chunks/<prefix>/<chunk-hash>          optional chunk cache while transferring
    manifests/<manifest-hash>             canonical chunk list
  inbox/                        platform share-target staging
  thumbnails/                   local cache, never synced
  db/trove.sqlite
```

- **File ID = SHA-256 of the complete plaintext bytes.** This gives natural dedupe: adding the same bytes twice reuses one blob.
- **Chunking:** fixed 4 MiB chunks, chunk hash = SHA-256 of the chunk; the manifest is a canonical list of chunk hashes + sizes, stored as its own small content-addressed object. `file.added` references the content hash and manifest hash.
- Chunks are written to staging, verified, fsynced, and atomically committed. The assembled file is marked available only after every chunk verifies.
- **No cloud backup:** set `NSURLIsExcludedFromBackupKey` on the blob/ledger directories on Apple; Android `android:allowBackup="false"` plus data-extraction rules excluding the vault. No iCloud Drive, CloudKit, Google Drive, or Play services backup.
- At rest, data is protected by OS sandboxing and device encryption. App-level vault encryption and biometric lock are explicit later options; v1's threat model is "trusted personal devices, not a compromised unlocked OS."

### 5.2 Sync protocol

Frames are length-prefixed binary messages inside the Noise-encrypted stream. CBOR for canonical signed payloads; simple fixed headers for frames.

```
HELLO     { protocol_versions[], vault, device, vector_clock }
OPS       { ops[] }                         // missing signed ops, in per-device seq order
OPS_ACK   { vector_clock }                  // durable high-water marks
HAVE      { files: [{ content_hash, chunks: bitmap }] }
WANT      { content_hash, chunks: bitmap }  // receiver asks for what it lacks
MANIFEST  { content_hash, manifest bytes }
CHUNK     { content_hash, index, bytes }
DONE      { content_hash, received: bitmap }
PING/PONG { nonce }                         // keepalive + liveness
ERROR     { code, message }
```

**Connection sequence**

1. **Connect & authenticate.** Noise XX with pinned static keys. Reject unpaired or revoked devices before any ledger data is exchanged.
2. **Hello & negotiate.** Exchange protocol major/minor versions and full vector clocks (`device_id → max seq`). A major-version mismatch ends with a clear "Update Trove" message, never a partial sync.
3. **Ledger first.** Each side sends the ops the other is missing, in per-device order. Verify signature, `prev` chain, seq continuity, vault ID, and trust before applying. A missing predecessor pauses that device's stream until it arrives. `OPS_ACK` only after durable commit.
4. **Then blobs.** After ops, each side knows every file that should exist. Exchange `HAVE` bitmaps for files that are relevant and locally present. For files the peer lacks or only partly has, send `WANT`; sender responds with `MANIFEST` if needed and the missing `CHUNK`s. Chunks are verified and committed as they arrive, so an interrupted transfer resumes from the bitmap next time.
5. **Small first.** Priority order: small files and recently added files before huge archives; a screenshot saved on iPhone should show up in the menu bar before a 4 GB video finishes.

**Why ops before blobs:** the ledger gives every device the full library instantly — names, categories, tags, and availability placeholders — even while bytes are still in flight. That matches the mockups: metadata everywhere, bytes on demand.

**Relay behavior:** every peer stores the full ledger and the blobs it has received. If phone and laptop never meet, but both meet an always-on Mac at different times, the Mac carries ops and blobs between them. This is ordinary gossip, not a special server role.

### 5.3 Availability and eviction

- The ledger says a file *exists*; `HAVE` advertisements say which connected peer currently holds its bytes.
- Every received file stays on the receiving device by default. Under storage pressure (especially iOS), a device may evict an assembled blob while keeping metadata, showing "Available from nearby devices" and fetching on demand.
- UI copy should distinguish "Synced" (metadata and bytes present), "Receiving 68%", "On 2 of 3 devices", and "Not on this device". The mockups use these states deliberately.

---

## 6. Discovery and transport by platform

| Path | macOS | iOS | Android |
| --- | --- | --- | --- |
| mDNS advertise/browse | `NWListener` / `NWBrowser` Bonjour (`_trove._tcp`) | same | `NsdManager` (`_trove._tcp.`) |
| Reliable stream | `NWConnection` (TCP, TLS not needed at transport because Noise runs above it) | `NWConnection` | `ServerSocket` / `Socket` (or `SSLSocket` unused; Noise above plain TCP) |
| Apple peer-to-peer (no router) | `NWParameters.includePeerToPeer = true` (AWDL) for Apple↔Apple | same | Not available |
| Wi-Fi Aware | Not a native macOS framework (Mac Catalyst only) | `WiFiAware` iOS 26+ with entitlement; device/hardware support required | `WifiAwareManager` (API 26+, hardware dependent); Android↔iOS interoperability must be proven on device |
| Cross-platform baseline | Shared Wi-Fi/LAN | Shared Wi-Fi/LAN or Apple peer-to-peer with Mac | Shared Wi-Fi/LAN |

**Baseline decision:** `_trove._tcp` over Bonjour/mDNS + TCP on a shared LAN works on all three platforms with native APIs. Apple peer-to-peer (AWDL) is enabled on Apple devices for Mac↔iPhone without a router. Android joins through the same LAN or a hotspot.

**TXT record (privacy-conscious):** `v=1`, `vk=<8-byte vault fingerprint>`, `dk=<8-byte device id prefix>`, plus protocol minor version. Device names and user-identifying strings are not broadcast; names are exchanged after the authenticated handshake.

**Wi-Fi Aware is a Phase 4 fast path, not a v1 dependency.** Apple added the `WiFiAware` framework in iOS 26 (iOS/iPadOS/Mac Catalyst; entitlement `com.apple.developer.wifi-aware` and `WiFiAwareServices` in Info.plist). Android's Wi-Fi Aware stack is separate. iOS↔Android Wi-Fi Aware pairing/interop is not something to assume from documentation; it needs a real hardware spike. If it works reliably, it becomes an additional transport candidate that carries the same Noise-framed stream. If not, LAN + hotspot fallback still satisfies the product.

**No-router fallback (Phase 4):** Android can start a LocalOnlyHotspot and show a QR with SSID/passphrase; an iPhone can join with `NEHotspotConfiguration` (requires the Hotspot Configuration entitlement and user approval). macOS joins via the user or CoreWLAN. This is for the "no Wi-Fi at all" case; it is not needed for the core v1 promise.

**Network realities to design for:** guest Wi-Fi/client isolation, VPNs, and corporate networks often block mDNS or peer traffic. The Nearby screen must say what is wrong and show a retry; manual peer address entry / hotspot guidance belongs in Phase 4.

---

## 7. Platform implementation

### 7.1 macOS

**App structure**
- One app, one process, two surfaces: a main `WindowGroup` and an AppKit `NSStatusItem` + `NSPopover` hosting SwiftUI content. Closing the window leaves the menu bar item running; Quit removes it and stops sync.
- Login item via `SMAppService.mainApp` (user opt-in in Settings).
- `NavigationSplitView`-style three-pane main window: sidebar, file browser, inspector.

**Menu bar popover and drag-out**
- Recents = newest `file.added` ops from the ledger, not a separate local list.
- Each row is an AppKit-backed drag source using **`NSFilePromiseProvider`** (the file is promised and written when the destination accepts it). This is the key to working with sandboxed destinations such as OpenCode: the destination receives a real file without Trove exposing its internal content-addressed store.
- A row shows thumbnail, name, category, age, and origin; dragging starts from the row/grip; clicking opens the inspector or preview. The window and popover accept dropped files for import.
- Drag-out must be tested against **OpenCode specifically**, plus Finder, Mail, Messages, Notes, and a plain `NSTextView`/terminal drop target. File promises can behave differently by destination; verify early in Phase 0.

**Full app details**
- Sidebar: All Files, Recents, Starred, Trash, smart collections (Screenshots, Photos, Documents, Media, Archives), tags, paired devices with status.
- Grid/list toggle, search (`⌘K`), sort, multi-select where useful, Quick Look previews (`QLPreviewPanel` / `QLThumbnailGenerator`), inspector with metadata, auto/manual tags, availability, and content fingerprint.
- Import: drop onto window/popover, `NSOpenPanel`, optional later "watch folder" using a security-scoped bookmark (not v1).
- Export: `NSSavePanel` or drag-out; an explicit **Export** action creates a user-accessible copy. Auto-organization is virtual in the library, not a mirror of folders on disk.
- Sandbox: App Sandbox on, network client/server, user-selected file read/write, `NSLocalNetworkUsageDescription`, `NSBonjourServices` = `_trove._tcp`. No Full Disk Access.
- Thumbnails: Quick Look / `NSImage` for images; PDF first page; AV asset poster frame; generic type icon fallback. Cached locally by content hash.

### 7.2 iOS

**App structure**
- SwiftUI app with Library, File Detail, Nearby/Devices, Settings; share extension target `TroveShare`.
- App Group container (e.g. `group.<team>.trove`) holds the inbox shared between the extension and the app. The core opens the vault inside the App Group (or moves/link files there); no duplicate stores.

**Share Extension ("Save to Trove")**
- Activation rules accept images, PDFs, movies, files, plain text, and web URLs (`NSExtensionActivationSupportsFileWithMaxCount`, `…ImageWithMaxCount`, `…SupportsText`, `…SupportsWebURLWithMaxCount`). Implemented: a single shared URL becomes a Markdown link note (`*.md`, auto-tag `link`); other shared text becomes a `*.txt` note (see `core/trove-core/src/share.rs`).
- Extension UI: compact sheet with file preview, auto-detected category/tags, destination, nearby-device hint, and one primary **Save to Trove** button. No login, no folder maze.
- The extension **streams** the incoming item into `inbox/<uuid>/` via `NSFileCoordinator`/`FileHandle`; it never loads the whole file into memory. It writes a small JSON marker with original filename, MIME type, and source metadata, then returns.
- Hashing, classification, ledger append, and sync happen in the containing app on next foreground/ingest. The app should try to ingest promptly after a save (e.g. when the user opens Trove; brief `beginBackgroundTask` finishes in-flight work). The UI must not promise instant background sync on iOS.
- **Large-file risk:** share extensions have tight memory and time budgets. Test 50 MB, 500 MB, and multi-GB files on hardware. v1 target: stream-copy typical files up to ~1 GB; for larger items, offer an in-app import path / "Open in Trove" if the extension cannot finish reliably.
- The share sheet label is the extension display name; keep it short ("Save to Trove").

**Background reality**
- iOS has no general background daemon. Sync runs while Trove is foreground, for a short finishing window after foregrounding/sharing, and opportunistically via `BGProcessingTask` when the system schedules it. The Nearby screen must show who is reachable and "Sync now"; the save sheet says "Syncs when Trove opens."
- No cloud APIs, no background upload session, no silent push.

**Other**
- Local network permission via `NSLocalNetworkUsageDescription` + `NSBonjourServices`; permission prompts explained in context.
- Thumbnails via `QLThumbnailGenerator`/`UIImage`; classification signals via `UniformTypeIdentifiers`, `ImageIO` metadata, `AVFoundation`, and later `Vision` (`VNRecognizeTextRequest`, `VNClassifyImageRequest`) — all on-device.
- Wi-Fi Aware (optional): `com.apple.developer.wifi-aware` + `WiFiAwareServices`, gated behind Phase 4 and hardware validation.

### 7.3 Android

**App structure**
- Kotlin, Jetpack Compose, Material 3; single-activity app with Library, File Detail, Devices, Settings. `minSdk 31` (Android 12), `targetSdk 37` (Android 17). Build with Gradle Kotlin DSL and a version catalog.
- Dependencies (keep the set small): Compose BOM + Material 3, Navigation Compose, Room only if needed for UI-owned caches (core owns canonical SQLite), WorkManager, Coroutines/Flow, AndroidX Core, `androidx.sharetarget`. No DI framework required for v1.

**Share target ("Save to Trove")**
- Exported `ShareReceiverActivity` with `ACTION_SEND` and `ACTION_SEND_MULTIPLE` for `*/*` (or narrower MIME filters if review wants it), translucent Material 3 bottom-sheet theme; reads `Intent.EXTRA_STREAM`/`ClipData`. Also publish Direct Share targets (`ShortcutManager` / `androidx.sharetarget`) so Trove can appear in the Sharesheet's direct row.
- The system Sharesheet is where the user picks Trove; Trove's own sheet is the confirmation/auto-organization step shown in the mockups. Setting **Quick save next time** skips that sheet and files immediately with a notification.
- **Copy immediately:** content URI grants are temporary. The receiver streams shared items into app-private storage before returning; for large/multiple files it starts a `dataSync` foreground service with a progress notification (with `FOREGROUND_SERVICE_DATA_SYNC` permission and Android 15+ time limits in mind). Ingest/classification/sync follow in WorkManager or the same foreground window.
- Optional Quick Settings tile: opens Trove's receive screen (file picker / "ready to receive" state). It is a shortcut into Trove, not a way to capture content from another app.
- No broad storage permission. Imports use the Storage Access Framework picker; no `READ_EXTERNAL_STORAGE`.

**Local networking**
- `NsdManager` advertise/browse `_trove._tcp.` plus TCP sockets carrying the Noise-framed protocol.
- **Android 17 Local Network Protection:** when targeting API 37, `ACCESS_LOCAL_NETWORK` is a runtime permission in the `NEARBY_DEVICES` group; it gates mDNS, outgoing/incoming LAN sockets, and `.local` resolution. Declare it, request it in context (Nearby/Devices screen and first sync attempt), and include the Play Console local-network declaration. `NsdManager`'s system picker is an alternative for one-off pairing without broad access, but automatic sync with paired devices needs the runtime permission. If denied, Trove stays a local filing cabinet and explains how to enable it.
- Wi-Fi Aware (optional): `WifiAwareManager` needs `NEARBY_WIFI_DEVICES`/Wi-Fi permissions and compatible hardware; same Phase 4 gate as iOS.

**Other**
- Internal app storage only; `android:allowBackup="false"` with data-extraction rules excluding the vault. Identity keys wrapped with an Android Keystore key (StrongBox when available).
- WorkManager for resumable/periodic catch-up; `dataSync` foreground service for user-initiated transfers that outlive the screen.
- Thumbnails via `ImageDecoder`, `MediaMetadataRetriever`, `PdfRenderer`; classification signals from `ContentResolver` MIME, `ExifInterface`, `MediaMetadataRetriever`, and later bundled ML Kit text recognition/image labeling (on-device only; adds APK size, so measure).

---

## 8. Automatic organization and tagging

### 8.1 Pipeline

1. **Ingest** gives core: original filename, MIME/UTI, size, and any platform signals available without loading the file fully.
2. **Signals** — Phase 1 uses filename, type, dimensions, duration, camera make/model, capture date, and screenshot flags. Phase 3 adds on-device OCR presence/merchant keywords for receipts and image labels for photo subjects.
3. **Rules engine** in `trove-core` (versioned ruleset) assigns:
   - one **primary category** (and confidence/rule id),
   - zero or more **auto tags**,
   - the signals they were based on (stored in the added op for audit/debug).
4. **User edits** (category override, tag add/remove, rename) are separate manual registers and always take precedence.
5. **Reclassification** can be run after a rules upgrade; it emits auto updates, never touching manual edits.

### 8.2 v1 categories

| Category | Signals (in priority order) |
| --- | --- |
| **Screenshots** | Filename/prefix hints (`Screenshot`, `Screen Shot`, localized variants), screen-class dimensions/aspect ratio, no camera EXIF, PNG/HEIC/JPEG, origin platform and capture context. Must beat Photos. |
| **Photos** | Camera EXIF (make/model/lens), image type, pixel dimensions, not a screenshot. |
| **Documents** | PDF, office documents/presentations/spreadsheets, plain text, Markdown, RTF, e-books. Subtype becomes a tag (`pdf`, `spreadsheet`, `markdown`). |
| **Media** | Audio/video containers; duration/codec; tag `audio` or `video`; poster frame. |
| **Archives** | ZIP, 7z, tar, gzip and similar; list contents for display, never auto-extract. |
| **Code** (optional v1 tag or category) | Common source/text file types; auto tag `code`; can remain under Documents if we want a smaller category set. |
| **Other** | Anything unknown is still saved, hashed, synced, and searchable. |

**Screenshot detection is a scored rule, not a single check.** A JPEG from a camera is never a screenshot; a PNG with device-screen dimensions and no camera EXIF usually is. Android `MediaStore` screenshot metadata can help when available; shared content URIs often omit paths. Origin-side detection is more reliable than receiver-side, so the ingesting device classifies and records why.

### 8.3 Tags

- Normalize to lowercase, trim, collapse separators; display user casing; dedupe synonyms in the rule layer.
- Auto tags from signals: `screenshot`, `photo`, `pdf`, `scan`, `has-text`, `receipt`, `portrait`, `landscape`, `audio`, `video`, `archive`, plus origin tags are **not** needed as tags because origin is already metadata (avoid tag clutter).
- Manual tags are free-form (reasonable length limit, e.g. 32 chars, max 12 per file for UI sanity) and synced via ledger ops.
- Search covers names, tags, categories, and later OCR text locally. No cloud OCR.

---

## 9. Security and privacy model

**Protects against**
- Someone on the same Wi-Fi passively sniffing traffic → Noise encryption.
- A random device connecting, impersonating a peer, or replaying frames → Noise XX mutual auth + pinned static keys + nonces + revoked-device rejection.
- A tampered/forged ledger op or chunk → Ed25519 signatures, `prev` hash chains, SHA-256 content/chunk verification.
- Cloud data collection → no cloud code, no third-party analytics, vault excluded from backups.
- Lost device after revocation → no future syncs or pairing; already-downloaded data remains (documented, not hidden).

**Does not protect against (v1)**
- A compromised or unlocked device where Trove is installed; app-level encryption/biometric lock is future work.
- A malicious *currently trusted* device — all paired devices are equally trusted.
- Metadata visible to someone with full filesystem access to an unlocked device.
- Traffic-analysis of local peer connections.

**Operational rules**
- No analytics SDKs; crash reporting is off by default (and if added, opt-in and clearly documented).
- Keep dependencies minimal and pinned; audit crypto/protocol crates.
- Never log file names, tags, or keys. Local logging uses content hashes/op ids only.
- Fuzz the protocol decoder and run tamper/replay tests in CI.
- Security review before TestFlight/internal release; re-review before public release.

---

## 10. Delivery plan

Estimates assume one experienced native engineer with Rust comfort, and are rough. Each phase ends with a demoable exit criterion, not just merged code.

### Phase 0 — De-risk and contract (≈1–2 weeks)

Goal: prove the three scariest things before building UI.

- Create Rust workspace, canonical-CBOR op envelope, signing/verification, chunk manifest, minimal blob store; CLI peer exchanges a ledger op + a file over an in-memory stream.
- Noise XX handshake with pinned keys between two core instances; add tamper/replay tests.
- UniFFI vertical slice: call core from macOS Swift, iOS simulator, and Android emulator; confirm build/size/debug workflow.
- **Spike A:** macOS menu bar popover row dragged via `NSFilePromiseProvider` into OpenCode successfully delivers a real file.
- **Spike B:** Bonjour/mDNS + TCP discovery between a Mac, an iPhone, and an Android device/emulator on one LAN; measure time-to-discover and permission prompts.
- **Spike C (timeboxed):** Wi-Fi Aware iOS↔Android hardware probe only if devices support it; document result either way.
- Record decisions and pin OS/toolchain versions.

**Exit:** vertical slice sends one signed op and one blob between two real processes; drag-out to OpenCode works; Go/No-Go on shared Rust core confirmed.

### Phase 1 — Local vault + Apple apps (≈3–4 weeks)

- Core: full op set, materialization, SQLite/FTS, pairing state machine, trust store, op sync and chunk sync, resume, GC.
- macOS: full library window, sidebar/smart collections, inspector, search, import/export, Quick Look, menu bar popover with drag-out. App Sandbox and local-network permissions configured.
- iOS: Library, File Detail, Nearby, Settings, Share Extension with inbox handoff and auto-organization preview. App Group container wired.
- Classification v1: Screenshots, Photos, Documents, Media, Archives, Other + auto tags + manual overrides.
- Sync: Bonjour LAN + Apple peer-to-peer/AWDL for Mac↔iPhone; QR pairing; revocation basics.
- Tests: core property/simulation tests, signature/chunk verification, XCUITest for primary flows, drag-out manual matrix.

**Exit:** save a screenshot from iPhone share sheet → appears in Mac menu bar as Screenshots, drags into OpenCode; tag/rename/trash on Mac syncs to iPhone; offline edits converge on reconnect.

### Phase 2 — Android + three-device mesh (≈2–3 weeks)

- Android app: Compose Library, File Detail, Devices, Settings; share target activity + bottom sheet + Quick save; Direct Share targets; foreground copy; WorkManager.
- Android discovery/sync: NsdManager + TCP transport; `ACCESS_LOCAL_NETWORK` runtime flow targeting API 37; Keystore-wrapped identity; internal storage/backup exclusion.
- Three-device convergence: Mac ↔ iPhone ↔ Pixel; interrupted transfer resume; partial files; simultaneous edits; revoked device rejection.
- Parity checks for categories, tags, detail states, and availability copy.

**Exit:** same file appears on all three; a 1 GB file interrupts at 50% and resumes; edits made offline on Pixel converge when it rejoins Wi-Fi; Android 17 permission denial leaves the app usable offline with clear guidance.

### Phase 3 — Organization, resilience, polish (≈2–3 weeks)

- On-device OCR/image labels (Vision on Apple, ML Kit on Android) behind a measured toggle; receipt and `has-text` rules; reclassification flow.
- Snapshots + log compaction; storage pressure and eviction UX on iOS; on-demand fetch; trash retention/GC.
- Search upgrades, accessibility (VoiceOver/TalkBack, Dynamic Type/font scale, keyboard nav, contrast, reduce motion), empty/error/loading states.
- Performance: 10k-file library load, 1–2 GB transfers, memory ceilings, battery; background/foreground transition polish.
- Distribution: macOS Developer ID + notarization (or App Store decision), iOS TestFlight, Android internal testing; privacy nutrition labels/data safety ("no data collected"); local-network permission copy.

**Exit:** release candidate on all three platforms; privacy review confirms no network calls beyond paired peers; accessibility pass; demo script end-to-end on real devices.

### Phase 4 — Optional reach (only if v1 is solid)

- Wi-Fi Aware fast path if Phase 0/real hardware proves it (including cross-platform pairing).
- Android LocalOnlyHotspot + iPhone `NEHotspotConfiguration` onboarding for no-router scenarios.
- User-supplied remote endpoint (e.g. VPN/LAN bridge) and manual peer addresses; explicit that Trove operates no relay.
- Shared-vault/multi-user exploration is a separate product decision; not implied by "Trove v2".

### Effort shape

Rough order of magnitude for one engineer: **9–12 focused weeks** to a solid v1 across all three platforms, plus device testing and store review buffers. The core/ledger is the schedule anchor; UI can proceed in parallel once the FFI surface is stable. Adding Wi-Fi Aware or hotspot onboarding is its own spike-sized project.

---

## 11. Testing strategy

| Layer | What | How |
| --- | --- | --- |
| Core logic | Op verification, canonical encoding, HLC/LWW rules, vector clocks, chunk manifests, classification rules | Unit tests + golden vectors; property tests for convergence (random op permutations, duplicates, partitions, clock skew) |
| Sync simulation | Two/three/four peers, disconnects, partial chunks, reordered delivery, revoked peers | In-memory deterministic harness in Rust; `trove-cli` peers over loopback; fault injection |
| Protocol | Decoder robustness, handshake, downgrade attempts, tamper/replay | `cargo-fuzz`, security test vectors, explicit negative tests |
| Persistence | Crash during op/blob commit, GC safety, snapshot rebuild equality | Temp-dir integration tests + kill/restart loops |
| Apple integration | Discovery/AWDL, permissions, share extension inbox, menu bar drag, Quick Look, background transitions | Two real devices + simulator; XCUITest for app flows; manual drag matrix with OpenCode/Finder/Mail/Notes |
| Android integration | Share intents (single/multiple), Direct Share, content URI copy, foreground service, NsdManager, Android 17 permission | Instrumentation tests + real Pixel over Wi-Fi; emulator for UI; adb intent scripts |
| Cross-platform | Same ledger after mixed edits on Mac/iPhone/Pixel; large-file resume; device revocation | Scripted 3-device acceptance run each release; record ledger root hashes and compare |
| UI/UX | Accessibility, large text, dark mode, empty/error states, performance on low storage | XCUITest/Compose UI tests + manual accessibility audit |

**Minimum real-device matrix:** one Mac (Apple silicon), one current iPhone, one current Pixel, one router/AP with client isolation OFF, plus a phone hotspot. Add an Intel Mac only if supported; add a Wi-Fi Aware-capable pair if Phase 4 proceeds.

---

## 12. Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Cross-platform mDNS is blocked (guest Wi-Fi, client isolation, VPN) | Devices can't see each other | Clear Nearby diagnostics; retry; document same-Wi-Fi requirement; hotspot/Android LocalOnly hotspot in Phase 4; no silent failures |
| iOS background limits make sync feel unreliable | User saves a file and expects it on Mac instantly | Set expectations in copy; ingest/sync when Trove opens; foreground + brief background task; Nearby shows reachable peers and "Sync now"; avoid promising always-on iPhone seeding |
| Share Extension cannot copy a multi-GB file before time/memory budget expires | Large share fails | Stream-copy, no hashing in extension; test thresholds on hardware; in-app import fallback; never load file into memory |
| macOS sandbox breaks drag-out for some destinations | Core "drag it out" promise fails | `NSFilePromiseProvider` + AppKit drag source; Phase 0 spike against OpenCode first; destination test matrix |
| Ledger divergence or a sync bug | Duplicate/lost metadata; trust damaged | Single Rust core; deterministic simulation/property tests; signed hash-chained ops; protocol versioning with hard fail on major mismatch |
| Android 17 local-network permission denied or Play declaration rejected | Discovery/sync dead on Android | Request in context with explanation; NsdManager picker for pairing; Play declaration early; app remains useful offline; no misleading "synced" states |
| Wi-Fi Aware iOS↔Android interop doesn't work or entitlement is gated | Fast path unavailable | Keep it out of v1; timeboxed hardware spike; baseline LAN/AWDL unaffected |
| Storage growth on phones | Vault consumes device storage | Dedupe, chunk GC, trash retention, on-demand eviction/re-fetch, clear storage UI; no sync of thumbnails |
| Crypto/protocol mistakes | Security/privacy breach | Use vetted crates for Noise/signatures/hashes; no custom primitives; fuzz and security review; keep protocol surface small |
| iOS 26+/macOS 26+ minimum excludes older devices | Smaller install base (personal use may not care) | Confirm minimums; older Apple OS can be supported later with conditional Wi-Fi Aware, baseline APIs already exist on iOS 18/macOS 15 |
| "Trove" name conflict / App Store availability | Rebrand late is costly | Check trademark and store listings before investing in brand assets; keep strings/design tokens centralized |
| Scope creep (shared vaults, link sharing, Windows) | v1 slips | Hold the non-goals; revisit only after three-device acceptance passes |

---

## 13. Decisions to confirm

These defaults were reviewed and accepted for the v0.2 build (December 30, 2026). Items 1–2 are updated by section 14: shared Rust core confirmed; optional self-hosted Hub added for remote sync + web client, with no Trove-operated cloud.

1. **Shared Rust core (UniFFI) with 100% native UI** — confirmed; native shells link the core.
2. **Network scope:** LAN + Apple peer-to-peer between devices; remote sync through the optional self-hosted Hub (HTTPS/WSS). No device-to-device NAT traversal/STUN/TURN and no Trove-operated relay in v1. Wi-Fi Aware and hotspot onboarding remain later options.
3. **Minimum OS versions:** recommended macOS 26, iOS 26, Android 12+ (target/compile SDK 37). If we need older iPhones/Macs, baseline LAN works back to iOS 18/macOS 15; Wi-Fi Aware stays conditional.
4. **Share scope for mobile:** files, images, PDFs, audio/video in v1, plus shared URLs and plain text (implemented: a single URL becomes a Markdown link note, other text a `.txt` note, stored as regular content-addressed files so they sync/preview on every client).
5. **Cloud backup exclusion:** recommended exclude Trove data from iCloud and Google backups by default. This means losing all devices loses the vault unless the user manually exports; there is no recovery phrase or cloud restore.
6. **Deletion semantics:** trash hides everywhere immediately; bytes retained ~30 days for undo, then GC. Confirm retention.
7. **Name clearance:** "Trove" is a common name; check App Store/Play/trademark before public release.

If these defaults are acceptable, the next action is Phase 0's vertical slice: Rust core + UniFFI on all three platforms, the menu bar drag-to-OpenCode spike, and LAN discovery measurements.

---

## 14. v0.2 addendum — Trove Hub and selective sync

### 14.1 Hub role and topology

The Hub is an optional, self-hosted server packaged as a single Rust binary in Docker. It is **another trusted peer in the vault**, not a separate sync system:

- It has its own Ed25519 signing key, X25519 Noise key, device id, ledger ops, and blob store (same `trove-core`).
- It is always reachable over HTTPS/WSS, so remote devices can sync asynchronously with it. Phones connect outbound; no inbound ports or NAT traversal on devices.
- It serves the web client: browse, search/filter, preview, upload, download, rename, tag, category, star, trash, devices.
- On the same LAN, devices still sync directly (and can sync with the Hub over LAN). The Hub is optional; the network of devices remains peer-to-peer.
- Any device is still a valid store-and-forward peer. A Hub is simply a convenient always-on one.

```
iPhone (remote) ── HTTPS/WSS ──┐
Android (remote) ─ HTTPS/WSS ──┼── Trove Hub (Docker) ── /data volume
Mac (LAN) ─────── LAN ─────────┘        └── web client (browser)
```

### 14.2 Hub transport and sync (implemented in Slice 2)

- **Transport:** WSS (TLS provided by Caddy/reverse proxy) carrying Noise XX-sealed binary WebSocket frames. The Noise session is end-to-end between the device and the Hub's Noise identity; TLS protects the network hop. Devices authenticate with their paired device keys; the Hub authenticates with the key pinned at pairing. Locally `ws://` is supported for development; production uses `wss://`.
- **Pairing remote devices (implemented):** a logged-in Hub admin creates a one-time signed invite (`HubPairingCode` = signed `PairingInvite` + Hub base URL, encoded compactly as `trove-pair:v3:<base64url cbor>`, ~780 chars, 10-minute TTL; legacy `v2:<hex cbor>` codes are still accepted). The 10-minute invite is shown as an inline SVG QR on the Devices page for the phone camera, plus a copyable text code. The device joins locally from the invite, posts its public keys via `POST /api/v1/pair/request`, and stays untrusted while the request is pending. The admin approves/denies on Devices (or admin API). Approval appends the signed `device.paired` op and stores a signed trust bundle; the device polls `GET /api/v1/pair/status/{nonce}` and applies the bundle. Invites are single-claim; no approval means no trust. Native apps will present the same code as a QR plus safety-code confirmation.
- **Wire protocol (implemented in `trove-core/src/sync.rs`):** sequential half-duplex phases over one WebSocket: (1) Hello exchange; (2) device ops → Hub, Hub ops → device (HLC ordered); (3) Hub `wanted_blobs` → device serves manifests/chunks/`blob_done` or `blob_unavailable` → `pull_done`; (4) device `wanted_blobs` → Hub serves per device policy → `pull_done`; (5) Hub `sync_complete`. Chunks are 4 MiB, verified, written to resumable partials. Unknown/unpaired/revoked Noise keys are rejected before any ledger data.
- **Reference client:** `trove-cli pair/sync/init/import/list` implements the device side; `scripts/hub-sync-smoke.sh` proves two devices and byte-identical transfer through a live Hub. Native Swift/Kotlin transports are the next slice and follow the same state machine.
- **Limitations / next:** pairing currently starts from the Hub's vault (new device vaults join it). Adopting an already-existing standalone vault into a Hub vault needs a vault-merge/adoption flow. Presence is last-seen-free for now; the Devices page shows paired/revoked state. The Hub cannot wake a suspended iOS app; phones sync when open/active. No APNs/FCM dependency.
- **Web auth:** Argon2id password hash from `TROVE_HUB_PASSWORD`, random 256-bit session tokens in HttpOnly/SameSite=Strict cookies, same-origin checks on mutations, secure cookies behind HTTPS. A future passkey/WebAuthn option is compatible with the same session layer.
- **Deployment:** Docker image (non-root, `/data` volume); Compose exposes the Hub on `127.0.0.1` by default; an optional Caddy profile terminates TLS for a public domain. Home-lab users without a public endpoint use a reverse-proxy tunnel or private overlay network. The container cannot make itself reachable.
- **Trust boundary:** v1 Hub is trusted and can read stored files (web previews/search work server-side). In transit: device↔Hub Noise, browser↔Hub TLS, disk encrypted on the host. Zero-knowledge (envelope encryption + browser decryption) is a later option; per-file encryption keys wrapped per device would let the Hub store ciphertext only, at the cost of server-side previews/search and more complex key recovery.

### 14.3 Selective sync and blob placement

The ledger entry is universal; **bytes are per device**:

| State | Meaning |
| --- | --- |
| Metadata only | Entry is visible/searchable in the library; no local bytes. UI shows "On Trove Hub" / size with a download action. |
| Local | Bytes are present and seedable. |
| Pin / Keep on this device | Fetch when missing; do not auto-evict. Explicit "Remove from this device" requires unpinning first. |
| Never auto (per file) | Never fetched automatically; a manual fetch still works. |
| Trashed | Global hidden state; auto-fetch is always off. Removing local bytes never sets this. |

Per-device `SyncPolicy`:

- `All` — keep every non-trashed file (default for Hub and Mac).
- `Auto` — keep files `<= max_auto_bytes` and not in `skip_categories`. Recommended phone default: `max_auto_bytes = 100 MB`, `skip_categories = [Media]`, Wi-Fi-only enforcement at the platform shell; cellular auto-fetch off by default.
- `OnDemand` — fetch nothing automatically.

Rules:

- A device only sends `WANT` for content it is willing to store; sync never pushes bytes unrequested. Policies are local to the device (not a server-enforced ACL).
- `remove_local_copy` deletes the blob only; manifest and ledger metadata stay. Last-copy protection belongs in UI/Hub logic: warn if no other known peer advertises the blob.
- Thumbnails: the Hub may generate small preview derivatives so cloud-only files still look good on phones; no full bytes needed. (Current slice shows originals in the web UI.)
- If "don't sync" should also hide the **metadata** from a device, that is per-device access control/selective ledger sharing, not v1.

Core implementation in Slice 1: `SyncPolicy`, `FilePreference`, `should_auto_fetch`, `pin_file`, `unpin_file`, `set_never_auto`, `remove_local_copy`, `fetch_file`; integration tests cover large media on the Hub staying off the phone.

### 14.4 Slice 1 status (what exists now)

Built and verified on December 30, 2026 (see `GATES.md`):

- `core/trove-core`: ledger ops, HLC, LWW convergence, pairing invites + Hub pairing codes + trust bundles + revocation, chunked blob store with resumable partials, step-wise Noise XX, sync wire protocol (`SyncMessage`, `BlobReceiver`) and blob transfer helpers, classification rules, selective sync, persistence, tests.
- `core/trove-ffi`: UniFFI 0.33 object API; Swift and Kotlin bindings generated.
- `core/trove-cli`: three-peer encrypted offline demo (`DEMO OK`) plus `init`, `import`, `pair`, `sync`, `list` against a live Hub.
- `scripts/build-apple-core.sh` + `apple-smoke.sh`: XCFramework (macOS, iOS device, iOS simulator) + Swift program calling the core (`SWIFT_FFI_OK`).
- `scripts/build-android-core.sh`: `.so` for arm64-v8a + x86_64, 16 KB-aligned, Kotlin bindings (`ANDROID_CORE_OK`, `ALIGN_OK`).
- `hub/trove-hub`: Axum server + Maud web UI + Argon2id auth + uploads/previews/downloads/organize + one-time remote pairing codes + admin approval + encrypted `/ws/sync` (Noise XX, ledger, blob push/pull) + persistence; tests; Dockerfile + Compose + Caddy; Docker health smoke.
- `scripts/hub-sync-smoke.sh`: two CLI devices pair through a live Hub's admin API and sync a screenshot up then down byte-identically (`HUB_SYNC_OK`).
- Docs/design: this addendum, Hub README, updated root README.

Not yet built (next slice): native app Xcode/Gradle projects (including native Hub pair/sync UI), existing-vault adoption into a Hub, menu bar drag-out into OpenCode, real-device Bonjour/AWDL measurements, Wi-Fi Aware. See `GATES.md` handoffs.

### 14.5 Revised build order

1. **Now:** Hub device pairing + encrypted WSS sync; native clients consume `trove-core` and sync to Hub + LAN peers.
2. **Apple:** XcodeGen project — `TroveMac` (library + `NSStatusItem`/`NSPopover` + `NSFilePromiseProvider`), `TroveiOS` + `TroveShare` extension; link `TroveCore.xcframework`; run on simulator/device.
3. **Android:** Compose app + `ACTION_SEND` target + Direct Share + foreground copy; `NsdManager` + `ACCESS_LOCAL_NETWORK`; consume generated Kotlin bindings.
4. **Hardening:** real-device LAN/AWDL matrix, drag-to-OpenCode, snapshots/GC, thumbnails/OCR, zero-knowledge option evaluation.

---

## Appendix A — Suggested FFI surface (draft)

The exact shape will follow UniFFI ergonomics; the intent is a small, UI-friendly API.

```
open_vault(data_dir, identity_provider) -> Vault
Vault:
  subscribe(listener)                       // change notifications, coalesced
  devices() -> [Device]
  start_pairing() -> PairingInvite (QR payload, expires_at)
  accept_pairing(payload, transport) -> PairingSession
  confirm_pairing(session_id, accept: bool)
  revoke_device(device_id)
  library(filter, sort) -> Page<FileRecord>
  get_file(content_hash) -> FileRecord
  import_paths([path], source) -> [content_hash]   // platform stages inbox files
  set_tags(content_hash, add[], remove[])
  set_category(content_hash, category?, manual: bool)
  rename(content_hash, name)
  set_starred(content_hash, bool)
  trash(content_hash, bool)
  export(content_hash, destination_path)
  sync_now() / nearby_status()
  set_transport(transport_callbacks)        // open stream, close, read/write pump
  on_transport_event(event)
```

Event/notification types: ledger appended, file availability changed, transfer progress, peer discovered/lost, pairing state changed, permission needed, error with user-presentable code.

## Appendix B — Threat-model quick notes

- **Noise XX** provides mutual authentication, forward secrecy, and encrypted framing; long-term static keys are pinned after pairing. Handshake payloads bind `vault_id`, protocol version, and device IDs to prevent cross-vault confusion.
- **Ledger signatures** cover the op envelope with canonical encoding. Verification is independent of transport auth.
- **Replay:** ops are idempotent and seq/hash-checked; frames carry direction-specific nonces through Noise; duplicate ops are ignored.
- **Downgrade:** HELLO negotiates a single protocol major; peers below minimum are rejected with an explicit "Update Trove" error rather than syncing partially.
- **Availability claims:** a peer can lie about having bytes; it can only waste its own time. Chunk hashes are verified against the manifest from the signed add op.
- **Local privacy:** TXT records avoid names; the Nearby screen shows paired devices only after discovery matches the vault fingerprint; an unknown device cannot browse the vault.

## Appendix C — Open protocol questions for Phase 0

- Snapshot wire format and signing authority (any trusted device vs. quorum) — needed before snapshot sync.
- Maximum op/frame/chunk sizes and backpressure policy — choose after measuring UniFFI stream overhead.
- Whether manifests are embedded in `file.added` below a size threshold or always separate — optimize for small files later.
- Manual-tag conflict UX when one device removes a tag while another renames the same file — LWW is deterministic; confirm the UI doesn't need a "conflict" badge for v1.
- Store-and-forward disk quotas on always-on Mac; eviction when a relay fills up — Phase 3/4.

## Appendix D — Rust on iOS and Android: build notes

Yes. Rust is a normal ahead-of-time compiled language on both platforms: the core becomes native ARM/x86 machine code linked into the app. There is no interpreter or JIT layer, so the App Store and Play policies that restrict downloaded/interpreted code are not a concern. Rust cores already ship in production mobile apps (for example Signal's `libsignal`, 1Password, and Firefox's Rust components). The work is in build integration and the FFI boundary, not platform feasibility.

### Targets and artifacts

| Platform | Rust target(s) | Build artifact | Integration |
| --- | --- | --- | --- |
| iOS device | `aarch64-apple-ios` | static library in an XCFramework | Xcode / Swift Package binary target + UniFFI-generated Swift |
| iOS simulator | `aarch64-apple-ios-sim`, `x86_64-apple-ios` | simulator slices in the same XCFramework | same |
| macOS | `aarch64-apple-darwin`, optional `x86_64-apple-darwin` | XCFramework slice | macOS app target |
| Android device | `aarch64-linux-android` (arm64-v8a); optional `armv7-linux-androideabi` | `cdylib` `.so` per ABI | packaged in `jniLibs` / AAB + UniFFI-generated Kotlin |
| Android emulator | `x86_64-linux-android` (x86_64) | `.so` | debug builds only; excluded from release AAB if not needed |

- `trove-core` stays a normal Rust library (`rlib`). Only `trove-ffi` declares `crate-type = ["staticlib", "cdylib"]`.
- **Apple:** cross-compile the device and simulator targets, combine with `xcodebuild -create-xcframework`, and let Xcode link the static library. Static linking is the standard, App Store-safe approach; no dynamic loading of unsigned code.
- **Android:** build `.so` files with `cargo-ndk` against the NDK and place them in `jniLibs`; Gradle packages them into the APK/AAB. UniFFI's Kotlin bindings use JNA by default, or we can use a thin JNI shim if size/startup measurements justify it.
- **Pin the toolchain:** `rust-toolchain.toml`, UniFFI version (bindgen + runtime must match), NDK version, and Xcode version. Build Apple slices on macOS runners; Android can build on macOS or Linux.

### Mobile-specific gotchas

- **Android 16 KB page sizes:** any native library in an app targeting Android 15+ must support 16 KB memory pages. Our target is API 37. Use **NDK r28 or newer**, which produces 16 KB-aligned `.so` files by default, and verify with `llvm-readelf`/APK Analyzer. Do not add older prebuilt native libraries.
- **Keep the FFI boundary coarse.** Let the core own SQLite, the ledger, and blob files. Swift/Kotlin pass file paths, handles, filters, and small result models — not whole file bodies. For plain LAN TCP, the core can own sockets directly; for AWDL/Wi-Fi Aware, where Network.framework/WiFiAware owns the stream, pump framed data through bounded buffers rather than creating per-chunk objects. Measure throughput and memory on device.
- **Don't link the core into the iOS Share Extension.** The extension's job is only to stream-copy items into the App Group inbox; keeping Rust out of it avoids duplicate binary size and stays well inside the extension's tight memory budget. The containing app links the core and does ingest/sync. macOS and iOS app targets each link their own slice.
- **App lifecycle:** iOS can suspend the process at any time. All durable state must be committed (SQLite WAL + atomic blob commits); never rely on in-memory-only queues. Core worker threads resume with the process. Android foreground service / WorkManager rules sit above the core.
- **Async at the boundary:** UniFFI async calls map to Swift concurrency and Kotlin coroutines. All core work runs off the main thread; UI observes coalesced state-change notifications.
- **Size and debugging:** start with `lto = "thin"`, optimize for size in release, and measure the XCFramework and AAB deltas on a sample app before committing. Keep debug symbols: dSYMs for iOS crash symbolication and native debug symbols uploaded with the AAB for Play Console. JNA adds a small runtime dependency on Android; measure startup and size, and fall back to thin JNI only if numbers justify it.
- **Compliance paperwork:** an App Store privacy manifest (`PrivacyInfo.xcprivacy`) may be needed if core filesystem code uses Apple's required-reason file-metadata APIs; Data Safety form on Play; license notices for Rust crates. None of this blocks the approach.
- **Phase 0 gate:** a hello-world UniFFI function must build and run from the macOS app, an iOS simulator, and an Android emulator before the ledger work starts. That validates toolchains, XCFramework/AAB packaging, and debugging on day one.
