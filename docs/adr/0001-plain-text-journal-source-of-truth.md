# ADR-0001: The plain-text journal is the source of truth; SQLite is a disposable cache

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting a decision load-bearing since v0.1)

## Context

A finance app needs fast queries (spending by category, balances, envelope
history) that a flat file can't serve directly. The obvious move is a database:
import once, then treat the DB as the record of your money. But a database *is*
custody — if it corrupts, if the schema migrates badly, if the app is
abandoned, your financial history is trapped in an opaque binary that only this
app understands. That contradicts the whole reason to build a local-first,
own-your-data finance tool. We need query speed without taking custody.

## Decision

The **`.journal` files on disk are the single source of truth.** They are the
hledger / Paisa plain-text double-entry format — human-readable, diffable,
grep-able, and readable by other tools. SQLite is used only as an **in-memory,
derived cache**, rebuilt from the journal files on every load:

- `GleanStore::from_dir` opens `Connection::open_in_memory()`, applies the
  schema, and populates it by parsing the journal files. Nothing persists.
- **Every mutation writes the journal file first**, atomically
  (`fs_util::atomic_write`), and only then updates the cache. If the cache
  update fails, `rebuild_cache()` re-derives it from the files — the journal and
  cache can never silently diverge.
- A written journal line must **re-parse to the same transaction**. Round-trip
  fidelity is the contract between the writer, the parser, and the rewriter.

## Consequences

- **Buys:** true data ownership and zero lock-in — delete Glean, keep your data.
  A crash can never corrupt "the database" because there isn't a persistent one.
  The files are auditable by hand and by any hledger-compatible tool. Git,
  Syncthing, or Dropbox back them up as ordinary text.
- **Costs:** the full journal is re-parsed on every launch and after any
  destructive edit (e.g. undo). That is fine for a household's ledger (thousands
  of transactions) and is an honest scale ceiling for millions of rows.
- **Forecloses:** treating the DB as authoritative, background write-behind
  caching, and any feature that would exist only in SQLite and not in the
  journal text.

## Alternatives considered

- **Persistent SQLite as the record, journal as an export:** rejected — that is
  custody, the exact thing this app refuses to take. An export you have to
  remember to run is not ownership.
- **No cache, query the parsed files directly:** rejected — analytics like
  monthly grouped sums and envelope history are far cleaner as SQL. The cache
  earns its place; it just isn't the truth.
