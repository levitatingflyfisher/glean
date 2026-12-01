use crate::{error::{GleanError, Result}, models::config::GleanConfig};
use std::path::Path;

pub fn parse_config_file(path: &Path) -> Result<GleanConfig> {
    parse_config_str(&std::fs::read_to_string(path)?)
}

/// [`parse_config_file`] on text that is not (yet) a file.
///
/// Report `A:A-STORE-3b`: `GleanStore::update_config` needs to ask "would the
/// load path accept this?" *before* the patched TOML reaches disk, and reading
/// it back from the file it is trying not to write is not an option. Splitting
/// the parse out keeps one answer to that question for both callers.
pub fn parse_config_str(content: &str) -> Result<GleanConfig> {
    let config: GleanConfig =
        toml::from_str(content).map_err(|e| GleanError::ConfigError(e.to_string()))?;
    // A setting glean cannot honour is refused here rather than ignored —
    // this is the single load path, so every caller gets the same answer.
    config.currency.validate()?;
    Ok(config)
}
