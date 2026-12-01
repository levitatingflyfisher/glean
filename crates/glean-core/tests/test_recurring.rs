//! Phase 5a — recurring / scheduled transactions.
//!
//! Covers the pure-date occurrence engine (`next_occurrences` / `upcoming`),
//! the `[[recurring]]` TOML round-trip through `GleanStore`, and the
//! materialization flow that writes a `!` hledger transaction and rebuilds
//! the cache.

use chrono::NaiveDate;
use glean_core::error::GleanError;
use glean_core::models::config::RecurrenceRule;
use glean_core::recurring::{next_occurrences, upcoming};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use std::fs;
use std::str::FromStr;
use tempfile::tempdir;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn base_toml() -> &'static str {
    r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#
}

fn monthly_rule(name: &str) -> RecurrenceRule {
    RecurrenceRule {
        name: name.into(),
        amount: "15.50".into(),
        cadence: "monthly".into(),
        day_of_month: Some(5),
        day_of_week: None,
        offset_account: "liabilities:credit:chase-sapphire:joint".into(),
        category: "expenses:subscriptions".into(),
        start_date: "2026-01-05".into(),
        end_date: None,
    }
}

// ── next_occurrences ─────────────────────────────────────────────────────────

#[test]
fn next_occurrences_monthly_enumerates_each_month() {
    let rule = monthly_rule("Streamco");
    let got = next_occurrences(&rule, d("2026-04-10"));
    assert_eq!(
        got,
        vec![d("2026-01-05"), d("2026-02-05"), d("2026-03-05"), d("2026-04-05")]
    );
}

#[test]
fn next_occurrences_monthly_day_31_clamps_to_last_day_of_month() {
    // Rule fires on the 31st; February has only 28 days in 2026.
    let rule = RecurrenceRule {
        name: "Rent".into(),
        amount: "2000.00".into(),
        cadence: "monthly".into(),
        day_of_month: Some(31),
        day_of_week: None,
        offset_account: "assets:checking".into(),
        category: "expenses:rent".into(),
        start_date: "2026-01-31".into(),
        end_date: None,
    };
    let got = next_occurrences(&rule, d("2026-04-30"));
    assert_eq!(
        got,
        vec![
            d("2026-01-31"),
            d("2026-02-28"), // clamp to short-month last day
            d("2026-03-31"),
            d("2026-04-30"), // clamp to last day of April (30)
        ]
    );
}

#[test]
fn next_occurrences_weekly_enumerates_matching_weekday() {
    // start_date 2026-01-05 is a Monday.
    let rule = RecurrenceRule {
        name: "Weekly".into(),
        amount: "25.00".into(),
        cadence: "weekly".into(),
        day_of_month: None,
        day_of_week: Some("mon".into()),
        offset_account: "assets:checking".into(),
        category: "expenses:misc".into(),
        start_date: "2026-01-05".into(),
        end_date: None,
    };
    let got = next_occurrences(&rule, d("2026-02-01"));
    assert_eq!(
        got,
        vec![
            d("2026-01-05"),
            d("2026-01-12"),
            d("2026-01-19"),
            d("2026-01-26"),
        ]
    );
}

#[test]
fn next_occurrences_biweekly_steps_14_days() {
    let rule = RecurrenceRule {
        name: "Payday".into(),
        amount: "2500.00".into(),
        cadence: "biweekly".into(),
        day_of_month: None,
        day_of_week: Some("fri".into()),
        offset_account: "assets:checking".into(),
        category: "income:salary".into(),
        start_date: "2026-01-02".into(), // Friday
        end_date: None,
    };
    let got = next_occurrences(&rule, d("2026-03-01"));
    assert_eq!(
        got,
        vec![
            d("2026-01-02"),
            d("2026-01-16"),
            d("2026-01-30"),
            d("2026-02-13"),
            d("2026-02-27"),
        ]
    );
}

#[test]
fn next_occurrences_yearly_enumerates_year_by_year() {
    let rule = RecurrenceRule {
        name: "Annual".into(),
        amount: "95.00".into(),
        cadence: "yearly".into(),
        day_of_month: Some(5),
        day_of_week: None,
        offset_account: "assets:checking".into(),
        category: "expenses:subscriptions".into(),
        start_date: "2024-06-05".into(),
        end_date: None,
    };
    let got = next_occurrences(&rule, d("2026-12-31"));
    assert_eq!(got, vec![d("2024-06-05"), d("2025-06-05"), d("2026-06-05")]);
}

#[test]
fn next_occurrences_respects_end_date() {
    let mut rule = monthly_rule("Streamco");
    rule.end_date = Some("2026-03-15".into());
    let got = next_occurrences(&rule, d("2026-12-31"));
    assert_eq!(got, vec![d("2026-01-05"), d("2026-02-05"), d("2026-03-05")]);
}

// ── upcoming ─────────────────────────────────────────────────────────────────

#[test]
fn upcoming_filters_to_window() {
    let rules = vec![monthly_rule("Streamco")];
    let got = upcoming(&rules, d("2026-03-01"), 40);
    // Window = [2026-03-01, 2026-04-10] → two occurrences at 03-05 and 04-05.
    let dates: Vec<_> = got.iter().map(|o| o.date).collect();
    assert_eq!(dates, vec![d("2026-03-05"), d("2026-04-05")]);
    assert_eq!(got[0].rule_name, "Streamco");
    assert_eq!(got[0].amount, Decimal::from_str("15.50").unwrap());
    assert_eq!(got[0].category, "expenses:subscriptions");
    assert_eq!(
        got[0].offset_account,
        "liabilities:credit:chase-sapphire:joint"
    );
}

#[test]
fn upcoming_empty_rules_is_empty() {
    let got = upcoming(&[], d("2026-03-01"), 30);
    assert!(got.is_empty());
}

// ── Store round-trip ─────────────────────────────────────────────────────────

fn setup_store_dir() -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), base_toml()).unwrap();
    dir
}

#[test]
fn store_add_list_recurrence_roundtrips_through_toml() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    assert!(store.list_recurrences().is_empty());

    store.add_recurrence(monthly_rule("Streamco")).unwrap();

    // In-memory
    let all = store.list_recurrences();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "Streamco");

    // On disk — reopen from TOML to prove the write stuck.
    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(reopened.list_recurrences().len(), 1);
    assert_eq!(reopened.list_recurrences()[0].amount, "15.50");
}

#[test]
fn store_add_recurrence_rejects_duplicate_name() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Streamco")).unwrap();

    let err = store.add_recurrence(monthly_rule("Streamco")).unwrap_err();
    assert!(
        matches!(err, GleanError::ConfigError(_) | GleanError::ValidationError(_)),
        "want Config/ValidationError, got {err:?}"
    );
}

#[test]
fn store_add_recurrence_rejects_invalid_cadence() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let mut bad = monthly_rule("Streamco");
    bad.cadence = "annually".into(); // not a supported cadence
    let err = store.add_recurrence(bad).unwrap_err();
    assert!(
        matches!(err, GleanError::ConfigError(_) | GleanError::ValidationError(_)),
        "want Config/ValidationError, got {err:?}"
    );
}

#[test]
fn store_add_recurrence_rejects_weekly_without_day_of_week() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    let bad = RecurrenceRule {
        name: "W".into(),
        amount: "10.00".into(),
        cadence: "weekly".into(),
        day_of_month: None,
        day_of_week: None, // missing
        offset_account: "assets:checking".into(),
        category: "expenses:misc".into(),
        start_date: "2026-01-05".into(),
        end_date: None,
    };
    let err = store.add_recurrence(bad).unwrap_err();
    assert!(
        matches!(err, GleanError::ConfigError(_) | GleanError::ValidationError(_)),
        "want Config/ValidationError, got {err:?}"
    );
}

#[test]
fn store_update_recurrence_changes_fields_on_disk() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Streamco")).unwrap();

    let mut updated = monthly_rule("Streamco");
    updated.amount = "20.50".into();
    store.update_recurrence("Streamco", updated).unwrap();

    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(reopened.list_recurrences()[0].amount, "20.50");
}

#[test]
fn store_delete_recurrence_removes_from_disk() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Streamco")).unwrap();
    store.add_recurrence(monthly_rule("Tunebox")).unwrap();

    store.delete_recurrence("Streamco").unwrap();

    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    let names: Vec<_> = reopened
        .list_recurrences()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, vec!["Tunebox".to_string()]);
}

// ── materialize_recurrence ───────────────────────────────────────────────────

#[test]
fn materialize_writes_hledger_transaction_and_cache_picks_it_up() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Streamco")).unwrap();

    let date = d("2026-03-05");
    let id = store.materialize_recurrence("Streamco", date).unwrap();

    // File landed at <journal_dir>/2026/03-march.journal
    let journal_path = dir.path().join("2026").join("03-march.journal");
    assert!(journal_path.exists(), "expected {journal_path:?}");

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(text.contains("2026-03-05 ! Streamco"), "header missing:\n{text}");
    assert!(text.contains(&format!("glean-id: {id}")), "id tag missing:\n{text}");
    assert!(
        text.contains("glean-recurrence: Streamco"),
        "recurrence tag missing:\n{text}"
    );
    assert!(
        text.contains("glean-recurrence-date: 2026-03-05"),
        "recurrence-date tag missing:\n{text}"
    );
    // Postings: category positive, offset negative.
    assert!(
        text.contains("expenses:subscriptions")
            && text.contains("$15.50"),
        "category posting missing:\n{text}"
    );
    assert!(
        text.contains("liabilities:credit:chase-sapphire:joint")
            && text.contains("-$15.50"),
        "offset posting missing:\n{text}"
    );

    // Cache sees the `!` transaction (unreviewed) by fetching unreviewed.
    let unreviewed = store.unreviewed_transactions(None, None).unwrap();
    assert!(
        unreviewed.iter().any(|t| t.id == id),
        "materialized transaction not visible via unreviewed_transactions"
    );
}

#[test]
fn materialize_is_idempotent_per_rule_and_date() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Streamco")).unwrap();

    let date = d("2026-03-05");
    let id1 = store.materialize_recurrence("Streamco", date).unwrap();
    let id2 = store.materialize_recurrence("Streamco", date).unwrap();
    assert_eq!(
        id1, id2,
        "second materialize must return the existing UUID, not a new one"
    );

    // And the journal file should have exactly one occurrence of the id.
    let journal_path = dir.path().join("2026").join("03-march.journal");
    let text = fs::read_to_string(&journal_path).unwrap();
    let hits = text.matches(&format!("glean-id: {id1}")).count();
    assert_eq!(hits, 1, "idempotent write must not duplicate:\n{text}");
}

#[test]
fn upcoming_recurrences_surfaces_configured_rules() {
    let dir = setup_store_dir();
    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    // Rule that fires every month from a year ago — at least one occurrence
    // should sit in the next 40 days.
    let mut rule = monthly_rule("Streamco");
    // Use today's day-of-month to guarantee a hit in the next 40 days.
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    rule.day_of_month = Some(today.day().min(28));
    rule.start_date = format!("{}-{:02}-{:02}", today.year() - 1, 1, today.day().min(28));
    store.add_recurrence(rule).unwrap();

    let got = store.upcoming_recurrences(40);
    assert!(
        !got.is_empty(),
        "expected at least one upcoming occurrence, got none"
    );
    assert!(got.iter().all(|o| o.rule_name == "Streamco"));
}

// ── A-STORE-1b: materialising into a journal that does not end in `\n` ──────

/// `append_to_journal` concatenated the new transaction onto whatever was
/// already in the file with no separator handling, so a month journal whose
/// last byte was not a newline had the recurrence header glued onto its last
/// posting: `    equity:opening  -$100.002026-03-05 ! Netflix`. The file then
/// parsed nowhere — not in glean, not in hledger — and every later command in
/// that data directory failed. Same class as `A:A-STORE-1` (the importer's
/// append, fixed in `importer/writer.rs`); report id `A:A-STORE-1b`.
#[test]
fn a_store_1b_materialize_into_a_journal_without_a_trailing_newline() {
    let dir = setup_store_dir();
    let journal_path = dir.path().join("2026").join("03-march.journal");
    fs::create_dir_all(journal_path.parent().unwrap()).unwrap();
    // Hand-authored month journal whose last byte is NOT a newline.
    let existing = "2026-03-01 * Opening Balance\n    \
; glean-id: 99999999-9999-4999-b999-999999999999\n    \
assets:checking                              $100.00\n    \
equity:opening                              -$100.00";
    fs::write(&journal_path, existing).unwrap();

    let mut store = GleanStore::from_dir(dir.path()).unwrap();
    store.add_recurrence(monthly_rule("Netflix")).unwrap();
    let id = store.materialize_recurrence("Netflix", d("2026-03-05")).unwrap();

    let text = fs::read_to_string(&journal_path).unwrap();
    assert!(
        text.contains("    equity:opening                              -$100.00\n"),
        "the pre-existing posting must survive intact:\n{text}"
    );
    assert!(
        text.contains("\n\n2026-03-05 ! Netflix"),
        "the new transaction starts its own block, one blank line down:\n{text}"
    );

    // The real proof: reopen the directory and see both transactions.
    let reopened = GleanStore::from_dir(dir.path()).unwrap();
    let all = reopened.export_transactions(Some(2026), Some(3)).unwrap();
    assert_eq!(all.len(), 2, "both transactions must re-parse:\n{text}");
    assert!(all.iter().any(|t| t.id == id), "the materialized transaction is one of them");
}

// ── C-14: an unparseable end_date must fail closed ─────────────────────────

#[test]
fn c_14_an_unparseable_end_date_yields_no_occurrences() {
    // Report C:C-14. `Err(_) => horizon` treated a typo'd month as "no end", so
    // a rule glean's own validator rejects fired forever — and
    // `materialize_recurrence` would have written those phantom occurrences into
    // the journal. An unparseable `start_date` already yields nothing; the two
    // branches now agree.
    let mut rule = monthly_rule("Netflix");
    rule.end_date = Some("2026-13-01".into());

    assert!(
        rule.validate().is_err(),
        "precondition: glean's own validator rejects this rule"
    );
    assert_eq!(
        next_occurrences(&rule, d("2026-12-31")),
        Vec::<NaiveDate>::new(),
        "an unparseable end_date must yield no occurrences, not run forever"
    );
    assert!(
        upcoming(std::slice::from_ref(&rule), d("2026-03-01"), 60).is_empty(),
        "and nothing must reach the upcoming window either"
    );
}

#[test]
fn c_14_a_valid_end_date_still_bounds_the_rule() {
    // Control: the correctly-ended rule keeps behaving as before.
    let mut rule = monthly_rule("Netflix");
    rule.end_date = Some("2026-02-28".into());
    assert_eq!(
        next_occurrences(&rule, d("2026-12-31")),
        vec![d("2026-01-05"), d("2026-02-05")]
    );
}
