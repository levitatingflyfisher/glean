# Reference: feature status

What's shipped, what's partial, and what's a stub — per area, as of v0.1.x.
Honest by design; pairs with [limitations.md](../limitations.md) and the
[VISION scorecard](../../VISION.md#honest-scorecard--built-vs-aspirational). The
code is AI-authored — verify a row before you depend on it.

Legend: ✅ shipped & tested · 🟡 partial / engine-only · 🔴 stub / not real

## Import

| Feature | Status | Notes |
|---|---|---|
| CSV import, 14 built-in institutions | ✅ | Chase (checking + Sapphire), Amex, Capital One, Discover, Citi, Fidelity, Ally, SoFi, Wealthfront, Venmo, Zelle, Square, Privacy.com |
| PDF import | 🟡 | Chase, Amex, Capital One, Fidelity; requires external `pdftotext` on `PATH` |
| User-defined custom CSV parser | ✅ | `[[import.custom_parser]]`; validated on save; GUI column-mapping form |
| Occurrence-aware deduplication | ✅ | Consumes each existing row once; exact-date preferred |
| Preview / commit split | ✅ | `import_preview` writes nothing; `import_commit` does |
| Per-row category/tag overrides on commit | ✅ | Validated before any disk write |
| Folder / bulk import | ✅ | Sorted, deterministic; per-file errors don't abort the batch |
| Undo import batch | ✅ | Batch tag + sidecar index; removes only the batch's transactions |
| Amazon order-history sidecar matching | ✅ | Reference data only, never in the ledger; USD-only |

## Journal & data integrity

| Feature | Status | Notes |
|---|---|---|
| Plain-text hledger journal as source of truth | ✅ | In-memory SQLite rebuilt from files on load |
| Journal round-trip (parse ↔ write) | ✅ | Written lines re-parse identically |
| Elided-posting auto-balance | ✅ | Filled to make postings sum to exactly zero |
| Atomic journal writes | ✅ | `fs_util::atomic_write` on every mutation |
| Journal-injection prevention | ✅ | Control chars stripped; account/tag validation |
| CSV-export formula-injection neutralization | ✅ | OWASP prefix + RFC-4180 quoting |
| UTF-8 byte-slice safety on non-US statements | ✅ | Regression-tested (multi-byte dates, BOM) |
| Transaction notes persistence | ✅ | Written to journal (`glean-notes`), survives reparse |

## Workflows

| Feature | Status | Notes |
|---|---|---|
| Review / clear pending (`!` → `*`) | ✅ | CLI, TUI, GUI |
| Categorization rules (substring + regex, direction) | ✅ | Applied on import |
| Bulk recategorize | ✅ | Splits skipped, not collapsed |
| Split a transaction across categories | ✅ | Sum validated to equal the original |
| Transfer detection & linking | ✅ | Matching amount, adjacent date, balance-sheet only |
| Reimbursement linking | ✅ | `glean-reimbursement-of` |
| Reconcile against a statement balance | ✅ | `reconcile.rs` |
| Syncthing conflict detection & resolution | ✅ | Refuses to import conflict files |

## Analytics & budgeting

| Feature | Status | Notes |
|---|---|---|
| Five Numbers (month & year) | ✅ | income, expenses, net cash flow, savings rate, net worth |
| Envelope budgeting (allocated/spent/available) | ✅ | Rollover, per-month overrides, history sparkline |
| Envelope goals | ✅ | target_balance, target_by_date, monthly_funding |
| To Be Budgeted | ✅ | Running `Σ income − Σ allocations` |
| Move money / copy prior month | ✅ | |
| Giving tracker (percentage-of-income) | ✅ | Configurable rate over base income accounts |
| Category spending reports | ✅ | Per month and per year |

## Surfaces

| Feature | Status | Notes |
|---|---|---|
| CLI (`glean`) | ✅ | Scriptable; `--json` on status/tithing |
| Terminal UI (ratatui) | ✅ | Dashboard, transactions, review, accounts, analytics, budget, import, giving |
| Desktop app (Tauri, Linux/Win/macOS) | ✅ | React + TS frontend over a thin Rust backend |
| Android build of the desktop app | 🟡 | Builds locally per [how-to/mobile.md](../how-to/mobile.md); release CI does not build it |
| Read-only web viewer | 🟡 | `web-viewer/` over `glean-wasm`; reads dropped journal files, writes nothing; built locally by `web-viewer/build.sh`, not by CI |
| Cross-platform release CI | ✅ | Unsigned desktop bundles on tag `glean-v*` |
| Signed / notarized installers | 🔴 | Not set up; OS gatekeepers warn on first launch |

## Not real yet

| Feature | Status | Notes |
|---|---|---|
| Multi-currency | 🔴 | `currency` field exists; write path hardcodes USD; `has_mixed_currencies()` always false |
| Recurring transactions | 🟡 | `[[recurring]]` config + materialization engine tested; desktop app has a Recurring screen (add, edit, delete) and an "Upcoming Bills" card; **no CLI command or TUI screen** |
| Bank aggregation / auto-sync | 🔴 | Deliberate non-goal — no server, no account |
| Built-in cross-device sync | 🔴 | Deliberate non-goal — use git/Syncthing/Dropbox over the files |
