# Vision

> The north star for Glean. If you (person or agent) are about to change
> something load-bearing, read this first — it says what must stay true and why.
> For *how it's built*, see [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md);
> for *why each decision was made*, [docs/adr/](docs/adr/).

## The one idea

**Your financial data is plain text that you own.** Not rows in someone else's
database, not a feed you rent access to — a folder of human-readable
double-entry journal files on your disk. Glean is a *lens* over those files: it
imports statements into them, categorizes them, and computes analytics from
them. Delete Glean tomorrow and your entire financial history is still there, in
a format [hledger](https://hledger.org), [Ledger](https://ledger-cli.org), and a
text editor all understand.

The move that makes this work:

> **The journal on disk is the single source of truth. Everything else — the
> SQLite cache, the dashboards, the budgets — is a derived, disposable view that
> Glean rebuilds from the files every time it starts.**

A finance app that owns your data can hold it hostage, mine it, or lose it when
the company folds. Glean cannot: it never has custody. The files were yours
before Glean touched them and stay yours after.

## What this is

A **local-first, desktop family-finance app** built on the plain-text
double-entry accounting model (hledger / [Paisa](https://paisa.fyi)). It runs on
Linux, Windows, and macOS as a native desktop app (Rust + Tauri), and also ships
a headless CLI and a terminal UI. The same Tauri app also builds for Android
(see [docs/how-to/mobile.md](docs/how-to/mobile.md)), and `web-viewer/` holds a
read-only viewer that runs the engine in the browser as WebAssembly.

```
   bank statement                Glean                     your journal
  ─────────────────         ─────────────────          ──────────────────
  CSV / PDF export   ──▶    detect · parse      ──▶     plain-text .journal
  (untrusted text)          categorize · dedup          files you own
                            preview · commit             (hledger format)
                                   │
                            analytics ◀── rebuilt from the files, in memory
```

Glean does the tedious, error-prone parts of plain-text accounting — importing
fourteen banks' statement formats, deduplicating re-imports, linking transfers,
categorizing by rule, splitting a receipt across envelopes — while keeping the
output as clean, diffable journal text a human can read and a script can grep.

## The invariants (do not break these)

These are the load-bearing beliefs. Breaking one is a design regression, not a
feature. Each is grounded in the code and recorded as an ADR.

1. **The journal is the source of truth.** Every mutation writes to the
   `.journal` file first (atomically); the SQLite cache is rebuilt *from* the
   files, never the other way around. A failed cache update triggers a rebuild,
   never a silent divergence. ([ADR-0001](docs/adr/0001-plain-text-journal-source-of-truth.md))
2. **Local-first, no account, no cloud.** Glean has no server, no login, no
   telemetry, and no network client in its core engine's dependency tree. It reads and writes
   files on your machine and nothing else. Sync is your choice of tool over
   those files. ([ADR-0002](docs/adr/0002-local-first-no-accounts.md))
3. **Statement data is untrusted input.** A payee string, a memo, a CSV cell —
   any of it can be attacker-influenced (a Venmo note, a merchant descriptor).
   It is sanitized before it reaches the journal and neutralized before it
   reaches an export, so it can never inject a journal transaction or a
   spreadsheet formula. ([ADR-0005](docs/adr/0005-untrusted-statement-data.md))
4. **Money is exact.** Amounts are decimals, never binary floats; the ledger
   must balance to the cent. A transaction's postings sum to zero — and when one
   posting's amount is elided, Glean fills it so the sum is exactly zero.
   ([ADR-0006](docs/adr/0006-decimal-money-not-float.md))
5. **Import is deterministic and reversible.** The same statement imported twice
   yields the same postings, occurrence-aware deduplication drops the genuine
   re-imports while keeping true same-day repeats, and every import is a tagged
   batch you can undo in one action. ([ADR-0004](docs/adr/0004-deterministic-import.md))
6. **`glean-core` owns the domain; the surfaces are thin.** The CLI, the TUI,
   and the Tauri app all go through one facade (`GleanStore`) and never touch
   SQLite or the parser directly. Business logic lives in one place, tested
   once. ([ADR-0003](docs/adr/0003-rust-tauri-crate-boundaries.md))

## Honest scorecard — built vs. aspirational

A guiding light has to tell the truth about where the light reaches. This code
and its comments were written by an AI assistant; treat them as *what currently
exists*, offered with gratitude and a grain of salt — not as gospel, and not as
guaranteed-correct. Verify a claim before you rely on it. As of v0.2.x:

**Real, tested, load-bearing:**
- The import spine — detect → parse → categorize → dedup → preview → commit —
  across **14 built-in bank/service parsers** (CSV; Chase, Amex, Capital One, and Fidelity also import from PDF) plus a
  user-configurable custom-parser escape hatch. Backed by made-up statements
  in each format and a broad test suite (`crates/glean-core/tests/`).
- The plain-text journal round-trip: parse hledger-style files, write them back
  identically, and rebuild an in-memory SQLite cache from them on every load.
- The safety hardening: journal-injection prevention, CSV-export
  formula-injection neutralization, UTF-8 byte-slice panic fixes on non-US
  statements, and validated (no-whitespace) account names and `key:value` tags.
- Analytics: **Five Numbers** (income, expenses, net cash flow, savings rate,
  net worth), **envelope budgeting** (YNAB-style, with goals and per-month
  allocations), **To Be Budgeted**, category spending, and a
  percentage-of-income **giving tracker**.
- Workflows: review/categorize, split a transaction across categories, link
  transfers between accounts, mark reimbursements, undo an import batch, and
  reconcile against a statement balance.
- Three surfaces, one core: the Tauri desktop app (React + TypeScript
  frontend), the `glean` CLI, and a `ratatui` terminal UI — all on `GleanStore`.

**Aspirational — documents, not shipped:**
- **Multi-currency.** The model carries a `currency` field but it is hardcoded
  to `USD` on the write path, and `has_mixed_currencies()` is a stub that always
  returns `false`. Non-USD amounts round-trip but are not truly supported.
- **Recurring transactions outside the desktop app.** The `[[recurring]]`
  config and its materialization engine exist and are tested, and the desktop
  app has a Recurring screen (add, edit, delete a rule) and an "Upcoming Bills"
  card that records an occurrence. The CLI and the terminal UI have no command
  or screen for them.
- **PDF import** depends on an external `pdftotext` binary being on `PATH`; it is
  gated by a runtime availability check, not bundled.
- **Signed release binaries / app-store distribution.** CI cross-builds
  unsigned desktop bundles; code-signing and notarization are not set up.

The import-and-own-your-data core is real. Anything with a *second currency* or
a *notarized installer* attached is still a hope. Keep that
line bright.

## Horizons (problems, not a feature list)

The roadmap is framed as *problems* on purpose: a dated feature list
self-destructs, but a well-named open problem endures.

- **Near** — Recurring transactions in the CLI and the terminal UI; today only
  the desktop app can manage them. First-run onboarding that scaffolds a journal directory and `glean.toml` for a
  household with no accounting background. Bundling or gracefully degrading the
  `pdftotext` dependency so PDF import "just works."
- **Mid** — Honest multi-currency: a real commodity/price model, mixed-currency
  balances, and analytics that don't assume dollars. This touches the parser,
  the writer, the cache schema, and every analytic — it is a *project*, not a
  patch.
- **Far** — The unsolved one worth naming: **reconciliation you can trust
  without re-reading every line.** Plain-text ledgers are auditable but
  laborious; the open problem is surfacing "does this match your bank, and where
  doesn't it?" with the rigor of double-entry and the ease of a glance — for a
  parent doing the books between school pickups, not an accountant.

## Name

**Glean** — to gather what's left in the field after the harvest, grain by
grain. Your statements are the field; the value is scattered through them in
charges, refunds, and transfers. Glean gathers it — patiently, completely, and
into a store that stays yours.
