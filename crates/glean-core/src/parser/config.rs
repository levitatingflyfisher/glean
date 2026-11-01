use crate::{error::{GleanError, Result}, models::config::GleanConfig};
use std::path::Path;

pub fn parse_config_file(path: &Path) -> Result<GleanConfig> {
    let content = std::fs::read_to_string(path)?;
    toml::from_str(&content).map_err(|e| GleanError::ConfigError(e.to_string()))
}
