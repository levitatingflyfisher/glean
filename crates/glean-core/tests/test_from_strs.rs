//! Tests for the filesystem-free constructor `GleanStore::from_journal_strs`,
//! which powers the wasm read-only viewer. These assert that a store built
//! from *strings* produces the same report figures as the hand-computed
//! ground truth (and, by extension, the same numbers the file-based
//! `from_dir` path produces from the identical fixture text).

use glean_core::store::GleanStore;
use rust_decimal_macros::dec;

/// A minimal, unambiguous journal that isolates the constructor from the
/// larger fixture: one paycheck (+1000 income) and one grocery run (+200
/// expense). No accounts.journal — every account defaults to
/// budgeted/trackable via COALESCE.
const TINY_JOURNAL: &str = "\
2026-01-15 * Paycheck
    ; glean-id: 00000000-0000-4000-a000-0000000000a1
    assets:checking     $1000.00
    income:salary      -$1000.00

2026-01-20 * Groceries
    ; glean-id: 00000000-0000-4000-a000-0000000000a2
    expenses:food:groceries   $200.00
    assets:checking          -$200.00
";

#[test]
fn tiny_journal_five_numbers_hand_computed() {
    let store = GleanStore::from_journal_strs(TINY_JOURNAL, "").expect("build store");
    let n = store.five_numbers(2026, 1).expect("five numbers");

    assert_eq!(n.total_income, dec!(1000.00), "income");
    assert_eq!(n.total_expenses, dec!(200.00), "expenses");
    assert_eq!(n.net_cash_flow, dec!(800.00), "net cash flow");
    assert_eq!(n.savings_rate, dec!(0.8000), "savings rate");
    // Net worth = all-time assets + liabilities (trackable): checking 1000-200.
    assert_eq!(n.net_worth, dec!(800.00), "net worth");
}

#[test]
fn tiny_journal_category_spending() {
    let store = GleanStore::from_journal_strs(TINY_JOURNAL, "").expect("build store");
    let cats = store.category_spending(2026, 1).expect("category spending");
    assert_eq!(cats, vec![("expenses:food".to_string(), dec!(200.00))]);
}

// ── Full-fixture parity: the strings are the exact bytes of the shipped
// test fixtures, so these numbers must match what `from_dir` computes and
// what the CLI's `glean status` prints. ──────────────────────────────────

const FIXTURE_JOURNAL: &str = include_str!("sample/simple.journal");
const FIXTURE_ACCOUNTS: &str = include_str!("sample/accounts.journal");

#[test]
fn fixture_five_numbers_match_ground_truth() {
    let store =
        GleanStore::from_journal_strs(FIXTURE_JOURNAL, FIXTURE_ACCOUNTS).expect("build store");
    let n = store.five_numbers(2026, 3).expect("five numbers");

    assert_eq!(n.total_income, dec!(4000.00), "income");
    assert_eq!(n.total_expenses, dec!(550.00), "expenses");
    assert_eq!(n.net_cash_flow, dec!(3450.00), "net cash flow");
    assert_eq!(n.savings_rate, dec!(0.8625), "savings rate");
    assert_eq!(n.net_worth, dec!(3450.00), "net worth");
}

#[test]
fn fixture_category_spending_match_ground_truth() {
    let store =
        GleanStore::from_journal_strs(FIXTURE_JOURNAL, FIXTURE_ACCOUNTS).expect("build store");
    let cats = store.category_spending(2026, 3).expect("category spending");
    assert_eq!(
        cats,
        vec![
            ("expenses:giving".to_string(), dec!(400.00)),
            ("expenses:food".to_string(), dec!(150.00)),
        ]
    );
}

/// The account flags are load-bearing: `assets:retirement:sample-401k` is
/// declared `is_budgeted: false, is_trackable: true`. Dropping the accounts
/// string must NOT change five-numbers here, because the only non-default
/// flag (`is_budgeted:false` on the 401k) affects *expense* budgeting, and
/// the 401k is an asset — so the numbers are identical with or without
/// accounts. This documents that empty-accounts is handled gracefully.
#[test]
fn fixture_empty_accounts_is_graceful() {
    let store = GleanStore::from_journal_strs(FIXTURE_JOURNAL, "").expect("build store");
    let n = store.five_numbers(2026, 3).expect("five numbers");
    assert_eq!(n.total_income, dec!(4000.00));
    assert_eq!(n.total_expenses, dec!(550.00));
    assert_eq!(n.net_worth, dec!(3450.00));
}

/// A hand-written hledger journal with NO `glean-id` comments forces the
/// parser down its `Uuid::new_v4()` path (journal.rs). This must succeed
/// natively — and is the exact path that requires a getrandom backend under
/// wasm. Kept as a regression guard for the viewer's real-world inputs.
#[test]
fn journal_without_glean_ids_builds() {
    let raw = "\
2026-02-01 * Salary
    assets:checking      $3000.00
    income:salary       -$3000.00

2026-02-03 * Rent
    expenses:housing:rent   $1500.00
    assets:checking        -$1500.00
";
    let store = GleanStore::from_journal_strs(raw, "").expect("build store");
    let n = store.five_numbers(2026, 2).expect("five numbers");
    assert_eq!(n.total_income, dec!(3000.00));
    assert_eq!(n.total_expenses, dec!(1500.00));
    assert_eq!(n.net_worth, dec!(1500.00));
    // Two transactions, each with a real (random) UUID → both cached.
    let txns = store.export_transactions(Some(2026), Some(2)).expect("export");
    assert_eq!(txns.len(), 2);
}
