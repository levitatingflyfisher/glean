# Privacy model

Glean handles the most sensitive data a household has — its complete financial
history. This document is concrete about **what leaves your device (nothing) and
how you can verify that yourself.**

## The one-sentence version

Glean has no server, no account, no telemetry, and **no network client in its core engine's
dependency tree.** It reads and writes files on your machine and does nothing
else over the network. The desktop app renders its own bundled UI in the OS webview and loads no remote content; the only external touch is an optional local `pdftotext`
subprocess for PDF import. Your financial data never leaves your device because
there is no code in Glean that could send it.

## What leaves the device

**Nothing.** Concretely:

| Data | Where it lives | Leaves the device? |
|---|---|---|
| Your ledger (`.journal` files) | Your chosen data directory | No |
| Statement copies | `statements/` next to your journal | No |
| Config (`glean.toml`) | Your data directory | No |
| The SQLite cache | In memory only, rebuilt from files, never written to disk | No |
| Amazon order sidecar (optional) | `.glean/amazon_orders.jsonl` in your data dir | No |
| Usage / analytics / crash telemetry | — | None collected |

There is no "sign in," no account, no sync server, and no phone-home. Sync, if
you want it, is a tool *you* run over the files (git, Syncthing, Dropbox) —
outside Glean, under your control.

## How to verify it yourself

This is the part that matters for a finance app: the privacy claim is
**checkable**, not just promised.

1. **No network crate.** `glean-core`'s dependencies are
   `anyhow`, `chrono`, `csv`, `regex`, `rust_decimal`, `rusqlite` (bundled
   SQLite), `serde`/`serde_json`, `thiserror`, `toml`/`toml_edit`, `uuid`, and
   `walkdir`. None of them is an HTTP/socket client. Read
   `crates/glean-core/Cargo.toml` and the workspace `Cargo.toml` and confirm
   there is no `reqwest`, `hyper`, `ureq`, `tokio` networking, etc.
2. **Watch it run.** Run Glean under a network monitor (e.g. observe with your
   OS firewall, `strace -e trace=network`, or a packet capture) while you import
   and browse. You will see file I/O and, if you import a PDF, a `pdftotext`
   subprocess — no outbound connections.
3. **Read the writes.** Every mutation is a write to a `.journal` file (or
   `glean.toml`, or the statement archive) in your data directory. `grep` your
   data dir; that is the entirety of Glean's persistence.

## Threat model — what Glean protects against, and what it doesn't

**Protects against:**

- **A cloud breach of your finances.** There is no cloud copy to breach. No
  server holds your data; no account can be compromised to reach it.
- **Data mining / resale.** Architecturally impossible — Glean has no channel to
  send your data anywhere and no business model that wants it.
- **Injection through statement text.** A malicious payee or memo (a Venmo note,
  a merchant descriptor) cannot forge a journal transaction or plant an executing
  spreadsheet formula in an export — control characters are stripped before a
  journal write and formula triggers are neutralized before an export write. See
  [ADR-0005](adr/0005-untrusted-statement-data.md).

**Does not protect against (and doesn't claim to):**

- **Local access to your machine.** The journal files are plain text, unencrypted
  at rest — anyone with read access to your data directory (or an unlocked,
  logged-in session) can read your finances. Protect them with OS-level
  full-disk encryption and account security, as you would any sensitive files.
- **Your own sync/backup tool's exposure.** If you sync the journal directory
  through a third-party service, that service now holds your (plain-text) files;
  the privacy of that copy is that tool's responsibility, not Glean's. Prefer a
  tool that encrypts, or encrypt the directory yourself.
- **A compromised `pdftotext` or OS.** PDF import trusts the local `pdftotext`
  binary and the OS. Glean can't defend against a subverted system it runs on.
- **Webview hardening.** The Tauri window runs under a strict content security
  policy: only the app's own bundled scripts and styles load, and the page can
  reach nothing but the app's own native bridge. The page never names a file
  or folder: choosing the journal folder, a statement, an Amazon order file,
  a folder to import, and the CSV export's destination all open their dialogs
  from the native side, and the page holds no dialog permission. Resolving a
  sync conflict touches only a conflict file glean found in its own folder.
  This narrows what an injected script could do; it does not make the webview
  a sandbox.

## The Amazon extension is separate

The optional browser extension in `tools/amazon-glean-extension/` runs in *your
browser*, in your already-authenticated Amazon session, to export your order
history for matching against opaque Amazon charges. It is a distinct, MIT-licensed
tool with its own privacy properties (all scraping is local; see its README). Its
output is a file you then import into Glean like any other. It does not change
Glean's own "nothing leaves the device" property.
