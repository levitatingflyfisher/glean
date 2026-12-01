# AGENTS.md

This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

Guidance for AI coding agents (and humans) working in this repo. This is the
top-level map; dense subsystems may carry their own notes — the closest guidance
to the file you're editing wins.

**Read these three, in order, before non-trivial work:**
1. [VISION.md](VISION.md) — what must stay true and why (the invariants).
2. [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md) — how it fits together, with diagrams.
3. [docs/README.md](docs/README.md) — the Diátaxis map to everything else.

## Take the code as current-state, not gospel

Every line of source and every comment here was written by an AI assistant.
Treat it as **an accurate record of what currently exists, offered with
gratitude and a grain of salt** — not as a specification and not as
guaranteed-correct. A comment claiming an invariant is a *hypothesis to verify*,
not a proof. If a comment and the tests disagree, the tests win; if the tests
and reality disagree, reality wins. When you rely on a claim, confirm it (read
the code, run the test) first.

## What this is

A **local-first desktop family-finance app** built on the plain-text
double-entry (hledger / Paisa) model. It imports bank statements (CSV/PDF) into
journal files you own, categorizes and deduplicates them, links transfers, and
computes budgeting/analytics — all offline, with the `.journal` files as the
single source of truth and SQLite as a disposable in-memory cache. Ships as a
Tauri desktop app, a CLI, and a terminal UI over one shared core.

## Non-negotiables (breaking one is a regression, not a feature)

- **The journal is the source of truth.** Any mutation writes the `.journal`
  file first — atomically, via `fs_util::atomic_write` — then updates the cache.
  If the cache update fails, rebuild the cache from the files; never let them
  diverge. Never make the cache authoritative.
- **Statement text is untrusted.** Anything derived from an imported statement
  (payee, memo, note, tag) is attacker-influenceable. Strip control characters
  before writing it into the journal (`sanitize_journal_text`) and neutralize
  formula triggers before writing it into a CSV export (`export::neutralize`).
  Validate account names and `key:value` tags to reject whitespace/newlines —
  those are journal-injection vectors.
- **Money is `rust_decimal::Decimal`, never `f64`.** Amounts must be exact and
  the ledger must balance to the cent. A transaction's postings sum to zero; a
  single elided posting is filled to make that true.
- **Import stays deterministic and reversible.** Same statement in → same
  postings out. Dedup is occurrence-aware (see `importer/duplicates.rs`). Every
  commit is a tagged batch that `undo_import_batch` can remove cleanly.
- **Surfaces go through `GleanStore`.** The CLI, TUI, and Tauri commands depend
  only on the `glean_core::store::GleanStore` facade — never on `rusqlite`, the
  parser, or the importer internals directly.
- **TDD, always.** Reproduce → failing test → fix → `cargo test` green → commit.
  Every bugfix ships with a regression test. Test data lives in
  `crates/glean-core/tests/sample/`: made-up statements in each bank's format,
  written by `tools/fixture-gen`. Never commit a real statement or a real
  journal, not even trimmed.
- **Atomic commits, one concern each.** Commit messages state the *why* and the
  failure mode fixed. **No AI-attribution lines** in commits — no automated
  co-author trailers, no tool-credit footers. Deliberate project policy.
- **Never commit** local agent working artifacts — planning/spec scratch files
  and per-tool memory notes are kept out of version control by `.gitignore`.
  This repo ships `AGENTS.md` as its committed agent guide.

## Where things are (progressive disclosure)

Start with the module map in
[OVERVIEW.md § Module map](docs/architecture/OVERVIEW.md#module-map-where-to-look).
The short version, by concern:

| You're touching… | Go to |
|---|---|
| **The domain model** | `glean-core/src/models/` (`transaction.rs`, `account.rs`, `config.rs`, `split.rs`) |
| **Reading/writing journal files** | `glean-core/src/parser/` (`journal.rs`, `metadata.rs`, `accounts.rs`), `importer/writer.rs`, `journal_rewriter.rs` |
| **Importing a statement** | `glean-core/src/importer/` — `pipeline.rs` (orchestration), `parsers/*` (one file per bank), `detector.rs`, `duplicates.rs`, `categorizer.rs`, `builder.rs` |
| **Analytics / budgeting** | `glean-core/src/analytics/` (`five_numbers.rs`, `envelopes.rs`, `tbb.rs`, `tithing.rs`, `reports.rs`, `basis.rs` — the As paid / Spread out switch and the `spread:` / `spread-end:` / `life:` tags, `buckets.rs` — needs / wants / savings, `pace.rs`, `safe_to_spend.rs`) |
| **Safety-critical text handling** | `importer/writer.rs::sanitize_journal_text`, `export.rs::neutralize`, `store.rs::validate_account_name` / `validate_tag` |
| **The public API every surface uses** | `glean-core/src/store.rs` (`GleanStore`) |
| **The CLI** | `glean-cli/src/main.rs` (arg parsing), `glean-cli/src/cli/*` (subcommands) |
| **The terminal UI** | `glean-cli/src/tui/` (`app.rs`, `screens/*`, `palette.rs`) |
| **The desktop app (backend)** | `glean-app/src-tauri/src/` (`commands.rs`, `dto.rs`, `state.rs`, `lib.rs`) |
| **The desktop app (frontend)** | `glean-app/src/` (`App.tsx`, `screens/*`, `components/*`, `api.ts`) |
| **The Android build** | `glean-app/src-tauri/gen/android/`, `glean-app/src-tauri/src/mobile.rs` |
| **The read-only web viewer** | `web-viewer/` (`index.html`, `app.js`, `build.sh`), `glean-wasm/src/lib.rs`, `glean-core-wasm/Cargo.toml` |

**Before designing a budgeting or reporting feature, check what already ships.**
Spreading big purchases over time, sinking funds (envelope goals), needs/wants/
savings buckets, tags, reconciling against statements and notes all exist; the
table in [Operate a household's ledger](docs/how-to/operate-glean-as-an-agent.md)
maps everyday requests to them. That guide is also the one to read before
working on someone's real data rather than on the code.

Docs are organized [Diátaxis](https://diataxis.fr/)-style — see
[docs/README.md](docs/README.md) for the tutorials / how-to / reference /
explanation split.

## How to work here

Rust workspace (three crates, plus the test-data generator in
`tools/fixture-gen`) + a Vite/React frontend for the desktop app. Two
more crates, `glean-core-wasm` and `glean-wasm`, sit outside the workspace and
feed the read-only viewer in `web-viewer/` (built by `web-viewer/build.sh`); the
root `cargo build` and `cargo test` do not touch them. `glean-core-wasm` compiles
`glean-core`'s own source files and repeats its dependency list, so a new
`glean-core` dependency must be added there too. The desktop app also builds for
Android: see [docs/how-to/mobile.md](docs/how-to/mobile.md).

```bash
# Rust — from the repo root
cargo build                     # build the three workspace crates
cargo test                      # the Rust suite — must be green before you commit
cargo run -p glean-cli -- --help   # run the CLI / TUI

# Desktop app frontend — from crates/glean-app
npm install                     # first time only
npm test                        # vitest — the React/TS component suite
npm run tauri dev               # run the desktop app in dev (uses the local tauri CLI)
npm run tauri build             # produce a desktop bundle for this OS
```

- Rust 2021 edition. `rusqlite` is `bundled` (no system SQLite needed). PDF
  import shells out to `pdftotext` if present — `GleanStore::pdftotext_available()`
  gates it; there is no bundled fallback.
- **Adding a bank parser**: implement the `CsvParser` (or `PdfParser`) trait in
  `importer/parsers/<bank>.rs`, register it in `detector.rs` and the `match` in
  `pipeline.rs`, and add a made-up statement for it to `tools/fixture-gen`
  (worked out from your parser, never copied from a real export), then run
  `cargo run -p glean-fixture-gen`. Prefer a fixture-backed test to a
  hand-written one.
- **Changing the journal format** ripples: the parser (`parser/journal.rs`), the
  writer (`importer/writer.rs`), the in-place rewriter (`journal_rewriter.rs`),
  and the cache loader (`db/cache.rs`) must all agree. A written line must
  re-parse to the same transaction — round-trip is the contract.
- **Never build a journal line with `format!` from raw statement text.** Route
  it through the sanitizing writer, or you reintroduce the injection bug the
  hardening commits closed.
- CI (`.github/workflows/desktop-release.yml`) cross-builds desktop bundles on
  tag `glean-v*`; it is a release pipeline, not a test gate.

## When you're unsure

Prefer writing the journal safely to writing it fast. Prefer a failing test to a
plausible fix. Prefer matching the surrounding code to introducing a new
pattern. When you touch anything that turns statement text into a journal line or
an export cell, assume the text is hostile and check the sanitizer covers your
path. When in doubt about a decision's rationale, grep
[docs/adr/](docs/adr/) before reopening it — you may be re-litigating a settled
trade-off.
