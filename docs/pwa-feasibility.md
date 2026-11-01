# A browser (PWA) version of Glean — feasibility assessment

**Verdict: feasible since December 2025, but it is a real port (~3–6 focused
weeks), and it structurally compromises Glean's "plain-text files you own"
thesis on two of the three browser engines. The Android app (Tauri 2) is the
mobile deliverable; a PWA only earns its cost if iOS or no-sideload users
matter.**

*(Assessment date: 2026-07. Sources inline; verify before relying — engines
and crates move.)*

*Since this assessment a read-only viewer was added (`web-viewer/`, with the
crates `glean-wasm` and `glean-core-wasm`). It reads journal files you drop
in and writes nothing. The full port costed below has not been done.*

## What changed recently

- **rusqlite runs on wasm now.** rusqlite 0.38.0 (2025-12-20) added official
  `wasm32-unknown-unknown` support by swapping `libsqlite3-sys` for
  `sqlite-wasm-rs` on wasm targets
  ([rusqlite#1769](https://github.com/rusqlite/rusqlite/pull/1769)). Glean-core
  pins 0.31, so step zero is a 0.31→0.40 upgrade (API churn, mechanical).
  Persistence uses the `opfs-sahpool` VFS — no COOP/COEP headers needed, so it
  would host fine on GitHub Pages — but it is **single-connection,
  dedicated-worker-only**
  ([sqlite-wasm-rs](https://github.com/Spxg/sqlite-wasm-rs),
  [sqlite.org/wasm](https://sqlite.org/wasm/doc/trunk/persistence.md)).

## Where the real cost is

1. **The filesystem half of glean-core must be rewritten.** `std::fs` +
   `walkdir` do not exist on `wasm32-unknown-unknown`. Every `.journal`
   read/write becomes an async OPFS / File System Access call behind an I/O
   trait seam. (This is the *same* seam the Android synced-folder option
   wants — see [mobile.md](how-to/mobile.md) — build it once, amortize twice.)
2. **Worker architecture.** Sync SQLite + `FileSystemSyncAccessHandle` are
   worker-only: glean-core becomes a `cdylib` + wasm-bindgen crate living in a
   dedicated worker, with an async message boundary to the React UI, and a
   single-broker design for multi-tab
   ([PowerSync's write-up](https://powersync.com/blog/sqlite-persistence-on-the-web)).
   Tauri has no web target — this is a separate build of the same frontend.
3. **"Files you own" is Chromium-only.** `showDirectoryPicker` /
   `showOpenFilePicker` are unsupported in Firefox and Safari
   ([caniuse](https://caniuse.com/native-filesystem-api)). On Chrome 122+ a
   PWA can genuinely live in the user's real `~/budget-data` (persistent
   permissions, IndexedDB-serializable handles). Everywhere else the journal
   degrades to OPFS-hidden storage + file-input import + download export —
   *worse* ownership than the desktop app, which is the whole thesis. Safari
   private mode has no OPFS at all.

Production precedent that the stack works: XMTP shipped diesel+SQLite-in-wasm
([diesel-wasm-sqlite](https://github.com/xmtp/diesel-wasm-sqlite)) before the
upstream path existed.

## Effort split

| Piece | Effort |
|---|---|
| rusqlite 0.31→0.40 + wasm build of glean-core | days |
| I/O trait seam + OPFS impl + worker/message boundary | the weeks |
| Chromium File-System-Access "real files" mode | ~a week on top |

## Recommendation

Ship and polish the **Android app** (one day of build plumbing — see
[how-to/mobile.md](how-to/mobile.md)); revisit the PWA only on a concrete
signal (iOS users, or sideload-averse users). If/when it happens, build the
I/O trait seam first and reuse it for the Android synced-folder feature.
