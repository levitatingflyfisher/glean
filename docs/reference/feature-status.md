# Reference: feature status

What's shipped, what's partial, and what's a stub — per area, as of v0.2.x.
Honest by design; pairs with [limitations.md](../limitations.md) and the
[VISION scorecard](../../VISION.md#honest-scorecard--built-vs-aspirational). The
code is AI-authored — verify a row before you depend on it.

Legend: ✅ shipped & tested · 🟡 partial / engine-only · 🔴 stub / not real

## Import

| Feature | Status | Notes |
|---|---|---|
| CSV import, 14 built-in institutions | ✅ | Chase (checking + Sapphire), Amex, Capital One, Discover, Citi, Fidelity, Ally, SoFi, Wealthfront, Venmo, Zelle, Square, Privacy.com — slugs and defaults in [institutions.md](institutions.md). Venmo: both the current "Account Statement" export and the older one; bank-funded payments are noted, not yet linked as transfers |
| PDF import | 🟡 | Chase, Amex, Capital One, Fidelity; requires external `pdftotext` on `PATH` |
| Paystub import | ✅ | Rippling (both layouts), ADP → one reconciled split; voids the matching bank deposit; CLI + desktop preview ([paystubs.md](paystubs.md)) |
| User-defined custom CSV parser | ✅ | `[[import.custom_parser]]`; validated on save; GUI column-mapping form |
| Occurrence-aware deduplication | ✅ | Consumes each existing row once; exact-date preferred |
| Preview / commit split | ✅ | `import_preview` writes nothing; `import_commit` does. The preview shows the statement's sign (money in +) and the batch total |
| Per-row category/tag overrides on commit | ✅ | Validated before any disk write |
| Folder / bulk import | ✅ | Sorted, deterministic; per-file errors don't abort the batch |
| Undo import batch | ✅ | An import is one entry in the universal history (a folder import too); `glean undo --batch <id>` still strips one batch from under newer changes |
| Universal undo / redo | ✅ | Every mutation, every surface: desktop Ctrl+Z / Ctrl+Y and header Undo/Redo, TUI `u` / `U`, CLI `glean undo` / `glean redo` / `--list`. Whole-file pre-images in `.glean/undo/`, refused (nothing written) if a file changed outside glean; bounded by `[undo] budget_mb` |
| Conflict resolution keeps both copies | ✅ | The loser is archived in `.glean/conflicts/`; undoable |
| Amazon order-history sidecar matching | ✅ | Reference data only, never in the ledger; USD-only |

## Journal & data integrity

| Feature | Status | Notes |
|---|---|---|
| Plain-text hledger journal as source of truth | ✅ | In-memory SQLite rebuilt from files on load |
| Journal round-trip (parse ↔ write) | ✅ | Written lines re-parse identically |
| Elided-posting auto-balance | ✅ | Filled to make postings sum to exactly zero |
| Atomic journal writes | ✅ | Every mutation goes through one primitive (`rewrite_journals`): read → transform → `fs_util::atomic_write`, all-or-nothing across files |
| Cross-process directory lock | ✅ | `.glean/lock` (advisory, per mutation, machine-local); a concurrent `glean` CLI and the desktop app cannot lose each other's edits |
| Staleness detection instead of re-parse | ✅ | Per-file `(len, fnv1a-64)` fingerprint taken before the parse; `reload_if_stale()` rebuilds only when a file changed on disk or a conflict copy appeared |
| Header flag beats `glean-reviewed:` comment | ✅ | An explicit `*`/`!` wins on parse; flipping the flag repairs the comment's boolean token in place |
| Journal-injection prevention | ✅ | Control chars stripped; account/tag validation |
| CSV-export formula-injection neutralization | ✅ | OWASP prefix + RFC-4180 quoting |
| UTF-8 byte-slice safety on non-US statements | ✅ | Regression-tested (multi-byte dates, BOM) |
| Transaction notes persistence | ✅ | Written to journal (`glean-notes`), survives reparse |

## Workflows

| Feature | Status | Notes |
|---|---|---|
| Review / clear pending (`!` → `*`) | ✅ | CLI, TUI, GUI |
| Categorization rules (substring + regex, direction) | ✅ | Applied on import |
| Rule management from the CLI | ✅ | `glean rule list|add|rm`; content-addressed set/remove; no whole-list rewrite |
| Bulk recategorize | ✅ | Splits skipped, not collapsed; one rewrite per journal file, one cache transaction |
| Void a redundant statement copy | ✅ | CLI + GUI Review card; reversible with `unvoid`; policy-chosen side kept |
| Duplicate-pair detection with keep policy | ✅ | CLI `--detect` + GUI Transfers; `[void] keep_precedence` config table |
| Bulk review (`mark_reviewed_many`) | ✅ | Tags validated up front; one rewrite per journal file; GUI "Approve selected" is one command |
| Categorization rules edited per rule | ✅ | Content-addressed set/remove; duplicates and ambiguity refused; never a whole-list rewrite |
| Split a transaction across categories | ✅ | Sum validated to equal the original |
| Tags: add / remove / list / totals | ✅ | CLI `glean tag add|rm|list|totals`; GUI remove (✕ on a saved tag, with Undo) on Transactions and Review, autocomplete everywhere; TUI Transactions `+`/`-`; all-or-nothing, every posting |
| Transfer detection & linking | ✅ | Matching amount, adjacent date, balance-sheet only |
| Reimbursement linking | ✅ | `glean-reimbursement-of` |
| Reconcile against a statement balance | ✅ | `reconcile.rs` |
| Syncthing conflict detection & resolution | ✅ | Refuses to import conflict files |

## Analytics & budgeting

| Feature | Status | Notes |
|---|---|---|
| Five Numbers (month & year) | ✅ | income, expenses, net cash flow, savings rate, net worth |
| Envelope budgeting (allocated/spent/available) | ✅ | Rollover, per-month overrides, history sparkline |
| Envelope goals | ✅ | target_balance, target_by_date, monthly_refill (alias: monthly_funding) |
| To Be Budgeted | ✅ | Running `Σ income − Σ allocations` |
| Move money / copy prior month | ✅ | |
| Giving tracker (percentage-of-income) | ✅ | Configurable rate over base income accounts and paid accounts; rate 0 reads "Tithing off"; a zero base says where income landed |
| Category spending reports | ✅ | Per month and per year |
| Where pay went (Taxes / Spent / Saved) | ✅ | Gross pay to taxes, spending and saved pieces (Retirement, HSA, Brokerage, Cash net of cards, Debt paydown); falls drawn as sources; savings rate of after-tax pay; `GleanStore::savings_breakdown`, the Dashboard Sankey and boxes, the Flow view |
| Three buckets (needs / wants / savings) | ✅ | Shares of after-tax pay (gross less taxes) with giving off the top; payroll retirement and HSA count in Savings |
| Scope (tag / account / payee / dates) | ✅ | One filter for every flow aggregate; net worth never scoped; GUI scope bar shared by Dashboard + Insights (all four fields), Transactions tag total; CLI: one set of filter flags on every read command ([Filtering](cli.md#filtering)); Unicode-aware payee match — see [Scope](scope.md) |

## Surfaces

| Feature | Status | Notes |
|---|---|---|
| CLI (`glean`) | ✅ | Scriptable; `--json` on status/tithing/tag list/tag totals |
| Terminal UI (ratatui) | ✅ | Dashboard, transactions, review, accounts, analytics, budget, import, giving |
| Desktop app (Tauri, Linux/Win/macOS) | ✅ | React + TS frontend over a thin Rust backend |
| Android build of the desktop app | 🟡 | Builds locally per [how-to/mobile.md](../how-to/mobile.md); release CI does not build it |
| Read-only web viewer | 🟡 | `web-viewer/` over `glean-wasm`; reads dropped journal files, writes nothing; built locally by `web-viewer/build.sh`, not by CI |
| Cross-platform release CI | ✅ | Unsigned desktop bundles on tag `glean-v*` |
| Signed / notarized installers | 🔴 | Not set up; OS gatekeepers warn on first launch |
| Desktop commands off the UI thread | ✅ | Every Tauri command is `async` on the blocking pool; the window keeps painting during bulk work; controls disable while their command is in flight |
| Import preview ↔ commit binding | ✅ | A commit names the `preview_token` it is showing; a stale token is refused, never written |
| CLI `--version`, non-terminal guards | ✅ | Bare `glean` off a terminal prints help; `resolve-conflict --keep`; `review` refuses a piped stdin |
| TUI status row | ✅ | Reserved on every screen; confirmations and errors are always visible; Ctrl-C quits, Ctrl-S saves the Add form |

## Not real yet

| Feature | Status | Notes |
|---|---|---|
| Multi-currency | 🔴 | `currency` field exists; write path hardcodes USD; `has_mixed_currencies()` always false |
| Recurring transactions | 🟡 | `[[recurring]]` config + materialization engine tested; desktop app has a Recurring screen (add, edit, delete) and an "Upcoming Bills" card; **no CLI command or TUI screen** |
| Bank aggregation / auto-sync | 🔴 | Deliberate non-goal — no server, no account |
| Built-in cross-device sync | 🔴 | Deliberate non-goal — use git/Syncthing/Dropbox over the files |
