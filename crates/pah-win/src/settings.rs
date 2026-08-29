//! Loading configuration, and noticing when the user changes it.
//!
//! macOS makes you restart the app (or log out) for a change to
//! `ApplePressAndHoldEnabled` to apply. We watch the file's modification time
//! instead, so `pah set false` takes effect within a second.

use std::path::PathBuf;
use std::time::SystemTime;

use pah_core::{AccentTable, Config};

pub struct Settings {
    path: PathBuf,
    last_modified: Option<SystemTime>,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            path: config_path(),
            last_modified: None,
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// Read the config, falling back to defaults on anything unreadable — a
    /// typo in a TOML file must never leave the user without a keyboard.
    pub fn load(&mut self) -> Config {
        self.last_modified = modified(&self.path);
        match std::fs::read_to_string(&self.path) {
            Ok(text) => match Config::from_toml(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("pressandhold: ignoring invalid config ({e}); using defaults");
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        }
    }

    /// `Some(config)` when the file changed since the last load.
    pub fn reload_if_changed(&mut self) -> Option<Config> {
        let now = modified(&self.path);
        if now == self.last_modified {
            return None;
        }
        Some(self.load())
    }

    pub fn table_for(config: &Config) -> AccentTable {
        match AccentTable::from_bundled(&config.tables) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("pressandhold: {e}; falling back to the built-in U.S. table");
                AccentTable::from_bundled(&["us".to_string()])
                    .expect("the U.S. table is always valid")
            }
        }
    }
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("pressandhold").join("config.toml")
}
