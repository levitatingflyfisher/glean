# AGENTS.md

This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

Top-level map for AI agents and humans working in Glean. Read [VISION.md](VISION.md) first (why plain-text files you own are the foundation), then [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md) and [docs/README.md](docs/README.md).

> Every line of code and prose here was written by an AI assistant. Treat claims as hypotheses to verify. Authority order: **reality > tests > code > comments > prose.**

## Philosophy & Canonical Architecture

**Your financial history is plain text that you own.** Delete Glean tomorrow and every `.journal` file and `budget.toml` remains readable by hledger, Ledger, and any text editor. All derived state is computed directly from those files in memory on startup so Glean never holds custody of your data.

| Concern | Canonical Architecture | Why / Location |
|---|---|---|
| **Domain & analytics** | One pure-Rust crate (`crates/glean-domain`) with zero `std::fs`, zero C dependencies, and exact `rust_decimal::Decimal` math | Compiles identically for CLI, TUI, Tauri desktop, Android, and browser WASM (`crates/glean-wasm`) |
| **Indexing & queries** | One typed in-memory `LedgerIndex` (`crates/glean-domain/src/index.rs`) | Rebuilt directly from `.journal` files; single source of truth without a cache layer that can drift |
| **Journal parsing & edits** | Lossless CST parser (`parser/cst.rs`) + `journal_rewriter.rs` supporting native hledger `=` balance assertions | Preserves comments, formatting, and round-trip fidelity through in-place edits |
| **Accounts & YNAB budgeting** | Typed `AccountCatalog` (`models/account_catalog.rs`), balance-sheet-conserving YNAB TBB (`analytics/tbb.rs`), and plain-text `<journal_dir>/budget.toml` (`models/budget_ledger.rs`) | Cash/credit envelopes conserve the balance sheet; allocations stay plain text |
| **Platform boundaries** | Narrow traits in `crates/glean-core/src/ports.rs` (`JournalFs`, `LockGuard`, `PdfTextExtractor`) + `GleanStore` facade (`store.rs`) | Decouples domain/storage from OS locking, SAF/FUSE, and external `pdftotext`; all surfaces call `GleanStore` only |
| **Desktop IPC security** | `CapabilityTable` (`crates/glean-app/src-tauri/src/state.rs`) | Frontend holds opaque capability handles instead of ambient filesystem paths |

## Non-Negotiables

- **Journal and `budget.toml` are authoritative.** Every mutation writes atomically (`fs_util::atomic_write` / `JournalFs::write_atomic`) and refreshes `LedgerIndex`.
- **Statement text is untrusted.** Route every imported string (payee, memo, note, tag) through `importer/writer.rs::sanitize_journal_text` (never raw `format!`), neutralize CSV exports via `export.rs::neutralize`, and reject whitespace/newlines in accounts and tags (`glean-domain/src/validation.rs`).
- **Exact decimal money.** Always use `rust_decimal::Decimal`, never `f64`. Every transaction balances to zero.
- **Deterministic, reversible imports.** Same statement in produces identical postings out (`importer/duplicates.rs`); every committed batch can be cleanly undone via `undo_import_batch`.
- **TDD and synthetic fixtures.** Reproduce -> failing test -> fix -> `cargo test` green. Bank fixtures live in `crates/glean-core/tests/sample/` via `tools/fixture-gen`. Never commit real statements or journals.
- **Check existing features first.** Spreading purchases, sinking funds, buckets, tags, reconciliation, and `=` assertions already ship; see [docs/how-to/operate-glean-as-an-agent.md](docs/how-to/operate-glean-as-an-agent.md).

## Verification Commands

```bash
cargo build                        # build all 6 workspace crates
cargo test                         # full Rust workspace suite (includes architecture invariant tests)
cargo run -p glean-cli -- --help   # CLI and TUI entry point

(cd crates/glean-app && npm test)  # React/TS vitest suite
./web-viewer/build.sh              # compile workspace glean-wasm (pinned wasm-bindgen 0.2.126)
```

- **Adding a bank parser:** implement `CsvParser`/`PdfParser` in `crates/glean-core/src/importer/parsers/<bank>.rs`, register in `detector.rs` and `pipeline.rs`, add synthetic fixtures in `tools/fixture-gen`, and run `cargo run -p glean-fixture-gen`.
- **Round-trip contract:** changes to journal syntax must agree across `parser/cst.rs`, `parser/journal.rs`, `importer/writer.rs`, `journal_rewriter.rs`, and `index.rs`.

## Progressive Disclosure & Hygiene

- [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md): full module map and dataflow diagrams.
- [docs/how-to/mobile.md](docs/how-to/mobile.md): Android Tauri build details.
- [docs/adr/](docs/adr/): settled architecture decisions (read before reopening trade-offs).
- **Commits:** atomic, imperative, state *why*, midnight-UTC (`YYYY-MM-01T00:00:00Z`), zero AI attribution lines, zero Unicode em-dashes, zero personal paths or local working notes.
