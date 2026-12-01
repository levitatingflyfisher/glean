# How to build and run Glean

Covers building the crates, running each surface (CLI, terminal UI, desktop
app), and setting up a data directory from scratch. Doubles as a first-run
tutorial.

## Prerequisites

- **Rust** (2021 edition, stable). `rusqlite` is vendored with `bundled`, so you
  do *not* need a system SQLite.
- **Node.js 20+** — only for the desktop app's frontend (`crates/glean-app`).
- **`pdftotext`** on your `PATH` — only if you want to import PDF statements. CSV
  import needs nothing extra.
- Desktop app on Linux additionally needs the WebKitGTK webview libraries
  (`libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`, `patchelf` on
  Debian/Ubuntu) — see `.github/workflows/desktop-release.yml` for the exact set.

## Build and test

From the repo root:

```bash
cargo build                # build the three workspace crates (add --release for optimized)
cargo test                 # run the Rust suite — keep this green
cargo run -p glean-cli -- --help
```

Frontend tests for the desktop app, from `crates/glean-app`:

```bash
npm install                # first time only
npm test                   # vitest — the React/TypeScript component suite
```

## Set up a data directory

A Glean data directory holds a `glean.toml` and your monthly `.journal` files.
Create one with `glean init` (the desktop app's "Set up a new journal here" does
the same):

```bash
glean init ~/finances                  # tithing off
glean init ~/finances --tithing 0.10   # or: a 10% giving target
```

It writes a commented `glean.toml`, a starter `accounts.journal` and this year's
folder, refuses to overwrite an existing `glean.toml`, and prints the next steps.
To write the settings by hand instead: a minimal `glean.toml`. Every section is optional — an empty file opens —
but stating `[tithing]` makes the giving target explicit. (Omitted, it is the
block below: tithing off.) `[sync]` is parsed but nothing reads it yet.

```toml
# ~/finances/glean.toml

# A configurable percentage-of-income giving target (set rate = 0 to disable).
[tithing]
base_accounts    = ["income:salary"]   # income accounts the target is a share of
exclude_accounts = []                  # accounts to leave out of the base
rate             = 0.0                  # e.g. 0.10 for 10% of income

[sync]
journal_dir = "."          # where the .journal files live (relative to this file)
cache_path  = ":memory:"   # the cache is in-memory; this is conventional

# Map an imported institution's slug → the account its charges post to.
[import.accounts]
"chase-checking" = "assets:checking:chase"

# Auto-categorize by payee substring (optional).
[[rules]]
payee_contains = "Trader Joe"
account        = "expenses:food:groceries"
```

Optionally declare accounts in `~/finances/accounts.journal` (this makes them
appear in autocomplete even before any transaction uses them):

```
account assets:checking:chase
account expenses:food:groceries
account income:salary
```

You now have a valid, empty ledger. Add a transaction by hand to prove the
round-trip:

```bash
cargo run -p glean-cli -- add --dir ~/finances \
  --date 2026-06-01 --payee "Opening balance" --amount 1000.00 \
  --from equity:opening --category assets:checking:chase
```

## Run the CLI

The CLI is scriptable and JSON-capable:

```bash
glean import   --dir ~/finances statement.csv     # import a statement (preview + confirm)
glean review   --dir ~/finances                   # step through pending (!) transactions
glean status   --dir ~/finances --month 2026-06   # Five Numbers + giving, --json for machines
glean search   "trader joe" --dir ~/finances      # same filter the GUI/TUI use
glean export   --dir ~/finances --format csv      # safe CSV (formula-injection neutralized)
```

Full command list: [reference/cli.md](../reference/cli.md).

## Run the terminal UI

Run `glean` with no subcommand to launch the `ratatui` terminal UI over the same
data directory:

```bash
cargo run -p glean-cli -- --dir ~/finances
```

## Run the desktop app

From `crates/glean-app`:

```bash
npm install            # first time only
npm run tauri dev      # dev build with hot-reload frontend
npm run tauri build    # produce a native bundle for your OS
```

`npm run tauri` uses the locally-installed Tauri CLI (a devDependency), so you do
**not** need a globally-installed `cargo tauri`. The dev build opens the desktop
window; point it at your data directory from the app's settings.

## Producing release bundles for all platforms

Windows and macOS bundles cannot be cross-compiled from Linux. Push a tag like
`glean-v0.1.0` (or run the workflow manually) to build `.AppImage`/`.deb`,
`.msi`/`.exe`, and a universal `.dmg` on native CI runners — see
`.github/workflows/desktop-release.yml`. The bundles are currently unsigned (see
[limitations.md](../limitations.md)).
