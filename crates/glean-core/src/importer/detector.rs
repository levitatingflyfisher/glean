use crate::models::config::CustomParserConfig;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Institution {
    ChaseChecking,
    ChaseSapphire,
    Amex,
    Discover,
    CapitalOne,
    CapitalOnePdf,
    Venmo,
    Fidelity,
    FidelityPdf,
    Privacy,
    Citi,
    Square,
    Zelle,
    Ally,
    Wealthfront,
    Sofi,
    /// A pay statement (Rippling, ADP) — booked as one
    /// split transaction by `importer::paystub`, not row by row.
    Paystub,
    Unknown,
}

impl Institution {
    pub fn slug(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "chase-checking",
            Institution::ChaseSapphire => "chase-sapphire",
            Institution::Amex          => "amex",
            Institution::Discover      => "discover",
            Institution::CapitalOne    => "capital-one",
            Institution::CapitalOnePdf => "capital-one-pdf",
            Institution::Venmo         => "venmo",
            Institution::Fidelity      => "fidelity",
            Institution::FidelityPdf   => "fidelity-pdf",
            Institution::Privacy       => "privacy",
            Institution::Citi          => "citi",
            Institution::Square        => "square",
            Institution::Zelle         => "zelle",
            Institution::Ally          => "ally",
            Institution::Wealthfront   => "wealthfront",
            Institution::Sofi          => "sofi",
            Institution::Paystub       => "paystub",
            Institution::Unknown       => "unknown",
        }
    }

    /// Every real institution (not `Unknown`), in display order.
    pub const ALL: &'static [Institution] = &[
        Institution::ChaseChecking, Institution::ChaseSapphire, Institution::Amex,
        Institution::Discover, Institution::CapitalOne, Institution::CapitalOnePdf,
        Institution::Venmo, Institution::Fidelity, Institution::FidelityPdf,
        Institution::Privacy, Institution::Citi, Institution::Square,
        Institution::Zelle, Institution::Ally, Institution::Wealthfront,
        Institution::Sofi, Institution::Paystub,
    ];

    /// Iterate [`Self::ALL`].
    pub fn all() -> impl Iterator<Item = Institution> {
        Self::ALL.iter().cloned()
    }

    /// Inverse of [`Self::slug`]. `None` for an unknown slug and for `Unknown`.
    pub fn from_slug(slug: &str) -> Option<Institution> {
        // A lookup over the real variants rather than a hand-kept match, so
        // it cannot drift from `slug()`.
        Self::all().find(|i| i.slug() == slug)
    }

    /// The bank's name as a person would say it. The `*Pdf` variants share
    /// their bank's name; the format is said separately.
    pub fn display_name(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "Chase Checking",
            Institution::ChaseSapphire => "Chase Sapphire",
            Institution::Amex          => "Amex",
            Institution::Discover      => "Discover",
            Institution::CapitalOne | Institution::CapitalOnePdf => "Capital One",
            Institution::Venmo         => "Venmo",
            Institution::Fidelity | Institution::FidelityPdf => "Fidelity",
            Institution::Privacy       => "Privacy.com",
            Institution::Citi          => "Citi",
            Institution::Square        => "Square",
            Institution::Zelle         => "Zelle",
            Institution::Ally          => "Ally",
            Institution::Wealthfront   => "Wealthfront",
            Institution::Sofi          => "SoFi",
            Institution::Paystub       => "Paystubs (Rippling, ADP)",
            Institution::Unknown       => "Unknown",
        }
    }

    /// Whether glean reads this institution's CSV export.
    pub fn reads_csv(&self) -> bool {
        !matches!(
            self,
            Institution::CapitalOnePdf | Institution::FidelityPdf | Institution::Paystub | Institution::Unknown
        )
    }

    /// Whether glean reads this institution's PDF statement (via pdftotext) —
    /// the variants `detect_institution_from_pdf` can return.
    pub fn reads_pdf(&self) -> bool {
        matches!(
            self,
            Institution::ChaseChecking | Institution::ChaseSapphire | Institution::Amex
                | Institution::CapitalOnePdf | Institution::FidelityPdf | Institution::Paystub
        )
    }

    /// The hledger account to use when no config override is provided.
    pub fn default_account(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "assets:checking:chase",
            Institution::ChaseSapphire => "liabilities:credit:chase-sapphire",
            Institution::Amex          => "liabilities:credit:amex",
            Institution::Discover      => "liabilities:credit:discover",
            Institution::CapitalOne    => "liabilities:credit:capital-one",
            Institution::CapitalOnePdf => "liabilities:credit:capital-one",
            Institution::Venmo         => "assets:venmo",
            Institution::Fidelity      => "assets:retirement:fidelity",
            Institution::FidelityPdf   => "assets:investments:fidelity",
            Institution::Privacy       => "assets:debit:privacy",
            Institution::Citi          => "liabilities:credit:citi",
            Institution::Square        => "assets:square",
            Institution::Zelle         => "assets:checking:zelle",
            Institution::Ally          => "assets:checking:ally",
            Institution::Wealthfront   => "assets:investments:wealthfront",
            Institution::Sofi          => "assets:checking:sofi",
            // A stub's net goes where `[paystub] deposit_account` says; this
            // is only the name an `[import.accounts]` lookup falls back to.
            Institution::Paystub       => "assets:checking",
            Institution::Unknown       => "assets:uncategorized",
        }
    }

    /// The glean-import-source value written into imported transactions.
    pub fn import_source(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "chase-checking-csv",
            Institution::ChaseSapphire => "chase-sapphire-csv",
            Institution::Amex          => "amex-csv",
            Institution::Discover      => "discover-csv",
            Institution::CapitalOne    => "capital-one-csv",
            Institution::CapitalOnePdf => "capital-one-pdf",
            Institution::Venmo         => "venmo-csv",
            Institution::Fidelity      => "fidelity-csv",
            Institution::FidelityPdf   => "fidelity-pdf",
            Institution::Privacy       => "privacy-csv",
            Institution::Citi          => "citi-csv",
            Institution::Square        => "square-csv",
            Institution::Zelle         => "zelle-csv",
            Institution::Ally          => "ally-csv",
            Institution::Wealthfront   => "wealthfront-csv",
            Institution::Sofi          => "sofi-csv",
            Institution::Paystub       => "paystub-pdf",
            Institution::Unknown       => "unknown-csv",
        }
    }
}

/// Detect the institution from the CSV header row.
/// `_path` is available for future filename-based disambiguation if needed.
pub fn detect_institution(_path: &Path, headers: &[String]) -> Institution {
    let h: Vec<&str> = headers.iter().map(|s| s.as_str()).collect();

    // Venmo: either export's header — see `is_venmo_header`.
    if crate::importer::parsers::venmo::is_venmo_header(&h) {
        return Institution::Venmo;
    }
    // Capital One: has "Card No." + both "Debit" and "Credit" columns
    if h.contains(&"Card No.") && h.contains(&"Debit") && h.contains(&"Credit") {
        return Institution::CapitalOne;
    }
    // Amex: has "Card Member"
    if h.contains(&"Card Member") {
        return Institution::Amex;
    }
    // Chase Checking: has "Details" + "Posting Date" + "Balance"
    if h.contains(&"Details") && h.contains(&"Posting Date") && h.contains(&"Balance") {
        return Institution::ChaseChecking;
    }
    // Chase Sapphire: has "Transaction Date" + "Post Date" + "Memo"
    if h.contains(&"Transaction Date") && h.contains(&"Post Date") && h.contains(&"Memo") {
        return Institution::ChaseSapphire;
    }
    // Discover: has "Trans. Date" + "Post Date"
    if h.contains(&"Trans. Date") && h.contains(&"Post Date") {
        return Institution::Discover;
    }
    // Privacy.com: unique "settlement-uuid" + "card-uuid" + "descriptor" headers
    if h.contains(&"settlement-uuid") && h.contains(&"card-uuid") {
        return Institution::Privacy;
    }
    // Citi: has "Status" + "Debit" + "Credit" + "Member Name" (no "Card No." — that's Capital One)
    if h.contains(&"Status") && h.contains(&"Debit") && h.contains(&"Credit")
        && h.contains(&"Member Name")
    {
        return Institution::Citi;
    }
    // Fidelity: unique "Run Date" + "Amount ($)" headers
    if h.contains(&"Run Date") && h.contains(&"Amount ($)") {
        return Institution::Fidelity;
    }
    // Square: unique combination of "Gross Sales" + "Net Total" + "Transaction ID"
    if h.contains(&"Gross Sales") && h.contains(&"Net Total") && h.contains(&"Transaction ID") {
        return Institution::Square;
    }
    // SoFi: headers "Date" + "Description" + "Type" + "Amount" + "Running Balance"
    // (specific — checks for "Running Balance" which is unique to SoFi's export)
    if h.contains(&"Date") && h.contains(&"Description") && h.contains(&"Type")
        && h.contains(&"Amount") && h.contains(&"Running Balance")
    {
        return Institution::Sofi;
    }
    // Ally: 5 cols "Date, Time, Amount, Type, Description" (leading-space variants supported).
    // Must include a "Time" column — that's what distinguishes it from other 5-col exports.
    if (h.contains(&" Date") || h.contains(&"Date"))
        && (h.contains(&" Time") || h.contains(&"Time"))
        && (h.contains(&" Amount") || h.contains(&"Amount"))
        && (h.contains(&" Type") || h.contains(&"Type"))
        && (h.contains(&" Description") || h.contains(&"Description"))
        && h.len() == 5
    {
        return Institution::Ally;
    }
    // Wealthfront: headers "Date" + "Amount" + "Category" + "Description" (4 cols)
    if h.contains(&"Date") && h.contains(&"Amount")
        && h.contains(&"Category") && h.contains(&"Description")
        && h.len() == 4
    {
        return Institution::Wealthfront;
    }
    // Zelle: minimal 4-column CSV "Date,Description,Type,Amount"
    // Must be strictly these 4 — otherwise too generic.
    if h.len() == 4
        && h.contains(&"Date") && h.contains(&"Description")
        && h.contains(&"Type") && h.contains(&"Amount")
    {
        return Institution::Zelle;
    }

    Institution::Unknown
}

/// Find a matching custom parser by inspecting CSV header names.
/// Returns the first config whose `header_contains` tokens all appear in `headers`.
///
/// This is checked AFTER `detect_institution` has returned `Unknown` — a
/// built-in parser always wins over a user-defined one on the same CSV.
pub fn detect_custom_institution(
    headers: &[String],
    configs: &[CustomParserConfig],
) -> Option<String> {
    configs.iter()
        .find(|c| c.matches_headers(headers))
        .map(|c| c.slug.clone())
}

/// Find a matching custom parser by file name (glob match).
/// Returns the first config whose `filename_pattern` matches the file's base name.
pub fn detect_custom_by_filename(
    path: &Path,
    configs: &[CustomParserConfig],
) -> Option<String> {
    let file_name = path.file_name()?.to_str()?;
    configs.iter()
        .find(|c| c.matches_filename(file_name))
        .map(|c| c.slug.clone())
}

/// Detect the institution from `pdftotext -layout` output.
/// Checks the first 1000 characters for distinctive header patterns.
pub fn detect_institution_from_pdf(text: &str) -> Institution {
    // Slice on a char boundary — a multibyte codepoint straddling byte 1000
    // (accented name, €/£, smart quote) would otherwise panic and poison the
    // store mutex for the session. (floor_char_boundary is still unstable.)
    let mut end = text.len().min(1000);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];

    // Amex: "American Express" is uniquely theirs
    if head.contains("American Express") {
        return Institution::Amex;
    }
    // Chase Sapphire: "Sapphire" in the header
    if head.contains("Sapphire") {
        return Institution::ChaseSapphire;
    }
    // Chase Checking: JPMorgan Chase + Checking (and not Sapphire — already handled above)
    if (head.contains("JPMorgan Chase") || head.contains("Chase Total Checking"))
        && head.contains("Checking")
    {
        return Institution::ChaseChecking;
    }
    // Capital One: distinctive branding on statements
    if head.contains("Capital One") {
        return Institution::CapitalOnePdf;
    }
    // Fidelity: distinctive branding on brokerage statements
    if head.contains("Fidelity Investments") || head.contains("Fidelity Brokerage") {
        return Institution::FidelityPdf;
    }
    // Capital One card statements open with the card's name ("Quicksilver
    // Credit Card | …") and print the brand only further down, past `head`.
    // Checked last, so a statement that merely mentions a Capital One
    // payment never outranks its own bank's header.
    if text.contains("capitalone.com") && text.contains("days in Billing Cycle") {
        return Institution::CapitalOnePdf;
    }

    Institution::Unknown
}

/// What the importer reads, for every surface's "Supported:" line — built
/// from [`Institution::ALL`] and the configured custom parsers, so the list
/// cannot drift from the code the way a hand-typed one did.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SupportedFormats {
    /// Banks whose CSV export is detected.
    pub csv: Vec<String>,
    /// Banks whose PDF statement is detected.
    pub pdf: Vec<String>,
    /// `display_name`s of `[[import.custom_parser]]` entries.
    pub custom: Vec<String>,
    /// Whether `pdftotext` is on PATH — PDF import needs it.
    pub pdf_available: bool,
}

impl SupportedFormats {
    pub fn new(custom: &[CustomParserConfig], pdf_available: bool) -> Self {
        let mut csv: Vec<String> = Vec::new();
        let mut pdf: Vec<String> = Vec::new();
        for i in Institution::all() {
            let name = i.display_name().to_string();
            if i.reads_csv() && !csv.contains(&name) { csv.push(name.clone()); }
            if i.reads_pdf() && !pdf.contains(&name) { pdf.push(name); }
        }
        let custom = custom.iter()
            .map(|c| if c.display_name.is_empty() { c.slug.clone() } else { c.display_name.clone() })
            .collect();
        Self { csv, pdf, custom, pdf_available }
    }

    /// The same facts as lines of text, ending with what to do when a bank
    /// is missing.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("CSV: {}", self.csv.join(", "))];
        let needs = if self.pdf_available { "" } else { " (needs pdftotext, not found)" };
        out.push(format!("PDF: {}{needs}", self.pdf.join(", ")));
        if !self.custom.is_empty() {
            out.push(format!("Your custom parsers: {}", self.custom.join(", ")));
        }
        out.push(MISSING_BANK_HINT.to_string());
        out
    }
}

/// What to do when a bank is not in the list.
pub const MISSING_BANK_HINT: &str =
    "Bank missing? Add an [[import.custom_parser]] block to glean.toml (see docs/how-to/import-statements.md), \
     or import the CSV in the desktop app and map its columns.";

#[cfg(test)]
mod pdf_detection_tests {
    use super::*;

    #[test]
    fn detects_chase_checking_from_pdf_text() {
        let text = "JPMorgan Chase Bank, N.A.\n\nCHECKING SUMMARY  Chase Total Checking\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::ChaseChecking);
    }

    #[test]
    fn detects_chase_sapphire_from_pdf_text() {
        let text = "Chase Sapphire Preferred\n\nAccount Number: 4111 XXXX XXXX 1234\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::ChaseSapphire);
    }

    #[test]
    fn detects_amex_from_pdf_text() {
        let text = "American Express\n\nAccount Ending 1004\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::Amex);
    }

    #[test]
    fn returns_unknown_for_unrecognized_text() {
        let text = "Some Other Bank\n\nStatement of Account\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::Unknown);
    }

    #[test]
    fn does_not_panic_when_byte_1000_is_mid_codepoint() {
        // 999 ASCII bytes, then a 3-byte € at bytes 999,1000,1001 — so byte 1000
        // (the slice length) is NOT a UTF-8 char boundary. Routine on statements
        // with accented names or €/£ symbols near the header.
        let text = format!("{}\u{20AC}", "a".repeat(999));
        assert_eq!(detect_institution_from_pdf(&text), Institution::Unknown);
    }
}

#[cfg(test)]
mod supported_formats_tests {
    use super::*;

    /// Adding a variant without listing it in `ALL` must fail here: the match
    /// is exhaustive, so a new variant breaks the build until it is placed.
    #[test]
    fn all_lists_every_real_variant() {
        for i in Institution::ALL {
            match i {
                Institution::Unknown => panic!("Unknown is not a real institution"),
                Institution::ChaseChecking | Institution::ChaseSapphire | Institution::Amex
                | Institution::Discover | Institution::CapitalOne | Institution::CapitalOnePdf
                | Institution::Venmo | Institution::Fidelity | Institution::FidelityPdf
                | Institution::Privacy | Institution::Citi | Institution::Square
                | Institution::Zelle | Institution::Ally | Institution::Wealthfront
                | Institution::Sofi | Institution::Paystub => {}
            }
            assert_eq!(Institution::from_slug(i.slug()).as_ref(), Some(i));
        }
        assert_eq!(Institution::ALL.len(), 17);
    }

    #[test]
    fn the_supported_line_is_built_from_the_enum_and_config() {
        let custom = vec![CustomParserConfig {
            slug: "mycu".into(), display_name: "My Credit Union".into(), ..Default::default()
        }];
        let f = SupportedFormats::new(&custom, false);
        assert!(f.csv.contains(&"SoFi".to_string()) && f.csv.contains(&"Privacy.com".to_string()));
        assert!(!f.csv.contains(&"Unknown".to_string()));
        assert_eq!(
            f.pdf,
            ["Chase Checking", "Chase Sapphire", "Amex", "Capital One", "Fidelity",
             "Paystubs (Rippling, ADP)"],
        );
        assert!(!f.csv.iter().any(|n| n.starts_with("Paystubs")), "paystubs are PDF only");
        assert_eq!(f.csv.iter().filter(|n| *n == "Capital One").count(), 1, "one name per bank");
        let lines = f.lines();
        assert!(lines[1].contains("needs pdftotext"), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("My Credit Union")), "{lines:?}");
        assert!(lines.last().unwrap().starts_with("Bank missing?"), "{lines:?}");
    }
}
