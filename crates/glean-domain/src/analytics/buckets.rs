//! Three buckets: needs, wants and savings as shares of after-tax pay, with
//! giving taken off the top first (the 50/30/20 rule and conscious-spending
//! plans).
//!
//! - **After-tax pay** is gross pay less taxes (`analytics::savings`):
//!   every `income:*` leg less the `expenses:taxes` tree, under *both*
//!   bases. A paycheck booked gross puts its 401k and HSA legs in it, so
//!   payroll saving counts in Savings and in the base alike — a rate on
//!   take-home with the 401k added only on top would overstate it.
//! - **Giving** is the spending in the `[buckets] off_top` trees (default
//!   `expenses:giving`). The shares are of after-tax pay less giving.
//! - **Needs** / **wants**: every other spending account is placed by the
//!   longest matching tree in `[buckets]`; one in none is a want, and is listed
//!   as unplaced until the household places it. Taxes are never a need or a
//!   want: they are already out of the base.
//! - **Savings** is what is left: after-tax pay − giving − needs − wants −
//!   big purchases (As paid). It can be negative. It is everything the
//!   household kept: payroll retirement and HSA, money moved into a
//!   brokerage, cash that stayed, debt paid down.
//!
//! Spending is the savings breakdown's — counted under the scope's basis, so
//! the one switch moves this view with every other, and a benefit withheld
//! from pay is spending here as it is in the money-flow pictures.

use crate::models::config::BucketsConfig;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Needs,
    Wants,
    OffTop,
}

impl std::str::FromStr for Bucket {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "needs" => Ok(Bucket::Needs),
            "wants" => Ok(Bucket::Wants),
            "off_top" | "off-top" => Ok(Bucket::OffTop),
            other => Err(format!("unknown bucket {other:?}: use needs, wants or off_top")),
        }
    }
}

fn in_tree(account: &str, root: &str) -> bool {
    let root = root.trim().trim_end_matches(':');
    !root.is_empty() && account.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// The bucket `account` falls in, and whether `[buckets]` placed it (the
/// longest matching tree wins; nothing matching is an unplaced want).
pub fn bucket_of(account: &str, cfg: &BucketsConfig) -> (Bucket, bool) {
    let mut best: Option<(usize, Bucket)> = None;
    for (bucket, list) in [(Bucket::Needs, &cfg.needs), (Bucket::Wants, &cfg.wants), (Bucket::OffTop, &cfg.off_top)] {
        for root in list {
            if in_tree(account, root) {
                let len = root.trim().trim_end_matches(':').len();
                if best.is_none_or(|(l, _)| len > l) {
                    best = Some((len, bucket));
                }
            }
        }
    }
    match best {
        Some((_, b)) => (b, true),
        None => (Bucket::Wants, false),
    }
}

/// One month's split.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct BucketMonth {
    pub month: String,
    /// Gross pay.
    pub earned: Decimal,
    pub taxes: Decimal,
    /// Earned less taxes.
    pub after_tax: Decimal,
    pub giving: Decimal,
    /// After-tax pay less giving: what the three shares are of.
    pub base: Decimal,
    pub needs: Decimal,
    pub wants: Decimal,
    pub big_purchases: Decimal,
    /// What was kept: base − needs − wants − big purchases.
    pub savings: Decimal,
}

/// One spending category and where it is placed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CategoryPlacement {
    pub account: String,
    pub bucket: Bucket,
    /// False when no `[buckets]` entry covers it (it counts as a want).
    pub placed: bool,
    /// Spending over all the months asked for.
    pub total: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BucketSplit {
    pub months: Vec<BucketMonth>,
    pub categories: Vec<CategoryPlacement>,
}

/// The split, from per-month spending by account, big purchases and
/// `(earned, taxes)`. Pure: the store gathers the inputs.
pub fn split(
    months: &[String],
    spending: &[(String, String, Decimal)],
    big: &BTreeMap<String, Decimal>,
    pay: &BTreeMap<String, (Decimal, Decimal)>,
    cfg: &BucketsConfig,
) -> BucketSplit {
    let mut by_month: BTreeMap<&str, BucketMonth> = months
        .iter()
        .map(|m| (m.as_str(), BucketMonth { month: m.clone(), ..BucketMonth::default() }))
        .collect();
    let mut cats: BTreeMap<String, Decimal> = BTreeMap::new();
    for (month, account, amount) in spending {
        let Some(row) = by_month.get_mut(month.as_str()) else { continue };
        match bucket_of(account, cfg).0 {
            Bucket::Needs => row.needs += *amount,
            Bucket::Wants => row.wants += *amount,
            Bucket::OffTop => row.giving += *amount,
        }
        *cats.entry(account.clone()).or_insert(Decimal::ZERO) += *amount;
    }
    let months_out = by_month
        .into_values()
        .map(|mut r| {
            (r.earned, r.taxes) = pay.get(&r.month).copied().unwrap_or_default();
            r.after_tax = r.earned - r.taxes;
            r.big_purchases = big.get(&r.month).copied().unwrap_or(Decimal::ZERO);
            r.base = r.after_tax - r.giving;
            r.savings = r.base - r.needs - r.wants - r.big_purchases;
            r
        })
        .collect();
    let mut categories: Vec<CategoryPlacement> = cats
        .into_iter()
        .filter(|(_, t)| !t.is_zero())
        .map(|(account, total)| {
            let (bucket, placed) = bucket_of(&account, cfg);
            CategoryPlacement { account, bucket, placed, total }
        })
        .collect();
    categories.sort_by(|a, b| a.bucket.cmp(&b.bucket).then_with(|| b.total.cmp(&a.total)).then_with(|| a.account.cmp(&b.account)));
    BucketSplit { months: months_out, categories }
}

/// `cfg` with `account` placed in `bucket`: its own entry moved (or added)
/// to that list, nothing else touched. A child keeps its own entry; the
/// account is placed exactly, so a tree entry above it still covers its
/// siblings.
pub fn place(cfg: &BucketsConfig, account: &str, bucket: Bucket) -> BucketsConfig {
    let a = account.trim().trim_end_matches(':').to_string();
    let mut out = cfg.clone();
    for list in [&mut out.needs, &mut out.wants, &mut out.off_top] {
        list.retain(|x| x.trim().trim_end_matches(':') != a);
    }
    match bucket {
        Bucket::Needs => out.needs.push(a),
        Bucket::Wants => out.wants.push(a),
        Bucket::OffTop => out.off_top.push(a),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn cfg() -> BucketsConfig {
        BucketsConfig {
            needs: vec!["expenses:housing".into(), "expenses:food".into()],
            wants: vec!["expenses:food:dining".into()],
            off_top: vec!["expenses:giving".into()],
        }
    }

    #[test]
    fn the_longest_tree_wins_and_an_unknown_category_is_an_unplaced_want() {
        let c = cfg();
        assert_eq!(bucket_of("expenses:food:groceries", &c), (Bucket::Needs, true));
        assert_eq!(bucket_of("expenses:food:dining:coffee", &c), (Bucket::Wants, true));
        assert_eq!(bucket_of("expenses:giving:tithing", &c), (Bucket::OffTop, true));
        assert_eq!(bucket_of("expenses:hobbies", &c), (Bucket::Wants, false));
        assert_eq!(bucket_of("expenses:foodie", &c), (Bucket::Wants, false), "a tree, not a string prefix");
    }

    #[test]
    fn giving_comes_off_the_top_and_savings_is_what_is_left() {
        let months = vec!["2026-03".to_string()];
        let spending = vec![
            ("2026-03".to_string(), "expenses:housing:rent".to_string(), dec!(2000)),
            ("2026-03".to_string(), "expenses:food:dining".to_string(), dec!(300)),
            ("2026-03".to_string(), "expenses:giving:tithing".to_string(), dec!(500)),
            ("2026-03".to_string(), "expenses:hobbies".to_string(), dec!(200)),
        ];
        let big = BTreeMap::from([("2026-03".to_string(), dec!(1000))]);
        // 6,250 gross, 1,250 of it taxes: 5,000 after tax.
        let pay = BTreeMap::from([("2026-03".to_string(), (dec!(6250), dec!(1250)))]);
        let s = split(&months, &spending, &big, &pay, &cfg());
        let m = &s.months[0];
        assert_eq!(m.after_tax, dec!(5000));
        assert_eq!((m.giving, m.base, m.needs, m.wants), (dec!(500), dec!(4500), dec!(2000), dec!(500)));
        assert_eq!(m.savings, dec!(1000));
        assert!(s.categories.iter().any(|c| c.account == "expenses:hobbies" && !c.placed));
    }

    #[test]
    fn placing_moves_only_that_entry() {
        let c = place(&cfg(), "expenses:food:dining", Bucket::Needs);
        assert!(c.wants.is_empty());
        assert!(c.needs.contains(&"expenses:food:dining".to_string()));
        let c = place(&c, "expenses:hobbies", Bucket::Wants);
        assert_eq!(c.wants, vec!["expenses:hobbies".to_string()]);
    }
}
