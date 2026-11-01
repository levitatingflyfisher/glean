pub mod csv_common;
pub mod pdf_common;
pub mod chase_checking;
pub mod chase_sapphire;
pub mod amex;
pub mod discover;
pub mod capital_one;
pub mod venmo;
pub mod fidelity;
pub mod chase_checking_pdf;
pub mod chase_sapphire_pdf;
pub mod privacy;
pub mod citi;
pub mod amex_pdf;
pub mod square;
pub mod zelle;
pub mod ally;
pub mod wealthfront;
pub mod sofi;
pub mod capital_one_pdf;
pub mod fidelity_pdf;
pub mod generic;

use crate::{error::Result, importer::record::ImportRecord};
use std::path::Path;

pub trait CsvParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>>;
}

/// Parser for a PDF bank statement's extracted text (from `pdftotext -layout`).
/// Each impl handles one institution's statement layout.
pub trait PdfParser {
    fn parse_text(&self, text: &str) -> crate::error::Result<Vec<crate::importer::record::ImportRecord>>;
}
