//! User configuration: ~/.config/claude-usage-tray/config.json

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub limit_5h_tokens: u64,
    pub limit_week_tokens: u64,
    pub count_cache_reads: bool,
    pub refresh_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            limit_5h_tokens: 2_000_000,
            limit_week_tokens: 20_000_000,
            count_cache_reads: false,
            refresh_seconds: 60,
        }
    }
}

/// Minimum allowed `refresh_seconds` in config (also enforced when reading).
pub const MIN_REFRESH_SECONDS: u64 = 30;

impl Config {
    /// Interval between usage refreshes; never less than [`MIN_REFRESH_SECONDS`].
    pub fn refresh_interval(&self) -> Duration {
        Duration::from_secs(self.refresh_seconds.max(MIN_REFRESH_SECONDS))
    }
}

/// Claude Code config directory (`CLAUDE_CONFIG_DIR` or `~/.claude`).
pub fn claude_config_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".claude"))
}

/// `~/.claude/projects` or `$CLAUDE_CONFIG_DIR/projects`.
pub fn claude_projects_dir() -> PathBuf {
    claude_config_dir().join("projects")
}

/// OAuth credentials file used by Claude Code.
pub fn credentials_path() -> PathBuf {
    claude_config_dir().join(".credentials.json")
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    home_dir().join(".config/claude-usage-tray/config.json")
}

/// Parses the JSON; missing keys take their default value.
pub fn parse(text: &str) -> Result<Config, serde_json::Error> {
    serde_json::from_str(text)
}

/// Loads the configuration. If the file does not exist, it is created with the default values.
/// If it exists but is invalid, the default values are used WITHOUT overwriting it
/// (the Python version overwrites it).
pub fn load_or_create(path: &Path) -> Config {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text).unwrap_or_default(),
        Err(_) => {
            let cfg = Config::default();
            let _ = write_config(path, &cfg);
            cfg
        }
    }
}

fn write_config(path: &Path, cfg: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    fs::write(path, json + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let c = Config::default();
        assert_eq!(c.limit_5h_tokens, 2_000_000);
        assert_eq!(c.limit_week_tokens, 20_000_000);
        assert!(!c.count_cache_reads);
        assert_eq!(c.refresh_seconds, 60);
    }

    #[test]
    fn partial_json_fills_defaults() {
        let c = parse(r#"{"limit_5h_tokens": 5, "count_cache_reads": true}"#).unwrap();
        assert_eq!(c.limit_5h_tokens, 5);
        assert!(c.count_cache_reads);
        assert_eq!(c.limit_week_tokens, 20_000_000);
        assert_eq!(c.refresh_seconds, 60);
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse("{not json").is_err());
    }

    #[test]
    fn zero_refresh_uses_minimum() {
        let c = Config { refresh_seconds: 0, ..Config::default() };
        assert_eq!(c.refresh_interval(), Duration::from_secs(MIN_REFRESH_SECONDS));
    }

    #[test]
    fn creates_file_if_missing() {
        let dir = std::env::temp_dir().join(format!("cut-rs-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);
        let cfg = load_or_create(&path);
        assert_eq!(cfg, Config::default());
        assert!(path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
