//! Amazon order-history ingestion + matching.
//!
//! Amazon charges appear on credit-card CSVs as opaque strings like
//! `AMZN Mktp US*XY2AB` — no item details, no category. To make review
//! usable, we ingest Amazon's order-history CSV (downloaded by the user from
//! their Amazon account) as reference data in a sidecar file, then look up
//! candidate matches when the user reviews a card charge.
//!
//! Storage: `<journal_dir>/.glean/amazon_orders.jsonl` — one JSON object
//! per order-shipment. Never persisted: shipping address, buyer name,
//! email. Everything else (titles, categories, amounts) is kept so the
//! Review screen can surface item details inline.
//!
//! Matching is deliberately loose (±3 days window, ±$1 on amount) —
//! Amazon groups multiple line items into a single card charge per
//! shipment, the charge posts a day or two after the shipment date, and
//! promo codes / sales tax / gift-card adjustments frequently shift the
//! final charge by cents or a dollar from the order subtotal.

use crate::error::{GleanError, Result};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// One line item within an order-shipment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AmazonOrderItem {
    pub title:      String,
    pub category:   String,
    /// `None` when the export's `Quantity` cell is blank or does not parse as a
    /// count (`1.0`, `-1`, `2 pcs`). Report `B:B-18`: it used to fall back to
    /// `1`, which is reference data a reviewer cannot tell from a real count.
    /// Serialized as `null`; an older sidecar carrying `1` still reads back.
    pub quantity:   Option<u32>,
    pub item_total: String, // Decimal as string (mirrors hledger convention)
}

/// One (order_id, shipment_date) grouping — matches the way Amazon charges
/// a card: once per shipment, for the sum of items in that shipment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AmazonOrder {
    pub order_id:        String,
    pub order_date:      String,          // YYYY-MM-DD
    pub shipment_date:   Option<String>,  // YYYY-MM-DD or None for pending
    pub items:           Vec<AmazonOrderItem>,
    pub shipment_total:  String,          // Decimal as string
    pub status:          String,
}

/// `<journal_dir>/.glean/amazon_orders.jsonl`.
pub fn sidecar_path(journal_dir: &Path) -> PathBuf {
    journal_dir.join(".glean").join("amazon_orders.jsonl")
}

// ─── CSV parsing ──────────────────────────────────────────────────────────────

/// Parse Amazon's order-history CSV into a vec of order-shipments.
///
/// Groups by (Order ID, Shipment Date). Strips PII (shipping address,
/// buyer name, email, zip/city/state) — these fields are read from the
/// CSV but never persisted.
///
/// Skips rows whose Order Status contains "Cancelled" or "Refund Issued"
/// (v1: we only store matchable shipments; refunds are treated as
/// non-matchable for now).
pub fn parse_amazon_csv(csv_text: &str) -> Result<Vec<AmazonOrder>> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_text.as_bytes());

    // Resolve column indices by header name — Amazon's CSV format is stable
    // in the fields we care about but the full column set varies over time.
    let headers = rdr.headers()
        .map_err(|e| GleanError::CsvError(format!("amazon csv: {e}")))?
        .clone();
    let idx = |name: &str| -> Option<usize> {
        headers.iter().position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let i_order_date     = idx("Order Date");
    let i_order_id       = idx("Order ID");
    let i_title          = idx("Title");
    let i_category       = idx("Category");
    let i_quantity       = idx("Quantity");
    let i_item_total     = idx("Item Total");
    let i_status         = idx("Order Status");
    let i_shipment_date  = idx("Shipment Date");

    if i_order_id.is_none() || i_title.is_none() || i_item_total.is_none() {
        return Err(GleanError::CsvError(
            "amazon csv: missing required columns (Order ID, Title, Item Total)".into(),
        ));
    }

    // (order_id, shipment_date_or_order_date) → (order, items)
    // Use BTreeMap so the returned Vec is deterministic (order_id-sorted).
    let mut groups: BTreeMap<(String, String), AmazonOrder> = BTreeMap::new();

    for record in rdr.records() {
        let row = match record {
            Ok(r) => r,
            // Malformed row is not fatal for the whole file — skip and continue.
            Err(_) => continue,
        };

        let field = |maybe_i: Option<usize>| -> &str {
            maybe_i.and_then(|i| row.get(i)).unwrap_or("").trim()
        };

        let order_id = field(i_order_id).to_string();
        if order_id.is_empty() { continue; }

        let order_date_raw    = field(i_order_date);
        let shipment_date_raw = field(i_shipment_date);
        let status            = field(i_status).to_string();

        // Skip non-matchable shipments.
        let status_l = status.to_lowercase();
        if status_l.contains("cancelled") || status_l.contains("refund issued") {
            continue;
        }

        // Normalize dates to YYYY-MM-DD (Amazon uses MM/DD/YYYY historically
        // and YYYY-MM-DD in newer exports — accept both).
        let order_date    = normalize_date(order_date_raw).unwrap_or_else(|| order_date_raw.to_string());
        let shipment_date = if shipment_date_raw.is_empty() {
            None
        } else {
            Some(normalize_date(shipment_date_raw).unwrap_or_else(|| shipment_date_raw.to_string()))
        };

        // Grouping key: order_id + whichever date is authoritative for the charge.
        let group_date = shipment_date.clone().unwrap_or_else(|| order_date.clone());
        let key = (order_id.clone(), group_date);

        // Parse money fields as Decimal (fail silently — skip malformed rows,
        // but only after we've normalized everything else).
        let item_total_str = field(i_item_total)
            .replace(['$', ','], "")
            .replace(' ', "");
        let item_total = match Decimal::from_str(&item_total_str) {
            Ok(d) => d,
            Err(_) => continue,
        };

        // `.ok()`, not `unwrap_or(1)` — an unreadable cell is an unknown
        // quantity, and saying so is the only honest answer (report `B:B-18`).
        let quantity = field(i_quantity).parse::<u32>().ok();

        let item = AmazonOrderItem {
            title:      field(i_title).to_string(),
            category:   field(i_category).to_string(),
            quantity,
            item_total: item_total.to_string(),
        };

        groups.entry(key.clone())
            .and_modify(|existing| {
                // Sum running shipment_total as Decimal, write back as string.
                let prev = Decimal::from_str(&existing.shipment_total).unwrap_or(Decimal::ZERO);
                existing.shipment_total = (prev + item_total).to_string();
                existing.items.push(item.clone());
            })
            .or_insert_with(|| AmazonOrder {
                order_id:       order_id.clone(),
                order_date:     order_date.clone(),
                shipment_date:  shipment_date.clone(),
                items:          vec![item.clone()],
                shipment_total: item_total.to_string(),
                status:         status.clone(),
            });
    }

    Ok(groups.into_values().collect())
}

/// Accept either `YYYY-MM-DD` or `MM/DD/YYYY` and return canonical `YYYY-MM-DD`.
/// Returns `None` if neither format parses.
fn normalize_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { return None; }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(trimmed, "%m/%d/%Y") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    None
}

// ─── Sidecar I/O ──────────────────────────────────────────────────────────────

/// Read every entry from the sidecar. Missing file → empty vec.
/// Corrupt lines are skipped (the sidecar is a cache, not a source of truth).
pub fn read_amazon_orders(journal_dir: &Path) -> Result<Vec<AmazonOrder>> {
    let path = sidecar_path(journal_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path)?;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        if let Ok(order) = serde_json::from_str::<AmazonOrder>(line) {
            out.push(order);
        }
    }
    Ok(out)
}

/// The sidecar identity of one order-shipment: `(order_id, shipment_date OR
/// order_date)` — byte for byte the grouping key `parse_amazon_csv` builds at
/// the `group_date` line.
///
/// Report `B:B-13`: dedup used to key on `(order_id, shipment_date)` while the
/// parser grouped on the fallback form. Two shipments of one order are two
/// groups, but while both are still pending their `shipment_date` is `None` for
/// both — so the second was dropped, and dropped permanently: the key was
/// already in the file, so re-running the import could never add it. A later
/// $22 card charge then had no Amazon detail to match against and the item // made-up amount
/// detail was simply gone from the file the user reads during review. The two
/// keys describe the same thing; disagreeing was never a decision anyone made.
fn sidecar_key(order: &AmazonOrder) -> (String, String) {
    (
        order.order_id.clone(),
        order.shipment_date.clone().unwrap_or_else(|| order.order_date.clone()),
    )
}

/// Append new orders to the sidecar, deduped by [`sidecar_key`].
/// Returns the number of orders that were actually new.
///
/// Dedup is done in-memory against the existing file, but the writer uses
/// `OpenOptions::append(true)` to extend the file in place — we never
/// rewrite the existing entries, so repeat imports on a large sidecar
/// stay O(new rows) for I/O even though the dedup pass is O(n).
pub fn append_amazon_orders(journal_dir: &Path, orders: &[AmazonOrder]) -> Result<usize> {
    let path = sidecar_path(journal_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let existing = read_amazon_orders(journal_dir)?;
    let mut seen: std::collections::HashSet<(String, String)> =
        existing.iter().map(sidecar_key).collect();

    // Collect only the genuinely new rows; everything else is already on disk.
    let mut to_append: Vec<&AmazonOrder> = Vec::new();
    for o in orders {
        let key = sidecar_key(o);
        if seen.contains(&key) { continue; }
        seen.insert(key);
        to_append.push(o);
    }

    if to_append.is_empty() {
        return Ok(0);
    }

    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    for o in &to_append {
        let line = serde_json::to_string(o).map_err(|e| {
            GleanError::ConfigError(format!("amazon sidecar serialize: {e}"))
        })?;
        f.write_all(line.as_bytes())?;
        f.write_all(b"\n")?;
    }
    f.sync_all()?;

    Ok(to_append.len())
}

// ─── Matching ─────────────────────────────────────────────────────────────────

/// Amount tolerance (inclusive) when matching card charges to Amazon orders.
/// Promo codes, sales tax, and gift-card adjustments routinely shift the
/// final charge by cents to roughly a dollar; $1 absorbs those without
/// opening up false-positive risk at family-spending scales.
const AMOUNT_TOLERANCE: Decimal = Decimal::ONE;

/// Date window (days) for matching a card *charge* to an order — a charge
/// posts within a few days of shipment.
pub const MATCH_WINDOW_DAYS: i64 = 3;

/// Date window (days) for matching a *refund/return* back to its original
/// order. Amazon return windows run 30–90 days, plus refund processing, so
/// the refund posts long after the order — far outside the charge window.
pub const REFUND_WINDOW_DAYS: i64 = 120;

/// Find candidate matches for a card charge: amount within ±$1 and the
/// effective date within `MATCH_WINDOW_DAYS` (±3) of `tx_date`. See
/// `find_matches_in_window` for the general form (e.g. refunds).
pub fn find_matches(
    orders:    &[AmazonOrder],
    tx_date:   &str,
    tx_amount: Decimal,
) -> Vec<AmazonOrder> {
    find_matches_in_window(orders, tx_date, tx_amount, MATCH_WINDOW_DAYS)
}

/// Find candidate matches within `window_days` of `tx_date`, matched by
/// absolute amount within `AMOUNT_TOLERANCE`. Use `MATCH_WINDOW_DAYS` for
/// charges and `REFUND_WINDOW_DAYS` for refunds (a return posts weeks after
/// the order). Results are sorted by date proximity, closest first, so the
/// most likely match leads.
///
/// `tx_amount` is compared via its absolute value so callers don't have to
/// care about sign (Privacy charges are negative from the card side, positive
/// on the expense posting; refunds are the reverse).
pub fn find_matches_in_window(
    orders:      &[AmazonOrder],
    tx_date:     &str,
    tx_amount:   Decimal,
    window_days: i64,
) -> Vec<AmazonOrder> {
    let target_amt = tx_amount.abs();
    let Some(tx_d) = chrono::NaiveDate::parse_from_str(tx_date, "%Y-%m-%d").ok() else {
        return Vec::new();
    };

    let mut hits: Vec<(i64, AmazonOrder)> = orders.iter()
        .filter_map(|o| {
            let ship_total = Decimal::from_str(&o.shipment_total).ok()?.abs();
            if (ship_total - target_amt).abs() > AMOUNT_TOLERANCE { return None; }

            let date_str = o.shipment_date.as_deref().unwrap_or(&o.order_date);
            let d = chrono::NaiveDate::parse_from_str(date_str, "%Y-%m-%d").ok()?;
            let delta = (d - tx_d).num_days().abs();
            if delta <= window_days { Some((delta, o.clone())) } else { None }
        })
        .collect();
    hits.sort_by_key(|(delta, _)| *delta);
    hits.into_iter().map(|(_, o)| o).collect()
}
