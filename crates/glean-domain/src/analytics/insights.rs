//! Exact-`Decimal` domain analytics (`GL-07`): category creep, usual monthly
//! spending, typical-month savings breakdown, spending category tree rollups,
//! and Sankey savings-flow routing.
//!
//! Replaces JavaScript IEEE-754 float math and `< 0.005` / `< 0.5` epsilon
//! patches previously duplicated in `crates/glean-app/src/insights/`.

use crate::analytics::reports::CategoryMonthSpend;
use crate::analytics::savings::{Piece, SavingsBreakdown};
use crate::analytics::prev_month;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// One category's movement against its own trailing baseline (`category_creep`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreepRow {
    pub category: String,
    pub current: Decimal,
    pub baseline: Decimal,
    /// Signed relative change `(current - baseline) / |baseline|`, rounded to 6 dp.
    /// `None` when baseline is zero.
    pub delta_pct: Option<Decimal>,
}

/// Compare each category's latest month against the exact `Decimal` mean of its
/// preceding `window` months. Missing `(category, month)` cells count as `$0`.
pub fn category_creep(
    rows: &[CategoryMonthSpend],
    months: &[String],
    window: usize,
) -> Vec<CreepRow> {
    if months.is_empty() {
        return Vec::new();
    }
    let current = &months[months.len() - 1];
    let prior_start = months.len().saturating_sub(1 + window);
    let prior_months = &months[prior_start..months.len() - 1];

    let mut by_key: HashMap<(&str, &str), Decimal> = HashMap::new();
    let mut categories: Vec<&str> = Vec::new();
    for r in rows {
        if !categories.contains(&r.category.as_str()) {
            categories.push(r.category.as_str());
        }
        *by_key
            .entry((r.category.as_str(), r.month.as_str()))
            .or_insert(Decimal::ZERO) += r.amount;
    }

    let amount = |cat: &str, m: &str| by_key.get(&(cat, m)).copied().unwrap_or(Decimal::ZERO);
    let prior_len = Decimal::from(prior_months.len() as u64);

    let mut out = Vec::with_capacity(categories.len());
    for cat in categories {
        let cur = amount(cat, current);
        let baseline = if prior_months.is_empty() {
            Decimal::ZERO
        } else {
            let sum: Decimal = prior_months.iter().map(|m| amount(cat, m)).sum();
            (sum / prior_len).round_dp(4)
        };
        let delta_pct = if baseline.is_zero() {
            None
        } else {
            Some(((cur - baseline) / baseline.abs()).round_dp(6))
        };
        out.push(CreepRow {
            category: cat.to_string(),
            current: cur,
            baseline,
            delta_pct,
        });
    }

    out.sort_by(|a, b| match (a.delta_pct, b.delta_pct) {
        (None, None) => b.current.cmp(&a.current).then_with(|| a.category.cmp(&b.category)),
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(da), Some(db)) => db
            .cmp(&da)
            .then_with(|| b.current.cmp(&a.current))
            .then_with(|| a.category.cmp(&b.category)),
    });
    out
}

/// Minimum complete prior months required before reporting a usual monthly amount.
pub const USUAL_MIN_MONTHS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsualFlag {
    Above,
    Below,
}

/// A category's usual month (exact `Decimal` median over prior complete months).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsualMonthly {
    pub usual: Decimal,
    pub low: Decimal,
    pub high: Decimal,
    pub current: Decimal,
    pub months: usize,
    pub flag: Option<UsualFlag>,
}

/// Exact `Decimal` median of a non-empty sorted slice.
pub fn decimal_median(mut vals: Vec<Decimal>) -> Decimal {
    if vals.is_empty() {
        return Decimal::ZERO;
    }
    vals.sort();
    let n = vals.len();
    if n % 2 == 1 {
        vals[n / 2]
    } else {
        ((vals[n / 2 - 1] + vals[n / 2]) / Decimal::from(2)).round_dp(4)
    }
}

/// Compute a category's usual monthly spend against `anchor` ("YYYY-MM").
pub fn usual_monthly(
    by_month: &HashMap<String, Decimal>,
    anchor: &str,
    partial_month: Option<&str>,
    record_start: Option<&str>,
    prior: usize,
) -> Option<UsualMonthly> {
    let (mut y, mut m) = crate::analytics::parse_month_key(anchor)?;
    let mut before = Vec::with_capacity(prior);
    for _ in 0..prior {
        (y, m) = prev_month(y, m);
        before.push(format!("{y:04}-{m:02}"));
    }
    before.reverse();

    let eligible: Vec<String> = before
        .into_iter()
        .filter(|k| partial_month != Some(k.as_str()))
        .filter(|k| record_start.is_none_or(|start| k.as_str() >= start))
        .collect();
    if eligible.len() < USUAL_MIN_MONTHS {
        return None;
    }

    let mut vals: Vec<Decimal> = eligible
        .iter()
        .map(|k| by_month.get(k).copied().unwrap_or(Decimal::ZERO))
        .collect();
    vals.sort();
    let low = vals[0];
    let high = vals[vals.len() - 1];
    let usual = decimal_median(vals);
    let current = by_month.get(anchor).copied().unwrap_or(Decimal::ZERO);
    let is_partial = partial_month == Some(anchor);
    let flag = if current > high {
        Some(UsualFlag::Above)
    } else if current < low && !is_partial {
        Some(UsualFlag::Below)
    } else {
        None
    };

    Some(UsualMonthly {
        usual,
        low,
        high,
        current,
        months: eligible.len(),
        flag,
    })
}

/// Exact `Decimal` typical-month summary derived from a [`SavingsBreakdown`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypicalTotals {
    pub earned: Decimal,
    pub taxes: Decimal,
    pub spent: Decimal,
    pub big_purchases: Decimal,
    pub pieces: Vec<(Piece, Decimal)>,
    pub timing: Decimal,
    pub not_placed: Decimal,
    pub spending: Vec<(String, Decimal)>,
}

/// Compute a typical month (per-component exact `Decimal` median over `months`,
/// grouping spending accounts to `depth` segments) with exact residual balance
/// conservation (zero floating-point epsilons).
pub fn typical_totals(
    breakdown: &SavingsBreakdown,
    months: &[String],
    depth: u8,
) -> TypicalTotals {
    let by_month: HashMap<&str, _> = breakdown
        .months
        .iter()
        .map(|m| (m.month.as_str(), m))
        .collect();

    let med_of = |f: &dyn Fn(&crate::analytics::savings::SavingsMonth) -> Decimal| -> Decimal {
        let vals: Vec<Decimal> = months
            .iter()
            .map(|k| by_month.get(k.as_str()).map_or(Decimal::ZERO, |m| f(m)))
            .collect();
        decimal_median(vals)
    };

    let all_pieces = [
        Piece::Retirement,
        Piece::Hsa,
        Piece::Brokerage,
        Piece::Cash,
        Piece::Debt,
    ];
    let mut pieces = Vec::with_capacity(all_pieces.len());
    for piece in all_pieces {
        let v = med_of(&|m| {
            m.pieces
                .iter()
                .find(|p| p.piece == piece)
                .map_or(Decimal::ZERO, |p| p.amount)
        });
        pieces.push((piece, v));
    }

    let month_set: std::collections::HashSet<&str> = months.iter().map(String::as_str).collect();
    let mut cats: BTreeMap<String, HashMap<&str, Decimal>> = BTreeMap::new();
    for r in &breakdown.spending {
        if !month_set.contains(r.month.as_str()) {
            continue;
        }
        let key = crate::index::account_prefix_depth(&r.account, depth).to_string();
        *cats
            .entry(key)
            .or_default()
            .entry(r.month.as_str())
            .or_insert(Decimal::ZERO) += r.amount;
    }

    let mut spending: Vec<(String, Decimal)> = cats
        .into_iter()
        .map(|(cat, m)| {
            let vals: Vec<Decimal> = months
                .iter()
                .map(|k| m.get(k.as_str()).copied().unwrap_or(Decimal::ZERO))
                .collect();
            (cat, decimal_median(vals))
        })
        .filter(|(_, v)| !v.is_zero())
        .collect();
    spending.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let earned = med_of(&|m| m.earned);
    let taxes = med_of(&|m| m.taxes);
    let spent: Decimal = spending.iter().map(|(_, v)| *v).sum();
    let big_purchases = med_of(&|m| m.big_purchases);
    let timing = med_of(&|m| m.timing);
    let pieces_sum: Decimal = pieces.iter().map(|(_, v)| *v).sum();
    // Exact residual so Earned - Taxes - Spent - Big == sum(Pieces) + Timing + NotPlaced.
    let not_placed = (earned - taxes - spent - big_purchases) - (pieces_sum + timing);

    TypicalTotals {
        earned,
        taxes,
        spent,
        big_purchases,
        pieces,
        timing,
        not_placed,
        spending,
    }
}

/// Exact `Decimal` node in a hierarchical spending category tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryTreeNode {
    pub key: String,
    pub level: usize,
    pub total: Decimal,
    pub by_month: BTreeMap<String, Decimal>,
    pub children: Vec<CategoryTreeNode>,
}

pub const CATEGORY_REST_SEGMENT: &str = "~rest";

/// Roll full-depth spending rows into an exact-`Decimal` category tree rooted
/// at `root_key` (typically `"expenses"`).
pub fn build_category_tree(rows: &[CategoryMonthSpend], root_key: &str) -> CategoryTreeNode {
    struct Builder {
        key: String,
        level: usize,
        own: BTreeMap<String, Decimal>,
        kids: BTreeMap<String, Builder>,
    }

    let root_level = root_key.split(':').count();
    let mut root = Builder {
        key: root_key.to_string(),
        level: root_level,
        own: BTreeMap::new(),
        kids: BTreeMap::new(),
    };
    let prefix = format!("{root_key}:");

    for r in rows {
        if r.amount.is_zero() {
            continue;
        }
        if r.category != root_key && !r.category.starts_with(&prefix) {
            continue;
        }
        let segs: Vec<&str> = r.category.split(':').collect();
        let mut cur = &mut root;
        for i in root_level..segs.len() {
            let key = segs[..=i].join(":");
            cur = cur.kids.entry(key.clone()).or_insert_with(|| Builder {
                key,
                level: i + 1,
                own: BTreeMap::new(),
                kids: BTreeMap::new(),
            });
        }
        *cur.own.entry(r.month.clone()).or_insert(Decimal::ZERO) += r.amount;
    }

    fn finish(b: Builder) -> CategoryTreeNode {
        let mut children: Vec<CategoryTreeNode> = b.kids.into_values().map(finish).collect();
        let own_total: Decimal = b.own.values().copied().sum();
        if !children.is_empty() && !own_total.is_zero() {
            children.push(CategoryTreeNode {
                key: format!("{}:{CATEGORY_REST_SEGMENT}", b.key),
                level: b.level + 1,
                total: own_total,
                by_month: b.own.clone(),
                children: Vec::new(),
            });
        }
        let by_month = if children.is_empty() {
            b.own
        } else {
            let mut m = BTreeMap::new();
            for c in &children {
                for (month, val) in &c.by_month {
                    *m.entry(month.clone()).or_insert(Decimal::ZERO) += *val;
                }
            }
            m
        };
        let total = if children.is_empty() {
            own_total
        } else {
            children.iter().map(|c| c.total).sum()
        };
        let is_rest = |k: &str| k.ends_with(&format!(":{CATEGORY_REST_SEGMENT}"));
        children.sort_by(|a, b| {
            is_rest(&a.key)
                .cmp(&is_rest(&b.key))
                .then_with(|| b.total.cmp(&a.total))
                .then_with(|| a.key.cmp(&b.key))
        });
        CategoryTreeNode {
            key: b.key,
            level: b.level,
            total,
            by_month,
            children,
        }
    }

    finish(root)
}

/// One exact-`Decimal` directed flow edge for the savings Sankey diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowEdge {
    pub source: String,
    pub target: String,
    pub value: Decimal,
}

/// Route positive sources (Earned + drawn pieces) into uses (Taxes, Saved,
/// Big purchases, Spent, Timing, Not placed) using exact `Decimal` arithmetic
/// with zero floating-point epsilons.
pub fn route_savings_flow(
    sources: &[(String, Decimal)],
    uses: &[(String, Decimal)],
) -> Vec<FlowEdge> {
    let mut rem_src: Vec<(String, Decimal)> = sources
        .iter()
        .filter(|(_, v)| *v > Decimal::ZERO)
        .cloned()
        .collect();
    let mut edges = Vec::new();

    for (target, amount) in uses {
        if *amount <= Decimal::ZERO {
            continue;
        }
        let mut need = *amount;
        for (source, avail) in &mut rem_src {
            if need <= Decimal::ZERO {
                break;
            }
            if *avail <= Decimal::ZERO {
                continue;
            }
            let take = need.min(*avail);
            edges.push(FlowEdge {
                source: source.clone(),
                target: target.clone(),
                value: take,
            });
            *avail -= take;
            need -= take;
        }
    }

    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn category_creep_uses_exact_decimal_with_zero_for_missing_months() {
        let rows = vec![
            CategoryMonthSpend { month: "2026-01".into(), category: "expenses:food".into(), amount: dec!(100.00) },
            CategoryMonthSpend { month: "2026-02".into(), category: "expenses:food".into(), amount: dec!(200.00) },
            CategoryMonthSpend { month: "2026-03".into(), category: "expenses:food".into(), amount: dec!(225.00) },
        ];
        let months = vec!["2026-01".into(), "2026-02".into(), "2026-03".into()];
        let creep = category_creep(&rows, &months, 2);
        assert_eq!(creep.len(), 1);
        assert_eq!(creep[0].current, dec!(225.00));
        assert_eq!(creep[0].baseline, dec!(150.00));
        assert_eq!(creep[0].delta_pct, Some(dec!(0.5)));
    }

    #[test]
    fn usual_monthly_flags_outlier_and_respects_partial_month() {
        let mut map = HashMap::new();
        map.insert("2026-01".into(), dec!(100));
        map.insert("2026-02".into(), dec!(110));
        map.insert("2026-03".into(), dec!(120));
        map.insert("2026-04".into(), dec!(200));

        let u = usual_monthly(&map, "2026-04", None, Some("2026-01"), 6).unwrap();
        assert_eq!(u.usual, dec!(110));
        assert_eq!(u.low, dec!(100));
        assert_eq!(u.high, dec!(120));
        assert_eq!(u.flag, Some(UsualFlag::Above));

        // Below range in a partial month must NOT be flagged as below.
        map.insert("2026-04".into(), dec!(20));
        let partial = usual_monthly(&map, "2026-04", Some("2026-04"), Some("2026-01"), 6).unwrap();
        assert_eq!(partial.flag, None);
    }

    #[test]
    fn build_category_tree_conserves_exact_decimal_totals_with_rest_node() {
        let rows = vec![
            CategoryMonthSpend { month: "2026-01".into(), category: "expenses:food".into(), amount: dec!(10.10) }, // made-up amount
            CategoryMonthSpend { month: "2026-01".into(), category: "expenses:food:groceries".into(), amount: dec!(20.20) }, // made-up amount
            CategoryMonthSpend { month: "2026-02".into(), category: "expenses:food:groceries".into(), amount: dec!(30.30) }, // made-up amount
        ];
        let tree = build_category_tree(&rows, "expenses");
        assert_eq!(tree.total, dec!(60.60)); // made-up amount
        assert_eq!(tree.children.len(), 1);
        let food = &tree.children[0];
        assert_eq!(food.key, "expenses:food");
        assert_eq!(food.total, dec!(60.60)); // made-up amount
        assert_eq!(food.children.len(), 2);
        assert_eq!(food.children[0].key, "expenses:food:groceries");
        assert_eq!(food.children[1].key, "expenses:food:~rest");
        assert_eq!(food.children[1].total, dec!(10.10)); // made-up amount
    }

    #[test]
    fn route_savings_flow_conserves_cents_exactly() {
        let sources = vec![
            ("Earned".into(), dec!(1000.01)), // made-up amount
            ("drawn:cash".into(), dec!(50.02)), // made-up amount
        ];
        let uses = vec![
            ("Taxes".into(), dec!(200.00)),
            ("Spent".into(), dec!(850.03)), // made-up amount
        ];
        let edges = route_savings_flow(&sources, &uses);
        let total_routed: Decimal = edges.iter().map(|e| e.value).sum();
        assert_eq!(total_routed, dec!(1050.03)); // made-up amount
        assert_eq!(edges.len(), 3);
    }
}
