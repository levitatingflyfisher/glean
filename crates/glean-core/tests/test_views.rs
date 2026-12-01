//! Views, the Three buckets mapping and safe to spend — the plain-text
//! settings behind the Dashboard's views, and the numbers they show.

use glean_core::analytics::buckets::Bucket;
use glean_core::analytics::safe_to_spend::PaydaySource;
use glean_core::models::config::ViewConfig;
use glean_core::store::{Basis, GleanStore, Scope};
use rust_decimal_macros::dec;
use std::collections::BTreeMap;
use tempfile::TempDir;

const TOML: &str = "\
# Our household's settings — this comment must survive every write.
[tithing]
rate = 0.10   # a tenth

[[envelope]]
name = \"Groceries\"
accounts = [\"expenses:food:groceries\"]
default_monthly = \"600.00\"

[[envelope]]
name = \"Fun\"
accounts = [\"expenses:fun\"]
default_monthly = \"100.00\"

[[envelope]]
name = \"Phone\"
accounts = [\"expenses:utilities:phone\"]
default_monthly = \"50.00\"

[[recurring]]
name = \"Phone bill\"
amount = \"85.00\"
cadence = \"monthly\"
day_of_month = 21
offset_account = \"liabilities:credit:visa\"
category = \"expenses:utilities:phone\"
start_date = \"2026-01-21\"

[[recurring]]
name = \"Card autopay\"
amount = \"500.00\"
cadence = \"monthly\"
day_of_month = 15
offset_account = \"assets:checking\"
category = \"liabilities:credit:visa\"
start_date = \"2026-01-15\"
";

const JOURNAL: &str = "\
2026-09-21 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $3000.00
    income:salary  -$3000.00

2026-10-05 * Payroll
    ; glean-id: 10000000-0000-4000-8000-000000000002
    assets:checking  $3000.00
    income:salary  -$3000.00

2026-10-06 * Market
    ; glean-id: 10000000-0000-4000-8000-000000000003
    expenses:food:groceries  $162.00  ; made-up amount
    liabilities:credit:visa  -$162.00  ; made-up amount

2026-10-06 * Ward
    ; glean-id: 10000000-0000-4000-8000-000000000004
    expenses:giving:tithing  $300.00
    assets:checking  -$300.00

2026-10-07 * Hobby shop
    ; glean-id: 10000000-0000-4000-8000-000000000005
    expenses:hobbies  $40.00
    liabilities:credit:visa  -$40.00
";

fn store_with(toml: &str) -> (TempDir, GleanStore) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), toml).unwrap();
    std::fs::write(dir.path().join("2026.journal"), JOURNAL).unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    (dir, s)
}

fn view(name: &str, cards: &[&str]) -> ViewConfig {
    ViewConfig { name: name.into(), cards: cards.iter().map(|c| c.to_string()).collect(), settings: BTreeMap::new() }
}

fn d(s: &str) -> chrono::NaiveDate {
    s.parse().unwrap()
}

#[test]
fn a_saved_view_is_plain_text_survives_a_reload_keeps_the_rest_and_undoes() {
    let (dir, mut s) = store_with(TOML);
    let mut v = view("Our month", &["hero", "safe-to-spend", "flow"]);
    v.settings.insert("flow.range".into(), "12".into());
    s.save_view(v.clone(), None).unwrap();
    let text = std::fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(text.contains("[[view]]\nname = \"Our month\"\ncards = [\"hero\", \"safe-to-spend\", \"flow\"]"), "{text}");
    assert!(text.contains("# Our household's settings — this comment must survive every write."));
    assert!(text.contains("rate = 0.10   # a tenth"));
    assert!(text.contains("name = \"Card autopay\""));
    let fresh = GleanStore::from_dir(dir.path()).unwrap();
    assert_eq!(fresh.views(), &[v]);

    s.undo(None).unwrap();
    let fresh = GleanStore::from_dir(dir.path()).unwrap();
    assert!(fresh.views().is_empty(), "undo takes the view back out");
    assert_eq!(std::fs::read_to_string(dir.path().join("glean.toml")).unwrap(), TOML);
}

#[test]
fn a_view_may_not_take_a_built_in_name_or_another_views_name() {
    let (_dir, mut s) = store_with(TOML);
    assert!(s.save_view(view("Balance sheet", &["hero"]), None).is_err());
    assert!(s.save_view(view("flow", &["hero"]), None).is_err(), "case-insensitively");
    s.save_view(view("Trips", &["hero"]), None).unwrap();
    assert!(s.save_view(view("trips", &["flow"]), None).is_err());
    assert!(s.save_view(view("Empty", &[]), None).is_err());
    assert!(s.save_view(view("Odd", &["Hero Card"]), None).is_err(), "card ids are the app's own");
    // An edit may rename, and may keep its own name.
    s.save_view(view("Trips", &["flow"]), Some("Trips")).unwrap();
    s.save_view(view("Holidays", &["flow"]), Some("Trips")).unwrap();
    assert_eq!(s.views().iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), vec!["Holidays"]);
    s.delete_view("Holidays").unwrap();
    assert!(s.views().is_empty());
    assert!(s.delete_view("Holidays").is_err());
}

#[test]
fn an_unknown_card_written_by_a_newer_glean_still_opens() {
    let (_dir, s) = store_with(&format!("{TOML}\n[[view]]\nname = \"Future\"\ncards = [\"hero\", \"hologram\"]\n"));
    assert_eq!(s.views()[0].cards, vec!["hero", "hologram"]);
}

#[test]
fn buckets_split_after_tax_pay_with_giving_off_the_top_and_list_what_is_unplaced() {
    let toml = format!("{TOML}\n[buckets]\nneeds = [\"expenses:food\"]\nwants = [\"expenses:fun\"]\n");
    let (dir, mut s) = store_with(&toml);
    let months = vec!["2026-10".to_string()];
    let split = s.bucket_split(&months, &Scope::default()).unwrap();
    let m = &split.months[0];
    assert_eq!((m.after_tax, m.giving, m.base), (dec!(3000.00), dec!(300.00), dec!(2700.00)));
    assert_eq!((m.needs, m.wants), (dec!(162.00), dec!(40.00))); // made-up amount
    assert_eq!(m.savings, dec!(2498.00)); // made-up amount
    let hobbies = split.categories.iter().find(|c| c.account == "expenses:hobbies").unwrap();
    assert!(!hobbies.placed, "a new category starts in Wants and is listed until placed");
    assert_eq!(hobbies.bucket, Bucket::Wants);

    s.set_bucket("expenses:hobbies", Bucket::Needs).unwrap();
    let split = s.bucket_split(&months, &Scope::default().with_basis(Basis::Spread)).unwrap();
    assert_eq!(split.months[0].needs, dec!(202.00)); // made-up amount
    let text = std::fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(text.contains("needs = [\"expenses:food\", \"expenses:hobbies\"]"), "{text}");
    s.undo(None).unwrap();
    let fresh = GleanStore::from_dir(dir.path()).unwrap();
    assert!(!fresh.get_config().buckets.needs.contains(&"expenses:hobbies".to_string()));
}

#[test]
fn safe_to_spend_runs_to_the_paycheck_cadence_and_a_card_payment_is_no_bill() {
    let (_dir, s) = store_with(&format!("{TOML}\n[safe_to_spend]\ncushion = \"50\"\n"));
    let st = s.safe_to_spend(d("2026-10-08")).unwrap().unwrap();
    // Paid on the 21st and the 5th: every 14 days, so next on the 19th.
    assert_eq!(st.payday.date, d("2026-10-19"));
    assert_eq!(st.payday.source, PaydaySource::Cadence { every_days: 14 });
    // Everyday: Groceries and Fun (Phone has a bill drawing on it).
    assert_eq!(st.everyday.iter().map(|e| e.envelope.as_str()).collect::<Vec<_>>(), vec!["Groceries", "Fun"]);
    assert_eq!(st.pool, dec!(438.00) + dec!(100.00)); // made-up amount
    // The phone bill (21st) is after payday; the card autopay (15th) is a
    // transfer — paying the card in full is no bill.
    assert!(st.bills.is_empty(), "{:?}", st.bills);
    assert_eq!(st.safe, dec!(538.00) - dec!(50)); // made-up amount
    assert_eq!(st.days, 11);
}

#[test]
fn a_recurring_paycheck_sets_payday_and_a_bill_before_it_counts_past_its_envelope() {
    let toml = format!(
        "{TOML}\n[[recurring]]\nname = \"Pay\"\namount = \"3000.00\"\ncadence = \"monthly\"\nday_of_month = 25\noffset_account = \"assets:checking\"\ncategory = \"income:salary\"\nstart_date = \"2026-01-25\"\n"
    );
    let (_dir, s) = store_with(&toml);
    let st = s.safe_to_spend(d("2026-10-08")).unwrap().unwrap();
    assert_eq!(st.payday.source, PaydaySource::Recurring { rule: "Pay".into() });
    assert_eq!(st.payday.date, d("2026-10-25"));
    let phone = &st.bills[0];
    assert_eq!((phone.name.as_str(), phone.covered, phone.gap), ("Phone bill", dec!(50.00), dec!(35.00)));
    assert_eq!(st.safe, dec!(538.00) - dec!(35.00)); // made-up amount
}

#[test]
fn with_no_paycheck_to_go_by_it_runs_to_the_month_end_and_without_envelopes_there_is_no_number() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[[envelope]]\nname = \"Food\"\naccounts = [\"expenses:food\"]\ndefault_monthly = \"100\"\n").unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    let st = s.safe_to_spend(d("2026-10-08")).unwrap().unwrap();
    assert_eq!((st.payday.date, st.payday.source), (d("2026-11-01"), PaydaySource::MonthEnd));
    let (_d2, none) = store_with("[sync]\njournal_dir = \".\"\n");
    assert!(none.safe_to_spend(d("2026-10-08")).unwrap().is_none());
}

#[test]
fn a_bad_cushion_or_bucket_is_refused_at_load() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[safe_to_spend]\ncushion = \"lots\"\n").unwrap();
    assert!(GleanStore::from_dir(dir.path()).is_err());
    std::fs::write(dir.path().join("glean.toml"), "[buckets]\nneeds = [\"expenses: food\"]\n").unwrap();
    assert!(GleanStore::from_dir(dir.path()).is_err());
}

#[test]
fn the_balance_sheet_reads_from_the_households_side_and_tells_tracking_from_on_budget() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.path().join("accounts.journal"), "account assets:vehicle:car\n    ; glean-is-budgeted: false\n").unwrap();
    std::fs::write(dir.path().join("2026.journal"), "\
2026-01-05 * Pay
    ; glean-id: 10000000-0000-4000-8000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-06 * Card
    ; glean-id: 10000000-0000-4000-8000-000000000002
    expenses:food  $40.00
    liabilities:credit:visa  -$40.00

2026-01-20 * Car
    ; glean-id: 10000000-0000-4000-8000-000000000003
    assets:vehicle:car  $3000.00
    assets:checking  -$3000.00
").unwrap();
    let s = GleanStore::from_dir(dir.path()).unwrap();
    let rows = s.balance_sheet(d("2026-01-31")).unwrap();
    let get = |a: &str| rows.iter().find(|r| r.account == a).unwrap().clone();
    assert_eq!((get("assets:checking").amount, get("assets:checking").label, get("assets:checking").on_budget), (dec!(2000.00), "have", true));
    assert_eq!((get("liabilities:credit:visa").amount, get("liabilities:credit:visa").label), (dec!(40.00), "owe"));
    assert!(!get("assets:vehicle:car").on_budget);
    // On the 10th the car was not bought yet.
    assert!(s.balance_sheet(d("2026-01-10")).unwrap().iter().all(|r| r.account != "assets:vehicle:car"));
}

#[test]
fn changing_only_a_views_card_settings_round_trips_and_undoes() {
    let (dir, mut s) = store_with(TOML);
    let mut v = view("Ours", &["envelopes", "sheet"]);
    v.settings.insert("sheet.depth".into(), "3".into());
    s.save_view(v.clone(), None).unwrap();
    let before = std::fs::read_to_string(dir.path().join("glean.toml")).unwrap();

    // The editor changes one card's setting and adds another; nothing else.
    let mut changed = v.clone();
    changed.settings.insert("envelopes.months".into(), "3".into());
    changed.settings.insert("sheet.depth".into(), "2".into());
    s.save_view(changed.clone(), Some("Ours")).unwrap();
    let text = std::fs::read_to_string(dir.path().join("glean.toml")).unwrap();
    assert!(text.contains("settings = { \"envelopes.months\" = \"3\", \"sheet.depth\" = \"2\" }"), "{text}");
    assert_eq!(GleanStore::from_dir(dir.path()).unwrap().views(), &[changed]);

    // A setting that would break the file is refused before anything is written.
    let mut bad = v.clone();
    bad.settings.insert("register.account".into(), "assets:checking\n[evil]".into());
    assert!(s.save_view(bad, Some("Ours")).is_err());

    s.undo(None).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("glean.toml")).unwrap(), before);
    assert_eq!(GleanStore::from_dir(dir.path()).unwrap().views(), &[v]);
}
