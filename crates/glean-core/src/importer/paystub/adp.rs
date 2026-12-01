//! ADP "Earnings Statement".
//!
//! Two panes: on the left, Earnings (ending in a Gross Pay row) and "Tax
//! Deductions" (ending in "Tax Deduction Total"), then a Wages Summary that
//! is information only; on the right, "Pre-tax Deductions" and "Post-tax
//! Deductions" (each ending in a Total row), "Net Pay", then "Employer Paid
//! Benefits" — memo lines (imputed life, the employer's HSA, PTO liability)
//! that move no money and are not read.
//!
//! Each pane has its own "This Period" / "Year-to-Date" columns; a row that
//! prints only a year-to-date figure has nothing this period.

use super::{
    text::{bare_amount, blank_before, blank_from, dates, header_ends, nearest_column, runs, words},
    Paystub, PaystubLayout, PrintedTotals, Section, StubLine,
};
use crate::error::{GleanError, Result};
use rust_decimal::Decimal;

fn err(msg: impl std::fmt::Display) -> GleanError {
    GleanError::ValidationError(format!("ADP paystub: {msg}"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Left { Before, Earnings, Taxes, Ignore }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Right { Before, PreTax, PostTax, Ignore }

/// Label words (before the first amount) and the amounts by column.
fn row(pane: &str, cols: &[usize]) -> (String, Vec<(usize, Decimal)>) {
    let mut label = Vec::new();
    let mut vals = Vec::new();
    for w in words(pane) {
        match bare_amount(w.text) {
            Some(v) => {
                if let Some(c) = nearest_column(w.end, cols) { vals.push((c, v)); }
            }
            None if vals.is_empty() => label.push(w.text),
            None => {}
        }
    }
    (label.join(" "), vals)
}

fn col(vals: &[(usize, Decimal)], c: usize) -> Option<Decimal> {
    vals.iter().find(|(i, _)| *i == c).map(|(_, v)| *v)
}

pub fn parse(text: &str) -> Result<Paystub> {
    let lines: Vec<&str> = text.lines().collect();

    let pay_date = lines.iter().find(|l| l.contains("Advice Date:"))
        .and_then(|l| dates(l).first().copied())
        .ok_or_else(|| err("no Advice Date"))?;
    let period_at = lines.iter().position(|l| l.contains("Period Beg/End:"));
    let period = period_at.map(|i| dates(lines[i]))
        .and_then(|d| (d.len() >= 2).then(|| (d[0], d[1])));
    // The employer's name is the line just above the period line.
    let employer = period_at
        .and_then(|i| lines[..i].iter().rev().find(|l| !l.trim().is_empty()))
        .and_then(|l| runs(l).first().map(|w| w.text.to_string()))
        .filter(|e| !e.contains(':') && !e.is_empty());

    // The right pane starts where its first heading does.
    let split = lines.iter()
        .find_map(|l| l.find("Pre-tax Deductions").or_else(|| l.find("Post-tax Deductions"))
            .map(|b| l[..b].chars().count()))
        .ok_or_else(|| err("no Pre-tax or Post-tax Deductions heading"))?;

    let left_cols = lines.iter()
        .map(|l| blank_from(l, split))
        .find_map(|l| header_ends(&l, &["Rate", "Units", "Period", "Year-to-Date"]))
        .ok_or_else(|| err("no Earnings column header"))?;
    let right_cols = lines.iter()
        .map(|l| blank_before(l, split))
        .find_map(|l| header_ends(&l, &["Period", "Year-to-Date"]))
        .ok_or_else(|| err("no Deductions column header"))?;
    // Left: 0 rate, 1 units, 2 this period, 3 YTD. Right: 0 this period, 1 YTD.

    let mut left = Left::Before;
    let mut right = Right::Before;
    let mut out = Vec::new();
    let mut current = PrintedTotals::default();
    let mut ytd = PrintedTotals::default();
    let mut deduction_totals = (Decimal::ZERO, Decimal::ZERO);
    let mut saw_total = false;

    for l in &lines {
        if current.net.is_some() && l.contains("Advice") { break; }
        // ── left pane ──
        let lp = blank_from(l, split);
        let lt = lp.trim();
        // A heading may share its line with the column header
        // ("Earnings   Rate   Units   Period Year-to-Date").
        let heads = |h: &str| lt == h || lt.starts_with(&format!("{h} "));
        match lt {
            _ if heads("Earnings") => left = Left::Earnings,
            _ if heads("Tax Deductions") => left = Left::Taxes,
            _ if heads("Wages Summary") => left = Left::Ignore,
            _ if matches!(left, Left::Earnings | Left::Taxes) && !lt.is_empty() => {
                let (label, vals) = row(&lp, &left_cols);
                if !label.is_empty() && !vals.is_empty() {
                    let (cur, y) = (col(&vals, 2), col(&vals, 3));
                    match (left, label.as_str()) {
                        (Left::Earnings, "Gross Pay") => { current.gross = cur; ytd.gross = y; }
                        (Left::Taxes, "Tax Deduction Total") => { current.taxes = cur; ytd.taxes = y; }
                        (Left::Earnings, _) => out.push(StubLine { section: Section::Earning, label, current: cur.unwrap_or_default(), ytd: y }),
                        (Left::Taxes, _) => out.push(StubLine { section: Section::Tax, label, current: cur.unwrap_or_default(), ytd: y }),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // ── right pane ──
        let rp = blank_before(l, split);
        let rt = rp.trim();
        if rt.starts_with("Pre-tax Deductions") { right = Right::PreTax; continue; }
        if rt.starts_with("Post-tax Deductions") { right = Right::PostTax; continue; }
        if rt.starts_with("Employer Paid Benefits") || rt.starts_with("Quota Summary") {
            right = Right::Ignore;
            continue;
        }
        if rt.is_empty() { continue; }
        let (label, vals) = row(&rp, &right_cols);
        if label.is_empty() || vals.is_empty() { continue; }
        let (cur, y) = (col(&vals, 0), col(&vals, 1));
        if label == "Net Pay" {
            current.net = cur;
            ytd.net = y;
            right = Right::Ignore;
            continue;
        }
        match right {
            Right::PreTax | Right::PostTax if label == "Total" => {
                deduction_totals.0 += cur.unwrap_or_default();
                deduction_totals.1 += y.unwrap_or_default();
                saw_total = true;
            }
            Right::PreTax | Right::PostTax => {
                out.push(StubLine { section: Section::Deduction, label, current: cur.unwrap_or_default(), ytd: y });
            }
            _ => {}
        }
    }
    if saw_total {
        current.deductions = Some(deduction_totals.0);
        ytd.deductions = Some(deduction_totals.1);
    }

    let stub = Paystub {
        layout: PaystubLayout::Adp, employer, pay_date, period, lines: out, current, ytd, distribution: vec![],
        unread: vec![],
    };
    let sum = |s: Section| stub.lines.iter().filter(|l| l.section == s).map(|l| l.current).sum::<Decimal>();
    for (what, printed, read) in [
        ("gross pay", stub.current.gross, sum(Section::Earning)),
        ("tax", stub.current.taxes, sum(Section::Tax)),
        ("deduction", stub.current.deductions, sum(Section::Deduction)),
    ] {
        let printed = printed.ok_or_else(|| err(format!("{pay_date}: no {what} total")))?;
        if printed != read {
            return Err(err(format!("{pay_date}: the {what} lines add to {read} but the total prints {printed}")));
        }
    }
    stub.net()?;
    Ok(stub)
}
