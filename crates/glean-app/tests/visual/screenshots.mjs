// Visual coverage — responsive screenshot sweep for the glean-app onboarding screen.
//
// First layer of VISUAL test coverage (visual-loop, Pillar A / Playwright).
//
// WHY ONLY THE ONBOARDING SCREEN:
//   glean-app is a Tauri desktop/mobile app. Every data screen (Dashboard,
//   Transactions, Review, Accounts, Budget, Analytics, Import, etc.) reaches the
//   Rust backend through the Tauri `invoke` bridge (see src/api.ts — every
//   `api.*` call is an `invoke<...>('command')`). When the Vite dev server is
//   served in a plain browser there is NO Tauri runtime, so `invoke` and the
//   `@tauri-apps/plugin-os` `platform()` call have no IPC host. App.tsx wraps
//   `getPlatform()` in try/catch and falls back to `'linux'` (desktop), so the
//   browser reliably renders the DESKTOP onboarding flow: the "Choose Journal
//   Directory" button. That screen is fully self-contained — it needs no backend
//   data — which makes it the one route this Playwright sweep can render honestly.
//
//   The data screens' BEHAVIOUR is already covered by the existing vitest + RTL
//   suite under src/__tests__/, which mocks the Tauri bridge via
//   `vi.mock('@tauri-apps/api/core')` and `vi.mock('../api')` (see App.test.tsx,
//   Dashboard.test.tsx, etc.). Adding screenshot coverage for those screens would
//   require an invoke-mock harness page that simulates the Tauri bridge responses
//   in the browser — out of scope here; the RTL mocks already verify the logic.
//
// It is deliberately self-contained: it imports no project source and has no
// effect on `vite build` / `tsc`. Run it manually against a running dev server.
//
// Prereqs:
//   - `playwright` + chromium available (e.g. via the shared visual-loop harness
//     in ~/.cache/oh-visual-loop, or `npx playwright install chromium`).
//   - ImageMagick (`magick`) on PATH for the montage (optional — the per-size
//     PNGs are still written if it is missing).
//
// Usage:
//   1. Start the app:   npm run dev          (Vite on http://localhost:1420)
//   2. Run the sweep:   node tests/visual/screenshots.mjs
//
//   Env overrides:
//     GLEAN_BASE_URL   base URL of the running app   (default http://localhost:1420)
//     GLEAN_OUT_DIR    output directory for PNGs      (default /tmp/glean-visual)

import { mkdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import { pathToFileURL } from 'node:url';

// Resolve playwright whether it is a local devDependency OR only present in the
// shared visual-loop harness (~/.cache/oh-visual-loop). ESM `import` ignores
// NODE_PATH, so locate the package file and import it by URL.
async function loadChromium() {
  const candidates = [
    'playwright', // local node_modules (if ever added as a devDependency)
    `${homedir()}/.cache/oh-visual-loop/node_modules/playwright`, // shared harness
  ];
  const req = createRequire(import.meta.url);
  for (const spec of candidates) {
    try {
      const resolved = req.resolve(spec);
      const mod = await import(pathToFileURL(resolved).href);
      const chromium = mod.chromium ?? mod.default?.chromium;
      if (chromium) return chromium;
    } catch {
      /* try next */
    }
  }
  console.error(
    "Could not find 'playwright'. Install it with one of:\n" +
      '  npx playwright install chromium   (after `npm i -D playwright`)\n' +
      '  bash <visual-loop>/scripts/web-setup.sh   (shared harness in ~/.cache/oh-visual-loop)',
  );
  process.exit(2);
}

const chromium = await loadChromium();

const BASE = (process.env.GLEAN_BASE_URL || 'http://localhost:1420').replace(/\/$/, '');
const OUT = process.env.GLEAN_OUT_DIR || '/tmp/glean-visual';

// Recon-specified breakpoints: 360 / 768 / 1440.
const SIZES = [
  { name: 'mobile', width: 360, height: 740 },
  { name: 'tablet', width: 768, height: 1024 },
  { name: 'desktop', width: 1440, height: 900 },
];

// The only browser-renderable route: the desktop onboarding / setup screen.
const ROUTES = [{ name: 'onboarding', path: '/' }];

const browser = await chromium.launch();
let failures = 0;

for (const route of ROUTES) {
  const dir = `${OUT}/${route.name}`;
  mkdirSync(dir, { recursive: true });
  const shots = [];

  for (const vp of SIZES) {
    const page = await browser.newPage({
      viewport: { width: vp.width, height: vp.height },
      deviceScaleFactor: 1,
    });
    const url = `${BASE}${route.path}`;
    const resp = await page
      .goto(url, { waitUntil: 'networkidle', timeout: 30000 })
      .catch((e) => {
        console.error(`  ! navigation failed: ${url} (${e.message})`);
        return null;
      });
    if (!resp || !resp.ok()) {
      failures++;
      console.error(`  ! ${url} -> ${resp ? resp.status() : 'no response'}`);
    }

    // The onboarding screen is gated behind an async init() effect that probes
    // the (absent) Tauri bridge and then falls back to the desktop setup view.
    // Assert the "Choose Journal Directory" button actually rendered so a green
    // run means the screen is real, not a blank shell.
    try {
      await page.waitForSelector('button.btn-primary', { timeout: 10000 });
    } catch {
      failures++;
      console.error(`  ! ${url} (${vp.name}): onboarding button never appeared`);
    }

    const out = `${dir}/shot-${vp.name}.png`;
    await page.screenshot({ path: out, fullPage: false });
    shots.push(out);
    console.log(`captured ${route.name} ${vp.name} (${vp.width}x${vp.height}) -> ${out}`);
    await page.close();
  }

  const montage = `${dir}/montage.png`;
  try {
    execFileSync(
      'magick',
      ['montage', ...shots, '-tile', `${shots.length}x1`, '-geometry', '360x+8+8',
        '-background', '#dddddd', '-bordercolor', '#888', '-border', '1',
        '-label', '%f', '-gravity', 'North', '-pointsize', '12', montage],
      { stdio: 'inherit' },
    );
    console.log(`montage -> ${montage}   (Read this image)`);
  } catch {
    console.log(`(montage skipped — is ImageMagick installed? read the per-size PNGs in ${dir}/)`);
  }
}

await browser.close();

if (failures > 0) {
  console.error(`\n${failures} check(s) failed — see errors above.`);
  process.exit(1);
}
console.log(`\nDone. Output under ${OUT}/<route>/ — read each montage.png.`);
