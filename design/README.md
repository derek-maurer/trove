# Trove — design artifacts

Open [`mockups.html`](mockups.html) in a browser for the interactive board. The full-page render and per-screen crops live in [`renders/`](renders/).

All artwork here is original vector/CSS work. Screenshot thumbnails, photos, document previews, icons, and the app icon are drawn inline or in [`app-icon.svg`](app-icon.svg); no external images or icon fonts are used.

## Artboards

| Render | Source id | What it shows |
| --- | --- | --- |
| `renders/00-board-full.png` | — | Full presentation board (1×, 1700 px wide) |
| `renders/01-macos-library.png` | `#mac-library` | macOS full app: sidebar, Screenshots smart collection, inspector, availability |
| `renders/02-macos-menu-bar.png` | `#mac-menubar` | Menu bar popover: recent files, drag-out affordance, drop zone |
| `renders/03-ios-library.png` | `#ios-library` | iOS Library |
| `renders/04-ios-file-detail.png` | `#ios-detail` | iOS File Detail with per-device availability and ledger verification |
| `renders/05-ios-share-sheet.png` | `#ios-share-sheet` | System share sheet with Trove's **Save to Trove** extension |
| `renders/06-ios-save-extension.png` | `#ios-save` | Trove share extension: auto-organization preview, nearby devices, Save |
| `renders/07-android-library.png` | `#android-library` | Android Library (Material 3) |
| `renders/08-android-save-sheet.png` | `#android-save` | Android share-target bottom sheet with Quick save toggle |
| `renders/09-android-detail.png` | `#android-detail` | Android File Detail |
| `renders/app-icon.png` | `app-icon.svg` | App icon (1024 px render) |

## Regenerating

Requires Node and Playwright (resolved from the repo, `~/.npm-global/lib/node_modules`, or `/opt/homebrew/lib/node_modules`). The script falls back to the newest cached Chromium headless shell if Playwright's pinned browser is missing. Set `CHROME_PATH` to override.

```sh
node design/render.mjs
```

The script renders every artboard at 2× and the full board at 1×. Text wrapping can shift with different fonts; the checked-in renders were produced on macOS with SF Pro and the system `Roboto`/fallback.

## Design direction — "Ledger Warm"

A warm paper-and-ink library with amber as the working accent, moss green for sync/verified states, and small ledger-style markers. Apple surfaces use SF Pro and standard macOS/iOS spacing; Android uses Material 3 components and Roboto with the same palette.

| Token | Hex | Use |
| --- | --- | --- |
| Ink | `#211C16` | Primary text, dark surfaces, selected pills |
| Ink 2 | `#463E34` | Secondary text |
| Paper | `#F6F1E7` | App background |
| Card | `#FFFDF8` | Cards, inspector, sheets |
| Amber | `#E58A2B` | Primary action, active category, drag affordance |
| Amber deep | `#B86412` | Text-safe amber on light surfaces |
| Amber soft | `#FBE7CD` | Auto/organized chips, selected tonal fills |
| Moss | `#3E7A5A` | Synced, verified, nearby |
| Blue / Violet / Rose | `#3E6FB0` / `#6E5BB8` / `#B8555B` | User tag variety |

Accent use is intentional: amber is for actions and automation, green is for trust/sync state, and other hues are reserved for tags so the library stays calm.

## Copy and state conventions shown in the mockups

- **Auto vs manual:** auto tags/categories carry a sparkle icon and the word “auto”; manual edits have no sparkle.
- **Availability:** "2 of 3 devices up to date" plus per-device rows; a transfer in progress shows a percentage and bar, never a generic spinner.
- **No cloud:** the save sheets say where the file is stored and where it goes. No screen implies an account, upload, or remote backup.
- **iOS quick share:** Trove appears in the system share sheet as **Save to Trove**; the extension sheet is the confirmation step.
- **Android quick share:** the system Sharesheet chooses Trove; the Material bottom sheet confirms and auto-organizes, with a Quick save toggle to skip it next time.
- **macOS export:** organization is virtual; the inspector uses **Export** (or drag-out) to materialize a copy for other apps. It does not claim a Finder folder mirror.

## App icon

A cream file card with ledger lines tucked into an amber tray on a dark warm squircle. The mark is meant to read at small sizes as “files landing in a trove” and to avoid literal treasure-chest or pirate cues.
