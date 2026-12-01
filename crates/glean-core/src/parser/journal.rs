use crate::{
    error::{GleanError, Result},
    models::transaction::{Posting, Transaction},
    parser::metadata::{parse_glean_comment, parse_posting_tags, GleanMeta},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use uuid::Uuid;

pub fn parse_journal_file(path: &Path, journal_dir: &Path) -> Result<Vec<Transaction>> {
    Ok(parse_journal_file_with_tx_tags(path, journal_dir)?.into_iter().map(|(t, _)| t).collect())
}

/// [`parse_journal_file`], with each transaction's **transaction-level**
/// spreading tags (`life:`, `resale:`, `salvage:`, `spread:`, `spread-end:`) — those
/// written in the comment on its first line or on a comment line before its
/// first posting. They are not posting tags and the model does not carry
/// them; the cache gives each to the one posting it applies to
/// (`analytics::basis::resolve_tx_tags`).
pub fn parse_journal_file_with_tx_tags(path: &Path, journal_dir: &Path) -> Result<Vec<(Transaction, Vec<String>)>> {
    let content = std::fs::read_to_string(path)?;
    parse_journal_str_with_tx_tags(&content, &path.to_string_lossy(), &derived_id_key(path, journal_dir))
}

/// The keys a transaction-level comment may carry for spreading. Anything
/// else there is an hledger comment glean leaves alone.
fn is_spreading_tag(tag: &str) -> bool {
    let key = tag.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(key.as_str(), "life" | "resale" | "salvage" | "spread" | "spread-end")
}

/// The spreading tags in one comment's text (after its `;`).
fn spreading_tags(comment: &str) -> Vec<String> {
    if comment.trim_start().starts_with("glean-") {
        return Vec::new();
    }
    comment.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty() && is_spreading_tag(t)).collect()
}

/// The location string an id-less transaction's id is derived from: the
/// journal's path *relative to the journal dir*, separated by `/` on every
/// platform.
///
/// Review of `a4d4084` (report `A:A-PARSER-4`): keying on `source_file` meant
/// keying on the **canonicalized absolute** path, because `GleanStore::from_dir`
/// canonicalizes the journal dir before walking it. One data directory shared
/// between machines — Syncthing, a restored backup, a USB stick — is mounted at
/// a different absolute path on each, so every hand-written transaction was
/// minted with a different id on each machine and nothing that carries an id
/// across the sync lined up. The relative name is the same bytes wherever the
/// dir is mounted.
///
/// `to_string_lossy` on the stripped `Path` would render the *native*
/// separator, so a Windows glean would key `2026/03.journal` as
/// `2026\03.journal` and derive different ids from the same file a Linux glean
/// read. The components are joined with `/` explicitly for the same reason
/// `importer::pipeline::sidecar_journal_path` does it (report `B:B-24`).
///
/// A journal *outside* the journal dir cannot be made relative and keeps its
/// full path, which is the old, mount-dependent behaviour — but every journal
/// glean loads comes from `collect_journal_files(&journal_dir)`, so that is a
/// fallback, not a shape the store produces.
fn derived_id_key(path: &Path, journal_dir: &Path) -> String {
    match path.strip_prefix(journal_dir) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.to_string_lossy().to_string(),
    }
}

/// `source_file` names the journal in `ParseError`s and in each transaction's
/// `journal_file` field, which the rewriter opens as a filesystem path, so it
/// stays whatever the caller passes (absolute, in production). `id_key` is the
/// portable relative name a derived id is keyed on — see `derived_id_key`.
pub fn parse_journal_str(content: &str, source_file: &str, id_key: &str) -> Result<Vec<Transaction>> {
    Ok(parse_journal_str_with_tx_tags(content, source_file, id_key)?.into_iter().map(|(t, _)| t).collect())
}

/// [`parse_journal_str`] with each transaction's transaction-level spreading
/// tags — see [`parse_journal_file_with_tx_tags`].
pub fn parse_journal_str_with_tx_tags(
    content: &str,
    source_file: &str,
    id_key: &str,
) -> Result<Vec<(Transaction, Vec<String>)>> {
    let mut transactions = Vec::new();
    let mut current: Option<TransactionBuilder> = None;
    let mut line_num: u32 = 0;

    for line in content.lines() {
        line_num += 1;

        if line.trim().is_empty() {
            if let Some(b) = current.take() {
                transactions.push(b.build(source_file, id_key)?);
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
            if let Some(comment) = trimmed.strip_prefix(';') {
                if let Some(b) = current.as_mut() {
                    if let Some(meta) = parse_glean_comment(line) {
                        b.apply_meta(meta);
                    } else if b.postings.is_empty() && b.elided.is_none() {
                        // A comment line before the first posting is the
                        // transaction's own (hledger), like the first line's.
                        b.tx_tags.extend(spreading_tags(comment));
                    }
                }
            } else if let Some(b) = current.as_mut() {
                b.add_posting(line, line_num, source_file)?;
            }
            continue;
        }

        // New transaction header
        if let Some(b) = current.take() {
            transactions.push(b.build(source_file, id_key)?);
        }
        current = Some(TransactionBuilder::from_header(line, line_num, source_file)?);
    }

    if let Some(b) = current {
        transactions.push(b.build(source_file, id_key)?);
    }

    Ok(transactions)
}

// ---- Internal builder ----

struct TransactionBuilder {
    id: Option<Uuid>,
    date: NaiveDate,
    payee: String,
    reviewed: bool,
    /// True when the header carried an explicit `*` or `!`. That flag is the
    /// review state, and a `; glean-reviewed:` comment may not overrule it —
    /// see `apply_meta` (report `t·F4`).
    header_marked: bool,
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
    /// Spreading tags written on the transaction rather than a posting.
    tx_tags: Vec<String>,
}

/// Split off the first whitespace-delimited token, returning it together with
/// the rest of the line, its leading whitespace already skipped.
///
/// ASCII whitespace never appears inside a UTF-8 multi-byte sequence, so these
/// offsets are always char boundaries.
///
/// `journal_rewriter::header_flag_span` walks the header with this too, so the
/// parser and the rewriter cannot disagree about where the status flag sits.
/// They were byte-identical copies of this loop in two modules until now, and
/// "the parser and the rewriter disagree" is exactly the bug class `A:A-JR-2`
/// describes: a transaction glean parses and lists, then cannot edit. One
/// function makes the agreement structural instead of a comment asking two
/// files to stay in step.
pub(crate) fn split_first_token(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() { idx += 1; }
    let start = idx;
    while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() { idx += 1; }
    let token = &s[start..idx];
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() { idx += 1; }
    (token, &s[idx..])
}

impl TransactionBuilder {
    fn from_header(line: &str, line_num: u32, source_file: &str) -> Result<Self> {
        // hledger's header grammar is `DATE [STATUS] [PAYEE]`, separated by any
        // run of whitespace. Splitting on single spaces (report `A:A-PARSER-3`)
        // read a tab-separated header as one giant date token — one such line
        // made the whole data dir unloadable — and read `DATE␣␣* Payee` as an
        // unflagged transaction whose payee began "* ", silently discarding the
        // review state.
        let (date_str, after_date) = split_first_token(line);
        let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
            .map_err(|_| GleanError::ParseError {
                file: source_file.to_string(), line: line_num,
                message: format!("invalid date: {date_str}"),
            })?;

        // The status mark is the token immediately after the date, and only
        // there; the raw remainder after it is the payee, internal spacing and
        // all, because payee text is user data.
        let (second, after_second) = split_first_token(after_date);
        let (reviewed, header_marked, rest) = match second {
            "*" => (true,  true,  after_second),
            "!" => (false, true,  after_second),
            _   => (false, false, after_date),
        };
        // hledger ends the description at a `;`: what follows is the
        // transaction's comment, where its tags live. Reading the `;` as part
        // of the payee made glean disagree with hledger about the same line
        // and lost any `life:` / `spread:` written there. glean's writer
        // never puts a `;` in a payee (it is neutralized on write), so only a
        // hand-written comment lands here.
        let (payee, tx_tags) = match rest.find(';') {
            Some(i) => (rest[..i].trim_end().to_string(), spreading_tags(&rest[i + 1..])),
            None => (rest.trim_end().to_string(), Vec::new()),
        };

        Ok(Self {
            id: None, date, payee, reviewed, header_marked,
            reviewed_by: None, transfer_pair: None, reimburses: None,
            import_source: None, import_file: None, import_line: None,
            auto_categorized: false, notes: None,
            header_line: line_num, postings: Vec::new(),
            elided: None, tx_tags,
        })
    }

    fn apply_meta(&mut self, meta: GleanMeta) {
        match meta {
            GleanMeta::Id(v)             => self.id = Some(v),
            // A transaction records its review state twice: the hledger status
            // flag in the header and glean's own `; glean-reviewed:` comment.
            // When they disagree the header wins, because the header is what
            // hledger reads, what `journal_rewriter::set_transaction_flag`
            // edits, and what a human sees on the line in front of them.
            //
            // Taking the comment unconditionally (report `t·F4`) made
            // `mark_reviewed` forget: the rewriter flipped the header to `*`,
            // the stale `; glean-reviewed: false` beside it stayed, and the
            // next `GleanStore::from_dir` read the transaction back as
            // pending. `tests/sample/simple.journal` carries exactly that
            // comment on all four of its transactions.
            //
            // A header with no flag has nowhere to keep the state, so there
            // the comment still decides — and with neither, it is pending.
            GleanMeta::Reviewed(v)       => if !self.header_marked { self.reviewed = v },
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

    fn add_posting(&mut self, line: &str, line_num: u32, source_file: &str) -> Result<()> {
        let tags = parse_posting_tags(line);
        let clean = match line.find(';') { Some(i) => &line[..i], None => line };
        let parts: Vec<&str> = clean.split_whitespace().collect();
        if parts.is_empty() { return Ok(()); }
        check_account_separator(line, line_num, source_file)?;

        // A posting elides its amount when the account stands alone — and also
        // when the only thing after it is a balance assertion
        // (`assets:checking  = $100.00`, hledger-legal). An assertion states
        // what the account's balance *is*, not what this posting moves, so the
        // amount is still whatever balances the transaction. Reading `=` as the
        // amount token instead failed the load with `invalid amount: =`.
        if parts.len() < 2 || parts[1].starts_with('=') {
            // Elided amount (ledger auto-balancing syntax): keep the account and
            // fill the balancing amount in build().
            //
            // At most one posting may elide its amount — its amount is whatever
            // balances the transaction, and with two the split between them is
            // undetermined. Keeping the first and ignoring the rest (report
            // `A:A-PARSER-1`) folded the dropped leg's balance into the leg that
            // survived, so the transaction still balanced and nothing
            // downstream could tell a leg had been lost. hledger refuses the
            // same file; refuse it here rather than invent an answer.
            if self.elided.is_some() {
                return Err(GleanError::ParseError {
                    file: source_file.to_string(),
                    line: line_num,
                    message: "transaction has more than one posting with no amount".to_string(),
                });
            }
            self.elided = Some((parts[0].to_string(), tags));
            return Ok(());
        }

        let account = parts[0].to_string();
        // An amount is a sign, a commodity symbol and a number, and hledger
        // allows whitespace between the symbol and the number: `$ 50.00`,
        // `-$ 50.00` and `$ -50.00` are the same fifty dollars as `$50.00`.
        // The amount is therefore not always one token. Reading it as `parts[1]`
        // alone (review of `ccb860d`) made the *number* the unexpected trailing
        // token, so such a posting died on `unsupported posting syntax after
        // amount: 50.00` — a message naming the amount itself as the syntax
        // glean cannot read, pointing the user nowhere. glean writes amounts
        // tight (`$50.00`), so the spaced spelling only ever arrives in a file a
        // person or another tool wrote: exactly the file the refusal below
        // exists to protect from a silent wrong number, not to reject outright.
        //
        // Rejoin the symbol to its number and everything after sees the single
        // token it expects — including the trailing-token check, which simply
        // moves along to `parts[3]`. Only a bare commodity symbol is joined, and
        // only to something that starts like a number: `$` with nothing after it
        // is still `invalid amount: $`, and `EUR 50.00` is still refused, since
        // glean records one currency (`A:A-STORE-3`).
        let joined;
        let (amount_token, trailing) = if matches!(parts[1], "$" | "-$" | "+$")
            && parts.get(2).is_some_and(|t| {
                t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+' || c == '.')
            }) {
            joined = format!("{}{}", parts[1], parts[2]);
            (joined.as_str(), parts.get(3))
        } else {
            (parts[1], parts.get(2))
        };
        // The amount is the single token after the account. Joining every token
        // after the account with `""` (report `A:A-PARSER-2`) turned an
        // hledger-legal assertion into the unparseable `-$50.00=$-50.00` and
        // aborted the load of the whole data dir.
        //
        // Exactly one trailing construct is accepted and ignored: a balance
        // assertion, in any of its spellings — `= $-50.00`, the strict
        // `== $-50.00`, or written tight against the amount as
        // `-$50.00=$-50.00`. It restates a balance the postings already imply,
        // so dropping it changes no number.
        //
        // Anything else after the amount *does* change the number. `10.00 EUR`
        // is ten euros and `$10.00 @ $1.20` is ten units at a price — neither is
        // ten dollars, and glean records one currency (`A:A-STORE-3`).
        // `parts[1].split('=').next()` discarded those tokens along with the
        // assertion (review of `1daa2b7`), so both loaded as 10.00 USD: a silent
        // wrong number in the ledger, where hledger and glean's own earlier code
        // had both refused outright. Refuse, and name the token that caused it.
        let amount_str = match amount_token.find('=') {
            // The assertion started inside the amount token; every token after
            // it belongs to the assertion.
            Some(i) => &amount_token[..i],
            None => {
                if let Some(next) = trailing.filter(|t| !t.starts_with('=')) {
                    return Err(GleanError::ParseError {
                        file: source_file.to_string(),
                        line: line_num,
                        message: format!("unsupported posting syntax after amount: {next}"),
                    });
                }
                amount_token
            }
        };
        let amount = parse_amount(amount_str, line_num, source_file)?;
        self.postings.push(Posting { account, amount, currency: "USD".to_string(), tags });
        Ok(())
    }

    fn build(mut self, source_file: &str, id_key: &str) -> Result<(Transaction, Vec<String>)> {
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
        // A transaction with no usable `; glean-id:` used to get a fresh random
        // v4 on every parse (report `A:A-PARSER-4`), so a hand-written entry
        // exported under a different id each run and could never be reviewed,
        // categorized, tagged, split or reconciled — every command carried an
        // id that had already ceased to exist. Derive it instead from where the
        // transaction lives, so the same file read twice yields the same
        // identifiers. `id_key` is the journal's path relative to the journal
        // dir, not its absolute path, so the id also survives moving the data
        // dir or sharing it between machines. Nothing is written back: the
        // journal is the user's file and reading it must not modify it.
        let id = self.id.unwrap_or_else(|| {
            Uuid::new_v5(
                &Uuid::NAMESPACE_OID,
                format!("{id_key}:{}", self.header_line).as_bytes(),
            )
        });
        Ok((Transaction {
            id,
            date: self.date, payee: self.payee, description: None,
            reviewed: self.reviewed, reviewed_by: self.reviewed_by,
            transfer_pair: self.transfer_pair, reimburses: self.reimburses,
            import_source: self.import_source, import_file: self.import_file,
            import_line: self.import_line, auto_categorized: self.auto_categorized,
            notes: self.notes,
            journal_file: source_file.to_string(),
            journal_line: self.header_line,
            postings: self.postings,
        }, self.tx_tags))
    }
}

/// Refuse a posting whose account hledger would read differently from glean.
///
/// hledger ends a posting's account name at the first run of **two or more**
/// whitespace characters (spaces or tabs, in any mix) or at the end of the
/// line; a single space or a single tab is part of the name (verified against
/// hledger 1.40). So `expenses:food $12.50` is, to hledger, an account named // made-up amount
/// `expenses:food $12.50` with no amount, and `expenses:food;kid:emma` is an // made-up amount
/// account named just that. glean used to split on any whitespace and strip at
/// `;` first, reading an amount or a tag hledger never sees: the two tools
/// silently disagreed about the same file, which is how the long-account
/// writer bug (`a498788`) survived until hledger read the output.
///
/// The journal is plain hledger and hledger is the arbiter, so glean must not
/// read such a line its own way. It must not quietly drop the amount either —
/// a ledger written by an older glean may hold these lines, and reading them
/// as hledger does would silently change what they mean. Refuse, naming the
/// file and line, and show the corrected line.
fn check_account_separator(line: &str, line_num: u32, source_file: &str) -> Result<()> {
    let body = line.trim_start();
    // hledger's account span: up to the first run of 2+ whitespace chars, or
    // the end of the line (a single trailing whitespace char is not part of it).
    let mut end = body.len();
    let mut chars = body.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() && chars.peek().is_none_or(|&(_, n)| n.is_whitespace()) {
            end = i;
            break;
        }
    }
    let span = &body[..end];
    // Where glean's own reading of the account stops: the first whitespace or `;`.
    let Some(k) = span.find(|c: char| c.is_whitespace() || c == ';') else {
        return Ok(());
    };
    let (account, after) = (&span[..k], body[k..].trim_start());
    let what = match after.chars().next() {
        Some(';') => Some("the comment"),
        Some('=') => Some("the balance assertion"),
        Some(c) if c.is_ascii_digit() || matches!(c, '$' | '-' | '+' | '.') => Some("the amount"),
        _ => None,
    };
    let message = match what {
        // `! acct  $10` — a posting-level status mark, not a spaced account.
        None if matches!(account, "*" | "!") => format!(
            "posting status marks (\"{account}\" before the account) are not supported by glean: \
             remove the \"{account}\" from \"{}\"",
            body.trim_end()
        ),
        Some(what) => format!(
            "the account is not followed by two or more spaces, so hledger reads \"{span}\" \
             as one account name{}. Put two or more spaces between the account and {what}: \"{account}  {after}\"",
            if what == "the amount" { ", with no amount" } else { "" },
        ),
        None => format!(
            "account name \"{span}\" contains a space: hledger reads it as one account, \
             but glean does not support spaces in account names — rename the account without spaces"
        ),
    };
    Err(GleanError::ParseError { file: source_file.to_string(), line: line_num, message })
}

/// `source_file` is threaded in so an unparseable amount names the journal it
/// came from (report `A:A-PARSER-2`): the error used to carry
/// `file: String::new()`, so "line 4" of nothing identified nothing on a corpus
/// of dozens of month journals.
fn parse_amount(s: &str, line: u32, source_file: &str) -> Result<Decimal> {
    let clean = s.replace(['$', ','], "");
    Decimal::from_str(&clean).map_err(|_| GleanError::ParseError {
        file: source_file.to_string(), line,
        message: format!("invalid amount: {s}"),
    })
}
