# Architecture Decision Records

An ADR captures **one architectural decision**: the context that forced it, the
choice made, and the consequences we accepted. They are immutable once accepted —
if a decision is revisited, add a *new* ADR that supersedes the old one (and mark
the old one `Superseded by ADR-NNNN`) rather than editing history.

Read these when you're about to change something load-bearing and want to know
whether you're fixing a mistake or unknowingly reopening a settled trade-off.

## Index

| # | Decision | Status |
|---|---|---|
| [0001](0001-plain-text-journal-source-of-truth.md) | The plain-text journal is the source of truth; SQLite is a disposable cache | Accepted |
| [0002](0002-local-first-no-accounts.md) | Local-first: no server, no account, no cloud, no network client | Accepted |
| [0003](0003-rust-tauri-crate-boundaries.md) | Rust + Tauri desktop; all logic in `glean-core` behind `GleanStore` | Accepted |
| [0004](0004-deterministic-import.md) | Deterministic, occurrence-aware, reversible import | Accepted |
| [0005](0005-untrusted-statement-data.md) | Treat statement text as untrusted; sanitize in, neutralize out | Accepted |
| [0006](0006-decimal-money-not-float.md) | Money is exact `Decimal`; the ledger balances to the cent | Accepted |

## Writing a new one

Copy [`0000-template.md`](0000-template.md) to the next number, fill it in, add a
row above. Keep it to ~one screen — an ADR that needs scrolling is two ADRs.
