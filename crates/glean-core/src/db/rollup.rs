//! Packed fixed-point (`i64` micro-units, 10^-6) aggregation and columnar
//! Structure-of-Arrays (SoA) rollup cache for Glean.
//!
//! Why: Glean stores posting amounts as exact ASCII decimal strings in SQLite
//! (`TEXT`) so no floating-point quantization ever enters the ledger. The naive
//! query path allocates a `String` per row and invokes `Decimal::from_str` on
//! every posting. For 99.999% of household finance postings (<= 6 fractional
//! digits, |amount| < $9.2e12), exact fixed-point `i64` micro-unit arithmetic
//! gives zero floating-point drift, zero heap allocation per row, and bit-exact
//! parity with `rust_decimal::Decimal` (including scale). Any posting with >6
//! non-zero fractional digits or `i64` overflow falls back transparently to
//! `Decimal`.

use crate::analytics::parse_month_key;
use crate::analytics::reports::{CategoryMonthSpend, IncomeExpenseMonth, NetWorthMonth};
use crate::error::{GleanError, Result};
use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use rust_decimal::Decimal;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

pub const MICROS_PER_UNIT: i64 = 1_000_000;
const POW10: [i64; 7] = [1, 10, 100, 1_000, 10_000, 100_000, 1_000_000];

/// Parse an ASCII decimal string directly into `(micros_i64, scale)` without
/// heap allocation or `Decimal::from_str`.
///
/// Returns `None` if the input is malformed, uses scientific notation, has
/// non-zero digits past 6 fractional places, or overflows `i64`.
#[inline]
pub fn parse_micros_i64(s: &str) -> Option<(i64, u8)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut end = bytes.len();
    while i < end && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while end > i && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if i >= end {
        return None;
    }

    let neg = match bytes[i] {
        b'-' => {
            i += 1;
            true
        }
        b'+' => {
            i += 1;
            false
        }
        _ => false,
    };
    if i >= end {
        return None;
    }

    let mut int_part: i64 = 0;
    let mut saw_digit = false;
    while i < end {
        let b = bytes[i];
        if b.is_ascii_digit() {
            saw_digit = true;
            int_part = int_part.checked_mul(10)?.checked_add((b - b'0') as i64)?;
            i += 1;
        } else if b == b'.' {
            i += 1;
            break;
        } else {
            return None;
        }
    }

    let mut frac_part: i64 = 0;
    let mut frac_digits: u8 = 0;
    let mut raw_scale: u8 = 0;
    while i < end {
        let b = bytes[i];
        if !b.is_ascii_digit() {
            return None;
        }
        saw_digit = true;
        let d = (b - b'0') as i64;
        if frac_digits < 6 {
            frac_part = frac_part * 10 + d;
            frac_digits += 1;
            raw_scale = frac_digits;
        } else if d != 0 {
            // Non-zero digit past 10^-6: caller falls back to exact Decimal.
            return None;
        } else {
            // Trailing zero beyond 6 places: fall back only if caller needs >6dp scale.
            return None;
        }
        i += 1;
    }

    if !saw_digit {
        return None;
    }

    // Scale fractional part up to 10^-6.
    let frac_micros = frac_part * POW10[(6 - frac_digits) as usize];
    let total_abs = int_part
        .checked_mul(MICROS_PER_UNIT)?
        .checked_add(frac_micros)?;

    let signed = if neg {
        total_abs.checked_neg()?
    } else {
        total_abs
    };
    Some((signed, raw_scale))
}

/// Exact fixed-point `i64` micro-unit accumulator with transparent `Decimal`
/// fallback for exotic (>6dp or >$9.2T) postings.
#[derive(Default, Clone, Debug)]
pub struct MicroAcc {
    micros: i64,
    max_scale: u8,
    overflow: Option<Decimal>,
    count: u64,
}

impl MicroAcc {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an ASCII decimal string into this accumulator.
    /// Returns `true` if the value parsed (matching `Decimal::from_str(s.trim()).ok()`).
    #[inline]
    pub fn add_str(&mut self, s: &str) -> bool {
        let trimmed = s.trim();
        if let Some((v, scale)) = parse_micros_i64(trimmed) {
            self.add_micros(v, scale);
            return true;
        }
        if let Ok(d) = Decimal::from_str(trimmed) {
            self.add_decimal_fallback(d);
            return true;
        }
        false
    }

    /// Add an ASCII decimal string only if strictly positive (> 0).
    #[inline]
    pub fn add_str_positive(&mut self, s: &str) -> bool {
        let trimmed = s.trim();
        if let Some((v, scale)) = parse_micros_i64(trimmed) {
            if v <= 0 {
                return false;
            }
            self.add_micros(v, scale);
            return true;
        }
        if let Ok(d) = Decimal::from_str(trimmed) {
            if d <= Decimal::ZERO {
                return false;
            }
            self.add_decimal_fallback(d);
            return true;
        }
        false
    }

    #[inline]
    pub fn add_micros(&mut self, v: i64, scale: u8) {
        self.count += 1;
        if let Some(sum) = self.micros.checked_add(v) {
            self.micros = sum;
            if scale > self.max_scale {
                self.max_scale = scale;
            }
        } else {
            // Preserve exact decimal scale on i64 overflow instead of inflating to 6dp.
            let cur_div = POW10[(6 - self.max_scale) as usize];
            let cur = Decimal::from_i128_with_scale(
                (self.micros / cur_div) as i128,
                self.max_scale as u32,
            );
            let add_div = POW10[(6 - scale) as usize];
            let add = Decimal::from_i128_with_scale(
                (v / add_div) as i128,
                scale as u32,
            );
            self.micros = 0;
            if scale > self.max_scale {
                self.max_scale = scale;
            }
            *self.overflow.get_or_insert(Decimal::ZERO) += cur + add;
        }
    }

    #[inline]
    pub fn add_decimal_fallback(&mut self, d: Decimal) {
        self.count += 1;
        *self.overflow.get_or_insert(Decimal::ZERO) += d;
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Materialize the exact `Decimal` total with matching scale.
    #[inline]
    pub fn to_decimal(&self) -> Decimal {
        let base = if self.count == 0 {
            Decimal::ZERO
        } else {
            let div = POW10[(6 - self.max_scale) as usize];
            Decimal::from_i128_with_scale((self.micros / div) as i128, self.max_scale as u32)
        };
        match self.overflow {
            Some(ov) => base + ov,
            None => base,
        }
    }
}

/// Slice the first `depth` colon-separated segments of an account name without
/// allocating a `Vec` or `String`.
#[inline]
pub fn account_prefix_depth(account: &str, depth: u8) -> &str {
    if depth == 0 {
        return "";
    }
    let mut colons = 0u8;
    for (idx, b) in account.bytes().enumerate() {
        if b == b':' {
            colons += 1;
            if colons == depth {
                return &account[..idx];
            }
        }
    }
    account
}

/// Fast zero-allocation `"YYYY-MM-DD"` parser into packed `(ym, ymd)`.
#[inline]
fn parse_ymd_packed(s: &str) -> Option<(u32, u32)> {
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let d = |i: usize| -> Option<u32> {
        let c = b[i];
        if c.is_ascii_digit() {
            Some((c - b'0') as u32)
        } else {
            None
        }
    };
    let y = d(0)? * 1000 + d(1)? * 100 + d(2)? * 10 + d(3)?;
    let m = d(5)? * 10 + d(6)?;
    let day = d(8)? * 10 + d(9)?;
    Some((y * 100 + m, y * 10000 + m * 100 + day))
}

#[inline]
fn naive_date_packed(d: NaiveDate) -> u32 {
    (d.year() as u32) * 10000 + d.month() * 100 + d.day()
}

#[inline]
fn format_ym(ym: u32) -> String {
    format!("{:04}-{:02}", ym / 100, ym % 100)
}

const KIND_EXPENSE: u8 = 1 << 0;
const KIND_ASSET: u8 = 1 << 1;
const KIND_LIABILITY: u8 = 1 << 2;
const KIND_EXPENSE_EXACT: u8 = 1 << 3;
const KIND_INCOME: u8 = 1 << 4;

/// Packed columnar Structure-of-Arrays (SoA) ledger for zero-SQL, zero-parse
/// L1-cache-resident integer rollups over `i64` micro-units.
pub struct PackedLedger {
    // Per-posting parallel arrays.
    ym: Vec<u32>,
    ymd: Vec<u32>,
    acct_id: Vec<u32>,
    cat2_id: Vec<u32>,
    amount_micros: Vec<i64>,
    scale: Vec<u8>,
    /// Sparse exact-Decimal storage for rows that did not fit `i64` micros
    /// (empty in normal household ledgers).
    overflow_rows: HashMap<usize, Decimal>,

    // Interned account table.
    acct_index: HashMap<String, u32>,
    acct_names: Vec<String>,
    acct_is_budgeted: Vec<bool>,
    acct_is_trackable: Vec<bool>,
    acct_kind: Vec<u8>,

    // Interned 2-segment category table (e.g. "expenses:food").
    cat2_names: Vec<String>,
}

impl PackedLedger {
    /// Materialize a packed integer ledger once from an open SQLite cache.
    pub fn from_connection(conn: &Connection) -> Result<Self> {
        let mut acct_flags: HashMap<String, (bool, bool)> = HashMap::new();
        {
            let mut astmt = conn.prepare_cached(
                "SELECT name, is_budgeted, is_trackable FROM accounts",
            )?;
            let mut arows = astmt.query([])?;
            while let Some(r) = arows.next()? {
                let name: String = r.get(0)?;
                let is_budgeted: i64 = r.get(1)?;
                let is_trackable: i64 = r.get(2)?;
                acct_flags.insert(name, (is_budgeted != 0, is_trackable != 0));
            }
        }

        let approx_rows: usize = conn
            .query_row("SELECT COUNT(*) FROM postings", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize;

        let mut ym = Vec::with_capacity(approx_rows);
        let mut ymd = Vec::with_capacity(approx_rows);
        let mut acct_id = Vec::with_capacity(approx_rows);
        let mut cat2_id = Vec::with_capacity(approx_rows);
        let mut amount_micros = Vec::with_capacity(approx_rows);
        let mut scale = Vec::with_capacity(approx_rows);
        let mut overflow_rows = HashMap::new();

        let mut acct_index: HashMap<String, u32> = HashMap::new();
        let mut acct_names = Vec::new();
        let mut acct_is_budgeted = Vec::new();
        let mut acct_is_trackable = Vec::new();
        let mut acct_kind = Vec::new();

        let mut cat2_index: HashMap<String, u32> = HashMap::new();
        let mut cat2_names = Vec::new();

        let mut stmt = conn.prepare_cached(
            "SELECT t.date, p.account, p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let date_s = r.get_ref(0)?.as_str().unwrap_or("");
            let account_s = r.get_ref(1)?.as_str().unwrap_or("");
            let amount_s = r.get_ref(2)?.as_str().unwrap_or("");

            let (p_ym, p_ymd) = match parse_ymd_packed(date_s) {
                Some(v) => v,
                None => continue,
            };

            let row_idx = ym.len();
            let amount_trimmed = amount_s.trim();
            if let Some((micros, sc)) = parse_micros_i64(amount_trimmed) {
                amount_micros.push(micros);
                scale.push(sc);
            } else if let Ok(dec) = Decimal::from_str(amount_trimmed) {
                amount_micros.push(0);
                scale.push(255); // sentinel: look up overflow_rows[row_idx]
                overflow_rows.insert(row_idx, dec);
            } else {
                continue;
            }

            let aid = if let Some(&id) = acct_index.get(account_s) {
                id
            } else {
                let id = acct_names.len() as u32;
                let (bud, trk) = acct_flags.get(account_s).copied().unwrap_or((true, true));
                let mut kind = 0u8;
                if Self::prefix_matches_sqlite_like(account_s, "expenses:") {
                    kind |= KIND_EXPENSE;
                } else if account_s == "expenses" {
                    kind |= KIND_EXPENSE_EXACT;
                } else if Self::prefix_matches_sqlite_like(account_s, "assets:") {
                    kind |= KIND_ASSET;
                } else if Self::prefix_matches_sqlite_like(account_s, "liabilities:") {
                    kind |= KIND_LIABILITY;
                } else if Self::prefix_matches_sqlite_like(account_s, "income:") {
                    kind |= KIND_INCOME;
                }
                acct_index.insert(account_s.to_owned(), id);
                acct_names.push(account_s.to_owned());
                acct_is_budgeted.push(bud);
                acct_is_trackable.push(trk);
                acct_kind.push(kind);
                id
            };

            let cat2_slice = account_prefix_depth(account_s, 2);
            let cid = if let Some(&id) = cat2_index.get(cat2_slice) {
                id
            } else {
                let id = cat2_names.len() as u32;
                cat2_index.insert(cat2_slice.to_owned(), id);
                cat2_names.push(cat2_slice.to_owned());
                id
            };

            ym.push(p_ym);
            ymd.push(p_ymd);
            acct_id.push(aid);
            cat2_id.push(cid);
        }

        Ok(Self {
            ym,
            ymd,
            acct_id,
            cat2_id,
            amount_micros,
            scale,
            overflow_rows,
            acct_index,
            acct_names,
            acct_is_budgeted,
            acct_is_trackable,
            acct_kind,
            cat2_names,
        })
    }

    pub fn len(&self) -> usize {
        self.ym.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ym.is_empty()
    }

    /// Match SQL `LIKE 'prefix%'` (ASCII case-insensitive by default in SQLite).
    #[inline]
    fn prefix_matches_sqlite_like(account: &str, prefix: &str) -> bool {
        if account.len() < prefix.len() {
            return false;
        }
        account.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    }

    fn build_prefix_mask(&self, prefixes: &[String], exclude_non_budgeted: bool) -> Vec<bool> {
        self.acct_names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                if exclude_non_budgeted && !self.acct_is_budgeted[i] {
                    return false;
                }
                prefixes
                    .iter()
                    .any(|p| Self::prefix_matches_sqlite_like(name, p))
            })
            .collect()
    }

    /// Packed integer twin of `queries::sum_postings_by_prefix_monthly`.
    pub fn sum_postings_by_prefix_monthly(
        &self,
        account_prefixes: &[String],
        date_from: NaiveDate,
        date_to: NaiveDate,
    ) -> HashMap<String, Decimal> {
        if account_prefixes.is_empty() {
            return HashMap::new();
        }
        let mask = self.build_prefix_mask(account_prefixes, false);
        let lo = naive_date_packed(date_from);
        let hi = naive_date_packed(date_to);
        let mut buckets: HashMap<u32, MicroAcc> = HashMap::new();

        for i in 0..self.ym.len() {
            let d = self.ymd[i];
            if d < lo || d > hi {
                continue;
            }
            if !mask[self.acct_id[i] as usize] {
                continue;
            }
            let acc = buckets.entry(self.ym[i]).or_default();
            let sc = self.scale[i];
            if sc != 255 {
                acc.add_micros(self.amount_micros[i], sc);
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                acc.add_decimal_fallback(dec);
            }
        }

        buckets
            .into_iter()
            .map(|(k, acc)| (format_ym(k), acc.to_decimal()))
            .collect()
    }

    /// Packed integer twin of `queries::sum_postings_for_month`.
    pub fn sum_postings_for_month(
        &self,
        account_prefix: &str,
        year: i32,
        month: u32,
        exclude_non_budgeted: bool,
    ) -> Decimal {
        let target_ym = (year as u32) * 100 + month;
        let prefixes = [account_prefix.to_owned()];
        let mask = self.build_prefix_mask(&prefixes, exclude_non_budgeted);
        let mut acc = MicroAcc::new();
        for i in 0..self.ym.len() {
            if self.ym[i] == target_ym && mask[self.acct_id[i] as usize] {
                let sc = self.scale[i];
                if sc != 255 {
                    acc.add_micros(self.amount_micros[i], sc);
                } else if let Some(&dec) = self.overflow_rows.get(&i) {
                    acc.add_decimal_fallback(dec);
                }
            }
        }
        acc.to_decimal()
    }

    /// Packed integer twin of `queries::sum_postings_for_year`.
    pub fn sum_postings_for_year(
        &self,
        account_prefix: &str,
        year: i32,
        exclude_non_budgeted: bool,
    ) -> Decimal {
        let lo = (year as u32) * 100 + 1;
        let hi = (year as u32) * 100 + 12;
        let prefixes = [account_prefix.to_owned()];
        let mask = self.build_prefix_mask(&prefixes, exclude_non_budgeted);
        let mut acc = MicroAcc::new();
        for i in 0..self.ym.len() {
            let ym = self.ym[i];
            if ym >= lo && ym <= hi && mask[self.acct_id[i] as usize] {
                let sc = self.scale[i];
                if sc != 255 {
                    acc.add_micros(self.amount_micros[i], sc);
                } else if let Some(&dec) = self.overflow_rows.get(&i) {
                    acc.add_decimal_fallback(dec);
                }
            }
        }
        acc.to_decimal()
    }

    /// Packed integer twin of `queries::net_worth_balances`.
    pub fn net_worth_balances(&self) -> Decimal {
        let mut acc = MicroAcc::new();
        for i in 0..self.ym.len() {
            let aid = self.acct_id[i] as usize;
            if (self.acct_kind[aid] & (KIND_ASSET | KIND_LIABILITY)) != 0
                && self.acct_is_trackable[aid]
            {
                let sc = self.scale[i];
                if sc != 255 {
                    acc.add_micros(self.amount_micros[i], sc);
                } else if let Some(&dec) = self.overflow_rows.get(&i) {
                    acc.add_decimal_fallback(dec);
                }
            }
        }
        acc.to_decimal()
    }

    /// Packed integer twin of `queries::spending_by_category`.
    pub fn spending_by_category(&self, year: i32, month: u32) -> Vec<(String, Decimal)> {
        let target_ym = (year as u32) * 100 + month;
        self.spending_by_ym_range(target_ym, target_ym)
    }

    /// Packed integer twin of `queries::spending_by_year`.
    pub fn spending_by_year(&self, year: i32) -> Vec<(String, Decimal)> {
        let lo = (year as u32) * 100 + 1;
        let hi = (year as u32) * 100 + 12;
        self.spending_by_ym_range(lo, hi)
    }

    fn spending_by_ym_range(&self, lo_ym: u32, hi_ym: u32) -> Vec<(String, Decimal)> {
        let mut accs = vec![MicroAcc::new(); self.cat2_names.len()];
        for i in 0..self.ym.len() {
            let ym = self.ym[i];
            if ym < lo_ym || ym > hi_ym {
                continue;
            }
            let aid = self.acct_id[i] as usize;
            if (self.acct_kind[aid] & KIND_EXPENSE) == 0 || !self.acct_is_budgeted[aid] {
                continue;
            }
            let cid = self.cat2_id[i] as usize;
            let sc = self.scale[i];
            if sc != 255 {
                let v = self.amount_micros[i];
                if v > 0 {
                    accs[cid].add_micros(v, sc);
                }
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                if dec > Decimal::ZERO {
                    accs[cid].add_decimal_fallback(dec);
                }
            }
        }
        let mut out: Vec<(String, Decimal)> = accs
            .into_iter()
            .enumerate()
            .filter(|(_, a)| !a.is_empty())
            .map(|(cid, a)| (self.cat2_names[cid].clone(), a.to_decimal()))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    /// Packed integer twin of `queries::account_balance_totals`.
    pub fn account_balance_totals(&self) -> Vec<(String, Decimal)> {
        let mut accs = vec![MicroAcc::new(); self.acct_names.len()];
        for i in 0..self.ym.len() {
            let aid = self.acct_id[i] as usize;
            let sc = self.scale[i];
            if sc != 255 {
                accs[aid].add_micros(self.amount_micros[i], sc);
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                accs[aid].add_decimal_fallback(dec);
            }
        }
        let mut out: Vec<(String, Decimal)> = accs
            .into_iter()
            .enumerate()
            .filter(|(_, a)| !a.is_empty())
            .map(|(aid, a)| (self.acct_names[aid].clone(), a.to_decimal()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Packed integer twin of `reconcile::compute_journal_balance`.
    /// Exact match on `account` and `date <= as_of`.
    pub fn account_balance_as_of(&self, account: &str, as_of: NaiveDate) -> Decimal {
        let Some(&target_aid) = self.acct_index.get(account) else {
            return Decimal::ZERO;
        };
        let hi = naive_date_packed(as_of);
        let mut acc = MicroAcc::new();
        for i in 0..self.ym.len() {
            if self.acct_id[i] == target_aid && self.ymd[i] <= hi {
                let sc = self.scale[i];
                if sc != 255 {
                    acc.add_micros(self.amount_micros[i], sc);
                } else if let Some(&dec) = self.overflow_rows.get(&i) {
                    acc.add_decimal_fallback(dec);
                }
            }
        }
        acc.to_decimal()
    }

    /// Packed integer twin of `analytics::reports::spending_by_category_monthly`.
    pub fn spending_by_category_monthly(
        &self,
        months: &[String],
        depth: u8,
    ) -> Result<Vec<CategoryMonthSpend>> {
        if depth == 0 {
            return Err(GleanError::ValidationError(
                "spending_by_category: depth must be >= 1".into(),
            ));
        }
        if months.is_empty() {
            return Ok(Vec::new());
        }
        let mut want_ym: HashSet<u32> = HashSet::with_capacity(months.len());
        let mut lo_ym = u32::MAX;
        let mut hi_ym = 0u32;
        for m in months {
            let (y, mo) = parse_month_key(m).ok_or_else(|| {
                GleanError::ValidationError(format!("Invalid month key: {m:?}"))
            })?;
            let packed = (y as u32) * 100 + mo;
            want_ym.insert(packed);
            if packed < lo_ym { lo_ym = packed; }
            if packed > hi_ym { hi_ym = packed; }
        }

        // Pre-intern category at requested depth per account index.
        let mut cat_names: Vec<String> = Vec::new();
        let mut cat_index: HashMap<&str, u32> = HashMap::new();
        let mut acct_cat: Vec<u32> = vec![u32::MAX; self.acct_names.len()];
        for (aid, name) in self.acct_names.iter().enumerate() {
            if (self.acct_kind[aid] & (KIND_EXPENSE | KIND_EXPENSE_EXACT)) == 0 {
                continue;
            }
            let cat = account_prefix_depth(name, depth);
            let cid = if let Some(&id) = cat_index.get(cat) {
                id
            } else {
                let id = cat_names.len() as u32;
                cat_index.insert(cat, id);
                cat_names.push(cat.to_owned());
                id
            };
            acct_cat[aid] = cid;
        }

        let mut bucket: HashMap<(u32, u32), MicroAcc> = HashMap::new();
        for i in 0..self.ym.len() {
            let ym = self.ym[i];
            if ym < lo_ym || ym > hi_ym || !want_ym.contains(&ym) {
                continue;
            }
            let cid = acct_cat[self.acct_id[i] as usize];
            if cid == u32::MAX {
                continue;
            }
            let acc = bucket.entry((ym, cid)).or_default();
            let sc = self.scale[i];
            if sc != 255 {
                acc.add_micros(self.amount_micros[i], sc);
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                acc.add_decimal_fallback(dec);
            }
        }

        let mut out: Vec<CategoryMonthSpend> = bucket
            .into_iter()
            .filter(|(_, acc)| !acc.is_empty())
            .map(|((ym, cid), acc)| CategoryMonthSpend {
                month: format_ym(ym),
                category: cat_names[cid as usize].clone(),
                amount: acc.to_decimal(),
            })
            .collect();
        out.sort_by(|a, b| a.month.cmp(&b.month).then_with(|| a.category.cmp(&b.category)));
        Ok(out)
    }

    /// Packed integer twin of `analytics::reports::income_vs_expense_monthly`.
    pub fn income_vs_expense_monthly(&self, months: &[String]) -> Result<Vec<IncomeExpenseMonth>> {
        if months.is_empty() {
            return Ok(Vec::new());
        }
        let mut parsed_ym: Vec<u32> = Vec::with_capacity(months.len());
        let mut want_ym: HashSet<u32> = HashSet::with_capacity(months.len());
        let mut lo_ym = u32::MAX;
        let mut hi_ym = 0u32;
        for m in months {
            let (y, mo) = parse_month_key(m).ok_or_else(|| {
                GleanError::ValidationError(format!("Invalid month key: {m:?}"))
            })?;
            let packed = (y as u32) * 100 + mo;
            parsed_ym.push(packed);
            want_ym.insert(packed);
            if packed < lo_ym { lo_ym = packed; }
            if packed > hi_ym { hi_ym = packed; }
        }

        let mut inc_buckets: HashMap<u32, MicroAcc> = HashMap::new();
        let mut exp_buckets: HashMap<u32, MicroAcc> = HashMap::new();
        for i in 0..self.ym.len() {
            let ym = self.ym[i];
            if ym < lo_ym || ym > hi_ym || !want_ym.contains(&ym) {
                continue;
            }
            let aid = self.acct_id[i] as usize;
            let kind = self.acct_kind[aid];
            let acc = if (kind & KIND_INCOME) != 0 {
                inc_buckets.entry(ym).or_default()
            } else if (kind & (KIND_EXPENSE | KIND_EXPENSE_EXACT)) != 0
                && self.acct_is_budgeted[aid]
            {
                exp_buckets.entry(ym).or_default()
            } else {
                continue;
            };
            let sc = self.scale[i];
            if sc != 255 {
                acc.add_micros(self.amount_micros[i], sc);
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                acc.add_decimal_fallback(dec);
            }
        }

        let mut out = Vec::with_capacity(months.len());
        for (m_str, &ym) in months.iter().zip(parsed_ym.iter()) {
            let income = -inc_buckets
                .get(&ym)
                .map(|a| a.to_decimal())
                .unwrap_or(Decimal::ZERO);
            let expense = exp_buckets
                .get(&ym)
                .map(|a| a.to_decimal())
                .unwrap_or(Decimal::ZERO);
            out.push(IncomeExpenseMonth {
                month: m_str.clone(),
                income,
                expense,
                net: income - expense,
            });
        }
        Ok(out)
    }

    /// Packed integer twin of `analytics::reports::net_worth_monthly`.
    pub fn net_worth_monthly(&self, months: &[String]) -> Result<Vec<NetWorthMonth>> {
        if months.is_empty() {
            return Ok(Vec::new());
        }
        let mut parsed_ym: Vec<u32> = Vec::with_capacity(months.len());
        let mut max_ym = 0u32;
        for m in months {
            let (y, mo) = parse_month_key(m).ok_or_else(|| {
                GleanError::ValidationError(format!("Invalid month key: {m:?}"))
            })?;
            let packed = (y as u32) * 100 + mo;
            parsed_ym.push(packed);
            if packed > max_ym { max_ym = packed; }
        }

        let mut deltas: HashMap<u32, (MicroAcc, MicroAcc)> = HashMap::new();
        for i in 0..self.ym.len() {
            let ym = self.ym[i];
            if ym > max_ym {
                continue;
            }
            let aid = self.acct_id[i] as usize;
            if !self.acct_is_trackable[aid] {
                continue;
            }
            let kind = self.acct_kind[aid];
            if (kind & (KIND_ASSET | KIND_LIABILITY)) == 0 {
                continue;
            }
            // Match `reports::net_worth_monthly`: case-sensitive starts_with on assets:/liabilities:
            let name = &self.acct_names[aid];
            let entry = deltas.entry(ym).or_default();
            let target = if name.starts_with("assets:") {
                &mut entry.0
            } else if name.starts_with("liabilities:") {
                &mut entry.1
            } else {
                continue;
            };
            let sc = self.scale[i];
            if sc != 255 {
                target.add_micros(self.amount_micros[i], sc);
            } else if let Some(&dec) = self.overflow_rows.get(&i) {
                target.add_decimal_fallback(dec);
            }
        }

        let mut out = Vec::with_capacity(months.len());
        for (m_str, &m_ym) in months.iter().zip(parsed_ym.iter()) {
            let mut assets = Decimal::ZERO;
            let mut liabilities_signed = Decimal::ZERO;
            for (&bucket_ym, (a, l)) in &deltas {
                if bucket_ym <= m_ym {
                    assets += a.to_decimal();
                    liabilities_signed += l.to_decimal();
                }
            }
            let liabilities = -liabilities_signed;
            out.push(NetWorthMonth {
                month: m_str.clone(),
                assets,
                liabilities,
                net_worth: assets - liabilities,
            });
        }
        Ok(out)
    }
}
