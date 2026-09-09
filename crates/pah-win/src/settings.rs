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
        let mut table = match AccentTable::from_bundled(&config.tables) {
            Ok(t) => t,
            Err(e) => {
                note(&format!("{e}; falling back to the built-in U.S. table"));
                AccentTable::from_bundled(&["us".to_string()])
                    .expect("the U.S. table is always valid")
            }
        };
        // The user's own bindings go on last, so they win.
        for problem in table.apply_overrides(config.bindings.iter()) {
            note(&problem);
        }
        table
    }

    /// Write the config, keeping the previous version so it can be undone.
    pub fn save(&mut self, config: &Config) -> Result<(), String> {
        snapshot(&self.path)?;
        write_atomically(&self.path, &config.to_toml())?;
        self.last_modified = modified(&self.path);
        Ok(())
    }

    /// Create the file if it has never been written, so "Edit settings" opens
    /// something with the current values in it rather than an empty document.
    pub fn ensure_exists(&mut self, config: &Config) {
        if !self.path.exists() {
            if let Err(e) = self.save(config) {
                note(&e);
            }
        }
    }

    /// Roll back to the most recent snapshot. Returns its file name.
    pub fn undo(&mut self) -> Result<String, String> {
        let dir = pah_core::backup_dir().ok_or("no backup directory")?;
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|_| "nothing has been changed yet, so there is nothing to undo".to_string())?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        entries.sort();
        let newest = entries
            .pop()
            .ok_or("nothing has been changed yet, so there is nothing to undo")?;
        let text = std::fs::read_to_string(&newest)
            .map_err(|e| format!("could not read {}: {e}", newest.display()))?;
        // Snapshot the current state first, so undo is itself undoable.
        snapshot(&self.path)?;
        write_atomically(&self.path, &text)?;
        // Deliberately do NOT refresh `last_modified` here. The daemon reloads
        // by comparing it against the file's mtime, so stamping it now would
        // mean the restored settings sit on disk while the old ones stay live —
        // the user is told "restored" and nothing changes.
        Ok(newest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default())
    }
}

/// Copy the current config into the backups folder before overwriting it.
///
/// Changing a binding is the kind of edit that can leave the feature not
/// working in a way that is hard to reason about — and the person making it may
/// not be comfortable hand-editing TOML back. Keeping the previous version
/// costs a few kilobytes and turns a scary edit into a reversible one.
fn snapshot(path: &PathBuf) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let dir = pah_core::backup_dir().ok_or("no backup directory")?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let stamp = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    std::fs::copy(path, dir.join(format!("config-{stamp}.toml")))
        .map_err(|e| format!("could not back up the config: {e}"))?;
    prune(&dir);
    Ok(())
}

/// Keep the last twenty. Enough to undo a bad afternoon, not enough to notice.
fn prune(dir: &PathBuf) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    while files.len() > 20 {
        let oldest = files.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
}

/// Temp file plus rename, so the daemon's once-a-second poll can never read a
/// half-written file and stand down because it failed to parse.
fn write_atomically(path: &PathBuf, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("could not replace {}: {e}", path.display()))
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}
