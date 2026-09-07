//! Loading configuration, and noticing when the user changes it.
//!
//! macOS makes you restart the app (or log out) for a change to
//! `ApplePressAndHoldEnabled` to apply. We watch the file's modification time
//! instead, so `pah set false` takes effect within a second.

use std::path::PathBuf;
use std::time::SystemTime;

use pah_core::{AccentTable, Config, Mode};

use crate::app::note;

pub struct Settings {
    path: PathBuf,
    last_modified: Option<SystemTime>,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            path: pah_core::config_path().unwrap_or_default(),
            last_modified: None,
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// Read the config.
    ///
    /// A *missing* file means defaults — that is a fresh install. An
    /// *unparseable* file falls back to `RepeatCharacter`, which is pure
    /// pass-through, not to defaults. Falling back to defaults would mean a
    /// user who deliberately ran `pah set false` gets keystroke swallowing and
    /// popups switched back on by an unrelated typo, with only a message on a
    /// console they have probably closed. For a global keyboard hook, the safe
    /// failure mode is to do nothing.
    pub fn load(&mut self) -> Config {
        self.last_modified = modified(&self.path);
        match std::fs::read_to_string(&self.path) {
            Ok(text) => match Config::from_toml(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    note(&format!(
                        "config is invalid ({e}); standing down to plain key repeat \
                         until it is fixed"
                    ));
                    Config {
                        mode: Mode::RepeatCharacter,
                        ..Config::default()
                    }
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
                note(&format!("{e}; falling back to the built-in U.S. table"));
                AccentTable::from_bundled(&["us".to_string()])
                    .expect("the U.S. table is always valid")
            }
        }
    }
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}
