use anyhow::{Context, Result};
use glean_core::store::{GleanStore, TithingStatus};
use rust_decimal::Decimal;
use std::path::Path;

pub fn run(journal_dir: &Path, year: i32, json: bool) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let t = store.tithing_status(year)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&to_json(&t, year))?);
    } else {
        println!("=== Tithing {year} ===");
        println!();
        print_block(&t, year);
    }
    Ok(())
}

/// The tithing figures as JSON — one shape for `glean tithing --json` and the
/// `tithing` object of `glean status --json`.
pub fn to_json(t: &TithingStatus, year: i32) -> serde_json::Value {
    serde_json::json!({
        "year":     year,
        "base":     t.base.to_string(),
        "rate_pct": (t.rate * Decimal::new(100, 0)).round_dp(1).to_string(),
        "owed":     t.owed.to_string(),
        "paid":     t.paid.to_string(),
        "balance":  t.balance.to_string(),
        "no_base_income": t.no_base_income,
        "gross_base": t.gross_base.to_string(),
        "excluded": t.excluded.to_string(),
        "off":      t.off,
        "paid_accounts": t.paid_accounts,
        "income_elsewhere": t.income_elsewhere.iter().map(|i| serde_json::json!({
            "account": i.account,
            "amount":  i.amount.to_string(),
        })).collect::<Vec<_>>(),
    })
}

/// The tithing block under its `=== Tithing YYYY ===` header, for every CLI
/// surface that shows one. The verdict comes from the core, in one order:
/// off (rate 0), then no base income, then the figures.
pub fn print_block(t: &TithingStatus, year: i32) {
    let paid_row = format!("Paid         {:>12}  ({})", t.paid, t.paid_accounts.join(", "));
    if t.off {
        println!("Tithing off — [tithing] rate is 0 in glean.toml.");
        println!("{paid_row}");
        return;
    }
    let rate_pct = (t.rate * Decimal::new(100, 0)).round_dp(1);
    if t.no_base_income {
        println!("{}", no_income_message(t, year));
        println!();
        println!("Rate         {:>11}%", rate_pct);
        println!("{paid_row}");
        return;
    }
    println!("Base         {:>12}", t.base);
    println!("Rate         {:>11}%", rate_pct);
    println!("─────────────────────");
    println!("Owed         {:>12}", t.owed);
    println!("{paid_row}");
    // Worded in the core (`TithingStatus::balance_line`): "Balance -100"
    // read as a debt when it meant paid ahead.
    if let Some(line) = t.balance_line() {
        println!("{:<13}{:>12}", line.label, glean_core::store::two_dp(line.amount));
    }
}

/// The result for a year with no base income: a zero base is not a paid
/// balance, so no Owed/Balance verdict — instead, where income did land and
/// how to count it.
pub fn no_income_message(t: &TithingStatus, year: i32) -> String {
    let base = t.base_accounts.join(", ");
    if t.gross_base > Decimal::ZERO {
        // Income is there; the exclusions (taxes, usually) outweigh it so far.
        return format!(
            "Nothing to tithe yet for {year}: {base} carried {} and exclude_accounts subtract {},\n\
             leaving a base of {}. Nothing is owed until income outpaces the exclusions.",
            t.gross_base, t.excluded, t.base,
        );
    }
    let mut msg = format!("No income recorded yet in {base} for {year}.");
    match t.income_elsewhere.as_slice() {
        [] => msg.push_str(&format!(
            "\nNo income of any kind is recorded for {year}; import a statement that carries a paycheck."
        )),
        found => {
            for i in found {
                msg.push_str(&format!("\n{} has {} this year.", i.account, i.amount));
            }
            let target = t.base_accounts.first().map(String::as_str).unwrap_or("income:salary");
            msg.push_str(&format!(
                "\nTo count it: glean categorize <payee> {target}            (what is already imported)\
                 \n             glean rule add <PAYEE> {target} --direction inflow   (future imports)\
                 \nor add the account to [tithing] base_accounts in glean.toml."
            ));
        }
    }
    msg
}
