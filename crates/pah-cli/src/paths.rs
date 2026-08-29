//! Where the config lives, without pulling in a directories crate for four
//! lines of logic.

use std::path::PathBuf;

/// `%APPDATA%\pressandhold\config.toml` on Windows,
/// `$XDG_CONFIG_HOME/pressandhold/config.toml` (or `~/.config/...`) elsewhere.
pub fn config_path() -> PathBuf {
    let mut dir = config_dir();
    dir.push("pressandhold");
    dir.push("config.toml");
    dir
}

fn config_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata);
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config")
}
