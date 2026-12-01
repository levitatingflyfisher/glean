pub use glean_domain::parser::config::*;

use crate::{error::Result, models::config::GleanConfig};
use std::path::Path;

pub fn parse_config_file(path: &Path) -> Result<GleanConfig> {
    parse_config_str(&std::fs::read_to_string(path)?)
}
