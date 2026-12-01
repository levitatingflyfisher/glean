use glean_core::models::{
    account::{Account, GleanAccountFlags},
    transaction::{Posting, Transaction},
};
use rust_decimal_macros::dec;
use uuid::Uuid;

#[test]
fn transaction_has_expected_fields() {
    let id = Uuid::new_v4();
    let txn = Transaction {
        id,
        date: "2026-03-01".parse().unwrap(),
        payee: "Acme Corp".to_string(),
        description: None,
        reviewed: true,
        reviewed_by: Some("dad".to_string()),
        transfer_pair: None,
        reimburses: None,
        import_source: Some("manual".to_string()),
        import_file: None,
        import_line: None,
        import_batch: None,
        auto_categorized: false,
        notes: None,
        journal_file: "simple.journal".to_string(),
        journal_line: 3,
        postings: vec![
            Posting {
                account: "assets:checking:chase".to_string(),
                amount: dec!(5000.00),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
            Posting {
                account: "income:salary".to_string(),
                amount: dec!(-5000.00),
                currency: "USD".to_string(),
                tags: vec![],
                balance_assertion: None,
            },
        ],
    };
    assert_eq!(txn.payee, "Acme Corp");
    assert_eq!(txn.postings.len(), 2);
    assert_eq!(txn.postings[0].amount, dec!(5000.00));
}

#[test]
fn account_flags_default_budgeted_and_trackable() {
    let acct = Account {
        name: "assets:checking:chase".to_string(),
        flags: GleanAccountFlags::default(),
        explicit_budgeted: None,
        explicit_trackable: None,
        owner: None,
        kind: None,
    };
    assert!(acct.flags.is_budgeted);
    assert!(acct.flags.is_trackable);
}

use glean_core::parser::metadata::{parse_glean_comment, parse_posting_tags, GleanMeta};

#[test]
fn parses_reviewed_true() {
    let meta = parse_glean_comment("    ; glean-reviewed: true").unwrap();
    assert_eq!(meta, GleanMeta::Reviewed(true));
}

#[test]
fn parses_reviewed_false() {
    let meta = parse_glean_comment("    ; glean-reviewed: false").unwrap();
    assert_eq!(meta, GleanMeta::Reviewed(false));
}

#[test]
fn parses_glean_id() {
    let line = "    ; glean-id: 10000000-0000-4000-8000-000000000001";
    let meta = parse_glean_comment(line).unwrap();
    let expected_id: uuid::Uuid = "10000000-0000-4000-8000-000000000001".parse().unwrap();
    assert_eq!(meta, GleanMeta::Id(expected_id));
}

#[test]
fn parses_transfer_pair() {
    let line = "    ; glean-transfer-pair: 10000000-0000-4000-8000-0000000000aa";
    let meta = parse_glean_comment(line).unwrap();
    let expected: uuid::Uuid = "10000000-0000-4000-8000-0000000000aa".parse().unwrap();
    assert_eq!(meta, GleanMeta::TransferPair(expected));
}

#[test]
fn parses_import_source() {
    let meta = parse_glean_comment("    ; glean-import-source: chase-checking-csv").unwrap();
    assert_eq!(meta, GleanMeta::ImportSource("chase-checking-csv".to_string()));
}

#[test]
fn parses_auto_categorized() {
    let meta = parse_glean_comment("    ; glean-auto-categorized: true").unwrap();
    assert_eq!(meta, GleanMeta::AutoCategorized(true));
}

#[test]
fn returns_none_for_non_glean_comment() {
    assert!(parse_glean_comment("    ; some other comment").is_none());
    assert!(parse_glean_comment("    expenses:food:groceries  $125.50").is_none());
}

#[test]
fn parses_posting_tags_from_inline_comment() {
    let tags = parse_posting_tags("    expenses:food:groceries  $125.50  ; kid:robin, impulse");
    assert_eq!(tags, vec!["kid:robin".to_string(), "impulse".to_string()]);
}

use glean_core::parser::{accounts::parse_accounts_file, config::parse_config_file};
use glean_core::parser::journal::parse_journal_file;
use std::path::Path;

#[test]
fn parses_simple_journal_transaction_count() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path, Path::new("tests/sample")).unwrap();
    assert_eq!(txns.len(), 4);
}

#[test]
fn parses_payroll_transaction_correctly() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path, Path::new("tests/sample")).unwrap();
    let payroll = &txns[0];

    assert_eq!(payroll.payee, "Sample Employer Payroll");
    assert!(payroll.reviewed);
    assert_eq!(payroll.reviewed_by, Some("parent".to_string()));
    assert_eq!(payroll.postings.len(), 2);
    assert_eq!(payroll.postings[0].account, "assets:checking:example-bank");
    assert_eq!(payroll.postings[0].amount, dec!(4000.00));
    assert_eq!(payroll.postings[1].account, "income:salary");
    assert_eq!(payroll.postings[1].amount, dec!(-4000.00));
}

#[test]
fn parses_unreviewed_with_auto_categorized_flag() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path, Path::new("tests/sample")).unwrap();
    let grocery = &txns[1];

    assert_eq!(grocery.payee, "Corner Grocery");
    assert!(!grocery.reviewed);
    assert!(grocery.auto_categorized);
    assert_eq!(grocery.postings[0].account, "expenses:food:groceries");
}

#[test]
fn parses_transfer_pair_uuid() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path, Path::new("tests/sample")).unwrap();
    let expected: uuid::Uuid = "10000000-0000-4000-8000-0000000000aa".parse().unwrap();
    assert_eq!(txns[2].transfer_pair, Some(expected));
}

#[test]
fn parses_glean_id_as_uuid() {
    let path = Path::new("tests/sample/simple.journal");
    let txns = parse_journal_file(path, Path::new("tests/sample")).unwrap();
    let expected: uuid::Uuid = "10000000-0000-4000-8000-000000000001".parse().unwrap();
    assert_eq!(txns[0].id, expected);
}

#[test]
fn parses_glean_toml_tithing_config() {
    let config = parse_config_file(Path::new("tests/sample/glean.toml")).unwrap();
    assert_eq!(config.tithing.rate, dec!(0.10));
    assert!(config.tithing.base_accounts.contains(&"income:salary".to_string()));
    assert!(config.tithing.exclude_accounts.contains(&"expenses:taxes".to_string()));
}

#[test]
fn parses_accounts_journal_flags() {
    let accounts = parse_accounts_file(Path::new("tests/sample/accounts.journal")).unwrap();
    assert_eq!(accounts.len(), 3);

    let retirement = accounts.iter().find(|a| a.name == "assets:retirement:sample-401k").unwrap();
    assert!(!retirement.flags.is_budgeted);
    assert!(retirement.flags.is_trackable);
    assert_eq!(retirement.owner, Some("parent".to_string()));

    let checking = accounts.iter().find(|a| a.name == "assets:checking:example-bank").unwrap();
    assert!(checking.flags.is_budgeted);
}

// ── Envelope config parsing ───────────────────────────────────────────────

/// Write the given TOML text to a tempfile and return (tempdir, path).
/// Keeps the tempdir alive for the caller's lifetime.
fn write_envelope_toml(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("glean.toml");
    fs::write(&p, body).unwrap();
    (dir, p)
}

#[test]
fn parse_envelope_section_roundtrip() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Food"
accounts        = ["expenses:food:groceries", "expenses:food:restaurants"]
default_monthly = "600.00"
rollover        = true

[[envelope]]
name            = "Gas"
accounts        = ["expenses:transportation:gas"]
default_monthly = "200.00"
rollover        = false
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    assert_eq!(cfg.envelopes.len(), 2);
    assert_eq!(cfg.envelopes[0].name, "Food");
    assert_eq!(cfg.envelopes[0].accounts.len(), 2);
    assert_eq!(cfg.envelopes[0].default_monthly, "600.00");
    assert!(cfg.envelopes[0].rollover);
    assert_eq!(cfg.envelopes[1].name, "Gas");
    assert!(!cfg.envelopes[1].rollover);
}

#[test]
fn parse_envelope_missing_rollover_defaults_true() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Dining Out"
accounts        = ["expenses:food:restaurants"]
default_monthly = "150.00"
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    assert_eq!(cfg.envelopes.len(), 1);
    assert!(cfg.envelopes[0].rollover, "missing rollover must default to true");
}

#[test]
fn parse_envelope_allocations_keyed_by_month() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[[envelope]]
name            = "Food"
accounts        = ["expenses:food"]
default_monthly = "600.00"
rollover        = true

[envelope_allocations."2026-04"]
Food = "650.00"

[envelope_allocations."2026-05"]
Food = "700.00"
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    let april = cfg.envelope_allocations.allocations.get("2026-04").unwrap();
    assert_eq!(april.get("Food").map(String::as_str), Some("650.00"));
    let may = cfg.envelope_allocations.allocations.get("2026-05").unwrap();
    assert_eq!(may.get("Food").map(String::as_str), Some("700.00"));
}

#[test]
fn elided_posting_is_kept_and_auto_balanced() {
    // Standard hledger/ledger auto-balancing syntax: a posting with no amount
    // takes whatever balances the transaction to zero. It must NOT be dropped —
    // dropping it leaves the transaction unbalanced and the account's cached
    // balance wrong.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elided.journal");
    std::fs::write(
        &path,
        "2026-01-01 * Groceries\n    expenses:food    $50.00\n    assets:checking\n",
    )
    .unwrap();

    let txns = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(txns.len(), 1);
    let t = &txns[0];
    assert_eq!(t.postings.len(), 2, "the elided posting must be kept, not dropped");
    let sum = t.postings.iter().fold(dec!(0), |acc, p| acc + p.amount);
    assert_eq!(sum, dec!(0), "the transaction must balance to zero");
    let checking = t
        .postings
        .iter()
        .find(|p| p.account == "assets:checking")
        .expect("assets:checking posting must exist");
    assert_eq!(checking.amount, dec!(-50.00), "elided posting balances to -$50");
}

// ── A-PARSER-2: an hledger-legal amount expression must not kill the store ──

/// `parser/journal.rs` used to join every token after the account with `""`
/// (`parts[1..].join("")`) before `Decimal::from_str`, so a balance assertion —
/// the most common hledger construct glean does not otherwise accept — turned
/// into the un-parseable `-$50.00=$-50.00` and aborted the load of the *entire*
/// data dir. The amount is the token after the account; a trailing
/// `= <amount>` assertion is not part of it.
///
/// The second half of the same bug: `parse_amount` built its `ParseError` with
/// `file: String::new()`, so the one error a user has to bisect a corpus with
/// named no file at all.
#[test]
fn a_parser_2_balance_assertion_parses_and_a_bad_amount_names_its_file() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();

    let path = dir.path().join("assert.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Grocery Store\n\
         \x20   ; glean-id: 11111111-1111-4111-8111-111111111111\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:checking                                -$50.00 = $-50.00\n",
    )
    .unwrap();

    let txns = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(txns.len(), 1);
    let checking = txns[0]
        .postings
        .iter()
        .find(|p| p.account == "assets:checking")
        .expect("assets:checking posting must exist");
    assert_eq!(
        checking.amount,
        dec!(-50.00),
        "the amount is the token after the account; the `= …` assertion is not part of it"
    );

    // hledger also allows the assertion with no space before `=`.
    let tight = dir.path().join("assert-tight.journal");
    std::fs::write(
        &tight,
        "2026-01-05 * Grocery Store\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:checking                                -$50.00=$-50.00\n",
    )
    .unwrap();
    let tight_txns = parse_journal_file(&tight, dir.path()).unwrap();
    assert_eq!(
        tight_txns[0]
            .postings
            .iter()
            .find(|p| p.account == "assets:checking")
            .unwrap()
            .amount,
        dec!(-50.00),
        "an assertion written without a space is still not part of the amount"
    );

    // A genuinely unparseable amount must still error — and name its file.
    let bad = dir.path().join("bad.journal");
    std::fs::write(
        &bad,
        "2026-01-05 * Broken\n\x20   expenses:food                                   twelve\n",
    )
    .unwrap();
    match parse_journal_file(&bad, dir.path()).unwrap_err() {
        GleanError::ParseError { file, line, message } => {
            assert_eq!(
                file,
                bad.to_string_lossy(),
                "an amount error must name the journal it came from"
            );
            assert_eq!(line, 2);
            assert!(message.contains("twelve"), "message was {message:?}");
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
}

/// Review of `1daa2b7`: `parts[1].split('=').next()` took the amount token and
/// silently discarded *every* trailing token, not just a balance assertion. A
/// commodity suffix (`10.00 EUR`) then loaded as 10.00 **USD** and a cost
/// (`$10.00 @ $1.20`) as a bare 10.00 — a loud refusal replaced by a silent // made-up amount
/// wrong number, which is the failure mode the differential report exists to
/// catch. glean records one currency (`A:A-STORE-3`, `A:A-CONFIG-*`); a posting
/// it cannot represent must say so, with the file and line to find it by.
#[test]
fn a_parser_2_a_commodity_suffix_is_refused_not_read_as_dollars() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("eur.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Berlin Hotel\n\
         \x20   expenses:travel:lodging                          10.00 EUR\n\
         \x20   assets:checking                                 -10.00 EUR\n",
    )
    .unwrap();

    match parse_journal_file(&path, dir.path()).unwrap_err() {
        GleanError::ParseError { file, line, message } => {
            assert_eq!(file, path.to_string_lossy());
            assert_eq!(line, 2);
            assert!(
                message.contains("unsupported posting syntax after amount: EUR"),
                "the message must name the token glean cannot read; got {message:?}"
            );
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
}

/// The same for a cost/price annotation. `@` (unit price) and `@@` (total
/// price) both restate the amount in another commodity, so ignoring them keeps
/// a number glean cannot interpret.
#[test]
fn a_parser_2_a_cost_is_refused_not_read_as_the_bare_amount() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();
    for (name, body, token) in [
        ("unit.journal", "$10.00 @ $1.20", "@"), // made-up amount
        ("total.journal", "$10.00 @@ $12.00", "@@"), // made-up amount
    ] {
        let path = dir.path().join(name);
        std::fs::write(
            &path,
            format!("2026-01-05 * Bureau de Change\n\x20   expenses:travel   {body}\n"),
        )
        .unwrap();
        match parse_journal_file(&path, dir.path()).unwrap_err() {
            GleanError::ParseError { line, message, .. } => {
                assert_eq!(line, 2);
                assert!(
                    message.contains(&format!("unsupported posting syntax after amount: {token}")),
                    "got {message:?}"
                );
            }
            other => panic!("expected ParseError, got {other:?}"),
        }
    }
}

/// A balance assertion is the one trailing construct glean accepts and ignores,
/// in every spelling hledger writes it: spaced (`= $-50.00`), tight
/// (`-$50.00=$-50.00`), half-spaced (`-$50.00 =$-50.00`), and the strict `==`.
/// These load today and must keep loading — the refusal above is for syntax
/// that changes the number, not for syntax that only restates it.
#[test]
fn a_parser_2_every_spelling_of_a_balance_assertion_is_accepted_and_ignored() {
    let dir = tempfile::tempdir().unwrap();
    for (i, tail) in [
        "-$50.00 = $-50.00",
        "-$50.00=$-50.00",
        "-$50.00 =$-50.00",
        "-$50.00 == $-50.00",
        "-$50.00== $-50.00",
    ]
    .iter()
    .enumerate()
    {
        let path = dir.path().join(format!("assert{i}.journal"));
        std::fs::write(
            &path,
            format!(
                "2026-01-05 * Grocery Store\n\
                 \x20   expenses:food      $50.00\n\
                 \x20   assets:checking    {tail}\n"
            ),
        )
        .unwrap();
        let txns = parse_journal_file(&path, dir.path())
            .unwrap_or_else(|e| panic!("`{tail}` must parse; got {e:?}"));
        assert_eq!(
            txns[0]
                .postings
                .iter()
                .find(|p| p.account == "assets:checking")
                .unwrap()
                .amount,
            dec!(-50.00),
            "`{tail}`: the assertion is not part of the amount"
        );
    }
}

/// hledger also allows a posting that carries *only* an assertion — the
/// balance is stated, the amount is whatever makes the transaction balance.
/// That is an elided posting, not the invalid amount `=`, and it goes through
/// the same one-elided-posting gate as a bare account (`A:A-PARSER-1`).
#[test]
fn a_parser_2_an_assertion_only_posting_is_an_elided_posting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assert-only.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Grocery Store\n\
         \x20   expenses:food      $50.00\n\
         \x20   assets:checking    = $100.00\n",
    )
    .unwrap();

    let txns = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(txns[0].postings.len(), 2, "the assertion-only posting must be kept");
    assert_eq!(
        txns[0]
            .postings
            .iter()
            .find(|p| p.account == "assets:checking")
            .unwrap()
            .amount,
        dec!(-50.00),
        "an assertion-only posting balances the transaction, like any elided one"
    );

    // And it counts as elided for A-PARSER-1: one bare account plus one
    // assertion-only posting is still two amount-less postings.
    let two = dir.path().join("two-elided.journal");
    std::fs::write(
        &two,
        "2026-01-05 * Grocery Store\n\
         \x20   expenses:food      $50.00\n\
         \x20   assets:checking    = $100.00\n\
         \x20   assets:cash\n",
    )
    .unwrap();
    let msg = parse_journal_file(&two, dir.path())
        .expect_err("two amount-less postings must be refused")
        .to_string();
    assert!(
        msg.contains("more than one posting with no amount"),
        "got {msg:?}"
    );
}

/// The comment is stripped before the line is tokenised, so a trailing
/// `; tag` is never mistaken for unsupported syntax. Pinned because the
/// refusal above would otherwise reject every tagged posting in the corpus.
#[test]
fn a_parser_2_a_comment_after_the_amount_is_not_an_unsupported_token() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tagged.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Grocery Store\n\
         \x20   expenses:food      $50.00  ; kid:emma, impulse\n\
         \x20   assets:checking   -$50.00 = $-50.00  ; reconciled\n",
    )
    .unwrap();

    let txns = parse_journal_file(&path, dir.path()).unwrap();
    let food = txns[0]
        .postings
        .iter()
        .find(|p| p.account == "expenses:food")
        .unwrap();
    assert_eq!(food.amount, dec!(50.00));
    assert_eq!(food.tags, vec!["kid:emma".to_string(), "impulse".to_string()]);
}

// ── A-PARSER-2b: the commodity symbol may stand apart from its number ───────

/// hledger writes an amount as an optional sign, a commodity symbol and a
/// number, and it allows **whitespace between the symbol and the number**:
/// `$ 50.00`, `-$ 50.00` and `$ -50.00` are all the same fifty dollars as
/// `$50.00`. glean accepted them until `ccb860d` made the amount exactly
/// `parts[1]` and refused every other trailing token; the number then arrived
/// as that trailing token and a hand-written journal died on
/// `unsupported posting syntax after amount: 50.00` — a message that names the
/// amount itself as the unsupported syntax and points nowhere useful.
///
/// glean writes `$50.00` tight, so this shape only ever comes from a file a
/// person or another tool wrote — exactly the file that must not brick the
/// data dir.
#[test]
fn a_parser_2b_spaced_commodity_symbol_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    for (i, spelling, expected) in [
        (0, "$ 50.00", dec!(50.00)),
        (1, "-$ 50.00", dec!(-50.00)),
        (2, "$ -50.00", dec!(-50.00)),
    ] {
        let path = dir.path().join(format!("spaced{i}.journal"));
        std::fs::write(
            &path,
            format!(
                "2026-01-05 * Grocery Store\n\
                 \x20   expenses:food      {spelling}\n\
                 \x20   assets:checking\n"
            ),
        )
        .unwrap();
        let txns = parse_journal_file(&path, dir.path())
            .unwrap_or_else(|e| panic!("`{spelling}` must parse; got {e:?}"));
        assert_eq!(
            txns[0]
                .postings
                .iter()
                .find(|p| p.account == "expenses:food")
                .unwrap()
                .amount,
            expected,
            "`{spelling}` is the same amount as the tight spelling"
        );
    }

    // The one trailing construct `ccb860d` accepts still works after a joined
    // amount: the assertion is read against `parts[3]`, not `parts[2]`.
    let asserted = dir.path().join("spaced-assert.journal");
    std::fs::write(
        &asserted,
        "2026-01-05 * Grocery Store\n\
         \x20   expenses:food      $ 50.00\n\
         \x20   assets:checking   -$ 50.00 = $-50.00\n",
    )
    .unwrap();
    let txns = parse_journal_file(&asserted, dir.path()).unwrap();
    assert_eq!(
        txns[0]
            .postings
            .iter()
            .find(|p| p.account == "assets:checking")
            .unwrap()
            .amount,
        dec!(-50.00),
        "a balance assertion after a spaced amount is still not part of it"
    );
}

/// Joining the symbol to the number moves the trailing-token check along by
/// one — it must still fire. A commodity suffix after a spaced amount is the
/// same unrepresentable posting `ccb860d` refuses, and a bare `$` with no
/// number after it is still an invalid amount, not a licence to read the next
/// line's token.
#[test]
fn a_parser_2b_a_spaced_amount_does_not_smuggle_in_unsupported_syntax() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();
    let suffixed = dir.path().join("spaced-eur.journal");
    std::fs::write(
        &suffixed,
        "2026-01-05 * Berlin Hotel\n\x20   expenses:travel   $ 50.00 EUR\n",
    )
    .unwrap();
    match parse_journal_file(&suffixed, dir.path()).unwrap_err() {
        GleanError::ParseError { line, message, .. } => {
            assert_eq!(line, 2);
            assert!(
                message.contains("unsupported posting syntax after amount: EUR"),
                "the check must shift to the token after the joined amount; got {message:?}"
            );
        }
        other => panic!("expected ParseError, got {other:?}"),
    }

    let lonely = dir.path().join("lonely-symbol.journal");
    std::fs::write(
        &lonely,
        "2026-01-05 * Broken\n\x20   expenses:food   $\n\x20   assets:checking   -$50.00\n",
    )
    .unwrap();
    match parse_journal_file(&lonely, dir.path()).unwrap_err() {
        GleanError::ParseError { line, message, .. } => {
            assert_eq!(line, 2);
            assert!(
                message.contains("invalid amount: $"),
                "a commodity symbol with no number is still an invalid amount; got {message:?}"
            );
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
}

// ── A-PARSER-1: a second elided posting is ambiguous, not ignorable ─────────

/// A transaction may carry at most one amount-less posting: its amount is
/// whatever balances the transaction. With two, the split between them is
/// undetermined. glean used to keep the first and silently drop the rest
/// (`if self.elided.is_none()`), folding the missing leg's balance into the one
/// it kept — the transaction balanced, so nothing downstream could tell a leg
/// had been lost. hledger refuses the same file ("There can't be more than one
/// real posting with no amount"), and so does glean now.
#[test]
fn a_parser_1_two_elided_postings_are_rejected_naming_file_and_line() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elided-double.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Split Grocery Run\n\
         \x20   ; glean-id: 33333333-3333-4333-8333-333333333333\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:checking                                -$30.00\n\
         \x20   assets:cash\n\
         \x20   liabilities:visa\n",
    )
    .unwrap();

    match parse_journal_file(&path, dir.path()).unwrap_err() {
        GleanError::ParseError { file, line, message } => {
            assert_eq!(
                file,
                path.to_string_lossy(),
                "the rejection must name the journal it came from"
            );
            assert_eq!(line, 6, "the line of the second amount-less posting");
            assert!(
                message.contains("more than one posting with no amount"),
                "message was {message:?}"
            );
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
}

/// A tag-only posting line (`assets:cash  ; kid:emma`) has no amount either, so
/// the same gate catches it — the comment is stripped before the split.
#[test]
fn a_parser_1_a_tag_only_posting_counts_as_elided() {
    use glean_core::error::GleanError;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elided-tagged.journal");
    std::fs::write(
        &path,
        "2026-01-05 * Split Grocery Run\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:cash                                     ; kid:emma\n\
         \x20   liabilities:visa\n",
    )
    .unwrap();

    assert!(matches!(
        parse_journal_file(&path, dir.path()).unwrap_err(),
        GleanError::ParseError { .. }
    ));
}

// ── A-PARSER-3: the header is tokenised on whitespace, not single spaces ────

/// hledger's header grammar is `DATE [STATUS] [PAYEE]` with *any* run of
/// whitespace between the tokens. `line.splitn(3, ' ')` broke both legal
/// spellings of that: a tab-separated header made the whole line the date token
/// ("invalid date: 2026-01-05\t*\tGrocery Store") and took the entire data dir
/// down with it, while two spaces after the date parsed *wrongly and silently*
/// — the flag became part of the payee and the review state was lost.
#[test]
fn a_parser_3_header_tokens_are_whitespace_delimited() {
    let dir = tempfile::tempdir().unwrap();

    // Two spaces after the date: flag and payee must still be read apart.
    let two_space = dir.path().join("two-space.journal");
    std::fs::write(
        &two_space,
        "2026-01-05  ! Coffee\n\
         \x20   expenses:food                                    $4.50\n\
         \x20   assets:checking                                 -$4.50\n",
    )
    .unwrap();
    let txns = parse_journal_file(&two_space, dir.path()).unwrap();
    assert_eq!(txns[0].payee, "Coffee", "the flag must not end up inside the payee");
    assert!(!txns[0].reviewed);

    // A tab-separated header is hledger-legal and must parse, not error.
    let tabbed = dir.path().join("tabbed.journal");
    std::fs::write(
        &tabbed,
        "2026-01-05\t*\tGrocery Store\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:checking                                -$50.00\n",
    )
    .unwrap();
    let txns = parse_journal_file(&tabbed, dir.path()).unwrap();
    assert_eq!(txns[0].payee, "Grocery Store");
    assert!(txns[0].reviewed, "a tab-separated `*` still marks the transaction reviewed");

    // A flagless header keeps its payee verbatim — including a `*` or `!` that
    // is part of the payee text rather than a status mark.
    let flagless = dir.path().join("flagless.journal");
    std::fs::write(
        &flagless,
        "2026-01-05 Star * Cafe\n\
         \x20   expenses:food                                    $9.00\n\
         \x20   assets:checking                                 -$9.00\n",
    )
    .unwrap();
    let txns = parse_journal_file(&flagless, dir.path()).unwrap();
    assert_eq!(txns[0].payee, "Star * Cafe");
    assert!(!txns[0].reviewed);

    // Internal spacing inside a payee is user data and survives untouched.
    let spaced = dir.path().join("spaced-payee.journal");
    std::fs::write(
        &spaced,
        "2026-01-05 * Grocery   Store\n\
         \x20   expenses:food                                   $50.00\n\
         \x20   assets:checking                                -$50.00\n",
    )
    .unwrap();
    let txns = parse_journal_file(&spaced, dir.path()).unwrap();
    assert_eq!(txns[0].payee, "Grocery   Store");
}

// ── A-PARSER-4: an id-less transaction needs a stable identity ──────────────

/// `id: self.id.unwrap_or_else(Uuid::new_v4)` minted a fresh random id on every
/// parse, so a hand-written transaction — the workflow VISION #1 exists to
/// support — exported under a different id every run and could never be
/// reviewed, categorized, tagged, split or reconciled: the id the command
/// carried had already ceased to exist.
///
/// The id is now derived from where the transaction lives, so the same file
/// read twice yields the same identifiers.
#[test]
fn a_parser_4_idless_transaction_gets_a_stable_derived_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("noid.journal");
    std::fs::write(
        &path,
        "2026-01-05 ! Hand Written Coffee\n\
         \x20   assets:checking                                 -$4.50\n\
         \x20   expenses:uncategorized                           $4.50\n\
         \n\
         2026-01-06 ! Hand Written Coffee\n\
         \x20   assets:checking                                 -$4.50\n\
         \x20   expenses:uncategorized                           $4.50\n\
         \n\
         2026-01-07 ! Malformed Id\n\
         \x20   ; glean-id: not-a-uuid\n\
         \x20   assets:checking                                 -$9.00\n\
         \x20   expenses:uncategorized                           $9.00\n",
    )
    .unwrap();

    let first = parse_journal_file(&path, dir.path()).unwrap();
    let second = parse_journal_file(&path, dir.path()).unwrap();
    assert_eq!(first.len(), 3);

    assert_eq!(
        first[0].id, second[0].id,
        "two parses of a file that never changed must yield the same id"
    );
    assert_ne!(
        first[0].id, first[1].id,
        "two identical transactions at different lines must not collide"
    );
    // `parse_glean_comment` returns None for the whole comment when the UUID
    // fails to parse, so a malformed `; glean-id:` lands on the same path.
    assert_eq!(
        first[2].id, second[2].id,
        "a malformed glean-id must derive a stable id too, not a fresh v4"
    );

    // Content-anchored v5 UUID (`GL-03`): inserting comments or blank lines above
    // does NOT shift or invalidate the derived ID of transactions below.
    let shifted_path = dir.path().join("noid.journal");
    let orig_text = std::fs::read_to_string(&shifted_path).unwrap();
    std::fs::write(&shifted_path, format!("; added comment above\n\n{orig_text}")).unwrap();
    let shifted = parse_journal_file(&shifted_path, dir.path()).unwrap();
    assert_eq!(
        first[0].id, shifted[0].id,
        "content-anchored derived id must survive line shifts above"
    );
    assert_eq!(first[1].id, shifted[1].id);

    // A journal that does carry ids is unaffected.
    assert_eq!(
        parse_journal_file(
            Path::new("tests/sample/simple.journal"),
            Path::new("tests/sample"),
        ).unwrap()[0].id,
        "10000000-0000-4000-8000-000000000001".parse::<Uuid>().unwrap()
    );
}

/// Review of `a4d4084`: the derived id keyed on the *absolute* journal path,
/// which `GleanStore::from_dir` canonicalizes before it walks the directory.
/// Two machines sharing one data dir through Syncthing — or one machine after
/// the dir is moved or restored from a backup — mount it at different absolute
/// paths, so every id-less transaction was minted with a different id on each,
/// and nothing that carries an id across a sync (a transfer pair, a
/// reimbursement link, an export diff) lined up.
///
/// The key is the journal's path *relative to the journal dir*, `/`-separated,
/// the same portable form `importer::pipeline::sidecar_journal_path` writes
/// into the undo sidecar (report `B:B-24`).
#[test]
fn a_parser_4_the_derived_id_survives_moving_the_data_dir() {
    const BODY: &str = "2026-01-05 ! Hand Written Coffee\n\
         \x20   assets:checking                                 -$4.50\n\
         \x20   expenses:uncategorized                           $4.50\n";

    // The same relative journal, the same bytes, two different absolute
    // locations — one data dir Syncthing-shared onto a second machine. The
    // journal sits in a sub-directory so the key has more than one component:
    // a single-component name cannot tell a `/`-join from a native-separator
    // render, and it is the multi-component case that diverges on Windows.
    let here = tempfile::tempdir().unwrap();
    let there = tempfile::tempdir().unwrap();
    let mut ids = Vec::new();
    for dir in [here.path(), there.path()] {
        let journal_dir = dir.join("journals");
        std::fs::create_dir_all(journal_dir.join("2026")).unwrap();
        let path = journal_dir.join("2026").join("01.journal");
        std::fs::write(&path, BODY).unwrap();
        ids.push(parse_journal_file(&path, &journal_dir).unwrap()[0].id);
    }

    assert_eq!(
        ids[0], ids[1],
        "the same relative journal at two absolute locations must derive the same id"
    );
    // And direct parse with `/`-separated relative id_key produces the exact same UUID.
    let via_str = glean_core::parser::journal::parse_journal_str(BODY, "2026/01.journal", "2026/01.journal").unwrap();
    assert_eq!(
        ids[0], via_str[0].id,
        "the key is the relative path with `/` separators, not the native one"
    );
}

// ── A-PARSER-5: a comment on an `account` directive is not part of the name ─

/// `AccountBuilder::new(rest.trim().to_string())` took the whole remainder of
/// the `account` line, so `account expenses:food  ; the grocery budget` was
/// stored under the name `"expenses:food  ; the grocery budget"`. That name
/// joins against nothing in `postings`, so `COALESCE(a.is_budgeted, 1)` fell
/// back to 1 and every `; glean-*` flag on the directive — is-budgeted,
/// is-trackable, owner — was silently void. hledger lists `expenses:food` for
/// both spellings; adding a legal comment must not change a reported figure.
#[test]
fn a_parser_5_account_directive_comment_is_not_part_of_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.journal");
    std::fs::write(
        &path,
        "account expenses:food  ; the grocery budget\n\
         \x20   ; glean-is-budgeted: false\n\
         \x20   ; glean-is-trackable: false\n\
         \x20   ; glean-owner: joint\n\
         \n\
         account assets:checking:chase\n\
         \x20   ; glean-is-budgeted: true\n",
    )
    .unwrap();

    let accounts = parse_accounts_file(&path).unwrap();
    let food = accounts
        .iter()
        .find(|a| a.name == "expenses:food")
        .unwrap_or_else(|| panic!("the comment must not be part of the name; got {accounts:?}"));
    assert!(!food.flags.is_budgeted, "the directive's flags must still apply");
    assert!(!food.flags.is_trackable);
    assert_eq!(food.owner, Some("joint".to_string()));

    // A directive with no comment is unchanged.
    assert!(accounts.iter().any(|a| a.name == "assets:checking:chase"));
}

// ── A-STORE-3: a currency the engine cannot honour is refused, not ignored ──

/// `[currency] base` was a documented setting nothing read: the journal parser
/// hard-codes `currency: "USD"` on every posting and strips only `$` and `,`,
/// so a `10.00EUR` amount does not parse at all, while `add_transaction` writes
/// `$` regardless. Accepting `base = "EUR"` therefore promised a currency the
/// journal never records and the export then claims. Until the parser carries a
/// commodity, refusing the setting at load is the honest answer (report
/// `A:A-STORE-3`).
#[test]
fn a_store_3_non_usd_currency_base_is_rejected_at_config_load() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[currency]
base  = "EUR"
known = ["EUR"]
"#;
    let (_d, p) = write_envelope_toml(body);
    let err = parse_config_file(&p)
        .expect_err("a base currency glean cannot record must not load silently");
    let msg = err.to_string();
    assert!(
        msg.contains("EUR") && msg.contains("USD"),
        "the error must name the rejected currency and the one glean supports; got {msg:?}"
    );
}

/// The default (absent `[currency]`) and an explicit `base = "USD"` both load.
#[test]
fn a_store_3_usd_currency_base_still_loads() {
    let body = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path  = ":memory:"

[currency]
base  = "USD"
known = ["USD"]
"#;
    let (_d, p) = write_envelope_toml(body);
    let cfg = parse_config_file(&p).unwrap();
    assert_eq!(cfg.currency.base, "USD");
}

// ── t·F4: the header flag is the review state; the comment is a mirror ──────

/// Two places record whether a transaction has been reviewed: the hledger
/// status flag in the header (`*` / `!`) and glean's own `; glean-reviewed:`
/// comment. When they disagree, exactly one has to win, and the parser used to
/// let whichever came *last* win — the comment, always, because it is read
/// after the header.
///
/// That made `mark_reviewed` a lie on any journal carrying the comment
/// (`tests/sample/simple.journal` does, on all four transactions): the
/// rewriter flipped the header to `*`, the stale `; glean-reviewed: false`
/// stayed put, and the very next `GleanStore::from_dir` read the transaction
/// back as pending. The user reviewed it; glean forgot.
///
/// The header wins. It is the flag hledger itself reads, the one the rewriter
/// edits, and the one a human sees on the line they are looking at.
fn parse_one(text: &str) -> glean_core::models::transaction::Transaction {
    let txns = glean_core::parser::journal::parse_journal_str(text, "t.journal", "t.journal")
        .expect("fixture must parse");
    assert_eq!(txns.len(), 1, "fixture must hold exactly one transaction");
    txns.into_iter().next().unwrap()
}

#[test]
fn header_star_beats_reviewed_false_comment() {
    let tx = parse_one(
        "2026-03-05 * Corner Grocery\n\
         \x20   ; glean-reviewed: false\n\
         \x20   expenses:food                                   $10.00\n\
         \x20   assets:checking                                -$10.00\n",
    );
    assert!(
        tx.reviewed,
        "an explicit `*` in the header is the review state; a stale \
         `; glean-reviewed: false` must not override it"
    );
}

#[test]
fn header_bang_beats_reviewed_true_comment() {
    let tx = parse_one(
        "2026-03-05 ! Corner Grocery\n\
         \x20   ; glean-reviewed: true\n\
         \x20   expenses:food                                   $10.00\n\
         \x20   assets:checking                                -$10.00\n",
    );
    assert!(
        !tx.reviewed,
        "an explicit `!` in the header is the review state; a stale \
         `; glean-reviewed: true` must not override it"
    );
}

#[test]
fn unmarked_header_uses_comment() {
    // A header with no status token has nowhere to keep the review state, so
    // the comment is all there is — today's behaviour, deliberately preserved.
    let tx = parse_one(
        "2026-03-05 Corner Grocery\n\
         \x20   ; glean-reviewed: true\n\
         \x20   expenses:food                                   $10.00\n\
         \x20   assets:checking                                -$10.00\n",
    );
    assert!(tx.reviewed, "with no header flag, the comment decides");
    assert_eq!(tx.payee, "Corner Grocery", "the payee must survive the flagless header");
}

#[test]
fn unmarked_header_no_comment_is_pending() {
    let tx = parse_one(
        "2026-03-05 Corner Grocery\n\
         \x20   expenses:food                                   $10.00\n\
         \x20   assets:checking                                -$10.00\n",
    );
    assert!(!tx.reviewed, "no flag and no comment means not yet reviewed");
}

// ── The account ends at two or more whitespace characters, as in hledger ────
//
// hledger ends a posting's account name at the first run of two or more
// spaces/tabs (or the end of the line). With a single space — or a single
// tab, verified against hledger 1.40 — it reads `expenses:food $12.50` as one // made-up amount
// account literally named `expenses:food $12.50` with no amount. glean split // made-up amount
// on any whitespace and read an amount, so the two tools silently disagreed
// about the same file; that is what hid the long-account writer bug fixed in
// `a498788`. glean now refuses the line, naming file and line and the fix.

fn parse_err(body: &str) -> (u32, String) {
    use glean_core::error::GleanError;
    let text = format!(
        "2026-01-05 * Grocery Store\n    ; glean-id: 44444444-4444-4444-8444-444444444444\n{body}\n    assets:checking  -$12.50\n" // made-up amount
    );
    match glean_core::parser::journal::parse_journal_str(&text, "2026/01-january.journal", "k").unwrap_err() {
        GleanError::ParseError { file, line, message } => {
            assert_eq!(file, "2026/01-january.journal");
            (line, message)
        }
        other => panic!("expected ParseError, got {other:?}"),
    }
}

fn parse_ok(body: &str) -> Vec<(String, rust_decimal::Decimal)> {
    let text = format!("2026-01-05 * Grocery Store\n{body}\n    assets:checking  -$12.50\n"); // made-up amount
    let txns = glean_core::parser::journal::parse_journal_str(&text, "j", "j").unwrap();
    txns[0].postings.iter().map(|p| (p.account.clone(), p.amount)).collect()
}

#[test]
fn single_space_between_account_and_amount_is_refused_with_the_fix() {
    let (line, msg) = parse_err("    expenses:food $12.50"); // made-up amount
    assert_eq!(line, 3);
    assert!(msg.contains("hledger reads \"expenses:food $12.50\" as one account name"), "{msg}"); // made-up amount
    assert!(msg.contains("two or more spaces"), "{msg}");
    assert!(msg.contains("\"expenses:food  $12.50\""), "must show the fixed line: {msg}"); // made-up amount
}

#[test]
fn full_error_names_file_and_line() {
    let text = "2026-01-05 * X\n    expenses:food $12.50\n    assets:checking\n"; // made-up amount
    let err = glean_core::parser::journal::parse_journal_str(text, "2026/01-january.journal", "k").unwrap_err();
    let shown = err.to_string();
    assert!(shown.contains("2026/01-january.journal:2"), "{shown}");
    assert!(shown.contains("two or more spaces"), "{shown}");
}

#[test]
fn single_tab_between_account_and_amount_is_refused_too() {
    // hledger 1.40 treats one tab like one space: part of the account name. // made-up amount
    let (_, msg) = parse_err("    expenses:food\t$12.50"); // made-up amount
    assert!(msg.contains("two or more spaces"), "{msg}");
}

#[test]
fn single_space_before_an_assertion_or_a_comment_is_refused() {
    // hledger: account `assets:cash = $0.00` / `expenses:food ; kid:emma`.
    let (_, msg) = parse_err("    expenses:food $12.50\n    assets:cash = $0.00"); // made-up amount
    assert!(msg.contains("expenses:food $12.50"), "the first bad line is reported: {msg}"); // made-up amount
    let (_, msg) = parse_err("    expenses:food  $12.50\n    assets:cash = $0.00"); // made-up amount
    assert!(msg.contains("\"assets:cash  = $0.00\""), "{msg}");
    let (_, msg) = parse_err("    expenses:food ; kid:emma");
    assert!(msg.contains("\"expenses:food  ; kid:emma\""), "{msg}");
}

#[test]
fn comment_tight_against_the_account_is_refused() {
    // hledger reads `expenses:food;kid:emma` as the account name.
    let (_, msg) = parse_err("    expenses:food;kid:emma");
    assert!(msg.contains("\"expenses:food  ;kid:emma\""), "{msg}");
}

#[test]
fn a_space_inside_an_account_name_is_refused_as_unsupported() {
    // hledger allows it; glean validates account names against whitespace, and
    // reading `and` as the amount was never right. Say what is actually wrong.
    let (_, msg) = parse_err("    expenses:food and drink  $12.50"); // made-up amount
    assert!(msg.contains("\"expenses:food and drink\""), "{msg}");
    assert!(msg.contains("space"), "{msg}");
    assert!(!msg.contains("expenses:food  and"), "no bogus fix: {msg}");
}

#[test]
fn a_posting_status_mark_is_named_not_called_a_spaced_account() {
    let (_, msg) = parse_err("    ! expenses:food  $12.50"); // made-up amount
    assert!(msg.contains("status mark"), "{msg}");
    assert!(!msg.contains("rename"), "{msg}");
}

#[test]
fn two_or_more_spaces_or_tabs_parse_as_before() {
    for body in [
        "    expenses:food  $12.50", // made-up amount
        "    expenses:food                                   $12.50", // made-up amount
        "    expenses:food\t\t$12.50", // made-up amount
        "    expenses:food \t$12.50", // made-up amount
        "\texpenses:food\t $12.50", // made-up amount
        "    expenses:food  $12.50  ; kid:emma", // made-up amount
        "    expenses:food  $12.50 ; kid:emma", // made-up amount
        "    expenses:food  $12.50 = $100.00", // made-up amount
    ] {
        assert_eq!(
            parse_ok(body),
            vec![("expenses:food".to_string(), dec!(12.50)), ("assets:checking".to_string(), dec!(-12.50))], // made-up amount
            "{body:?}"
        );
    }
}

#[test]
fn an_elided_posting_still_parses() {
    for body in ["    expenses:food", "    expenses:food ", "    expenses:food  ; kid:emma", "    expenses:food  = $0.00"] {
        assert_eq!(
            parse_ok(body),
            vec![("assets:checking".to_string(), dec!(-12.50)), ("expenses:food".to_string(), dec!(12.50))], // made-up amount
            "{body:?}"
        );
    }
}

// ── glean-kind: investment|property on an asset account ──

#[test]
fn glean_kind_is_read_and_an_unknown_value_is_ignored() {
    use glean_core::models::account::AssetKind;
    use glean_core::parser::accounts::parse_accounts_str;
    let accounts = parse_accounts_str(
        "account assets:savings:boat\n    ; glean-is-budgeted: false\n    ; glean-kind: property\n\n\
         account assets:collectibles\n    ; glean-kind: Investment\n\n\
         account assets:vehicle:car\n    ; glean-kind: stocks\n",
    )
    .unwrap();
    let kind = |n: &str| accounts.iter().find(|a| a.name == n).unwrap().kind;
    assert_eq!(kind("assets:savings:boat"), Some(AssetKind::Property));
    assert_eq!(kind("assets:collectibles"), Some(AssetKind::Investment));
    assert_eq!(kind("assets:vehicle:car"), None, "an unknown value leaves the name to decide");
    assert_eq!(parse_glean_comment("    ; glean-kind: property"), Some(GleanMeta::Kind(AssetKind::Property)));
}

#[test]
fn glean_kind_history_is_read_on_any_account() {
    use glean_core::models::account::AssetKind;
    use glean_core::parser::accounts::parse_accounts_str;
    let accounts = parse_accounts_str("account equity:spreadsheets\n    ; glean-kind: history\n").unwrap();
    assert_eq!(accounts[0].kind, Some(AssetKind::History));
    assert_eq!(parse_glean_comment("    ; glean-kind: History"), Some(GleanMeta::Kind(AssetKind::History)));
}
