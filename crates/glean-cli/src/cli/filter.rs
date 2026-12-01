//! The one set of filter flags every read command takes.
//!
//! clig: "use the same flag names for the same things". `--tag`, `--account`,
//! `--payee`, `--from`/`--to` and the period flags `--month`/`--year` mean
//! the same thing on `status`, `search`, `export`, `review` and `tag
//! list|totals`, because every one of them flattens [`ScopeArgs`] and
//! [`ScopeArgs::resolve`] is the only code that turns flags into a
//! `glean_core::store::Scope`. Documented once, in docs/reference/cli.md
//! § Filtering.

use anyhow::{bail, Result};
use chrono::NaiveDate;
use glean_core::store::Basis;
use glean_core::store::Scope;

#[derive(clap::Args, Debug, Clone, Default)]
#[command(next_help_heading = "Filtering (docs/reference/cli.md#filtering)")]
pub struct ScopeArgs {
    /// Only transactions carrying this key:value tag (repeatable; all must match)
    #[arg(long = "tag", value_name = "KEY:VALUE")]
    pub tags: Vec<String>,
    /// Only transactions with a leg in this category or one under it (repeatable; any may match; ANDed with --account)
    #[arg(long = "category", value_name = "PREFIX")]
    pub categories: Vec<String>,
    /// Only transactions touching this account or one under it (repeatable; any may match)
    #[arg(long = "account", value_name = "PREFIX")]
    pub accounts: Vec<String>,
    /// Only payees containing TEXT (case-insensitive)
    #[arg(long, value_name = "TEXT")]
    pub payee: Option<String>,
    /// First date to include
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = parse_date, conflicts_with_all = ["month", "year"])]
    pub from: Option<NaiveDate>,
    /// Last date to include
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = parse_date, conflicts_with_all = ["month", "year"])]
    pub to: Option<NaiveDate>,
    /// One month
    #[arg(long, value_name = "YYYY-MM", value_parser = parse_month)]
    pub month: Option<String>,
    /// One calendar year
    #[arg(long, value_name = "YYYY", value_parser = parse_year)]
    pub year: Option<i32>,
    /// How money is counted: `paid` (the default — as it left your everyday
    /// accounts; card purchases count when charged) or `spread` (big purchases
    /// and yearly bills spread over the months they cover). Only reports that
    /// count money take it.
    #[arg(long, value_name = "paid|spread", value_parser = parse_basis)]
    pub basis: Option<Basis>,
}

/// `--basis`'s value parser: `paid` or `spread`.
fn parse_basis(s: &str) -> Result<Basis, String> {
    s.parse()
}

/// The years a period flag may name. A year chrono cannot represent (262143
/// and up) used to turn into an *open* bound — "every date" — so `export
/// --year 262143` listed everything and `categorize … --year 300000`
/// rewrote a 2026 charge. Every `--year`, `--month`, `--from` and `--to`
/// goes through the parsers below, which refuse anything outside this range
/// as a usage error (clap's exit 2) before a journal is opened.
pub const FIRST_YEAR: i32 = glean_core::store::FIRST_YEAR;
pub const LAST_YEAR: i32 = glean_core::store::LAST_YEAR;

fn year_in_range(y: i64) -> Result<i32, String> {
    if (FIRST_YEAR as i64..=LAST_YEAR as i64).contains(&y) {
        Ok(y as i32)
    } else {
        Err(format!("the year must be between {FIRST_YEAR} and {LAST_YEAR}"))
    }
}

/// `--year`'s value parser (also `tithing --year`, `void --year`). Parses as
/// clap's `i32` parser does — an `i64` first, so `abc` still reads `invalid
/// digit found in string` — then checks the range.
pub fn parse_year(s: &str) -> Result<i32, String> {
    let y: i64 = s.parse().map_err(|e: std::num::ParseIntError| e.to_string())?;
    year_in_range(y)
}

/// `--from` / `--to`: chrono's `FromStr` (clap's parser for `NaiveDate`),
/// then the range.
pub fn parse_date(s: &str) -> Result<NaiveDate, String> {
    use chrono::Datelike;
    let d: NaiveDate = s.parse().map_err(|e: chrono::ParseError| e.to_string())?;
    year_in_range(d.year() as i64)
        .map(|_| d)
        .map_err(|_| format!("the date must be between {FIRST_YEAR}-01-01 and {LAST_YEAR}-12-31"))
}

/// `--month`: passed through as given. Every check — shape, month, year
/// range — is [`ScopeArgs::resolve`]'s, so a bad `--month` gets one message
/// ([`bad_month`]) whatever is wrong with it (S-8: there used to be three).
fn parse_month(s: &str) -> Result<String, String> {
    Ok(s.to_string())
}

/// A filter flag the caller has to fix — reported as a usage error (exit 2),
/// the way clap reports the flags it checks itself.
#[derive(Debug)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// The one refusal for a `--month` glean cannot read: the value as given and
/// the form it takes.
fn bad_month(m: &str) -> anyhow::Error {
    anyhow::Error::new(UsageError(format!(
        "--month {m:?} is not a month glean can read — give the year and month as YYYY-MM, \
         e.g. --month 2026-03 (years {FIRST_YEAR}-{LAST_YEAR})"
    )))
}

/// The period part of a filter, kept apart because some reports are shaped
/// by it (`status` prints `=== 2026 03 ===` for a month).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    All,
    Month(i32, u32),
    Year(i32),
    /// `--from` and/or `--to`.
    Range(Option<NaiveDate>, Option<NaiveDate>),
}

impl Period {
    /// Inclusive first and last day, `None` for an open end.
    pub fn bounds(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        match *self {
            Period::All => (None, None),
            Period::Month(y, m) => {
                let first = NaiveDate::from_ymd_opt(y, m, 1);
                let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) };
                (first, next.and_then(|d| d.pred_opt()))
            }
            Period::Year(y) => (NaiveDate::from_ymd_opt(y, 1, 1), NaiveDate::from_ymd_opt(y, 12, 31)),
            Period::Range(f, t) => (f, t),
        }
    }

    /// How reports name the period: `2026-03`, `2026`, `all dates`,
    /// `2025-12-01 to 2026-01-31`.
    pub fn label(&self) -> String {
        match *self {
            Period::All => "all dates".into(),
            Period::Month(y, m) => format!("{y}-{m:02}"),
            Period::Year(y) => y.to_string(),
            Period::Range(Some(f), Some(t)) => format!("{f} to {t}"),
            Period::Range(Some(f), None) => format!("from {f}"),
            Period::Range(None, Some(t)) => format!("through {t}"),
            Period::Range(None, None) => "all dates".into(),
        }
    }
}

/// Resolved flags: a period plus the other criteria.
#[derive(Debug, Clone)]
pub struct Filter {
    pub period: Period,
    /// Tags, accounts, payee — everything but the dates — and the basis.
    pub criteria: Scope,
    /// `--basis` was given (rather than the default).
    pub basis_given: bool,
}

impl Filter {
    /// The full scope: criteria bounded by the period.
    pub fn scope(&self) -> Scope {
        let (from, to) = self.period.bounds();
        Scope { from, to, ..self.criteria.clone() }
    }

    /// True when nothing but (possibly) a period was given. The basis is not
    /// a filter.
    pub fn is_unfiltered(&self) -> bool {
        self.criteria.is_everything()
    }

    /// Refuse `--basis` on a command that lists transactions rather than
    /// counting money: ignoring it would let a caller think it did something.
    pub fn refuse_basis(&self, command: &str) -> Result<()> {
        if self.basis_given {
            return Err(anyhow::Error::new(UsageError(format!(
                "--basis changes how money is counted; `glean {command}` lists transactions and counts none — drop --basis"
            ))));
        }
        Ok(())
    }
}

impl ScopeArgs {
    /// Turn the flags into a [`Filter`] — the one place that happens.
    ///
    /// `--year Y --month N` (the old spelling `search`, `export` and `review`
    /// used) still works, with a one-line deprecation warning on stderr that
    /// shows the new form; a bare `--month N` with no year is refused with the
    /// fix, since the year it would mean is a guess.
    pub fn resolve(&self) -> Result<Filter> {
        for t in &self.tags {
            if Scope::tag(t).validate().is_err() {
                bail!("invalid tag {t:?}: a tag is key:value with exactly one ':' and no spaces, commas or ';' — e.g. --tag trip:alps");
            }
        }
        let criteria = Scope {
            tags: self.tags.iter().map(|t| t.trim().to_string()).collect(),
            categories: self.categories.iter().map(|a| a.trim().trim_end_matches(':').to_string()).collect(),
            accounts: self.accounts.iter().map(|a| a.trim().trim_end_matches(':').to_string()).collect(),
            payee_contains: self.payee.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(str::to_string),
            from: None,
            to: None,
            basis: self.basis.unwrap_or(Basis::DEFAULT),
        };
        criteria.validate().map_err(|e| anyhow::anyhow!("{e} — see `glean <command> --help` under Filtering"))?;

        let period = match (&self.month, self.year) {
            (Some(m), year) => {
                if let Some((y, mo)) = parse_year_month(m) {
                    if year_in_range(y as i64).is_err() {
                        return Err(bad_month(m));
                    }
                    if year.is_some() {
                        bail!("--month {m} already names its year — drop --year");
                    }
                    Period::Month(y, mo)
                } else {
                    // The old `--year Y --month N` spelling still works, with a
                    // warning; a bare month number has no year to mean.
                    match (year, m.trim().parse::<u32>()) {
                        (Some(y), Ok(mo)) if (1..=12).contains(&mo) => {
                            eprintln!("warning: `--year {y} --month {mo}` is deprecated; use `--month {y}-{mo:02}`");
                            Period::Month(y, mo)
                        }
                        _ => return Err(bad_month(m)),
                    }
                }
            }
            (None, Some(y)) => Period::Year(y),
            (None, None) if self.from.is_some() || self.to.is_some() => {
                if let (Some(f), Some(t)) = (self.from, self.to) {
                    if f > t {
                        bail!("--from {f} is after --to {t}");
                    }
                }
                Period::Range(self.from, self.to)
            }
            (None, None) => Period::All,
        };
        Ok(Filter { period, criteria, basis_given: self.basis.is_some() })
    }
}

/// `YYYY-MM` → (year, month); anything else → None.
fn parse_year_month(s: &str) -> Option<(i32, u32)> {
    let (y, m) = s.trim().split_once('-')?;
    if y.len() != 4 || m.is_empty() || m.len() > 2 {
        return None;
    }
    let (y, m) = (y.parse().ok()?, m.parse().ok()?);
    (1..=12).contains(&m).then_some((y, m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> ScopeArgs {
        ScopeArgs::default()
    }

    #[test]
    fn periods_resolve_to_inclusive_bounds() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
        let f = ScopeArgs { month: Some("2024-02".into()), ..args() }.resolve().unwrap();
        assert_eq!(f.period.bounds(), (d("2024-02-01"), d("2024-02-29")));
        let f = ScopeArgs { year: Some(2025), ..args() }.resolve().unwrap();
        assert_eq!(f.scope().from, d("2025-01-01"));
        assert_eq!(f.scope().to, d("2025-12-31"));
        assert_eq!(ScopeArgs::default().resolve().unwrap().period, Period::All);
    }

    #[test]
    fn the_old_year_month_spelling_still_resolves() {
        let f = ScopeArgs { year: Some(2026), month: Some("3".into()), ..args() }.resolve().unwrap();
        assert_eq!(f.period, Period::Month(2026, 3));
    }

    #[test]
    fn ambiguous_or_malformed_periods_are_refused_with_the_fix() {
        let e = ScopeArgs { month: Some("3".into()), ..args() }.resolve().unwrap_err().to_string();
        assert!(e.contains("--month 2026-03") || e.contains("YYYY-MM"), "{e}");
        assert!(ScopeArgs { month: Some("2026-13".into()), ..args() }.resolve().is_err());
        assert!(ScopeArgs { month: Some("2026-03".into()), year: Some(2026), ..args() }.resolve().is_err());
    }

    /// S-8: every unreadable `--month` gets the same sentence — the value as
    /// given, then the form it takes.
    #[test]
    fn every_bad_month_gets_one_message_naming_the_value_and_the_form() {
        let cases: [(&str, Option<i32>); 8] = [
            ("13", None), ("2026-13", None), ("notamonth", None), ("3", None),
            ("13", Some(2026)), ("2026-00", None), ("1899-12", None), ("0000-01", None),
        ];
        for (m, year) in cases {
            let e = ScopeArgs { month: Some(m.into()), year, ..args() }.resolve().unwrap_err().to_string();
            assert_eq!(e, bad_month(m).to_string(), "--month {m} (year {year:?})");
            assert!(e.contains(&format!("{m:?}")) && e.contains("YYYY-MM") && e.contains("--month 2026-03"), "{e}");
        }
    }

    #[test]
    fn criteria_are_kept_apart_from_the_period() {
        let f = ScopeArgs {
            tags: vec!["trip:alps".into()],
            accounts: vec!["liabilities:sample-card:".into()],
            payee: Some("  ".into()),
            year: Some(2026),
            ..args()
        }
        .resolve()
        .unwrap();
        assert_eq!(f.criteria.accounts, vec!["liabilities:sample-card"]);
        assert_eq!(f.criteria.payee_contains, None, "a blank payee filters nothing");
        let c = ScopeArgs { categories: vec!["expenses:food:".into()], ..args() }.resolve().unwrap();
        assert_eq!(c.criteria.categories, vec!["expenses:food"]);
        assert!(!c.is_unfiltered());
        assert!(f.criteria.from.is_none());
        assert!(!f.is_unfiltered());
    }

    #[test]
    fn years_outside_1900_to_9999_are_refused_with_the_range() {
        assert_eq!(parse_year("1900"), Ok(1900));
        assert_eq!(parse_year("9999"), Ok(9999));
        for y in ["1899", "10000", "262143", "300000", "-5", "3000000000"] {
            let e = parse_year(y).unwrap_err();
            assert!(e.contains("1900") && e.contains("9999"), "{y}: {e}");
        }
        assert_eq!(parse_year("abc").unwrap_err(), "invalid digit found in string");
        assert!(parse_date("1899-12-31").unwrap_err().contains("1900-01-01"));
        assert!(parse_date("+10000-01-01").is_err());
        assert!(parse_date("2026-02-30").is_err());
        assert!(parse_date("9999-12-31").is_ok());
        // `resolve` owns every `--month` check, so the value passes through.
        assert_eq!(parse_month("1899-12"), Ok("1899-12".into()));
        assert_eq!(parse_month("3"), Ok("3".into()));
        assert_eq!(parse_month("2026-13"), Ok("2026-13".into()));
    }

    #[test]
    fn a_bad_tag_names_the_shape() {
        let e = ScopeArgs { tags: vec!["alps".into()], ..args() }.resolve().unwrap_err().to_string();
        assert!(e.contains("key:value"), "{e}");
    }
}
