//! `glean tag …` and the `--tag` / `--account` scope flags on report commands.
//!
//! Driven against the built binary, over a copy of glean-core's scope fixture
//! (`crates/glean-core/tests/scope_fixture`): a trip tagged `trip:alps` that
//! crosses a year boundary, with a refund, a split, a leg-only tag and a
//! non-budgeted expense sink.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn glean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glean"))
}

fn scope_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../glean-core/tests/scope_fixture")
}

/// A private copy of the scope fixture.
fn data(tmp: &Path) -> PathBuf {
    let dir = tmp.join("h");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["glean.toml", "accounts.journal", "2025.journal", "2026.journal"] {
        std::fs::copy(scope_fixture().join(f), dir.join(f)).unwrap();
    }
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    glean().arg("--dir").arg(dir).args(args).output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

// ── Regression gate: unscoped `status` is byte-identical to pre-scope ──────

#[test]
fn unscoped_status_matches_the_pre_scope_golden_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let mut got = String::new();
    for args in [
        vec!["status", "--month", "2026-01"],
        vec!["status", "--month", "2026-01", "--json"],
        vec!["status", "--month", "2025-12"],
    ] {
        let o = run(&dir, &args);
        assert!(o.status.success(), "{}", stderr(&o));
        got.push_str(&format!("$ glean {}\n", args.join(" ")));
        got.push_str(&stdout(&o));
    }
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/status_unscoped_golden.txt");
    if std::env::var_os("GLEAN_BLESS").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).expect("golden missing — bless on pre-scope code");
    assert_eq!(got, want);
}

// ── glean tag add / rm ─────────────────────────────────────────────────────

const AIR: &str = "00000000-0000-4000-a000-000000000102";
const GROCERIES: &str = "00000000-0000-4000-a000-000000000108";
const COFFEE: &str = "00000000-0000-4000-a000-000000000112";
const MISSING: &str = "00000000-0000-4000-a000-0000000009ff";

fn journals(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("2025.journal")).unwrap()
        + &std::fs::read_to_string(dir.join("2026.journal")).unwrap()
}

#[test]
fn tag_add_tags_the_named_transactions_and_names_the_universal_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["tag", "add", AIR, GROCERIES, COFFEE, "--tag", "trip:alps"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let err = stderr(&o);
    // One undo for the whole command, the universal one — not a per-row
    // inverse command (which could not put a tag back on only some legs).
    assert!(err.contains("Undo: glean undo"), "{err}");
    assert!(!err.contains("glean tag rm"), "{err}");
    assert!(err.contains("already"), "{err}");
    assert!(stdout(&o).contains("Tagged 2 transaction(s)"), "{}", stdout(&o));
    assert!(journals(&dir).contains("$200.00  ; trip:alps"));
}

#[test]
fn tag_add_with_an_unknown_id_or_bad_tag_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let before = journals(&dir);

    let o = run(&dir, &["tag", "add", GROCERIES, MISSING, "--tag", "trip:alps"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("not found") && stderr(&o).contains("glean search"), "{}", stderr(&o));

    let o = run(&dir, &["tag", "add", GROCERIES, "--tag", "alps"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("key:value"), "{}", stderr(&o));

    assert_eq!(journals(&dir), before);
}

#[test]
fn tag_add_requires_a_tag_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["tag", "add", GROCERIES]);
    assert!(!o.status.success());
}

#[test]
fn tag_rm_removes_and_names_the_universal_undo_then_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let before = journals(&dir);
    let o = run(&dir, &["tag", "rm", AIR, GROCERIES, "--tag", "trip:alps"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stderr(&o).contains("Undo: glean undo"), "{}", stderr(&o));
    assert!(stderr(&o).contains("-trip:alps"), "the change is still listed: {}", stderr(&o));
    assert!(!stderr(&o).contains("glean tag add"), "{}", stderr(&o));
    assert!(stdout(&o).contains("Untagged 1 transaction(s)"), "{}", stdout(&o));

    let o = run(&dir, &["tag", "add", AIR, "--tag", "trip:alps"]);
    assert!(o.status.success());
    assert_eq!(journals(&dir), before, "rm then add is byte-identical");
}

// ── glean tag list / totals ────────────────────────────────────────────────

#[test]
fn tag_list_shows_counts_and_net_expenses() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let out = stdout(&run(&dir, &["tag", "list"]));
    let row = |t: &str| out.lines().find(|l| l.starts_with(t)).unwrap_or_else(|| panic!("{t}: {out}")).split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(row("kid:emma"), "kid:emma 2 405.00");
    assert_eq!(row("trip:alps"), "trip:alps 6 1075.00");

    let out = stdout(&run(&dir, &["tag", "list", "--year", "2026", "--json"]));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v[1]["tag"], "trip:alps");
    assert_eq!(v[1]["transactions"], 3);
    assert_eq!(v[1]["expenses"], "125.00");
}

#[test]
fn tag_totals_breaks_a_cross_year_trip_down_by_category() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["tag", "totals", "trip:alps"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let squash = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
    let lines: Vec<String> = out.lines().map(squash).collect();
    assert!(lines.contains(&"expenses:travel:lodging 350.00".to_string()), "{out}");
    assert!(lines.contains(&"Net expenses 1075.00".to_string()), "{out}");
    assert!(lines.contains(&"income:gifts 40.00".to_string()), "{out}");
    assert!(out.contains("6 transactions"), "{out}");

    let v: serde_json::Value =
        serde_json::from_str(&stdout(&run(&dir, &["tag", "totals", "trip:alps", "--year", "2025", "--json"]))).unwrap();
    assert_eq!(v["expenses"], "950.00");
    assert_eq!(v["transactions"], 3);
    assert_eq!(v["expense_categories"][0]["account"], "expenses:travel:air");

    let v: serde_json::Value = serde_json::from_str(&stdout(&run(
        &dir, &["tag", "totals", "trip:alps", "--year", "2026", "--month", "1", "--json"],
    ))).unwrap();
    assert_eq!(v["expenses"], "125.00");
}

#[test]
fn tag_totals_of_an_unknown_tag_fails_and_points_at_tag_list() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["tag", "totals", "trip:nowhere"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("glean tag list"), "{}", stderr(&o));
}

// ── status under a scope ───────────────────────────────────────────────────

fn status_line(out: &str, label: &str) -> String {
    out.lines()
        .find(|l| l.starts_with(label))
        .unwrap_or_else(|| panic!("no {label:?} in:\n{out}"))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn status_with_a_tag_and_no_period_covers_the_whole_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["status", "--tag", "trip:alps"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("tag trip:alps"), "the scope is in the header: {out}");
    assert_eq!(status_line(&out, "Expenses"), "Expenses 1075.00");
    assert_eq!(status_line(&out, "Income"), "Income 40.00");
    assert!(out.contains("whole ledger"), "net worth is labelled unscoped: {out}");
    assert!(!out.contains("=== Tithing"), "tithing is not scoped, so not shown: {out}");
}

#[test]
fn status_with_a_tag_and_a_year_or_month() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let out = stdout(&run(&dir, &["status", "--tag", "trip:alps", "--year", "2025"]));
    assert_eq!(status_line(&out, "Expenses"), "Expenses 950.00");
    let out = stdout(&run(&dir, &["status", "--tag", "trip:alps", "--month", "2026-01"]));
    assert_eq!(status_line(&out, "Expenses"), "Expenses 125.00");
}

#[test]
fn status_with_an_account_scope_and_json() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["status", "--account", "liabilities:credit:amex", "--month", "2026-01", "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["expenses"], "300.00");
    assert_eq!(v["scope"]["accounts"][0], "liabilities:credit:amex");
    assert_eq!(v["net_worth_scope"], "whole-ledger");
    assert!(v.get("tithing").is_none());
}

#[test]
fn bare_status_is_this_month_and_two_periods_are_refused() {
    // A bare `glean status` used to be a usage error (exit 2). Like `tithing`
    // defaulting to this year, it now reports the current month.
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["status"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let this_month = chrono::Local::now().format("%Y-%m").to_string();
    let explicit = run(&dir, &["status", "--month", &this_month]);
    assert_eq!(stdout(&o), stdout(&explicit), "bare status = status --month {this_month}");
    let o = run(&dir, &["status", "--month", "2026-01", "--year", "2026"]);
    assert!(!o.status.success());
    let o = run(&dir, &["status", "--tag", "nocolon"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("key:value"), "{}", stderr(&o));
}

// ── Regression gate: unscoped read commands are byte-identical to before the
//    shared filter flags (captured from the pre-ScopeArgs code) ─────────────

#[test]
fn unscoped_read_commands_match_the_pre_scopeargs_golden_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let mut got = String::new();
    for args in [
        vec!["export"],
        vec!["export", "--year", "2026", "--format", "json"],
        vec!["export", "--year", "2025", "--month", "12"],
        vec!["search", "groceries"],
        vec!["search", "alps", "--year", "2026"],
        vec!["search", "a", "--year", "2026", "--month", "1"],
        vec!["tag", "list"],
        vec!["tag", "list", "--year", "2026"],
        vec!["tag", "totals", "trip:alps"],
        vec!["tag", "totals", "trip:alps", "--year", "2026", "--month", "1", "--json"],
        vec!["status", "--year", "2026"],
        vec!["status", "--tag", "trip:alps", "--json"],
    ] {
        let o = run(&dir, &args);
        assert!(o.status.success(), "{args:?}: {}", stderr(&o));
        got.push_str(&format!("$ glean {}\n", args.join(" ")));
        // The temp dir's name differs per run; nothing else may.
        got.push_str(&stdout(&o).replace(dir.to_str().unwrap(), "<DIR>"));
    }
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/read_commands_golden.txt");
    if std::env::var_os("GLEAN_BLESS").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).expect("golden missing — bless on pre-ScopeArgs code");
    assert_eq!(got, want);
}

// ── One filter vocabulary across every read command ───────────────────────

const SHARED: [&str; 10] = [
    "--tag", "trip:alps", "--account", "liabilities:credit:amex", "--payee", "o",
    "--from", "2025-12-01", "--to", "2026-01-31",
];

/// Every command that reads a set of transactions, as invoked before the
/// shared flags are appended.
fn read_commands() -> Vec<Vec<&'static str>> {
    vec![
        vec!["status"],
        vec!["tag", "list"],
        vec!["tag", "totals", "trip:alps"],
        vec!["search"],
        vec!["export"],
        vec!["review"],
    ]
}

#[test]
fn every_read_command_accepts_the_shared_filter_flags() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    for cmd in read_commands() {
        let help = run(&dir, &[cmd.clone(), vec!["--help"]].concat());
        let h = stdout(&help);
        for flag in ["--tag", "--account", "--payee", "--from", "--to", "--month", "--year"] {
            assert!(h.contains(flag), "{cmd:?} --help lacks {flag}");
        }
        assert!(h.contains("Filtering"), "{cmd:?} --help points at the Filtering section");

        let o = run(&dir, &[cmd.clone(), SHARED.to_vec()].concat());
        if cmd == ["review"] {
            // Interactive: off a terminal it refuses to prompt — but only
            // after the flags parsed, which a clap usage error would deny.
            assert!(stderr(&o).contains("refusing to prompt"), "{}", stderr(&o));
        } else {
            assert!(o.status.success(), "{cmd:?}: {}", stderr(&o));
        }
    }
}

fn ids_of(json: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    v.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn one_filter_selects_the_same_transactions_in_every_command() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let f = ["--tag", "trip:alps", "--from", "2025-12-23", "--to", "2026-01-05"];
    let with = |cmd: &[&str]| -> String {
        let o = run(&dir, &[cmd, &f[..]].concat());
        assert!(o.status.success(), "{cmd:?}: {}", stderr(&o));
        stdout(&o)
    };

    let exported = ids_of(&with(&["export", "--format", "json"]));
    let searched = ids_of(&with(&["search", "--json"]));
    let want: Vec<String> = [103, 104, 105, 106]
        .iter()
        .map(|n| format!("00000000-0000-4000-a000-{n:012}"))
        .collect();
    assert_eq!(exported, want, "hotel, refund, market, train");
    assert_eq!(searched, want);

    let totals: serde_json::Value = serde_json::from_str(&with(&["tag", "totals", "trip:alps", "--json"])).unwrap();
    assert_eq!(totals["transactions"], 4);
    assert_eq!(totals["expenses"], "475.00");

    let list: serde_json::Value = serde_json::from_str(&with(&["tag", "list", "--json"])).unwrap();
    let row = list.as_array().unwrap().iter().find(|r| r["tag"] == "trip:alps").unwrap();
    assert_eq!(row["transactions"], 4);
    assert_eq!(row["expenses"], "475.00");

    let status: serde_json::Value = serde_json::from_str(&with(&["status", "--json"])).unwrap();
    assert_eq!(status["expenses"], "475.00");
    assert_eq!(status["period"], "2025-12-23 to 2026-01-05");
}

#[test]
fn the_old_year_month_spelling_warns_but_gives_the_same_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    for cmd in [
        vec!["export"],
        vec!["search", "a"],
        vec!["status"],
        vec!["tag", "totals", "trip:alps"],
        vec!["tag", "list"],
    ] {
        let old = run(&dir, &[cmd.clone(), vec!["--year", "2026", "--month", "1"]].concat());
        let new = run(&dir, &[cmd.clone(), vec!["--month", "2026-01"]].concat());
        assert!(old.status.success() && new.status.success(), "{cmd:?}: {}", stderr(&old));
        assert_eq!(stdout(&old), stdout(&new), "{cmd:?}: same answer either way");
        let warn = stderr(&old);
        assert!(warn.contains("deprecated") && warn.contains("--month 2026-01"), "{cmd:?}: {warn}");
        assert_eq!(warn.lines().filter(|l| l.contains("deprecated")).count(), 1, "one line");
        assert!(!stderr(&new).contains("deprecated"), "{cmd:?}");
    }
}

#[test]
fn periods_conflict_and_ambiguities_are_usage_errors_with_the_fix() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let o = run(&dir, &["export", "--from", "2026-01-01", "--month", "2026-01"]);
    assert_eq!(o.status.code(), Some(2), "--from/--to conflict with --month/--year");
    let o = run(&dir, &["search", "--to", "2026-01-31", "--year", "2026"]);
    assert_eq!(o.status.code(), Some(2));
    let o = run(&dir, &["export", "--month", "3"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("--month 2026-03") || stderr(&o).contains("YYYY-MM"), "{}", stderr(&o));
    let o = run(&dir, &["export", "--from", "2026-13-01"]);
    assert_eq!(o.status.code(), Some(2), "a bad date is a usage error");
}

#[test]
fn search_keeps_its_own_criteria_on_top_of_the_shared_filter() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    let ids = ids_of(&stdout(&run(&dir, &["search", "--amount=-350", "--json"])));
    assert!(ids.is_empty(), "no posting of 350");
    let ids = ids_of(&stdout(&run(&dir, &["search", "--amount", "50", "--tag", "trip:alps", "--json"])));
    assert_eq!(ids, vec!["00000000-0000-4000-a000-000000000104"], "the refund, sign ignored");
    let ids = ids_of(&stdout(&run(&dir, &["search", "hotel", "--payee", "refund", "--json"])));
    assert_eq!(ids, vec!["00000000-0000-4000-a000-000000000104"], "QUERY and --payee both apply");
}

#[test]
fn categorize_takes_the_shared_filter_and_the_new_period_spelling() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    // Make two pending transactions to aim at.
    for (date, payee) in [("2026-01-10", "Kiosk A"), ("2026-02-10", "Kiosk B")] {
        let o = run(&dir, &["add", "--date", date, "--payee", payee, "--amount", "4.00",
                            "--from", "assets:cash", "--category", "expenses:uncategorized"]);
        assert!(o.status.success(), "{}", stderr(&o));
    }
    let o = run(&dir, &["categorize", "kiosk", "expenses:food:snacks", "--month", "2026-02"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Categorized 1 transaction(s)"), "{}", stdout(&o));
    let o = run(&dir, &["categorize", "kiosk", "expenses:food:snacks", "--year", "2026", "--month", "1"]);
    assert!(stderr(&o).contains("--month 2026-01"), "deprecation names the new form: {}", stderr(&o));
    assert!(stdout(&o).contains("Categorized 1 transaction(s)"), "{}", stdout(&o));
}

// ── Persona run 2026-10 (S-6): one savings-rate definition ─────────────────
//
// `status --tag` printed −892.3 % for a trip (a refund in income over the  // made-up amount
// trip's spending) while the desktop said 0.0 %. Both now read
// `glean_core::store::SavingsRate`: under a tag/account/payee filter it is
// "—" with the reason (the desktop's Dashboard shows the same, pinned in
// glean-app's ipc_tests). --json keeps the raw figure.

#[test]
fn savings_rate_under_a_filter_is_a_dash_with_the_reason() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    for args in [
        vec!["status", "--tag", "trip:alps"],
        vec!["status", "--account", "liabilities:credit:amex"],
        vec!["status", "--payee", "hotel", "--year", "2026"],
    ] {
        let o = run(&dir, &args);
        assert!(o.status.success(), "{args:?}: {}", stderr(&o));
        let out = stdout(&o);
        let row = out.lines().find(|l| l.starts_with("Savings Rate")).unwrap();
        assert!(row.contains("—") && row.contains("not meaningful under a filter"), "{args:?}: {row}");
        assert!(!row.contains('%'), "{row}");
    }
    let o = run(&dir, &["status", "--tag", "trip:alps", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["savings_rate_pct"].is_string(), "--json keeps the raw engine figure");
}

#[test]
fn savings_rate_with_no_income_is_a_dash_not_zero_percent() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    // A month with nothing in it: no income, so no rate.
    let o = run(&dir, &["status", "--month", "2024-06"]);
    let out = stdout(&o);
    let row = out.lines().find(|l| l.starts_with("Savings Rate")).unwrap();
    assert!(row.contains("—  (no income in this period)"), "{row}");
    // A date range alone is still the whole household: a real rate.
    let o = run(&dir, &["status", "--from", "2026-01-01", "--to", "2026-01-31"]);
    let row = stdout(&o).lines().find(|l| l.starts_with("Savings Rate")).unwrap().to_string();
    assert!(row.trim_end().ends_with('%'), "{row}");
}

/// S-8: every unreadable `--month`, on every command that filters, gets the
/// same sentence (the value as given, then the form) and the same exit 2.
#[test]
fn every_bad_month_is_one_usage_error_everywhere() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = data(tmp.path());
    for (cmd, month, year) in [
        (vec!["status"], "13", None),
        (vec!["status"], "2026-13", None),
        (vec!["status"], "notamonth", None),
        (vec!["status"], "3", None),
        (vec!["status"], "13", Some("2026")),
        (vec!["review"], "13", None),
        (vec!["search"], "2026-00", None),
        (vec!["tag", "totals", "trip:alps"], "13", None),
    ] {
        let mut args = cmd.clone();
        args.extend(["--month", month]);
        if let Some(y) = year {
            args.extend(["--year", y]);
        }
        let o = run(&dir, &args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
        let want = format!(
            "error: --month \"{month}\" is not a month glean can read — give the year and month as YYYY-MM, e.g. --month 2026-03"
        );
        assert!(stderr(&o).starts_with(&want), "{args:?}:\n{}", stderr(&o));
    }
}
