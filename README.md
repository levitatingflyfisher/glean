# Glean

**Local-first family finance built on plain-text double-entry accounting.**

> Your financial data is plain text that you own — a folder of human-readable
> [hledger](https://hledger.org)-style journal files on your disk, not rows in
> someone else's database. Glean is a lens over those files: it imports your bank
> statements into them, categorizes and deduplicates them, links transfers, and
> computes budgets and analytics — entirely offline. Delete Glean and your whole
> financial history is still there, in a format a text editor understands.

Glean ships as a native desktop app (Linux, Windows, macOS) built with Rust +
[Tauri](https://tauri.app), plus a headless CLI and a terminal UI — all over one
shared core. No account, no server, no telemetry, no network client in the core engine's
dependency tree.

- **No cloud, no lock-in.** The `.journal` files are the source of truth. Glean
  never has custody of your data; sync it (or don't) with any tool you like.
- **Import from 14 built-in bank/service parsers** (CSV or PDF) — Chase, Amex, Capital One,
  Discover, Citi, Fidelity, Ally, SoFi, Wealthfront, Venmo, Zelle, Square,
  Privacy.com, and a user-configurable parser for anything else.
- **Real double-entry.** Every transaction balances to the cent; amounts are
  exact decimals, never floats.
- **Budgeting that fits a household** — envelope budgeting (YNAB-style) with
  goals, a "To Be Budgeted" ledger, Five Numbers (income, expenses, net cash
  flow, savings rate, net worth), and a configurable percentage-of-income giving
  tracker.
- **Mistakes are cheap to fix.** One universal undo/redo (`glean undo`, Ctrl+Z,
  the TUI's `u`), `void`/`unvoid` for redundant copies with duplicate
  detection, `recategorize`, `refile`, `approve`, per-transaction `note`s and
  `key:value` `tag`s, plus `reconcile` against a statement and `balance` as of a
  date. One shared filter works across the CLI, TUI and desktop.
- **Insights.** A single desktop screen (cash flow, Sankey, treemap, net worth,
  spread-out basis, envelopes and three buckets) replaces the old Analytics and
  Reports screens. `glean init` sets up a new journal folder.

## Quickstart

```bash
# Build everything (Rust 2021; rusqlite is bundled — no system SQLite needed)
cargo build --release

# Point Glean at a data directory containing a glean.toml and your .journal files
cargo run -p glean-cli -- --dir /path/to/your/finances        # launches the terminal UI
cargo run -p glean-cli -- import --dir /path/to/finances statement.csv
cargo run -p glean-cli -- status --dir /path/to/finances --month 2026-06
```

Run the desktop app in development:

```bash
cd crates/glean-app
npm install
npm run tauri dev
```

A data directory holds a `glean.toml` (accounts, categorization rules,
envelopes, giving config) and your `YYYY/MM-month.journal` files. See
[docs/how-to/build-and-run.md](docs/how-to/build-and-run.md) to set one up from
scratch, and [docs/reference/data-model.md](docs/reference/data-model.md) for
the journal and config format.

## Importing a statement

Glean detects the institution from the file, parses it, applies your
categorization rules, drops duplicates (occurrence-aware, so genuine same-day
repeats survive), and shows you a preview before writing anything. Committing
appends clean transactions to the right monthly journal and copies the statement
into a `statements/` archive. Every import is a tagged batch you can undo in one
step. Full walkthrough: [docs/how-to/import-statements.md](docs/how-to/import-statements.md).

## Documentation

Start at **[docs/README.md](docs/README.md)** — the documentation hub, organized
[Diátaxis](https://diataxis.fr/)-style (tutorials · how-to · reference ·
explanation). The two anchors:

- **[VISION.md](VISION.md)** — the one idea, the invariants, and an honest
  scorecard of what's built vs. aspirational.
- **[docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md)** — how the
  crates fit together, with diagrams.

Contributing or sending an agent in? Read **[AGENTS.md](AGENTS.md)** first.

## Project layout

```
crates/
  glean-core/          domain + engine (models, parser, importer, analytics, GleanStore)
  glean-cli/           the `glean` CLI and the ratatui terminal UI
  glean-app/           the Tauri desktop app (src-tauri = Rust backend, src = React/TS frontend);
                       the same app builds for Android (src-tauri/gen/android)
  glean-core-wasm/     glean-core's own source built for wasm (outside the cargo workspace)
  glean-wasm/          the wasm bridge the web viewer calls (outside the cargo workspace)
web-viewer/            read-only viewer: drop in journal files, the engine runs in the browser
tools/
  amazon-glean-extension/   optional browser extension: export Amazon order history for matching
```

## Status & caveats

v0.2.x. The import-and-own-your-data core is real and tested; multi-currency is a
stub (USD only), recurring transactions can be managed only in the desktop app
(the CLI and terminal UI have no command or screen for them), and PDF import
needs `pdftotext` on your `PATH`. Read [docs/limitations.md](docs/limitations.md)
before adopting, and [VISION.md § honest scorecard](VISION.md#honest-scorecard--built-vs-aspirational)
for the full built-vs-aspirational line.

## License

FLOSS, open by default. The repo-root [LICENSE](LICENSE) file is MIT; the
bundled browser extension carries its own MIT license
([tools/amazon-glean-extension/LICENSE](tools/amazon-glean-extension/LICENSE)).
Clone: `git clone https://github.com/levitatingflyfisher/glean`.

*The code and docs in this repo were authored by an AI assistant and describe
what currently exists — take them with gratitude and a grain of salt, and verify
before relying.*
