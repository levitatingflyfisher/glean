//! Setting up a new journal folder — the first run.
//!
//! The persona run (2026-10, R1/M-5) found no way to start: a new, empty
//! folder ended at `glean.toml not found`, and neither the CLI nor the
//! desktop could create one. [`init_journal_dir`] is the one scaffold both
//! use (`glean init`, and the desktop's "Set up a new journal here"):
//!
//! - `glean.toml` — commented settings with sane defaults; tithing **off**
//!   (rate 0) unless a rate is asked for;
//! - `accounts.journal` — a commented starter list of accounts;
//! - `<year>/` — the folder this year's monthly journals are written into;
//! - `.gitignore` — naming `.glean/`, glean's own working state (the undo
//!   history, the write lock, archived conflict copies), so a household that
//!   keeps the folder in git commits its money and not glean's scratch. An
//!   existing `.gitignore` gets the line appended, never rewritten.
//!
//! It never overwrites. An existing `glean.toml` (here or in `../config/`)
//! means the folder is already a journal: it refuses, naming the file,
//! before writing anything. An existing `accounts.journal` is kept exactly as
//! it is and the report says so — a folder with accounts and journals but no
//! settings is set up by adding `glean.toml` beside them.

use crate::error::{GleanError, Result};
use crate::fs_util::atomic_write;
use rust_decimal::Decimal;
use std::path::{Path, PathBuf};

/// What a folder holds, as far as setting up a journal is concerned.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DirState {
    /// The folder does not exist (setup would create it).
    Missing,
    /// Exists and holds nothing but hidden files (`.stfolder`, `.DS_Store`).
    Empty,
    /// A glean journal: `glean.toml` here or in `../config/`.
    Ready,
    /// `.journal` files but no `glean.toml` — setup can add the settings
    /// beside them without touching a journal.
    JournalsWithoutConfig { journals: usize },
    /// Other files and no `glean.toml`: not a journal folder.
    NotAJournal,
}

/// Look at `dir` without changing anything.
pub fn probe_dir(dir: &Path) -> DirState {
    if !dir.exists() {
        return DirState::Missing;
    }
    if dir.join("glean.toml").is_file()
        || dir.parent().is_some_and(|p| p.join("config").join("glean.toml").is_file())
    {
        return DirState::Ready;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return DirState::NotAJournal };
    let mut visible = 0usize;
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with('.') {
            visible += 1;
        }
    }
    if visible == 0 {
        return DirState::Empty;
    }
    let journals = walkdir::WalkDir::new(dir)
        .max_depth(2)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "journal"))
        .count();
    if journals > 0 {
        DirState::JournalsWithoutConfig { journals }
    } else {
        DirState::NotAJournal
    }
}

/// Options for [`init_journal_dir`].
#[derive(Debug, Clone, Default)]
pub struct InitOptions {
    /// Giving target as a fraction of income (0.10 = 10 %). `None` or 0 is
    /// tithing off.
    pub tithing_rate: Option<Decimal>,
    /// The year folder to create. Defaults to the current year.
    pub year: Option<i32>,
}

/// What [`init_journal_dir`] created, in order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InitReport {
    /// The journal folder, absolute.
    pub dir: PathBuf,
    /// Every file and folder written, absolute.
    pub created: Vec<PathBuf>,
    /// Files that were already there and were left untouched (an existing
    /// `accounts.journal`), absolute.
    pub kept: Vec<PathBuf>,
    /// Existing files glean added a line to (a `.gitignore` that did not yet
    /// name `.glean/`), absolute.
    pub updated: Vec<PathBuf>,
}

/// The `.gitignore` line that keeps glean's working state out of git.
pub const GITIGNORE_LINE: &str = ".glean/";

/// Scaffold a new journal in `dir` (created if missing). Refuses, writing
/// nothing, if `glean.toml` is already there (or in `../config/`); keeps an
/// existing `accounts.journal` byte-for-byte.
pub fn init_journal_dir(dir: &Path, opts: &InitOptions) -> Result<InitReport> {
    let rate = opts.tithing_rate.unwrap_or(Decimal::ZERO);
    if rate < Decimal::ZERO || rate > Decimal::ONE {
        return Err(GleanError::ValidationError(format!(
            "Tithing rate must be a number from 0 (off) to 1, got {rate} - e.g. 0.10 for 10%"
        )));
    }
    let year = opts.year.unwrap_or_else(|| chrono::Datelike::year(&chrono::Local::now().date_naive()));
    crate::store::validate_year(year)?;

    let config = dir.join("glean.toml");
    if config.exists() {
        return Err(GleanError::ValidationError(format!(
            "{} already exists — this folder is already a glean journal. Nothing was changed. \
             Open it as it is (glean --dir <folder>, or choose it in the desktop app), or choose \
             an empty folder to start a new one.",
            config.display()
        )));
    }
    if let Some(parent_config) = dir.parent().map(|p| p.join("config").join("glean.toml")) {
        if parent_config.is_file() {
            return Err(GleanError::ValidationError(format!(
                "{} already configures this folder — it is already a glean journal. Nothing was changed.",
                parent_config.display()
            )));
        }
    }

    let mut created = Vec::new();
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
        created.push(dir.to_path_buf());
    }
    let dir = dir.canonicalize()?;
    let year_dir = dir.join(year.to_string());

    atomic_write(&dir.join("glean.toml"), glean_toml(rate).as_bytes())?;
    created.push(dir.join("glean.toml"));
    let mut kept = Vec::new();
    let accounts = dir.join("accounts.journal");
    if accounts.exists() {
        // Somebody's own account list: never rewritten.
        kept.push(accounts);
    } else {
        atomic_write(&accounts, ACCOUNTS_JOURNAL.as_bytes())?;
        created.push(accounts);
    }
    if !year_dir.exists() {
        std::fs::create_dir_all(&year_dir)?;
        created.push(year_dir);
    }
    let mut updated = Vec::new();
    let gitignore = dir.join(".gitignore");
    match std::fs::read_to_string(&gitignore) {
        Ok(existing) => {
            let named = existing
                .lines()
                .map(str::trim)
                .any(|l| matches!(l, ".glean" | ".glean/" | "/.glean" | "/.glean/"));
            if !named {
                let mut text = existing;
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(GITIGNORE_COMMENT);
                text.push_str(GITIGNORE_LINE);
                text.push('\n');
                atomic_write(&gitignore, text.as_bytes())?;
                updated.push(gitignore);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            atomic_write(&gitignore, format!("{GITIGNORE_COMMENT}{GITIGNORE_LINE}\n").as_bytes())?;
            created.push(gitignore);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(InitReport { dir, created, kept, updated })
}

const GITIGNORE_COMMENT: &str =
    "# glean's working state: undo history, write lock, archived conflict copies.\n";

fn glean_toml(rate: Decimal) -> String {
    let tithing = if rate > Decimal::ZERO {
        let pct = (rate * Decimal::ONE_HUNDRED).round_dp(0);
        format!(
            "rate             = \"{}\"               # {pct}% of income",
            rate.normalize()
        )
    } else {
        "rate             = \"0\"                  # off. e.g. \"0.10\" to give 10% of income".to_string()
    };
    format!(
        "\
# glean settings for this journal folder.
#
# Your money lives in the .journal files beside this one — plain text you
# own, readable by hledger and any text editor. glean never sends them
# anywhere. Every setting below is optional; delete a line to get its default.

# A giving target as a share of income. Rate 0 turns tithing off.
[tithing]
base_accounts    = [\"income:salary\"]          # the income it is a share of
exclude_accounts = []                         # e.g. [\"expenses:taxes\"] to tithe after tax
paid_accounts    = [\"expenses:giving:tithing\"] # where giving is recorded
{tithing}

# Which account each bank's statements post to. glean picks a sensible
# default per bank (e.g. assets:checking:chase); override it here.
# [import.accounts]
# \"chase-checking\" = \"assets:checking:chase:joint\"

# Categorize by payee automatically on import (add these from the app or
# with `glean rule add`).
# [[rules]]
# payee_contains = \"Trader Joe\"
# account        = \"expenses:food:groceries\"

# Every change glean makes can be undone (Ctrl+Z, `glean undo`). The history
# lives in .glean/undo/ and is bounded by disk, not by a count.
# [undo]
# budget_mb = 50
"
    )
}

const ACCOUNTS_JOURNAL: &str = "\
; Your accounts. Declaring one here makes it show up in autocomplete before
; any transaction uses it; glean also learns accounts from your statements,
; so this list can stay short. Add `; glean-is-budgeted: false` under an
; account to keep it out of spending totals (e.g. a retirement account).

account assets:checking
account liabilities:credit
account income:salary
account income:uncategorized
account expenses:uncategorized
account expenses:giving:tithing
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_tells_the_states_apart() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(probe_dir(&t.path().join("nope")), DirState::Missing);
        std::fs::write(t.path().join(".stfolder"), "").unwrap();
        assert_eq!(probe_dir(t.path()), DirState::Empty, "hidden files don't count");
        std::fs::write(t.path().join("notes.txt"), "x").unwrap();
        assert_eq!(probe_dir(t.path()), DirState::NotAJournal);
        std::fs::create_dir(t.path().join("2026")).unwrap();
        std::fs::write(t.path().join("2026/03-march.journal"), "").unwrap();
        assert_eq!(probe_dir(t.path()), DirState::JournalsWithoutConfig { journals: 1 });
        std::fs::write(t.path().join("glean.toml"), "").unwrap();
        assert_eq!(probe_dir(t.path()), DirState::Ready);
    }

    #[test]
    fn init_writes_a_gitignore_naming_dot_glean() {
        let t = tempfile::tempdir().unwrap();
        let r = init_journal_dir(t.path(), &InitOptions::default()).unwrap();
        let text = std::fs::read_to_string(t.path().join(".gitignore")).unwrap();
        assert!(text.lines().any(|l| l == ".glean/"), "{text}");
        assert!(r.created.iter().any(|p| p.ends_with(".gitignore")));
    }

    #[test]
    fn init_appends_to_an_existing_gitignore_once() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join(".gitignore"), "*.bak").unwrap();
        let r = init_journal_dir(t.path(), &InitOptions::default()).unwrap();
        let text = std::fs::read_to_string(t.path().join(".gitignore")).unwrap();
        assert!(text.starts_with("*.bak\n"), "kept what was there: {text}");
        assert!(text.lines().any(|l| l == ".glean/"));
        assert_eq!(r.updated.len(), 1);

        // Already named: left byte-for-byte.
        let u = tempfile::tempdir().unwrap();
        std::fs::write(u.path().join(".gitignore"), "/.glean\n").unwrap();
        let r = init_journal_dir(u.path(), &InitOptions::default()).unwrap();
        assert_eq!(std::fs::read_to_string(u.path().join(".gitignore")).unwrap(), "/.glean\n");
        assert!(r.updated.is_empty() && !r.created.iter().any(|p| p.ends_with(".gitignore")));
    }

    #[test]
    fn the_scaffolded_config_still_loads() {
        let t = tempfile::tempdir().unwrap();
        init_journal_dir(t.path(), &InitOptions::default()).unwrap();
        let c = crate::parser::config::parse_config_file(&t.path().join("glean.toml")).unwrap();
        assert_eq!(c.undo.budget_mb, crate::undo::DEFAULT_BUDGET_MB);
    }
}
