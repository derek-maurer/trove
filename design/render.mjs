// Renders the HTML design board and each artboard to PNG.
// Usage: node design/render.mjs
// Playwright is resolved from the repo first, then the machine's global npm modules.
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';

const require = createRequire(import.meta.url);
let chromium;
for (const candidate of [
  'playwright',
  path.join(os.homedir(), '.npm-global/lib/node_modules/playwright'),
  '/opt/homebrew/lib/node_modules/playwright',
]) {
  try {
    ({ chromium } = require(candidate));
    break;
  } catch {}
}
if (!chromium) {
  throw new Error('Playwright not found. Run `npm i -D playwright` in the repo first.');
}

const here = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.join(here, 'renders');
fs.mkdirSync(outDir, { recursive: true });

// Prefer an explicit CHROME_PATH; otherwise fall back to Playwright's bundled
// browser, then to the newest cached headless shell on this machine.
let executablePath = process.env.CHROME_PATH;
if (!executablePath) {
  const cacheRoot = path.join(os.homedir(), 'Library/Caches/ms-playwright');
  const shells = fs
    .readdirSync(cacheRoot)
    .filter((d) => d.startsWith('chromium_headless_shell-'))
    .sort()
    .reverse()
    .map((d) => path.join(cacheRoot, d, 'chrome-headless-shell-mac-arm64/chrome-headless-shell'));
  executablePath = shells.find((p) => fs.existsSync(p));
}
const browser = await chromium.launch(executablePath ? { executablePath } : {});
const page = await browser.newPage({
  viewport: { width: 1700, height: 1200 },
  deviceScaleFactor: 2,
});
await page.goto(pathToFileURL(path.join(here, 'mockups.html')).href);
await page.waitForFunction(() =>
  Array.from(document.images).every((img) => img.complete && img.naturalWidth > 0)
);
await page.evaluate(() => document.fonts.ready);

const artboards = [
  ['mac-library', '01-macos-library'],
  ['mac-menubar', '02-macos-menu-bar'],
  ['ios-library', '03-ios-library'],
  ['ios-detail', '04-ios-file-detail'],
  ['ios-share-sheet', '05-ios-share-sheet'],
  ['ios-save', '06-ios-save-extension'],
  ['android-library', '07-android-library'],
  ['android-save', '08-android-save-sheet'],
  ['android-detail', '09-android-file-detail'],
];

for (const [id, file] of artboards) {
  await page.locator(`#${id}`).screenshot({ path: path.join(outDir, `${file}.png`) });
  console.log('rendered', file);
}

// Full board at 1x so it stays a reasonable size for quick scrolling.
const full = await browser.newPage({ viewport: { width: 1700, height: 1200 }, deviceScaleFactor: 1 });
await full.goto(pathToFileURL(path.join(here, 'mockups.html')).href);
await full.waitForFunction(() =>
  Array.from(document.images).every((img) => img.complete && img.naturalWidth > 0)
);
await full.evaluate(() => document.fonts.ready);
await full.screenshot({ path: path.join(outDir, '00-board-full.png'), fullPage: true });
console.log('rendered 00-board-full');

await browser.close();
