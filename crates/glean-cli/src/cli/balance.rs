use anyhow::{bail, Result};
use chrono::NaiveDate;
use glean_core::store::{two_dp, AccountBalanceView, GleanStore};
use rust_decimal::Decimal;

/// `glean balance [ACCOUNT…] [--as-of DATE]` — what each account holds on a
/// date, from the household's side: an asset is what you **have**, a
/// liability what you **owe** (positive; negative when the card owes you),
/// as the desktop's Accounts screen reads them. That figure is exactly what
/// `glean reconcile --balance` takes, so one can be copied into the other.
///
/// With no ACCOUNT: every asset and liability account (its own postings),
/// then net worth. With ACCOUNTs: each one's whole tree (`assets:checking`
/// includes `assets:checking:sample-bank`), any kind of account. `--json` carries
/// the raw double-entry balance beside the household figure.
pub fn run(store: &GleanStore, accounts: &[String], as_of: NaiveDate, json: bool) -> Result<()> {
    let listing = accounts.is_empty();
    let rows: Vec<AccountBalanceView> = if listing {
        store
            .balance_sheet_as_of(as_of)?
            .into_iter()
            .map(|(a, raw)| AccountBalanceView::of(&a, raw))
            .collect()
    } else {
        let mut v = Vec::with_capacity(accounts.len());
        for a in accounts {
            let a = a.trim_end_matches(':');
            if !store.account_exists(a)? {
                bail!("No account named {a} — `glean balance` with no account lists them");
            }
            v.push(AccountBalanceView::of(a, store.get_account_balance(a, as_of)?));
        }
        v
    };
    let net_worth: Option<Decimal> = listing.then(|| rows.iter().map(|r| r.raw).sum());

    if json {
        let mut out = serde_json::json!({
            "as_of": as_of.format("%Y-%m-%d").to_string(),
            "accounts": rows.iter().map(|r| serde_json::json!({
                "account": r.account,
                "label":   r.label,
                "amount":  two_dp(r.amount),
                "raw":     two_dp(r.raw),
            })).collect::<Vec<_>>(),
        });
        if let Some(n) = net_worth {
            out["net_worth"] = serde_json::json!(two_dp(n));
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    println!("Balances as of {as_of}");
    if rows.is_empty() {
        println!("  (no asset or liability account has a posting by then)");
        return Ok(());
    }
    let width = rows.iter().map(|r| r.account.chars().count()).max().unwrap_or(0).max(9);
    for r in &rows {
        println!("  {:<width$}  {:<6} {:>12}", r.account, r.label, two_dp(r.amount));
    }
    if let Some(n) = net_worth {
        println!("  {:<width$}  {:<6} {:>12}", "Net worth", "", two_dp(n));
    }
    Ok(())
}
