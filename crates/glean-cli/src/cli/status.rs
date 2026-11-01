use anyhow::Result;
use glean_core::store::GleanStore;
use rust_decimal::Decimal;

pub fn run(store: &GleanStore, year: i32, month: u32, json: bool) -> Result<()> {
    let nums    = store.five_numbers(year, month)?;
    let tithing = store.tithing_status(year)?;

    if json {
        let v = serde_json::json!({
            "year":           year,
            "month":          month,
            "income":         nums.total_income.to_string(),
            "expenses":       nums.total_expenses.to_string(),
            "net_cash_flow":  nums.net_cash_flow.to_string(),
            "savings_rate_pct": (nums.savings_rate * Decimal::new(100, 0)).round_dp(4).to_string(),
            "net_worth":      nums.net_worth.to_string(),
            "tithing": {
                "year":    year,
                "base":    tithing.base.to_string(),
                "rate_pct": (tithing.rate * Decimal::new(100, 0)).round_dp(1).to_string(),
                "owed":    tithing.owed.to_string(),
                "paid":    tithing.paid.to_string(),
                "balance": tithing.balance.to_string(),
                "no_base_income": tithing.no_base_income,
            }
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        let rate_pct = (tithing.rate * Decimal::new(100, 0)).round_dp(1);
        println!("=== {} {:02} ===", year, month);
        println!();
        println!("Income       {:>12}", nums.total_income);
        println!("Expenses     {:>12}", nums.total_expenses);
        println!("─────────────────────");
        println!("Cash Flow    {:>12}", nums.net_cash_flow);
        println!("Savings Rate {:>11.1}%", nums.savings_rate * Decimal::new(100, 0));
        println!("Net Worth    {:>12}", nums.net_worth);
        println!();
        println!("=== Tithing {} ===", year);
        if tithing.no_base_income {
            let accounts = store.get_config().tithing.base_accounts.join(", ");
            println!("{}", super::tithing::no_income_message(&accounts, year));
            println!("Paid         {:>12}", tithing.paid);
            return Ok(());
        }
        println!("Base         {:>12}", tithing.base);
        println!("Rate         {:>11}%", rate_pct);
        println!("─────────────────────");
        println!("Owed         {:>12}", tithing.owed);
        println!("Paid         {:>12}", tithing.paid);
        println!("Balance      {:>12}", tithing.balance);
    }
    Ok(())
}
