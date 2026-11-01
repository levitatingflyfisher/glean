# ADR-0002: Local-first — no server, no account, no cloud, no network client

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting a decision load-bearing since v0.1)

## Context

Every mainstream personal-finance app is a cloud service: you create an account,
it aggregates your bank logins server-side, and your entire financial life sits
on someone else's machine — monetized by cross-selling, data brokering, or a
subscription that holds your history ransom. For the most sensitive data a family
has, that is exactly the wrong architecture. The question is whether a finance
app can be genuinely useful with *no* server at all.

## Decision

Glean is **local-first with no cloud component whatsoever.** There is no account,
no login, no telemetry, and **no network client in the dependency tree.** The
core (`glean-core`) depends only on file/format/DB crates — `anyhow`, `chrono`,
`csv`, `regex`, `rust_decimal`, `rusqlite` (bundled), `serde`, `toml`, `uuid`,
`walkdir`. None of them opens a socket. Glean reads and writes files on your
machine and does nothing else over the network.

Sync is **the user's choice of tool over the plain-text files** — git, Syncthing,
Dropbox, a USB stick. Glean does not implement sync; it only *helps reconcile*
Syncthing's `.sync-conflict-*` files when it finds them (`conflict.rs`,
`glean resolve-conflict`), because a plain-text ledger under file sync is a
realistic setup we want to support gracefully.

The one external touch is **`pdftotext`**, an optional subprocess used only for
PDF statement import and gated by a runtime availability check — a local binary,
not a network call.

## Consequences

- **Buys:** the strongest privacy posture in the fleet — "nothing leaves the
  device" is not a promise, it is a property you can verify by reading the
  dependency manifest (no HTTP crate to audit). No account to breach, no server
  to subpoena, no subscription to trap your data behind.
- **Costs:** no automatic bank aggregation — you export statements yourself and
  import them. No built-in cross-device sync — you bring your own. These are
  deliberate trades of convenience for ownership.
- **Forecloses:** any server-side feature, any "sign in to sync," any analytics
  that phone home, and any revenue model that depends on holding user data.

## Alternatives considered

- **Encrypted-blob sync through a dumb relay** (the pattern the E2E apps in this
  family use): rejected *here* — Glean has no sync subsystem at all, which is a
  simpler and stronger claim than "we sync, but safely." Plain files plus the
  user's own sync tool is the truest local-first story.
- **Optional cloud backup:** rejected as a default — it would reintroduce an
  account and a server. Users who want off-device backup point their existing
  backup tool at the journal directory.
