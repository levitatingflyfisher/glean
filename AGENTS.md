# AGENTS.md

This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

Guidance for AI coding agents (and humans) working in this repo. This is the
top-level map; dense subsystems may carry their own notes, and the closest guidance
to the file you're editing wins.

**Read these three, in order, before non-trivial work:**
1. [VISION.md](VISION.md): what must stay true and why (the invariants).
2. [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md): how it fits together, with diagrams.
3. [docs/README.md](docs/README.md): the Diataxis map to everything else.

## Take the code as current-state, not gospel

Every line of source and every comment here was written by an AI assistant.
Treat it as **an accurate record of what currently exists, offered with
gratitude and a grain of salt**, not as a specification and not as
guaranteed-correct. A comment claiming an invariant is a *hypothesis to verify*,
not a proof. If a comment and the tests disagree, the tests win; if the tests
and reality disagree, reality wins. When you rely on a claim, confirm it (read
the code, run the test) first.

## What this is

A **local-first desktop family-finance app** built on the plain-text
double-entry (hledger / Paisa) model. It imports bank statements (CSV/PDF) into
journal files you own, categorizes and deduplicates them, links transfers, and
computes budgeting and analytics completely offline. The `.journal` files and
`budget.toml` are the single source of truth, parsed directly into one typed
in-memory `LedgerIndex`. Ships as a Tauri desktop/Android app, a CLI, a TUI, and
a read-only WASM web viewer over **one shared pure-Rust domain crate**.

## Canonical Architecture ("One Thing For Everything")

- **ONE pure-Rust domain crate (`crates/glean-domain`):** Zero `std::fs`, zero C
  or SQLite dependencies, exact `rust_decimal::Decimal` math. Compiled
  identically for `glean-core`, `glean-cli`, `glean-app`, and `glean-wasm`.
- **ONE in-memory typed `LedgerIndex` (`crates/glean-domain/src/index.rs`):**
  Direct in-memory indexing over parsed journal files, with no relational cache
  layer and no duplicate serialization format.
- **Lossless CST parser (`crates/glean-domain/src/parser/cst.rs`):** Preserves
  comments, formatting, and native hledger `=` balance assertions through
  in-place journal rewrites (`journal_rewriter.rs`).
- **Typed `AccountCatalog` (`crates/glean-domain/src/models/account_catalog.rs`)
  and balance-sheet-conserving YNAB TBB (`analytics/tbb.rs`):** Envelopes and
  To-Be-Budgeted derive from actual cash/credit balances and explicit monthly
  allocations in plain-text `<journal_dir>/budget.toml`
  (`models/budget_ledger.rs`).
- **Narrow platform ports (`crates/glean-core/src/ports.rs`):** Storage, atomic
  writes, directory locking (`JournalFs`, `LockGuard`), and PDF extraction
  (`PdfTextExtractor`) sit behind narrow traits so desktop, Android, WASM, and
  in-memory tests share one contract.
- **Capability-scoped Tauri boundary (`crates/glean-app/src-tauri/src/state.rs`):**
  `CapabilityTable` hands opaque handles to the frontend instead of ambient
  filesystem paths.

### Demolished Stacks (Never Re-Introduce)

- **No SQLite or `rusqlite`**: The disposable SQLite cache was demolished in
  favor of the pure-Rust in-memory `LedgerIndex`.
- **No `glean-core-wasm` shadow crate**: `crates/glean-wasm` sits in the root
  workspace and compiles `crates/glean-domain` directly.
- **No `PackedLedger` or `.glean/import_batches.jsonl`**: Batch metadata and
  reconciliation state live in plain-text journal files and `budget.toml`.

## Non-negotiables (breaking one is a regression, not a feature)

- **The journal and `budget.toml` are the source of truth.** Any mutation writes
  atomically via `fs_util::atomic_write` / `JournalFs::write_atomic` and
  refreshes the in-memory `LedgerIndex`.
- **Statement text is untrusted.** Anything derived from an imported statement
  (payee, memo, note, tag) is attacker-influenceable. Strip control characters
  before writing it into the journal (`sanitize_journal_text`) and neutralize
  formula triggers before writing it into a CSV export (`export::neutralize`).
  Validate account names and `key:value` tags to reject whitespace/newlines
  (journal-injection vectors).
- **Money is `rust_decimal::Decimal`, never `f64`.** Amounts must be exact and
  the ledger must balance to the cent. A transaction's postings sum to zero; a
  single elided posting is filled to make that true.
- **Import stays deterministic and reversible.** Same statement in -> same
  postings out. Dedup is occurrence-aware (`importer/duplicates.rs`). Every
  commit is a tagged batch that `undo_import_batch` can remove cleanly.
- **Surfaces go through `GleanStore`.** The CLI, TUI, and Tauri commands depend
  only on the `glean_core::store::GleanStore` facade, never on parser or
  importer internals directly.
- **TDD, always.** Reproduce -> failing test -> fix -> `cargo test` green ->
  commit. Every bugfix ships with a regression test. Test data lives in
  `crates/glean-core/tests/sample/`: made-up statements in each bank's format,
  written by `tools/fixture-gen`. Never commit a real statement or a real
  journal, not even trimmed.
- **Atomic commits, one concern each.** Commit messages state the *why* and the
  failure mode fixed. **No AI-attribution lines** in commits (no automated
  co-author trailers, no tool-credit footers). Set `GIT_AUTHOR_DATE` and
  `GIT_COMMITTER_DATE` to `YYYY-MM-01T00:00:00Z`.
- **Never commit** local agent working artifacts, private paths, or host details.
  This repo ships `AGENTS.md` as its committed agent guide.

## Where things are (progressive disclosure)

Start with the module map in
[OVERVIEW.md](docs/architecture/OVERVIEW.md#module-map-where-to-look).
The short version, by concern:

| You're touching... | Go to |
|---|---|
| **Pure-Rust domain, models, CST parser, `LedgerIndex`, analytics** | `crates/glean-domain/src/` (`index.rs`, `models/account_catalog.rs`, `models/budget_ledger.rs`, `parser/cst.rs`, `parser/journal.rs`, `journal_rewriter.rs`, `analytics/*`) |
| **Platform ports, atomic I/O, directory locks** | `crates/glean-core/src/` (`ports.rs`, `dir_lock.rs`, `fs_util.rs`) |
| **Importing a statement** | `crates/glean-core/src/importer/` (`pipeline.rs`, `parsers/*`, `detector.rs`, `duplicates.rs`, `categorizer.rs`, `builder.rs`, `writer.rs`) |
| **Safety-critical text handling** | `importer/writer.rs::sanitize_journal_text`, `export.rs::neutralize`, `glean-domain/src/validation.rs` |
| **The public API every surface uses** | `crates/glean-core/src/store.rs` (`GleanStore`) |
| **The CLI & terminal UI** | `crates/glean-cli/src/` (`main.rs`, `cli/*`, `tui/*`) |
| **The desktop app (backend)** | `crates/glean-app/src-tauri/src/` (`commands.rs`, `dto.rs`, `state.rs` with `CapabilityTable`, `lib.rs`) |
| **The desktop app (frontend)** | `crates/glean-app/src/` (`App.tsx`, `screens/*`, `components/*`, `api.ts`) |
| **The Android build** | `crates/glean-app/src-tauri/gen/android/`, `crates/glean-app/src-tauri/src/mobile.rs` |
| **The read-only web viewer** | `web-viewer/` (`index.html`, `app.js`, `build.sh`), `crates/glean-wasm/src/lib.rs` |

**Before designing a budgeting or reporting feature, check what already ships.**
Spreading big purchases over time, sinking funds (envelope goals), needs/wants/
savings buckets, tags, reconciling against statements, native hledger `=`
assertions, and notes all exist; the table in
[Operate a household's ledger](docs/how-to/operate-glean-as-an-agent.md) maps
everyday requests to them.

Docs are organized [Diataxis](https://diataxis.fr/)-style; see
[docs/README.md](docs/README.md) for the tutorials / how-to / reference /
explanation split.

## How to work here

Single Rust workspace (`glean-domain`, `glean-core`, `glean-cli`, `glean-app/src-tauri`,
`glean-wasm`, `tools/fixture-gen`) plus a Vite/React frontend for the desktop app.
`web-viewer/build.sh` compiles the workspace `glean-wasm` crate directly to
`wasm32-unknown-unknown` with pinned `wasm-bindgen 0.2.126`. The desktop app also
builds for Android: see [docs/how-to/mobile.md](docs/how-to/mobile.md).

```bash
# Rust: from the repo root
cargo build                        # build all workspace crates
cargo test                         # full Rust workspace suite (must be green before commit)
cargo run -p glean-cli -- --help   # run the CLI / TUI

# Desktop app frontend: from crates/glean-app
npm install                        # first time only
npm test                           # vitest React/TS component suite
npm run tauri dev                  # run the desktop app in dev
npm run tauri build                # produce a desktop bundle for this OS

# Read-only browser viewer (zero C/SQLite deps)
./web-viewer/build.sh
```

- Rust 2021 edition. PDF import uses `ExternalPdfToText` (`pdftotext`) via
  `ports::PdfTextExtractor`, gated by `GleanStore::pdftotext_available()`.
- **Adding a bank parser**: implement the `CsvParser` (or `PdfParser`) trait in
  `crates/glean-core/src/importer/parsers/<bank>.rs`, register it in
  `detector.rs` and the `match` in `pipeline.rs`, and add a made-up statement for
  it to `tools/fixture-gen` (worked out from your parser, never copied from a
  real export), then run `cargo run -p glean-fixture-gen`.
- **Changing the journal format** ripples: the CST parser (`parser/cst.rs`),
  journal parser (`parser/journal.rs`), writer (`importer/writer.rs`), in-place
  rewriter (`journal_rewriter.rs`), and `LedgerIndex` (`index.rs`) must all agree.
  A written line must re-parse to the same transaction; round-trip is the contract.
- **Never build a journal line with `format!` from raw statement text.** Route
  it through the sanitizing writer, or you reintroduce journal-injection bugs.
- CI (`.github/workflows/desktop-release.yml`) cross-builds desktop bundles on
  tag `glean-v*`; it is a release pipeline, not a test gate.

## When you're unsure

Prefer writing the journal safely to writing it fast. Prefer a failing test to a
plausible fix. Prefer matching the surrounding code to introducing a new
pattern. When you touch anything that turns statement text into a journal line or
an export cell, assume the text is hostile and check the sanitizer covers your
path. When in doubt about a decision's rationale, grep
[docs/adr/](docs/adr/) before reopening it.
