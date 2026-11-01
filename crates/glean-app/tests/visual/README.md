# Visual tests — glean-app

A first layer of **visual** coverage (responsiveness/layout) for glean-app, using
the [visual-loop] Playwright pillar. It complements — does not replace — the
existing vitest + React Testing Library suite under `src/__tests__/`.

## What `screenshots.mjs` covers

The **onboarding (setup) screen** only — the desktop "Choose Journal Directory"
flow rendered by `src/App.tsx` while `!initialized`. The sweep renders it at three
breakpoints (mobile 360, tablet 768, desktop 1440), asserts the primary button
actually appears, and stitches a contact-sheet montage you can read at a glance.

```bash
npm run dev                       # Vite on http://localhost:1420
node tests/visual/screenshots.mjs # writes PNGs + montage under /tmp/glean-visual/
```

Env overrides: `GLEAN_BASE_URL` (default `http://localhost:1420`),
`GLEAN_OUT_DIR` (default `/tmp/glean-visual`).

## Why only the onboarding screen — the Tauri invoke bridge

glean-app is a Tauri app. Every data screen (Dashboard, Transactions, Review,
Accounts, Budget, Analytics, Import, Transfers, Conflicts, Rules, Recurring,
Reconcile, Reports, Settings, Tithing) gets its data from the Rust backend over
the **Tauri `invoke` bridge**: each `api.*` function in `src/api.ts` is an
`invoke<...>('command_name')` call.

When the Vite dev server is opened in a plain browser there is **no Tauri
runtime**, so `invoke()` and the `@tauri-apps/plugin-os` `platform()` call have no
IPC host. `App.tsx` wraps `getPlatform()` in a try/catch and falls back to
`'linux'` (desktop), so the browser deterministically renders the **desktop
onboarding flow**. The data screens never load (their `invoke` calls reject), so
they cannot be screenshotted from a plain browser.

Those screens' **behaviour is already verified** by the vitest + RTL suite, which
mocks the bridge via `vi.mock('@tauri-apps/api/core')` and `vi.mock('../api')`
(see `src/__tests__/App.test.tsx`, `Dashboard.test.tsx`, and siblings).

### Deeper visual coverage would need an invoke-mock harness

To screenshot the data screens you would build a small **invoke-mock harness
page** that installs a fake `window.__TAURI_INTERNALS__` / `invoke` shim
returning canned responses for each command, then drives the app to each screen.
That is a meaningful piece of infrastructure and is intentionally **out of scope**
here: the RTL mocks already assert the data-screen logic, and this sweep covers
the one route a plain browser can render honestly.

[visual-loop]: ../../../../../../iss-skills/skills/visual-loop/SKILL.md
