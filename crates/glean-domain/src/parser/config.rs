use crate::{error::{GleanError, Result}, models::config::GleanConfig};

/// Parse `glean.toml` text and validate all settings through the single domain
/// load path shared across native and wasm targets.
pub fn parse_config_str(content: &str) -> Result<GleanConfig> {
    let config: GleanConfig =
        toml::from_str(content).map_err(|e| GleanError::ConfigError(e.to_string()))?;
    // A setting glean cannot honour is refused here rather than ignored:
    // this is the single load path, so every caller gets the same answer.
    config.currency.validate()?;
    Ok(config)
}
