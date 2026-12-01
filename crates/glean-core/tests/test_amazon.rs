//! Amazon order-history ingestion + matching tests.
//!
//! Feature spec: sidecar-stored, PII-stripped order reference data,
//! used to surface item titles/categories on opaque Amazon charges
//! during Review.

use glean_core::importer::amazon::{
    AmazonOrder, AmazonOrderItem,
    append_amazon_orders, find_matches, find_matches_in_window, parse_amazon_csv, read_amazon_orders,
};
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;
use std::{fs, path::Path, path::PathBuf};
use tempfile::TempDir;

const FIXTURE_CSV: &str = "tests/sample/import/amazon_orders.csv";

fn read_fixture() -> String {
    fs::read_to_string(FIXTURE_CSV).unwrap()
}

// ── Parser ───────────────────────────────────────────────────────────────────

#[test]
fn parse_amazon_csv_single_item_order() {
    let text = read_fixture();
    let orders = parse_amazon_csv(&text).unwrap();
    // Lamp order — single line item, single shipment.
    let lamp = orders.iter()
        .find(|o| o.order_id == "100-0000002-0000002")
        .expect("lamp order missing");
    assert_eq!(lamp.items.len(), 1);
    assert_eq!(lamp.items[0].title, "Sample Lamp");
    assert_eq!(lamp.items[0].category, "Home");
    assert_eq!(lamp.shipment_total, "15.00");
    assert_eq!(lamp.shipment_date.as_deref(), Some("2026-04-12"));
}

#[test]
fn parse_amazon_csv_multi_item_groups_by_shipment() {
    let text = read_fixture();
    let orders = parse_amazon_csv(&text).unwrap();
    // Notebook + pens — same order_id + same shipment_date → one grouped row.
    let office_order = orders.iter()
        .find(|o| o.order_id == "100-0000001-0000001")
        .expect("office order missing");
    assert_eq!(office_order.items.len(), 2);
    assert_eq!(office_order.shipment_total, "25.00",
        "shipment_total must equal sum of items (20.00 + 5.00)");
    // Verify individual items preserved
    let titles: Vec<&str> = office_order.items.iter().map(|i| i.title.as_str()).collect();
    assert!(titles.contains(&"Sample Notebook"));
    assert!(titles.contains(&"Sample Pens"));
}

#[test]
fn parse_amazon_csv_strips_pii() {
    // The CSV contains shipping address, buyer name, email, city/state/zip.
    // None of these must appear in the parsed structure (serialize to JSON
    // and grep — the contract is: these fields are never persisted).
    let text = read_fixture();
    let orders = parse_amazon_csv(&text).unwrap();
    let json = serde_json::to_string(&orders).unwrap();

    for pii in [
        "Sample Family",
        "1 Example Way",
        "Sampleton",
        "99999",
        "family@example.com",
    ] {
        assert!(!json.contains(pii),
            "PII leak: {pii:?} must not appear in serialized orders");
    }
}

#[test]
fn parse_amazon_csv_handles_missing_shipment_date_uses_order_date() {
    // Sample Mug — not shipped yet, shipment_date is blank.
    let text = read_fixture();
    let orders = parse_amazon_csv(&text).unwrap();
    let pending = orders.iter()
        .find(|o| o.order_id == "100-0000003-0000003")
        .expect("pending order missing");
    assert!(pending.shipment_date.is_none());
    assert_eq!(pending.order_date, "2026-04-18");
    assert_eq!(pending.shipment_total, "10.00");
}

#[test]
fn parse_amazon_csv_skips_cancelled_orders() {
    let text = read_fixture();
    let orders = parse_amazon_csv(&text).unwrap();
    // Cancelled order must not appear.
    let has_cancelled = orders.iter().any(|o| o.order_id == "100-0000004-0000004");
    assert!(!has_cancelled, "Cancelled orders must be skipped in v1");
}

// ── Sidecar ──────────────────────────────────────────────────────────────────

fn make_tempdir() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn order(id: &str, ship: &str, items: Vec<(&str, &str, u32, &str)>, total: &str) -> AmazonOrder {
    AmazonOrder {
        order_id:       id.to_string(),
        order_date:     ship.to_string(),
        shipment_date:  Some(ship.to_string()),
        items: items.into_iter().map(|(title, cat, qty, amt)| AmazonOrderItem {
            title:      title.to_string(),
            category:   cat.to_string(),
            quantity:   Some(qty),
            item_total: amt.to_string(),
        }).collect(),
        shipment_total: total.to_string(),
        status:         "Shipped".to_string(),
    }
}

#[test]
fn append_amazon_orders_dedups_by_order_id_and_shipment_date() {
    let tmp = make_tempdir();
    let dir = tmp.path();

    let o1 = order("ABC-1", "2026-04-15", vec![("Thing", "Home", 1, "10.00")], "10.00");
    let o2 = order("ABC-2", "2026-04-16", vec![("Other", "Home", 1, "20.00")], "20.00");
    // Same order_id + shipment_date as o1 but different items — must be deduped.
    let o1_dup = order("ABC-1", "2026-04-15",
        vec![("Different Title", "Different", 1, "10.00")], "10.00");

    // First append: both go in.
    let n1 = append_amazon_orders(dir, &[o1.clone(), o2.clone()]).unwrap();
    assert_eq!(n1, 2);

    // Second append: o1_dup deduped; no-ops return 0.
    let n2 = append_amazon_orders(dir, &[o1_dup, o2.clone()]).unwrap();
    assert_eq!(n2, 0, "both were already stored by key");

    let read = read_amazon_orders(dir).unwrap();
    assert_eq!(read.len(), 2, "only the two unique (id, shipment_date) rows must remain");
}

#[test]
fn read_amazon_orders_empty_when_no_sidecar() {
    let tmp = make_tempdir();
    let orders = read_amazon_orders(tmp.path()).unwrap();
    assert!(orders.is_empty());
}

// ── Matching ─────────────────────────────────────────────────────────────────

fn basic_orders() -> Vec<AmazonOrder> {
    vec![
        order("O-1", "2026-04-17", vec![("Item A", "Home", 1, "25.00")], "25.00"),
        order("O-2", "2026-04-12", vec![("Item B", "Electronics", 1, "15.00")], "15.00"),
        order("O-3", "2026-04-17", vec![("Item C", "Home", 1, "25.00")], "25.00"), // same day, same amt
        order("O-4", "2026-03-01", vec![("Item D", "Home", 1, "95.00")], "95.00"), // way off
    ]
}

#[test]
fn find_matches_within_three_days_exact_amount() {
    let orders = basic_orders();
    // Charge on 2026-04-18 for $25.00 — O-1 shipped 2026-04-17 (delta=1)
    let matches = find_matches(&orders, "2026-04-18", dec!(25.00));
    let ids: Vec<&str> = matches.iter().map(|o| o.order_id.as_str()).collect();
    assert!(ids.contains(&"O-1"));
    assert!(ids.contains(&"O-3"));
    assert_eq!(matches.len(), 2);
}

#[test]
fn find_matches_different_amount_returns_empty() {
    let orders = basic_orders();
    // No $90.00 shipment near 2026-04-18.
    let matches = find_matches(&orders, "2026-04-18", dec!(90.00));
    assert_eq!(matches.len(), 0);
}

#[test]
fn find_matches_beyond_three_days_returns_empty() {
    let orders = basic_orders();
    // $25.00 shipped 2026-04-17, charge on 2026-04-22 — delta=5, outside window.
    let matches = find_matches(&orders, "2026-04-22", dec!(25.00));
    assert_eq!(matches.len(), 0);
}

#[test]
fn find_matches_multiple_same_day_returns_all() {
    let orders = basic_orders();
    // Exact date match 2026-04-17; two shipments with amount 25.00 → both returned.
    let matches = find_matches(&orders, "2026-04-17", dec!(25.00));
    assert_eq!(matches.len(), 2);
}

#[test]
fn find_matches_handles_negative_tx_amount() {
    // Transactions from the card side have negative amounts (outflow).
    // find_matches must compare by absolute value.
    let orders = basic_orders();
    let matches = find_matches(&orders, "2026-04-18", dec!(-25.00));
    assert_eq!(matches.len(), 2);
}

#[test]
fn find_matches_within_one_dollar_tolerance() {
    // Order is $25.00; a charge of $24.99 (made-up amount: one cent off from promo/tax
    // rounding) must still match.
    let orders = basic_orders();
    let matches = find_matches(&orders, "2026-04-18", dec!(24.99)); // made-up amount
    assert_eq!(matches.len(), 2, "one-cent difference must still match");
}

#[test]
fn find_matches_at_exact_one_dollar_boundary_matches() {
    // Order is $25.00; a charge of $26.00 (made-up amount) is exactly $1.00 away — tolerance
    // is inclusive.
    let orders = basic_orders();
    let matches = find_matches(&orders, "2026-04-18", dec!(26.00)); // made-up amount
    assert_eq!(matches.len(), 2, "exactly $1.00 away must match (inclusive)");
}

#[test]
fn find_matches_beyond_one_dollar_tolerance_returns_empty() {
    // Order is $25.00; a charge of $26.01 is $1.01 away (made-up amount) — just outside the
    // tolerance, must not match.
    let orders = basic_orders();
    let matches = find_matches(&orders, "2026-04-18", dec!(26.01)); // made-up amount
    assert_eq!(matches.len(), 0, "$1.01 away must not match"); // made-up amount
}

// ── GleanStore integration ───────────────────────────────────────────────────

/// Copy fixture journal+config into a temp data_dir (no CSV needed for these tests).
fn setup_store_dir() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    let fixture_dir = Path::new("tests/sample");
    for entry in walkdir::WalkDir::new(fixture_dir).min_depth(1).max_depth(1) {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy();
        if name.ends_with(".journal") || name.ends_with(".toml") {
            fs::copy(entry.path(), data_dir.join(&*name)).unwrap();
        }
    }
    (tmp, data_dir)
}

#[test]
fn import_amazon_orders_store_method() {
    let (_tmp, data_dir) = setup_store_dir();
    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    // Import the Amazon CSV fixture (copy into temp first so we don't depend
    // on cwd-relative paths across crates).
    let csv_src = Path::new(FIXTURE_CSV);
    let csv_dest = data_dir.join("orders.csv");
    fs::copy(csv_src, &csv_dest).unwrap();

    let added = store.import_amazon_orders(&csv_dest).unwrap();
    assert!(added > 0, "CSV must yield new orders");

    // Re-importing the same file is a no-op (dedup on order_id + shipment_date).
    let added2 = store.import_amazon_orders(&csv_dest).unwrap();
    assert_eq!(added2, 0, "re-import must be idempotent");

    // Sidecar lives under <journal_dir>/.glean/
    let sidecar = data_dir.canonicalize().unwrap()
        .join(".glean").join("amazon_orders.jsonl");
    assert!(sidecar.exists(), "sidecar must be created");

    let stored = store.list_amazon_orders().unwrap();
    assert_eq!(stored.len(), added);
}

#[test]
fn find_amazon_matches_by_tx_id() {
    // Build a temp data_dir with a journal containing one known tx, then
    // ingest Amazon orders that match it.
    let (_tmp, data_dir) = setup_store_dir();

    // Write a journal with one charge: 2026-04-18, $25.00 on AMZN Mktp.
    let tx_id = "11111111-2222-3333-4444-555555555555";
    let journal_dir = data_dir.join("2026");
    fs::create_dir_all(&journal_dir).unwrap();
    let journal_text = format!(
        "2026-04-18 ! AMZN Mktp US*XY2AB\n    \
         ; glean-id: {tx_id}\n    \
         expenses:uncategorized    $25.00\n    \
         liabilities:credit:amex  $-25.00\n",
    );
    fs::write(journal_dir.join("04-april.journal"), journal_text).unwrap();

    let mut store = GleanStore::from_dir(&data_dir).unwrap();

    // Import the Amazon CSV — fixture has $25.00 on 2026-04-17 shipment.
    let csv_src = Path::new(FIXTURE_CSV);
    let csv_dest = data_dir.join("orders.csv");
    fs::copy(csv_src, &csv_dest).unwrap();
    store.import_amazon_orders(&csv_dest).unwrap();

    let matches = store.find_amazon_matches(tx_id).unwrap();
    assert!(!matches.is_empty(),
        "must find at least the office shipment ($25.00 on 2026-04-17, within ±3 days)");
    // One of the matches should include the office order.
    let has_office_order = matches.iter().any(|o| o.order_id == "100-0000001-0000001");
    assert!(has_office_order);
}

#[test]
fn find_amazon_matches_unknown_tx_errors() {
    let (_tmp, data_dir) = setup_store_dir();
    let store = GleanStore::from_dir(&data_dir).unwrap();
    let err = store.find_amazon_matches("00000000-0000-0000-0000-000000000000").unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(msg.contains("not found"), "expected NotFound, got: {msg}");
}

// ── refund matching window ──────────────────────────────────────────────────

#[test]
fn find_matches_in_window_widens_for_refunds() {
    // Order shipped 2026-01-10; a refund/credit posts 41 days later (2026-02-20)
    // — a real Amazon return cadence, well outside the ±3-day charge window.
    let orders = vec![
        order("O-R", "2026-01-10", vec![("Returned lamp", "Home", 1, "60.00")], "60.00"),
    ];
    // The charge window (±3 days) cannot reach a 41-day-old order.
    assert!(find_matches_in_window(&orders, "2026-02-20", dec!(-60.00), 3).is_empty());
    // The refund window (120 days) reaches it; amount matched by absolute value.
    let hits = find_matches_in_window(&orders, "2026-02-20", dec!(-60.00), 120);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].order_id, "O-R");
}

#[test]
fn find_matches_default_window_unchanged() {
    // find_matches stays at ±3 days (charge behavior) — delegates to the
    // windowed form with the narrow window.
    let orders = vec![
        order("O-1", "2026-01-10", vec![("Thing", "Home", 1, "60.00")], "60.00"),
    ];
    assert!(find_matches(&orders, "2026-02-20", dec!(60.00)).is_empty());
    assert_eq!(find_matches(&orders, "2026-01-11", dec!(60.00)).len(), 1);
}

// ─── Report `B:B-18` — a quantity that will not parse is absent, not 1 ────────
//
// `parse::<u32>().unwrap_or(1)` turned a blank cell, `1.0`, `-1` or `2 pcs`
// into a confident `1`. The sidecar is reference data a user reads while
// reviewing an opaque `AMZN Mktp US*XY2AB` charge; a fabricated quantity of 1
// beside a $10.00 item total is indistinguishable from a real one. It is now
// `Option<u32>`, serialized as `null`.

const QUANTITY_CSV: &str = "\
Order Date,Order ID,Title,Category,Quantity,Item Total,Order Status,Shipment Date
2026-04-02,111-0000006-0000001,Qty junk,Home,2 pcs,10.00,Shipped,2026-04-03
2026-04-02,111-0000006-0000002,Qty blank,Home,,10.00,Shipped,2026-04-03
2026-04-02,111-0000006-0000003,Qty decimal,Home,1.0,10.00,Shipped,2026-04-03
2026-04-02,111-0000006-0000004,Qty negative,Home,-1,10.00,Shipped,2026-04-03
2026-04-02,111-0000006-0000005,Qty real,Home,3,10.00,Shipped,2026-04-03
";

#[test]
fn b_18_unparseable_quantity_is_absent_not_a_fabricated_one() {
    let orders = parse_amazon_csv(QUANTITY_CSV).unwrap();
    let item_of = |id: &str| {
        orders.iter()
            .find(|o| o.order_id == id)
            .unwrap_or_else(|| panic!("order {id} missing"))
            .items[0]
            .clone()
    };

    for (id, label) in [
        ("111-0000006-0000001", "2 pcs"),
        ("111-0000006-0000002", "(blank)"),
        ("111-0000006-0000003", "1.0"),
        ("111-0000006-0000004", "-1"),
    ] {
        assert_eq!(
            item_of(id).quantity, None,
            "Quantity {label:?} does not parse as a count and must not become 1",
        );
    }

    assert_eq!(item_of("111-0000006-0000005").quantity, Some(3),
        "a real quantity is still read");
}

#[test]
fn b_18_absent_quantity_serializes_as_null() {
    let orders = parse_amazon_csv(QUANTITY_CSV).unwrap();
    let junk = orders.iter()
        .find(|o| o.order_id == "111-0000006-0000001")
        .expect("junk-quantity order missing");
    let json = serde_json::to_string(junk).unwrap();
    assert!(json.contains(r#""quantity":null"#),
        "the sidecar must render an unknown quantity as null, got: {json}");
}

// ─── Report `B:B-13` — two pending shipments of one order both survive ────────
//
// `parse_amazon_csv` groups rows by `(order_id, shipment_date OR order_date)`,
// so two shipments of one order are two groups. `append_amazon_orders` deduped
// by `(order_id, shipment_date)` — and while both shipments are pending that
// second component is `None` for both, so the second group was dropped, and
// dropped *permanently*: re-running the import could never add it, the key was
// already in the file. The dedup key is now the grouping key.

/// A still-pending shipment: `shipment_date` is `None`, `order_date` is what
/// distinguishes it.
fn pending_order(id: &str, order_date: &str, title: &str, total: &str) -> AmazonOrder {
    AmazonOrder {
        order_id:      id.to_string(),
        order_date:    order_date.to_string(),
        shipment_date: None,
        items: vec![AmazonOrderItem {
            title:      title.to_string(),
            category:   "Home".to_string(),
            quantity:   Some(1),
            item_total: total.to_string(),
        }],
        shipment_total: total.to_string(),
        status:         "Shipped".to_string(),
    }
}

#[test]
fn b_13_two_pending_shipments_of_one_order_both_reach_the_sidecar() {
    let tmp = make_tempdir();
    let dir = tmp.path();

    let a = pending_order("111-0000007-0000007", "2026-04-05", "Pending A", "11.00"); // made-up amount
    let b = pending_order("111-0000007-0000007", "2026-04-09", "Pending B", "22.00"); // made-up amount

    let n = append_amazon_orders(dir, &[a, b]).unwrap();
    assert_eq!(n, 2, "both pending shipments of the order are new");

    let stored = read_amazon_orders(dir).unwrap();
    assert_eq!(stored.len(), 2);
    let titles: Vec<&str> = stored.iter().map(|o| o.items[0].title.as_str()).collect();
    assert!(titles.contains(&"Pending A") && titles.contains(&"Pending B"),
        "the second shipment must not be dropped, got {titles:?}");
}

#[test]
fn b_13_a_pending_shipment_is_still_deduped_against_itself() {
    let tmp = make_tempdir();
    let dir = tmp.path();

    let a = pending_order("111-0000007-0000007", "2026-04-05", "Pending A", "11.00"); // made-up amount
    assert_eq!(append_amazon_orders(dir, std::slice::from_ref(&a)).unwrap(), 1);
    assert_eq!(append_amazon_orders(dir, &[a]).unwrap(), 0,
        "re-importing the same pending shipment must still be a no-op");
    assert_eq!(read_amazon_orders(dir).unwrap().len(), 1);
}

#[test]
fn b_13_end_to_end_two_pending_shipments_parse_and_append() {
    // The report's repro, as a file.
    let csv = "\
Order Date,Order ID,Title,Category,Quantity,Item Total,Order Status,Shipment Date
2026-04-05,111-0000007-0000007,Pending A,Home,1,10.00,Shipped,
2026-04-09,111-0000007-0000007,Pending B,Home,1,20.00,Shipped,
";
    let orders = parse_amazon_csv(csv).unwrap();
    assert_eq!(orders.len(), 2, "the parser already sees two shipments");

    let tmp = make_tempdir();
    assert_eq!(append_amazon_orders(tmp.path(), &orders).unwrap(), 2,
        "and the sidecar must keep both");
}
