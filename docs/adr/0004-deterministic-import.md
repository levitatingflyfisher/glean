# ADR-0004: Deterministic, occurrence-aware, reversible import

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting a decision load-bearing since v0.1)

## Context

Importing bank statements is where a finance app most often corrupts a ledger.
Users re-download an overlapping date range and import it twice; a naïve dedup
either drops legitimate repeats (you really did buy the same $5.00 transit fare
twice today) or lets true duplicates through (now every balance is wrong). And an
import that writes dozens of transactions with no clean way to undo is a trap:
one wrong mapping and you're hand-editing the journal to recover.

## Decision

Make import **deterministic**, **occurrence-aware**, and **reversible**.

- **Deterministic.** The same statement parsed twice yields the same
  `ImportRecords` and the same `Transaction`s. Folder imports process files in
  sorted order. `import_preview` is pure (no disk writes); only `import_commit`
  mutates.
- **Occurrence-aware dedup** (`importer/duplicates.rs`). The dedup key is
  `(balance-sheet account, ~date within ±1 day, |amount|)` — matched only on the
  `assets:`/`liabilities:` leg, because expense/income categories are shared
  across institutions and would cause false cross-account duplicates. Crucially,
  each existing ledger row is **consumed once**: a candidate that claims an
  existing row as its "original" cannot let a second identical candidate claim
  the same row. The result is `max(0, incoming − existing)` genuine repeats
  survive while a true re-import of already-present charges is fully skipped.
  Exact-date matches are consumed before ±1-day neighbours, so identical amounts
  on consecutive days don't steal each other's match.
- **Reversible.** Every commit stamps its transactions with a fresh batch UUID
  (`; glean-import-batch: <id>`) and records the batch in a sidecar index.
  `undo_import_batch` removes exactly the transactions bearing that tag — and
  nothing else — then rebuilds the cache. The batch tag is the authoritative
  record; the sidecar is a fast index that can be rebuilt by scanning journals.

## Consequences

- **Buys:** safe re-imports of overlapping date ranges, honest handling of true
  same-day repeats, and a one-click undo that can't clip an adjacent unrelated
  transaction (a regression that was found and fixed — see the git history and
  the yellow paper).
- **Costs:** the dedup is a per-candidate scan against the cache with a
  consuming set; it is `O(candidates × window)`, fine for statement-sized
  batches. The batch sidecar is one more file to keep roughly in sync (tolerated
  as best-effort; the tag is the truth).
- **Forecloses:** dedup on shared category legs (false positives), and any
  "import that can't be undone."

## Alternatives considered

- **Match on any posting, including categories:** rejected — two cards both
  categorized `expenses:food:groceries` would false-match once rules run.
- **Content-hash dedup (skip byte-identical rows):** rejected — it can't tell a
  real second identical purchase from a re-import, which is the whole problem.
