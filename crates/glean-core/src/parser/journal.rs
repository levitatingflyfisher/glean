use crate::{
    error::{GleanError, Result},
    models::transaction::{Posting, Transaction},
    parser::metadata::{parse_glean_comment, parse_posting_tags, GleanMeta},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use uuid::Uuid;

pub fn parse_journal_file(path: &Path) -> Result<Vec<Transaction>> {
    let content = std::fs::read_to_string(path)?;
    parse_journal_str(&content, &path.to_string_lossy())
}

pub fn parse_journal_str(content: &str, source_file: &str) -> Result<Vec<Transaction>> {
    let mut transactions = Vec::new();
    let mut current: Option<TransactionBuilder> = None;
    let mut line_num: u32 = 0;

    for line in content.lines() {
        line_num += 1;

        if line.trim().is_empty() {
            if let Some(b) = current.take() {
                transactions.push(b.build(source_file)?);
            }
            continue;
        }

        // Top-level comment line (not a glean metadata comment)
        if line.starts_with(';') { continue; }

        // `account` directive — skip (handled by accounts parser)
        if line.starts_with("account ") { continue; }

        // Indented: glean comment or posting
        if line.starts_with(' ') || line.starts_with('\t') {
            let trimmed = line.trim();
            if trimmed.starts_with(';') {
                if let Some(b) = current.as_mut() {
                    if let Some(meta) = parse_glean_comment(line) {
                        b.apply_meta(meta);
                    }
                }
            } else if let Some(b) = current.as_mut() {
                b.add_posting(line, line_num)?;
            }
            continue;
        }

        // New transaction header
        if let Some(b) = current.take() {
            transactions.push(b.build(source_file)?);
        }
        current = Some(TransactionBuilder::from_header(line, line_num, source_file)?);
    }

    if let Some(b) = current {
        transactions.push(b.build(source_file)?);
    }

    Ok(transactions)
}

// ---- Internal builder ----

struct TransactionBuilder {
    id: Option<Uuid>,
    date: NaiveDate,
    payee: String,
    reviewed: bool,
    reviewed_by: Option<String>,
    transfer_pair: Option<Uuid>,
    reimburses: Option<Uuid>,
    import_source: Option<String>,
    import_file: Option<String>,
    import_line: Option<u32>,
    auto_categorized: bool,
    notes: Option<String>,
    header_line: u32,
    postings: Vec<Posting>,
    /// Account (+ tags) of a posting whose amount was elided (ledger
    /// auto-balancing). Its amount is filled in build() to balance the txn.
    elided: Option<(String, Vec<String>)>,
}

impl TransactionBuilder {
    fn from_header(line: &str, line_num: u32, source_file: &str) -> Result<Self> {
        let mut parts = line.splitn(3, ' ');
        let date_str = parts.next().unwrap_or("");
        let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
            .map_err(|_| GleanError::ParseError {
                file: source_file.to_string(), line: line_num,
                message: format!("invalid date: {date_str}"),
            })?;

        let second = parts.next().unwrap_or("");
        let (reviewed, payee) = match second {
            "*" => (true,  parts.next().unwrap_or("").trim().to_string()),
            "!" => (false, parts.next().unwrap_or("").trim().to_string()),
            _   => (false, format!("{second} {}", parts.next().unwrap_or("")).trim().to_string()),
        };

        Ok(Self {
            id: None, date, payee, reviewed,
            reviewed_by: None, transfer_pair: None, reimburses: None,
            import_source: None, import_file: None, import_line: None,
            auto_categorized: false, notes: None,
            header_line: line_num, postings: Vec::new(),
            elided: None,
        })
    }

    fn apply_meta(&mut self, meta: GleanMeta) {
        match meta {
            GleanMeta::Id(v)             => self.id = Some(v),
            GleanMeta::Reviewed(v)       => self.reviewed = v,
            GleanMeta::ReviewedBy(v)     => self.reviewed_by = Some(v),
            GleanMeta::TransferPair(v)   => self.transfer_pair = Some(v),
            GleanMeta::Reimburses(v)     => self.reimburses = Some(v),
            GleanMeta::ImportSource(v)   => self.import_source = Some(v),
            GleanMeta::ImportFile(v)     => self.import_file = Some(v),
            GleanMeta::ImportLine(v)     => self.import_line = Some(v),
            GleanMeta::AutoCategorized(v)=> self.auto_categorized = v,
            GleanMeta::Notes(v)          => self.notes = Some(v),
            _ => {}
        }
    }

    fn add_posting(&mut self, line: &str, line_num: u32) -> Result<()> {
        let tags = parse_posting_tags(line);
        let clean = match line.find(';') { Some(i) => &line[..i], None => line };
        let parts: Vec<&str> = clean.split_whitespace().collect();
        if parts.is_empty() { return Ok(()); }
        if parts.len() < 2 {
            // Elided amount (ledger auto-balancing syntax): keep the account and
            // fill the balancing amount in build(). Only the first elided posting
            // balances the transaction; any extra is ignored.
            if self.elided.is_none() {
                self.elided = Some((parts[0].to_string(), tags));
            }
            return Ok(());
        }

        let account = parts[0].to_string();
        let amount_str = parts[1..].join("");
        let amount = parse_amount(&amount_str, line_num)?;
        self.postings.push(Posting { account, amount, currency: "USD".to_string(), tags });
        Ok(())
    }

    fn build(mut self, source_file: &str) -> Result<Transaction> {
        // Fill an elided posting's amount so the transaction balances to zero.
        if let Some((account, tags)) = self.elided.take() {
            let balance: Decimal = self.postings.iter().map(|p| p.amount).sum();
            self.postings.push(Posting {
                account,
                amount: -balance,
                currency: "USD".to_string(),
                tags,
            });
        }
        Ok(Transaction {
            id: self.id.unwrap_or_else(Uuid::new_v4),
            date: self.date, payee: self.payee, description: None,
            reviewed: self.reviewed, reviewed_by: self.reviewed_by,
            transfer_pair: self.transfer_pair, reimburses: self.reimburses,
            import_source: self.import_source, import_file: self.import_file,
            import_line: self.import_line, auto_categorized: self.auto_categorized,
            notes: self.notes,
            journal_file: source_file.to_string(),
            journal_line: self.header_line,
            postings: self.postings,
        })
    }
}

fn parse_amount(s: &str, line: u32) -> Result<Decimal> {
    let clean = s.replace(['$', ','], "");
    Decimal::from_str(&clean).map_err(|_| GleanError::ParseError {
        file: String::new(), line,
        message: format!("invalid amount: {s}"),
    })
}
