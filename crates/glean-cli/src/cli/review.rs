use super::filter::Filter;
use anyhow::{bail, Context, Result};
use glean_core::store::GleanStore;
use std::{
    io::{self, Write},
    path::Path,
};

/// What the reviewer typed at the `[a]ccept  [r]ecategorize  [s]kip  [q]uit`
/// prompt, once it has been read as an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewAction {
    Accept,
    Recategorize,
    Skip,
    Quit,
    Unknown,
}

/// Consecutive unrecognised answers before the loop gives up and quits.
const MAX_UNKNOWN_ANSWERS: u32 = 3;

/// Read one prompt answer as an action, bounded by how many unrecognised
/// answers came immediately before it.
///
/// Report `t·F8`: the old catch-all arm re-prompted and advanced nothing, so
/// any stream that never yields `a`, `r`, `s` or `q` looped forever —
/// `yes 'x' | glean review` printed 1.5 M lines in five seconds. A terminal
/// check (in `run`) keeps such a stream out of the loop entirely; this bound
/// is the second lock, so even a human who cannot find a working key is let
/// out rather than left hammering.
pub fn parse_review_action(input: &str, unknown_streak: u32) -> ReviewAction {
    match input.trim().to_lowercase().as_str() {
        "a" => ReviewAction::Accept,
        "r" => ReviewAction::Recategorize,
        "s" => ReviewAction::Skip,
        // A bare Enter, and EOF, both mean "stop".
        "q" | "" => ReviewAction::Quit,
        _ if unknown_streak + 1 >= MAX_UNKNOWN_ANSWERS => ReviewAction::Quit,
        _ => ReviewAction::Unknown,
    }
}

pub fn run(journal_dir: &Path, filter: &Filter) -> Result<()> {
    // A mistyped `--dir` is a mistyped `--dir` whether or not anyone is at the
    // keyboard, and "this command is interactive" is no answer to it. Checking
    // the path first costs nothing — a `stat`, no read and no cache rebuild —
    // and mirrors how `resolve_conflict` validates its path before it does
    // anything else.
    if !journal_dir.exists() {
        bail!("Directory not found: {}", journal_dir.display());
    }
    if !journal_dir.is_dir() {
        bail!("Not a directory: {}", journal_dir.display());
    }

    // Report `t·F8`, and clig's script test. `review` is a prompt loop; with
    // nobody at the keyboard there is no answer it can wait for. Refuse before
    // opening the store, so a script gets the same exit code and the same
    // redirect whatever the journal happens to hold — and so nothing is read,
    // rebuilt or written on the way to saying no.
    super::confirm::require_tty("glean review is interactive; use glean search / glean categorize in scripts");

    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal dir: {}", journal_dir.display()))?;

    // The shared filter (docs § Filtering) picks the set; review keeps the
    // pending ones.
    let transactions: Vec<_> = store
        .transactions_in_scope(&filter.scope())
        .context("Failed to fetch unreviewed transactions")?
        .into_iter()
        .filter(|tx| !tx.reviewed)
        .collect();

    if transactions.is_empty() {
        println!("No unreviewed transactions.");
        return Ok(());
    }

    println!("=== Unreviewed Transactions ===");
    println!();

    let mut idx = 0;
    let mut unknown_streak = 0u32;
    while idx < transactions.len() {
        let tx = &transactions[idx];
        println!(
            "{}  !  {:<32}  {:>10}",
            tx.date,
            tx.payee,
            display_amount(tx)
        );
        for posting in &tx.postings {
            let tag = if tx.auto_categorized
                && !posting.account.ends_with(":uncategorized")
                && (posting.account.starts_with("expenses:")
                    || posting.account.starts_with("income:"))
            {
                " [auto]"
            } else {
                ""
            };
            println!("               {}{}", posting.account, tag);
        }
        println!();
        print!("[a]ccept  [r]ecategorize  [s]kip  [q]uit > ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        let action = parse_review_action(&input, unknown_streak);
        // Re-reading the same answer with a clean slate tells a typed `q` from
        // a quit the bound imposed: only the bound turns an `Unknown` into a
        // `Quit`. Giving up silently would look like the answer was accepted.
        let gave_up = action == ReviewAction::Quit
            && parse_review_action(&input, 0) == ReviewAction::Unknown;
        if action == ReviewAction::Unknown {
            unknown_streak += 1;
        } else {
            unknown_streak = 0;
        }

        match action {
            ReviewAction::Accept => {
                store.mark_reviewed(tx.id).context("Failed to mark reviewed")?;
                println!("✓ Accepted");
                idx += 1;
            }
            ReviewAction::Recategorize => {
                let uncat = tx
                    .postings
                    .iter()
                    .find(|p| p.account.ends_with(":uncategorized"))
                    .map(|p| p.account.clone());

                let old_account = match uncat {
                    Some(a) => a,
                    None => {
                        println!("No uncategorized posting — use [a]ccept or [s]kip.");
                        continue;
                    }
                };

                print!("New account (e.g. expenses:food:groceries): ");
                io::stdout().flush()?;
                let mut new_acct = String::new();
                io::stdin().read_line(&mut new_acct)?;
                let new_account = new_acct.trim().to_string();
                if new_account.is_empty() {
                    println!("No account entered.");
                    continue;
                }

                // One journal write, not two: as a pair, a header the review
                // flip rejects left the account change on disk while this loop
                // reported failure.
                store
                    .recategorize_and_review(tx.id, &old_account, &new_account)
                    .context("Failed to recategorize")?;
                println!("✓ {} → {}", old_account, new_account);
                idx += 1;
            }
            ReviewAction::Skip => {
                println!("Skipped.");
                idx += 1;
            }
            ReviewAction::Quit => {
                if gave_up {
                    eprintln!(
                        "three unrecognized answers — quitting. Use a, r, s, or q."
                    );
                }
                let remaining = transactions.len() - idx;
                if remaining > 0 {
                    println!("{} transaction(s) skipped.", remaining);
                }
                return Ok(());
            }
            ReviewAction::Unknown => {
                println!("Unknown action. Use a, r, s, or q.");
            }
        }
    }

    println!("All transactions reviewed!");
    Ok(())
}

fn display_amount(tx: &glean_core::store::Transaction) -> String {
    // Household side: money in +, money out −, a transfer unsigned.
    tx.household().plain()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Report `t·F8`. The loop's catch-all arm printed `Unknown action. Use a,
    /// r, s, or q.` and advanced nothing, so `yes 'x' | glean review` ran
    /// forever. A terminal-less run can no longer reach the loop at all, so
    /// the bound is asserted where it lives: three unrecognised answers in a
    /// row and the third is read as `Quit`.
    #[test]
    fn review_bounded_retry() {
        assert_eq!(parse_review_action("x", 0), ReviewAction::Unknown);
        assert_eq!(parse_review_action("x", 1), ReviewAction::Unknown);
        assert_eq!(parse_review_action("x", 2), ReviewAction::Quit);
    }

    /// The loop has to tell a typed `q` from a quit the bound imposed, so that
    /// only the second one prints `three unrecognized answers — quitting`. It
    /// does that by re-reading the answer with a clean slate: only the bound
    /// turns an `Unknown` into a `Quit`.
    #[test]
    fn a_bounded_quit_is_distinguishable_from_a_typed_quit() {
        // Gave up: Quit under the bound, Unknown without it.
        assert_eq!(parse_review_action("x", 2), ReviewAction::Quit);
        assert_eq!(parse_review_action("x", 0), ReviewAction::Unknown);
        // Typed: Quit either way, so the loop stays silent.
        assert_eq!(parse_review_action("q", 2), ReviewAction::Quit);
        assert_eq!(parse_review_action("q", 0), ReviewAction::Quit);
        assert_eq!(parse_review_action("",  2), ReviewAction::Quit);
        assert_eq!(parse_review_action("",  0), ReviewAction::Quit);
    }

    #[test]
    fn review_action_mapping_is_case_and_space_insensitive() {
        assert_eq!(parse_review_action(" A \n", 0), ReviewAction::Accept);
        assert_eq!(parse_review_action("R\n",   0), ReviewAction::Recategorize);
        assert_eq!(parse_review_action("s\n",   0), ReviewAction::Skip);
        assert_eq!(parse_review_action("q\n",   0), ReviewAction::Quit);
        // A bare Enter, and EOF (Ctrl-D), both mean "stop".
        assert_eq!(parse_review_action("\n",    0), ReviewAction::Quit);
        assert_eq!(parse_review_action("",      0), ReviewAction::Quit);
        // A recognised answer never trips the bound, however many strikes.
        assert_eq!(parse_review_action("a\n",   2), ReviewAction::Accept);
    }
}
