//! Pure, platform-independent domain core of Glean.
//!
//! Zero filesystem I/O, zero SQLite/C dependencies, zero OS locks: compiles
//! identically on native targets (`glean-core`, `glean-cli`, `glean-app`) and
//! `wasm32-unknown-unknown` (`glean-wasm`) inside the single root workspace.

pub mod amazon_categories;
pub mod analytics;
pub mod error;
pub mod household;
pub mod index;
pub mod journal_rewriter;
pub mod models;
pub mod parser;
pub mod reconcile;
pub mod recurring;
pub mod scope;
pub mod validation;
