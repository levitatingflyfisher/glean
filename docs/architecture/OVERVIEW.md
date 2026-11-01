# Architecture Overview

> The one-page mental model of Glean, then the diagrams that make it concrete.
> For *why* each load-bearing decision was made, see [`docs/adr/`](../adr/). For
> the domain concepts, see [`concepts.md`](../concepts.md).

## What this is, in one paragraph

Glean is a **local-first desktop finance app over a plain-text double-entry
ledger**. Your money lives in human-readable `.journal` files on disk (the
hledger / Paisa format); those files are the **single source of truth**. Glean
imports bank statements into them, categorizes and deduplicates the
transactions, and computes budgets and analytics. Everything derived — the
in-memory SQLite cache, the dashboards, the envelope balances — is rebuilt *from*
the files on every load and never becomes authoritative. One Rust engine crate
(`glean-core`) holds all the logic behind a single facade (`GleanStore`); three
thin surfaces (a Tauri desktop app, a CLI, a terminal UI) call it.

## The spine (the single most important picture)

Everything hangs off the import pipeline and the journal-as-truth loop. Read this
and you understand most of the codebase.

```mermaid
flowchart LR
    stmt([bank statement<br/>CSV / PDF]) --> detect[detect institution]
    detect --> parse[parse → ImportRecords]
    parse --> build[build Transactions]
    build --> rules[apply categorization rules]
    rules --> dedup{occurrence-aware<br/>dedup}
    dedup --> preview[[ImportPreview<br/>new + duplicates]]
    preview -->|commit| write[(write .journal<br/>atomically + batch tag)]
    write --> journal[(plain-text journal files<br/>SOURCE OF TRUTH)]
    journal -->|rebuild on load| cache[(in-memory SQLite cache)]
    cache --> analytics[analytics · budgets · dashboards]
```

Two facts to hold onto:

1. **The journal file is written first, atomically, and is authoritative.** The
   SQLite cache is a *derived view* rebuilt from the files
   (`Connection::open_in_memory()` on every `GleanStore::from_dir`). If a cache
   update fails, Glean rebuilds from the journal rather than trusting the cache.
   See [ADR-0001](../adr/0001-plain-text-journal-source-of-truth.md).
2. **Statement text is untrusted and is sanitized on the way in and neutralized
   on the way out.** A payee or memo can carry a newline or a spreadsheet-formula
   trigger; it is stripped before it reaches a journal line and escaped before it
   reaches a CSV export. See [ADR-0005](../adr/0005-untrusted-statement-data.md).

## Where it sits (the crate boundaries)

Glean is a Rust workspace of three crates plus a web frontend. All the domain
logic lives in `glean-core`; the surfaces are thin and go through one facade.

```mermaid
flowchart TB
    subgraph surfaces [Surfaces — thin]
        cli[glean-cli<br/>CLI subcommands]
        tui[glean-cli<br/>ratatui TUI]
        app[glean-app<br/>Tauri desktop]
    end
    subgraph front [Desktop frontend]
        react[React + TypeScript<br/>screens · components · api.ts]
    end
    subgraph core [glean-core — the engine]
        store[[GleanStore<br/>the one public facade]]
        dom[models · parser · importer<br/>analytics · transfer · reconcile]
        db[(in-memory SQLite cache)]
    end
    files[(plain-text .journal files<br/>+ glean.toml on disk)]

    react -- Tauri IPC / commands --> app
    cli --> store
    tui --> store
    app --> store
    store --> dom
    dom --> db
    dom <--> files
```

- **`glean-core`** owns everything: the data model, the hledger parser/writer,
  the import pipeline, the analytics, and the `GleanStore` facade. Callers depend
  only on `GleanStore` — never on `rusqlite` or internal modules.
  See [ADR-0003](../adr/0003-rust-tauri-crate-boundaries.md).
- **`glean-cli`** is `clap` subcommands (`import`, `status`, `review`, …) *and*
  a `ratatui` terminal UI, both on `GleanStore`.
- **`glean-app`** is a Tauri app: a Rust backend (`src-tauri/`, thin `#[command]`
  wrappers around `GleanStore`) and a React/TypeScript frontend (`src/`) that
  talks to it over Tauri IPC. The same app builds for Android
  (`src-tauri/gen/android/`; see [how-to/mobile.md](../how-to/mobile.md)).
- **`glean-core-wasm`** and **`glean-wasm`** sit outside the workspace (the root
  `Cargo.toml` excludes them, because they need a different `rusqlite` version).
  The first compiles `glean-core`'s own source for WebAssembly; the second
  exposes `analyze` and `analyze_with_config`, which build a `GleanStore` from
  journal text and return a JSON read-model. `web-viewer/` is the static page that calls it.
  The viewer is read-only.

## The import pipeline (staged, deterministic)

`import_preview` never touches disk; `import_commit` does. Splitting the two lets
the UI show exactly what will be written before anything is.

```mermaid
flowchart TB
    start([import_preview file, journal_dir]) --> guard{Syncthing<br/>conflict file?}
    guard -- yes --> reject([reject: resolve conflict first])
    guard -- no --> route{PDF or CSV?}
    route -- PDF --> pdftext[pdftotext → text → PDF parser]
    route -- CSV --> hdr[read headers → detect institution]
    hdr --> known{built-in parser?}
    known -- no --> custom[user custom_parser<br/>by filename / header]
    known -- yes --> parse[institution parser]
    pdftext --> recs[ImportRecords]
    parse --> recs
    custom --> recs
    recs --> bt[build_transaction × N]
    bt --> cat[apply_rules — categorize by payee]
    cat --> dd[find_duplicates — occurrence-aware]
    dd --> prev[[ImportPreview]]
    prev -->|import_commit| ov[apply per-row overrides<br/>validate tags]
    ov --> wr[write_transactions_with_batch<br/>sanitize + batch tag]
    wr --> cp[copy statement to archive]
    cp --> sc[append batch to sidecar index]
```

- **Detection** (`detector.rs`) fingerprints the file by name and header row;
  14 built-in institutions plus user-declared `[[import.custom_parser]]` entries.
- **Dedup** (`duplicates.rs`) is *occurrence-aware*: the key is
  `(balance-sheet account, ~date, |amount|)`, and each existing ledger row is
  *consumed* once — so a true re-import is fully skipped while two genuine
  identical same-day charges both survive. See
  [ADR-0004](../adr/0004-deterministic-import.md).
- **Commit** stamps every transaction with a batch UUID (`; glean-import-batch:`)
  so the whole import can be undone atomically, and records the batch in a
  sidecar index for fast "undo last import."

## Mutating the journal (the rewriter contract)

Edits to an existing transaction — recategorize, split, add tags, mark reviewed —
go through `journal_rewriter.rs`, which anchors on the exact `; glean-id: <uuid>`
line, rewrites the block in memory, and writes the whole file once (atomically).
Multiple edits are composed on one in-memory `String` so a crash can't leave a
half-applied change.

```mermaid
flowchart LR
    edit([recategorize / split / tag / review]) --> find[find ; glean-id: uuid line]
    find --> hdr[walk up to the header line]
    hdr --> block[compute block extent]
    block --> rw[rewrite block in memory<br/>compose all edits]
    rw --> atomic[(atomic_write whole file)]
    atomic --> sync[update SQLite cache<br/>or rebuild on failure]
```

## The data model (what you're accounting about)

```mermaid
classDiagram
    class Transaction {
        id  Uuid
        date  NaiveDate
        payee  String
        reviewed  bool
        transfer_pair  optional Uuid
        reimburses  optional Uuid
        import_source file line
        notes  optional String
        journal_file line
        postings  Posting list
    }
    class Posting {
        account  String
        amount  Decimal
        currency  String
        tags  key value list
    }
    class GleanConfig {
        tithing  TithingConfig
        import  ImportConfig
        rules  CategorizationRule list
        envelopes  Envelope list
        envelope_allocations  per month
        recurring  RecurrenceRule list
    }
    Transaction --> Posting
```

- A **Transaction** is a header plus ≥2 **Postings**. The postings must sum to
  zero (double-entry); a single elided posting is auto-filled to `-Σ` so the sum
  is exactly zero. Amounts are `rust_decimal::Decimal`, never `f64`.
- Glean-specific fields (id, reviewed state, import provenance, transfer/
  reimbursement links, notes) live in `; glean-*` metadata comments in the
  journal, invisible to plain hledger but round-tripped by Glean. See
  [reference/data-model.md](../reference/data-model.md).

## Analytics (all derived from the cache)

Every analytic is a pure function of the journal, computed off the in-memory
cache. None of them mutate anything.

| Analytic | Module | What it computes |
|---|---|---|
| **Five Numbers** | `analytics/five_numbers.rs` | income, expenses, net cash flow, savings rate, net worth |
| **Envelope budgeting** | `analytics/envelopes.rs` | YNAB-style per-envelope allocated/spent/available, goals, history |
| **To Be Budgeted** | `analytics/tbb.rs` | running `Σ income − Σ allocations` from the earliest month |
| **Giving tracker** | `analytics/tithing.rs` | configurable percentage-of-income giving target vs. actual |
| **Reports** | `analytics/reports.rs` | category spending, per-year rollups |

## Module map (where to look)

| Concern | Modules |
|---|---|
| **Domain model** | `models/transaction.rs`, `models/account.rs`, `models/config.rs`, `models/split.rs`, `models/config_writer.rs` |
| **Journal I/O** | `parser/journal.rs`, `parser/metadata.rs`, `parser/accounts.rs`, `parser/config.rs`, `importer/writer.rs`, `journal_rewriter.rs`, `fs_util.rs` |
| **Import pipeline** | `importer/pipeline.rs`, `importer/detector.rs`, `importer/builder.rs`, `importer/categorizer.rs`, `importer/duplicates.rs`, `importer/batches.rs`, `importer/record.rs`, `importer/pdf.rs`, `importer/column_preview.rs` |
| **Bank parsers** | `importer/parsers/*` (one file per institution; `csv_common.rs`, `pdf_common.rs`, `generic.rs` for the custom parser) |
| **Analytics** | `analytics/five_numbers.rs`, `analytics/envelopes.rs`, `analytics/tbb.rs`, `analytics/tithing.rs`, `analytics/reports.rs` |
| **Workflows** | `transfer.rs`, `reimbursement.rs`, `reconcile.rs`, `recurring.rs`, `conflict.rs`, `export.rs` |
| **The cache** | `db/schema.rs`, `db/cache.rs`, `db/queries.rs` |
| **Public facade** | `store.rs` (`GleanStore`) |
| **CLI** | `glean-cli/src/main.rs`, `glean-cli/src/cli/*` |
| **TUI** | `glean-cli/src/tui/app.rs`, `glean-cli/src/tui/screens/*`, `glean-cli/src/tui/palette.rs` |
| **Desktop backend** | `glean-app/src-tauri/src/commands.rs`, `dto.rs`, `state.rs`, `lib.rs` |
| **Desktop frontend** | `glean-app/src/App.tsx`, `screens/*`, `components/*`, `api.ts`, `hooks/*` |

## Invariants that must always hold

These are the rules the whole design depends on. Breaking one is a design
regression, not a feature. (See the [ADRs](../adr/).)

1. **The journal is the source of truth.** Write the file first, atomically; the
   cache is derived and disposable.
2. **Statement text is untrusted.** Sanitize before writing a journal line;
   neutralize before writing an export cell; validate account names and tags.
3. **Money is exact and balances.** `Decimal`, not `f64`; postings sum to zero.
4. **Import is deterministic and reversible.** Same statement → same postings;
   dedup consumes each existing row once; every import is an undoable batch.
5. **Surfaces are thin.** All logic is in `glean-core` behind `GleanStore`.
