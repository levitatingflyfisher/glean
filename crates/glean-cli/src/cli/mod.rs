pub mod add;
pub mod amazon;
pub mod categorize;
pub mod confirm;
pub mod export;
pub mod filter;
pub mod import;
pub mod init;
pub mod note;
pub mod approve;
pub mod balance;
pub mod recategorize;
pub mod reconcile;
pub mod refile;
pub mod reimburse;
pub mod resolve_conflict;
pub mod review;
pub mod rule;
pub mod search;
pub mod status;
pub mod tag;
pub mod tithing;
pub mod undo;
pub mod void_cmd;

/// Render an optional path for display, or `—` when there is none.
///
/// Report `B:B-22`: an import with nothing to import writes no journal and no
/// statement copy, and now says so instead of naming files derived from
/// today's date. One em dash, the way an empty cell reads in a table.
pub fn path_or_dash(path: Option<&std::path::Path>) -> String {
    match path {
        Some(p) => p.display().to_string(),
        None    => "—".to_string(),
    }
}
