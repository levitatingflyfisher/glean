use crate::{
    importer::{detector::Institution, record::ImportRecord},
    models::{config::{CustomParserConfig, ImportConfig}, transaction::{Posting, Transaction}},
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Build a pending hledger Transaction from an ImportRecord.
/// Unreviewed (`!`), auto-categorized, two postings that balance to zero.
pub fn build_transaction(
    record: &ImportRecord,
    institution: &Institution,
    config: &ImportConfig,
    source_file: &str,
) -> Transaction {
    let institution_account = config.accounts
        .get(institution.slug())
        .cloned()
        .unwrap_or_else(|| institution.default_account().to_string());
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
    let institution_account = config.accounts
        .get(&custom.slug)
        .cloned()
        .unwrap_or_else(|| custom.account.clone());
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
            },
            Posting {
                account:  institution_account,
                amount:   -record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
            },
        ]
    } else {
        // Inflow: institution +(-record.amount), income:uncategorized record.amount
        vec![
            Posting {
                account:  institution_account,
                amount:   -record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
            },
            Posting {
                account:  "income:uncategorized".to_string(),
                amount:   record.amount,
                currency: "USD".to_string(),
                tags:     vec![],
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
        import_line:      Some(record.raw_row as u32),
        auto_categorized: true,
        notes:            None,
        journal_file:     String::new(),
        journal_line:     0,
        postings,
    }
}
