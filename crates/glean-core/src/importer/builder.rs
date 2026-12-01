use crate::{
    error::{GleanError, Result},
    importer::{detector::Institution, record::ImportRecord},
    models::{config::{CustomParserConfig, ImportConfig}, transaction::{Posting, Transaction}},
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// The balance-sheet account a built-in institution's rows are booked to: the
/// `[import.accounts]` override for its slug when there is one, else the
/// institution's own default.
///
/// One resolution shared by the builder and by dedup (report `B:B-03`) — two
/// copies of this fallback would be two chances to disagree about which leg
/// identifies the import.
pub fn institution_account(institution: &Institution, config: &ImportConfig) -> String {
    config.accounts
        .get(institution.slug())
        .cloned()
        .unwrap_or_else(|| institution.default_account().to_string())
}

/// The same resolution for a `[[import.custom_parser]]`, whose default account
/// comes from its own table rather than from a built-in institution.
pub fn custom_parser_account(custom: &CustomParserConfig, config: &ImportConfig) -> String {
    config.accounts
        .get(&custom.slug)
        .cloned()
        .unwrap_or_else(|| custom.account.clone())
}

/// Reject an `[import.accounts]` value that is not a balance-sheet account.
/// Called at config load beside `validate_rules`.
///
/// Report `B:B-03` (per standing decision C2): the map is the one documented
/// way to say where an institution's rows land, and it took any account name.
/// An institution pointed at `equity:opening-balances` — a legitimate hledger
/// tree — used to silently lose deduplication, because dedup only ever compared
/// `assets:`/`liabilities:` legs; the same statement imported three times wrote
/// three copies of every row. Dedup no longer depends on the prefix, but a
/// mapping outside the balance sheet is still not a thing an importer can mean:
/// every row it writes has one real-world account behind it, and hledger's
/// `equity:`/`expenses:`/`income:` trees are not it. Said out loud at load
/// rather than discovered in a triple-counted month.
///
/// "Balance sheet" is the same tree test the rest of the engine uses
/// (`A:A-DB-4` / `A:A-DB-4b`): the root itself, or anything under it. A bare
/// `assets` / `liabilities` is a real account — it is the shape an
/// opening-balance entry most often takes, `analytics::reports::in_tree` and
/// `transfer.rs`'s candidate allow-list both count it — so an
/// `[import.accounts]` mapping to one must load. The colon test refused it.
/// A look-alike such as `assetsX` is still a different top-level tree.
///
/// Keys are visited in sorted order so the first (and only) error reported for
/// a config with several bad entries is the same one every run.
pub fn validate_import_accounts(config: &ImportConfig) -> Result<()> {
    let mut slugs: Vec<&String> = config.accounts.keys().collect();
    slugs.sort();
    for slug in slugs {
        let account = &config.accounts[slug];
        if !(in_tree(account, "assets") || in_tree(account, "liabilities")) {
            return Err(GleanError::ConfigError(format!(
                "Invalid account in [import.accounts] for '{slug}': '{account}' — \
                 institution accounts must be under 'assets:' or 'liabilities:'"
            )));
        }
    }
    Ok(())
}

/// True when `account` is `root` itself or sits under it. Same semantics as
/// `analytics::reports::in_tree` and as the SQL allow-list in `transfer.rs`;
/// duplicated rather than shared because that one is private to the analytics
/// module — if a third copy appears, hoist all three.
fn in_tree(account: &str, root: &str) -> bool {
    account == root
        || (account.len() > root.len()
            && account.starts_with(root)
            && account.as_bytes()[root.len()] == b':')
}

/// Where an imported inflow's offset leg goes before anyone categorizes it.
///
/// Money coming *in* on a credit card (a `liabilities` account) is one of two
/// things: a **payment** from the household's checking, or a **return** of
/// something bought on the card. A return is a negative expense — the
/// refund convention — so it books to `expenses:uncategorized` with a
/// negative amount and, once categorized like its charge, nets against it
/// (a trip's hotel refund lowers what the trip cost). Booking it to
/// `income:uncategorized`, as glean did before the October 2026 persona run,
/// left the trip $150 dearer and counted the refund as income.
///
/// A payment keeps the old default, `income:uncategorized`: that is where
/// card-payment rules, Review and the transfer workflow have always found
/// it. Card CSVs carry no reliable type column across issuers, so a payment
/// is recognised by its description: `PAYMENT`, `PYMT`, `PMT`, `AUTOPAY`,
/// `AUTO-PAY` or `THANK YOU` as a whole word, case-insensitive (every
/// payment row in the fixtures and the statements seen so far). A payment
/// whose description says none of those would book as a negative expense
/// until categorized — visible in Review as an uncategorized row either way.
///
/// Inflows on asset accounts (paychecks, deposits, a debit-card refund) are
/// unchanged: `income:uncategorized`.
pub fn inflow_offset_account(institution_account: &str, payee: &str) -> &'static str {
    if in_tree(institution_account, "liabilities") && !looks_like_card_payment(payee) {
        "expenses:uncategorized"
    } else {
        "income:uncategorized"
    }
}

/// True when a card statement's description reads as a payment to the card.
pub fn looks_like_card_payment(payee: &str) -> bool {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(payment|pymt|pmt|autopay|auto-pay|thank you)\b")
            .expect("static regex")
    })
    .is_match(payee)
}

/// Build a pending hledger Transaction from an ImportRecord.
/// Unreviewed (`!`), auto-categorized, two postings that balance to zero.
pub fn build_transaction(
    record: &ImportRecord,
    institution: &Institution,
    config: &ImportConfig,
    source_file: &str,
) -> Transaction {
    let institution_account = institution_account(institution, config);
    build_transaction_with_accounts(
        record,
        &institution_account,
        institution.import_source(),
        source_file,
    )
}

/// Build a transaction for a custom (user-configured) parser.
///
/// Unlike the built-in `Institution`, a custom parser supplies its own
/// default account and import-source slug from `[[import.custom_parser]]`.
/// Import config's `accounts` map is still honored — a user can override
/// the custom parser's account via `[import.accounts]` by slug.
pub fn build_transaction_custom(
    record: &ImportRecord,
    custom: &CustomParserConfig,
    config: &ImportConfig,
    source_file: &str,
) -> Transaction {
    let institution_account = custom_parser_account(custom, config);
    let source = format!("{}-csv", custom.slug);
    build_transaction_with_accounts(
        record,
        &institution_account,
        &source,
        source_file,
    )
}

fn build_transaction_with_accounts(
    record: &ImportRecord,
    institution_account: &str,
    import_source: &str,
    source_file: &str,
) -> Transaction {
    let institution_account = institution_account.to_string();

    let postings = if record.amount >= Decimal::ZERO {
        // Outflow: expenses:uncategorized +amount, institution -amount
        vec![
            Posting {
                account:  "expenses:uncategorized".to_string(),
                amount:   record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
                balance_assertion: None,
            },
            Posting {
                account:  institution_account,
                amount:   -record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
                balance_assertion: None,
            },
        ]
    } else {
        // Inflow: institution +(-record.amount), offset record.amount on
        // `inflow_offset_account` — `expenses:uncategorized` for a card
        // return (a negative expense nets against its charge),
        // `income:uncategorized` for everything else.
        let offset = inflow_offset_account(&institution_account, &record.payee);
        vec![
            Posting {
                account:  institution_account,
                amount:   -record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
                balance_assertion: None,
            },
            Posting {
                account:  offset.to_string(),
                amount:   record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
                balance_assertion: None,
            },
        ]
    };

    Transaction {
        id:               Uuid::new_v4(),
        date:             record.date,
        payee:            record.payee.clone(),
        description:      None,
        reviewed:         false,
        reviewed_by:      None,
        transfer_pair:    None,
        reimburses:       None,
        import_source:    Some(import_source.to_string()),
        import_file:      Some(source_file.to_string()),
        // The physical line, not the record number — see `ImportRecord`
        // and report `B:B-20`.
        import_line:      Some(record.source_line as u32),
        import_batch:     None,
        auto_categorized: true,
        notes:            record.notes.clone(),
        journal_file:     String::new(),
        journal_line:     0,
        postings,
    }
}
