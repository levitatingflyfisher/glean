# ADR-0003: Rust + Tauri desktop; all logic in `glean-core` behind `GleanStore`

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting a decision load-bearing since v0.1)

## Context

Glean handles money — correctness and data integrity matter more than almost
anything. It also needs to run as a real desktop app on Linux, Windows, and
macOS (this is a household's finance tool, not a phone toy), *and* be scriptable
from a terminal. Most of this family's apps are Flutter/mobile; Glean's needs are
different: exact decimal arithmetic, a plain-text file engine, and desktop
distribution. And whatever the surface, the logic that parses a bank statement or
writes a journal line must be identical across all of them — a bug that lives in
one surface but not another is a data-integrity bug waiting to happen.

## Decision

Build Glean as a **Rust workspace** with a **Tauri** desktop front, and put
**every piece of domain logic in one engine crate behind one facade.**

- **`glean-core`** — the entire engine: the data model, the hledger
  parser/writer, the import pipeline and bank parsers, the analytics, and the
  `GleanStore` facade. `Decimal` money, exhaustive `match`, and a strong test
  suite backed by statements in each bank's format make correctness the default.
- **`glean-cli`** — `clap` subcommands *and* a `ratatui` terminal UI.
- **`glean-app`** — a Tauri app: a thin Rust backend (`src-tauri/`, `#[command]`
  wrappers) and a React + TypeScript frontend (`src/`) over Tauri IPC. Tauri
  gives native desktop bundles for all three OSes from one codebase, using the
  OS webview (small binaries, no bundled Chromium).

**The rule that ties it together:** every surface depends only on
`glean_core::store::GleanStore`. No surface touches `rusqlite`, the parser, or
the importer internals directly. Business logic is written and tested once, in
one place.

## Consequences

- **Buys:** one tested implementation of every money-touching operation, shared
  by CLI, TUI, and GUI — the surfaces cannot drift. Native cross-platform desktop
  bundles from CI. A scriptable CLI for power users and automation, free.
- **Costs:** two languages in the desktop app (Rust backend + TypeScript
  frontend) and a Tauri IPC boundary to marshal DTOs across (`dto.rs`). Desktop
  cross-compilation needs CI (Windows/macOS can't be built from Linux) — see
  `.github/workflows/desktop-release.yml`.
- **Forecloses:** putting logic in a surface. A Tauri command or a CLI handler
  that computes a balance itself, instead of calling `GleanStore`, is a bug.

## Alternatives considered

- **Flutter (this family's default stack):** rejected for Glean — its strengths
  are mobile UI; Glean needs desktop distribution, exact decimal money, and a
  plain-text file engine that Rust serves better. Clean Architecture's
  domain/data/presentation split still applies in spirit — it just becomes a
  crate boundary (`glean-core` = domain+data, surfaces = presentation).
- **Electron:** rejected — bundling Chromium per app is heavy; Tauri's OS-webview
  approach yields far smaller binaries for the same web frontend.
