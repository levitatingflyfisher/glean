use anyhow::Result;
use super::filter::{Filter, Period};
use glean_core::store::Basis;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;

pub fn run(store: &GleanStore, year: i32, month: u32, basis: Basis, json: bool) -> Result<()> {
    let scope   = glean_core::store::Scope::default().with_basis(basis);
    let nums    = store.five_numbers_scoped(year, month, &scope)?;
    let tithing = store.tithing_status(year)?;

    if json {
        let mut v = serde_json::json!({
            "year":           year,
            "month":          month,
            "income":         nums.total_income.to_string(),
            "expenses":       nums.total_expenses.to_string(),
            "net_cash_flow":  nums.net_cash_flow.to_string(),
            "savings_rate_pct": (nums.savings_rate * Decimal::new(100, 0)).round_dp(4).to_string(),
            "net_worth":      nums.net_worth.to_string(),
            "tithing": super::tithing::to_json(&tithing, year),
        });
        add_basis_json(&mut v, &nums, basis);
        add_warnings_json(&mut v, store)?;
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        print_warnings(store)?;
        println!("=== {} {:02} ===", year, month);
        println!();
        print_basis(basis);
        println!("Income       {:>12}", nums.total_income);
        println!("Expenses     {:>12}", nums.total_expenses);
        print_big_purchases(&nums);
        println!("─────────────────────");
        println!("Cash Flow    {:>12}", nums.net_cash_flow);
        print_savings_rate(&nums, &scope);
        println!("Net Worth    {:>12}", nums.net_worth);
        println!();
        println!("=== Tithing {} ===", year);
        super::tithing::print_block(&tithing, year);
    }
    Ok(())
}

/// `glean status` for anything but the plain unscoped `--month` report
/// (which is [`run`], unchanged): a year, a date range, or any filter.
///
/// Income and expenses are the filtered transactions' own; net worth is the
/// whole ledger's and is labelled so; tithing is a whole-ledger obligation
/// and is left out under a filter rather than shown beside numbers it does
/// not belong to.
pub fn run_scoped(store: &GleanStore, filter: &Filter, json: bool) -> Result<()> {
    let scope = &filter.criteria;
    let nums = match filter.period {
        Period::Month(y, m) => store.five_numbers_scoped(y, m, scope)?,
        Period::Year(y) => store.five_numbers_year_scoped(y, scope)?,
        Period::All | Period::Range(..) => store.five_numbers_over(&filter.scope())?,
    };
    let label = match filter.period {
        Period::Month(y, m) => format!("{y} {m:02}"),
        p => p.label(),
    };
    let scoped = !scope.is_everything();

    if json {
        let mut v = serde_json::json!({
            "period":         label,
            "income":         nums.total_income.to_string(),
            "expenses":       nums.total_expenses.to_string(),
            "net_cash_flow":  nums.net_cash_flow.to_string(),
            "savings_rate_pct": (nums.savings_rate * Decimal::new(100, 0)).round_dp(4).to_string(),
            "net_worth":      nums.net_worth.to_string(),
        });
        add_basis_json(&mut v, &nums, scope.basis);
        add_warnings_json(&mut v, store)?;
        if scoped {
            // The full scope — criteria *and* the period's dates. Serializing
            // `filter.criteria` alone reported `"from": null, "to": null`
            // under `--from/--to` (and `--year`/`--month`), since the dates
            // live in the period.
            v["scope"] = serde_json::to_value(filter.scope())?;
            v["net_worth_scope"] = serde_json::json!("whole-ledger");
        } else if let Period::Year(y) = filter.period {
            v["tithing"] = super::tithing::to_json(&store.tithing_status(y)?, y);
        }
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }

    print_warnings(store)?;
    if scoped {
        println!("=== {label} · {} ===", scope.describe());
    } else {
        println!("=== {label} ===");
    }
    println!();
    print_basis(scope.basis);
    println!("Income       {:>12}", nums.total_income);
    println!("Expenses     {:>12}", nums.total_expenses);
    print_big_purchases(&nums);
    println!("─────────────────────");
    println!("Cash Flow    {:>12}", nums.net_cash_flow);
    print_savings_rate(&nums, &filter.scope());
    if scoped {
        println!("Net Worth    {:>12}  (whole ledger — net worth is never scoped)", nums.net_worth);
        eprintln!("Tithing is a whole-ledger figure — run without --tag/--account to see it.");
    } else {
        println!("Net Worth    {:>12}", nums.net_worth);
        if let Period::Year(y) = filter.period {
            let tithing = store.tithing_status(y)?;
            println!();
            println!("=== Tithing {} ===", y);
            super::tithing::print_block(&tithing, y);
        }
    }
    Ok(())
}

/// What the journals say that glean could not act on (a transaction-level
/// `life:` that could apply to two postings), on stderr so the report on
/// stdout reads exactly as before: file, line, payee and what to do.
fn print_warnings(store: &GleanStore) -> Result<()> {
    for w in store.load_warnings()? {
        eprintln!("warning: {}:{} ({}): {}", w.file, w.line, w.payee, w.message);
    }
    Ok(())
}

/// `--json`: a `warnings` list, only when there are any.
fn add_warnings_json(v: &mut serde_json::Value, store: &GleanStore) -> Result<()> {
    let w = store.load_warnings()?;
    if !w.is_empty() {
        v["warnings"] = serde_json::to_value(w)?;
    }
    Ok(())
}

/// The basis line, and under Spread out the note that cash flow no longer
/// equals the change in net worth. Under the default (As paid) the report
/// reads exactly as it did before the basis existed.
fn print_basis(basis: Basis) {
    if basis == Basis::DEFAULT {
        return;
    }
    println!("Counting     {}", basis.label());
    if let Some(note) = basis.cash_flow_note() {
        println!("             {note}");
    }
    println!();
}

/// As paid's "Big purchases" row — money moved into tracking assets (a car)
/// — or, when more came back than went in (a sale), its "Money back" row.
/// Either is apart from Expenses and inside Cash Flow.
fn print_big_purchases(nums: &glean_core::store::FiveNumbers) {
    if nums.big_purchases > rust_decimal::Decimal::ZERO {
        println!("Big purchases{:>12}", nums.big_purchases);
    } else if nums.big_purchases < rust_decimal::Decimal::ZERO {
        println!("Money back   {:>12}", -nums.big_purchases);
    }
}

/// `--json`: the basis (and its note) when it is not the default, and the
/// big purchases when there were any — additive keys, so the default report
/// is byte-for-byte what it was.
fn add_basis_json(v: &mut serde_json::Value, nums: &glean_core::store::FiveNumbers, basis: Basis) {
    if basis != Basis::DEFAULT {
        v["basis"] = serde_json::json!(basis.as_str());
        if let Some(note) = basis.cash_flow_note() {
            v["basis_note"] = serde_json::json!(note);
        }
    }
    if !nums.big_purchases.is_zero() {
        v["big_purchases"] = serde_json::json!(nums.big_purchases.to_string());
    }
    if nums.big_purchases < rust_decimal::Decimal::ZERO {
        v["money_back"] = serde_json::json!((-nums.big_purchases).to_string());
    }
}

/// The savings-rate row, from the one definition the desktop also uses
/// (`glean_core::store::SavingsRate`): a rounded percentage (report
/// `A:A-MONEY-1` — rounded, never sliced), or "—" with the reason when a rate
/// would mean nothing: under a tag/account/payee filter (a trip read −892 %),
/// or with no income in the period (it read 0.0 %). `--json` keeps the raw
/// `savings_rate_pct`, unchanged.
fn print_savings_rate(nums: &glean_core::store::FiveNumbers, scope: &glean_core::store::Scope) {
    let rate = glean_core::store::SavingsRate::of(nums, scope);
    match &rate {
        glean_core::store::SavingsRate::Rate { .. } => println!("Savings Rate {:>12}", rate.display()),
        glean_core::store::SavingsRate::NotMeaningful { reason } => {
            println!("Savings Rate {:>12}  ({reason})", rate.display())
        }
    }
}
