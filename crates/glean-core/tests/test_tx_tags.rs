//! Spreading tags written on the transaction — its first line, or a comment
//! line before its first posting — apply to the posting they mean, the same
//! as when written there. A posting tag wins; a tag that could apply to two
//! postings is refused with a warning, never guessed.

use glean_core::scope::{Basis, Scope};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

const ACCOUNTS: &str = "\
account assets:checking
account assets:vehicle:civic
    ; glean-is-budgeted: false
account assets:vehicle:trailer
    ; glean-is-budgeted: false
";

const PAY: &str = "\
2026-01-05 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00
";

fn store(extra: &str) -> (tempfile::TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), ACCOUNTS).unwrap();
    std::fs::write(dir.path().join("2026.journal"), format!("{PAY}\n{extra}")).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn spread_expenses(s: &GleanStore) -> Decimal {
    s.five_numbers_scoped(2026, 1, &Scope::default().with_basis(Basis::Spread)).unwrap().total_expenses
}

#[test]
fn life_on_the_first_line_spreads_the_car_like_life_on_its_posting() {
    let (_a, on_line) = store(
        "2026-01-20 * Valley Auto  ; life: 8y, resale: 2400\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $12000.00\n    assets:checking  -$12000.00\n",
    );
    let (_b, on_posting) = store(
        "2026-01-20 * Valley Auto\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $12000.00  ; life: 8y, resale: 2400\n    assets:checking  -$12000.00\n",
    );
    assert_eq!(spread_expenses(&on_line), dec!(100.00), "(12000 − 2400) / 96");
    assert_eq!(spread_expenses(&on_line), spread_expenses(&on_posting));
    // hledger ends the description at `;`: the payee is the name alone.
    let tx = on_line.export_transactions(Some(2026), Some(1)).unwrap();
    assert!(tx.iter().any(|t| t.payee == "Valley Auto"), "{:?}", tx.iter().map(|t| &t.payee).collect::<Vec<_>>());
    assert!(on_line.load_warnings().unwrap().is_empty());
}

#[test]
fn a_comment_line_before_the_first_posting_is_the_transactions_own() {
    let (_d, s) = store(
        "2026-01-12 * Insurance, six months\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    ; spread: 6m\n    expenses:insurance  $1080.00\n    assets:checking  -$1080.00\n",
    );
    assert_eq!(spread_expenses(&s), dec!(180.00));
}

#[test]
fn a_posting_tag_wins_over_the_transactions() {
    let (_d, s) = store(
        "2026-01-20 * Valley Auto  ; life: 2y\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $9600.00  ; life: 8y\n    assets:checking  -$9600.00\n",
    );
    assert_eq!(spread_expenses(&s), dec!(100.00), "8y from the posting, not 2y");
    // A key the posting does not set still comes from the transaction.
    let (_e, r) = store(
        "2026-01-20 * Valley Auto  ; resale: 2400\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $12000.00  ; life: 8y\n    assets:checking  -$12000.00\n",
    );
    assert_eq!(spread_expenses(&r), dec!(100.00));
}

#[test]
fn a_tag_that_could_apply_to_two_postings_is_refused_with_a_warning() {
    let (_d, s) = store(
        "2026-01-20 * Valley Auto  ; life: 8y\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $9600.00\n    assets:vehicle:trailer  $2400.00\n    assets:checking  -$12000.00\n\n\
         2026-01-22 * Insurance  ; spread: 6m\n    ; glean-id: 10000000-0000-4000-8000-000000000003\n    expenses:insurance:auto  $600.00\n    expenses:insurance:home  $480.00\n    assets:checking  -$1080.00\n",
    );
    assert_eq!(spread_expenses(&s), dec!(1080.00), "nothing spread: the insurance counts in full, the car not at all");
    let w = s.load_warnings().unwrap();
    assert_eq!(w.len(), 2, "{w:?}");
    assert_eq!((w[0].line, w[0].payee.as_str()), (6, "Valley Auto"));
    assert!(w[0].message.contains("could apply to 2 asset postings"), "{}", w[0].message);
    assert!(w[0].message.contains("assets:vehicle:civic, assets:vehicle:trailer"));
    assert!(w[1].message.contains("`spread: 6m`") && w[1].message.contains("2 expense postings"), "{}", w[1].message);
}

#[test]
fn other_header_comments_stay_comments_not_tags() {
    let (_d, s) = store(
        "2026-01-20 * Alpine Lodge  ; trip: alps\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    expenses:travel  $300.00\n    assets:checking  -$300.00\n",
    );
    assert!(s.list_all_tags().unwrap().is_empty());
    assert_eq!(spread_expenses(&s), dec!(300.00));
}

#[test]
fn a_semicolon_in_a_payee_glean_writes_cannot_become_a_tag() {
    let (dir, mut s) = store("");
    s.add_transaction("2026-01-25".parse().unwrap(), "ACME ; life: 1m", dec!(50), "assets:checking", "expenses:shop", None).unwrap();
    // The running store reads it as the file does — before any reload.
    let live = s.export_transactions(Some(2026), Some(1)).unwrap();
    assert!(live.iter().any(|t| t.payee == "ACME , life: 1m"), "{:?}", live.iter().map(|t| &t.payee).collect::<Vec<_>>());
    let fresh = GleanStore::from_dir(dir.path()).unwrap();
    let t = fresh.export_transactions(Some(2026), Some(1)).unwrap();
    assert!(t.iter().any(|t| t.payee == "ACME , life: 1m"), "{:?}", t.iter().map(|t| &t.payee).collect::<Vec<_>>());
    assert!(fresh.list_all_tags().unwrap().is_empty());
    assert!(fresh.load_warnings().unwrap().is_empty());
}

const CAR_ON_LINE: &str = "2026-01-20 * Valley Auto  ; life:8y\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    assets:vehicle:civic  $9600.00\n    assets:checking  -$9600.00\n";

#[test]
fn a_tag_written_on_the_transaction_is_not_removed_from_the_cache_alone() {
    let (dir, mut s) = store(CAR_ON_LINE);
    let id: uuid::Uuid = "10000000-0000-4000-8000-000000000002".parse().unwrap();
    let before = std::fs::read_to_string(dir.path().join("2026.journal")).unwrap();
    let e = s.remove_tags(&[id], &["life:8y".to_string()]).unwrap_err().to_string();
    assert!(e.contains("written on the transaction itself") && e.contains("2026.journal:6"), "{e}");
    assert_eq!(std::fs::read_to_string(dir.path().join("2026.journal")).unwrap(), before, "nothing written");
    assert_eq!(spread_expenses(&s), dec!(100.00), "still spread in the running store");
}

#[test]
fn adding_a_tag_never_copies_the_transactions_tag_onto_a_posting_line() {
    let (dir, mut s) = store(CAR_ON_LINE);
    let id: uuid::Uuid = "10000000-0000-4000-8000-000000000002".parse().unwrap();
    s.add_tags(id, &["trip:move".to_string()]).unwrap();
    let text = std::fs::read_to_string(dir.path().join("2026.journal")).unwrap();
    assert_eq!(text.matches("life:8y").count(), 1, "{text}");
    assert!(text.contains("2026-01-20 * Valley Auto  ; life:8y"), "{text}");
    let fresh = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(spread_expenses(&fresh), dec!(100.00));
}

#[test]
fn spread_end_on_the_transaction_ends_a_spread_written_on_its_posting() {
    for header in ["2026-01-12 * Phone  ; spread-end: 2026-03\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n",
                   "2026-01-12 * Phone\n    ; glean-id: 10000000-0000-4000-8000-000000000002\n    ; spread-end:2026-03\n"] {
        let (_d, s) = store(&format!("{header}    expenses:phone  $1200.00  ; spread: 12m\n    assets:checking  -$1200.00\n"));
        assert_eq!(spread_expenses(&s), dec!(100.00), "{header}");
        let march = s.five_numbers_scoped(2026, 3, &Scope::default().with_basis(Basis::Spread)).unwrap().total_expenses;
        assert_eq!(march, dec!(1000.00), "{header}: the 1,200 less January and February");
        let april = s.five_numbers_scoped(2026, 4, &Scope::default().with_basis(Basis::Spread)).unwrap().total_expenses;
        assert_eq!(april, dec!(0), "{header}");
        assert!(s.load_warnings().unwrap().is_empty(), "{header}");
    }
}
