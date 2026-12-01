use anyhow::Result;
use chrono::NaiveDate;
use glean_core::store::{two_dp, AccountBalanceView, GleanStore, ReconcileRow};
use rust_decimal::Decimal;

/// What happened, for `main` to turn into an exit code: a statement the
/// ledger disagrees with is exit 1, so a script can test it.
pub enum Outcome {
    Agreed,
    Disagreed,
}

/// `glean reconcile ACCOUNT --balance AMOUNT [--as-of DATE] [--dry-run]` —
/// the desktop's Reconcile dialog on the command line.
///
/// `--balance` is the statement's figure from the household's side, as
/// `glean balance` prints it: what you **have** in an asset account, what
/// you **owe** on a liability (positive). It is turned into the journal's raw
/// sign before the core compares, so the marker written is byte-identical to
/// the one the desktop writes.
///
/// When the ledger agrees, the reconciliation marker is written (as the
/// desktop's Confirm does) — one undoable change; `--dry-run` only checks.
/// When it disagrees nothing is written: the difference is shown with the
/// rows most likely to be why, and the exit status is 1.
pub fn run(
    store: &mut GleanStore,
    account: &str,
    balance: Decimal,
    as_of: NaiveDate,
    dry_run: bool,
    json: bool,
) -> Result<Outcome> {
    let account = account.trim_end_matches(':');
    // Household side ↔ raw is the same flip both ways (identity for assets,
    // negation for liabilities).
    let side = |raw: Decimal| AccountBalanceView::of(account, raw);
    let statement_raw = AccountBalanceView::raw_from_side(account, balance);
    let check = store.reconcile_check(account, as_of, statement_raw)?;
    let label = side(check.ledger).label;

    let marker = if check.matches && !dry_run {
        Some(store.reconcile_account(account, as_of, statement_raw)?)
    } else {
        None
    };

    if json {
        let rows = |rs: &[ReconcileRow]| -> Vec<serde_json::Value> {
            rs.iter()
                .map(|r| serde_json::json!({
                    "id":         r.id.to_string(),
                    "date":       r.date.format("%Y-%m-%d").to_string(),
                    "payee":      r.payee,
                    "amount":     two_dp(side(r.amount).amount),
                    "amount_raw": two_dp(r.amount),
                    "reviewed":   r.reviewed,
                    "explains":   r.explains,
                }))
                .collect()
        };
        let out = serde_json::json!({
            "account":        check.account,
            "as_of":          as_of.format("%Y-%m-%d").to_string(),
            "matches":        check.matches,
            "label":          label,
            "ledger":         two_dp(side(check.ledger).amount),
            "statement":      two_dp(side(check.statement).amount),
            "difference":     two_dp(side(check.difference).amount),
            "ledger_raw":     two_dp(check.ledger),
            "statement_raw":  two_dp(check.statement),
            "difference_raw": two_dp(check.difference),
            "last_reconciled": check.last.map(|(d, b)| serde_json::json!({
                "date": d.format("%Y-%m-%d").to_string(),
                "balance": two_dp(side(b).amount),
                "balance_raw": two_dp(b),
            })),
            "pending":     rows(&check.pending),
            "after":       rows(&check.after),
            "same_amount": rows(&check.same_amount),
            "written":     marker.is_some(),
            "marker_id":   marker.as_ref().map(|m| m.marker_id.to_string()),
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(if check.matches { Outcome::Agreed } else { Outcome::Disagreed });
    }

    if check.matches {
        println!(
            "{account} agrees with the statement: {label} {} on {as_of}.",
            two_dp(side(check.ledger).amount)
        );
        match marker {
            Some(_) => {
                println!("Marked reconciled.");
                println!("Undo: glean undo");
            }
            None => println!("Nothing was written (--dry-run)."),
        }
        return Ok(Outcome::Agreed);
    }

    println!("{account} does not agree with the statement on {as_of}.");
    println!("  Ledger      {label:<6} {:>12}", two_dp(side(check.ledger).amount));
    println!("  Statement   {label:<6} {:>12}", two_dp(side(check.statement).amount));
    println!("  Difference  {:<6} {:>12}  (ledger − statement)", "", two_dp(side(check.difference).amount));

    let list = |title: String, rs: &[ReconcileRow]| {
        if rs.is_empty() {
            return;
        }
        println!();
        println!("{title}");
        for r in rs {
            let payee = r.payee.split_whitespace().collect::<Vec<_>>().join(" ");
            println!(
                "  {}  {:<32} {:>12}  {}{}",
                r.date,
                payee,
                two_dp(side(r.amount).amount),
                r.id,
                if r.explains { "  ← exactly the difference" } else { "" }
            );
        }
    };
    list(format!("Pending, not yet reviewed (on or before {as_of}):"), &check.pending);
    list(
        format!(
            "Dated in the {} days after {as_of} — not in the ledger's balance; the statement may include them:",
            glean_core::store::RECONCILE_AFTER_DAYS
        ),
        &check.after,
    );
    list("Reviewed, and exactly the difference (a duplicate, or misdated?):".to_string(), &check.same_amount);
    if check.pending.is_empty() && check.after.is_empty() && check.same_amount.is_empty() {
        println!();
        println!("No pending row, no row just after {as_of}, and no row of exactly the difference.");
        println!("Look for a missing statement row, or check the as-of date (--as-of).");
    }
    println!();
    match check.last {
        Some((d, b)) => println!("Last reconciled {d}: {label} {}.", two_dp(side(b).amount)),
        None => println!("Never reconciled before."),
    }
    println!("Nothing was written.");
    Ok(Outcome::Disagreed)
}
