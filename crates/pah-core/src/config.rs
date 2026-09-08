//! User-facing settings.
//!
//! The macOS original is a single boolean flipped with `defaults write`. We
//! keep that boolean as the headline setting (`mode`) and expose the rest as
//! things macOS hard-codes but people have always wanted to change.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What holding a key down does. This is the direct analogue of
/// `ApplePressAndHoldEnabled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// `ApplePressAndHoldEnabled = true` — show the accent menu.
    #[default]
    AccentMenu,
    /// `ApplePressAndHoldEnabled = false` — let the key auto-repeat.
    RepeatCharacter,
}

impl Mode {
    /// Maps to/from the boolean so the CLI can speak `defaults`-ese.
    pub fn from_bool(enabled: bool) -> Self {
        if enabled {
            Mode::AccentMenu
        } else {
            Mode::RepeatCharacter
        }
    }

    pub fn as_bool(self) -> bool {
        matches!(self, Mode::AccentMenu)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Config {
    pub mode: Mode,
    /// How long a key must be held before the menu appears, in milliseconds.
    /// macOS uses roughly 500 ms and does not let you change it.
    pub hold_ms: u64,
    /// Whether arrow-key selection wraps at the ends. macOS clamps.
    pub wrap_selection: bool,
    /// Close an open menu after this long with no interaction, in
    /// milliseconds. `0` disables the timeout.
    ///
    /// macOS has no such timeout, but macOS also cannot lose track of the
    /// window you were typing into. Here, a menu left open while you switch to
    /// an elevated window is invisible to the hook and would otherwise sit
    /// there indefinitely, ready to commit into whatever you focus next.
    pub menu_timeout_ms: u64,
    /// Accent tables to load, in order. Later entries override earlier ones.
    pub tables: Vec<String>,
    /// Executable names (case-insensitive, no path) where press-and-hold is
    /// disabled entirely — games being the obvious case, where swallowing key
    /// repeat would be actively harmful.
    pub excluded_apps: Vec<String>,
    /// Stand down automatically while a fullscreen game or a presentation is
    /// running, without needing every game listed by name.
    pub pause_in_games: bool,
    /// Your own candidate lists, layered over the built-in table.
    ///
    /// A key listed here replaces the built-in list for that key entirely.
    /// An **empty** list switches the menu off for that key while leaving the
    /// rest alone — which is how you keep `a` and `s` behaving normally if you
    /// play games with WASD and would rather not rely on detection.
    ///
    /// ```toml
    /// [bindings]
    /// e = ["é", "è", "ê"]   # just the three you actually use
    /// a = []                # no menu on `a`; it repeats like any other key
    /// ```
    pub bindings: BTreeMap<String, Vec<String>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::AccentMenu,
            hold_ms: 500,
            wrap_selection: false,
            menu_timeout_ms: 5_000,
            tables: vec!["us".to_string()],
            excluded_apps: default_excluded_apps(),
            pause_in_games: true,
            bindings: BTreeMap::new(),
        }
    }
}

fn default_excluded_apps() -> Vec<String> {
    // Held keys mean movement, not text, in these. Shipping a starter list
    // costs nothing and avoids the first bad review.
    ["steam.exe", "steamwebhelper.exe"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// `%APPDATA%\\pressandhold\\config.toml` on Windows,
/// `$XDG_CONFIG_HOME/pressandhold/config.toml` (or `~/.config/...`) elsewhere.
///
/// Both the daemon and the CLI call this. They used to have separate copies
/// that had already drifted — the daemon's fell back to the *current working
/// directory*, which would have let a config file sitting next to the exe
/// (in Downloads, say) drive a global keyboard hook.
/// Where previous versions of the config are kept, so a change that turns out
/// to be wrong can be undone.
pub fn backup_dir() -> Option<std::path::PathBuf> {
    Some(config_path()?.parent()?.join("backups"))
}

pub fn config_path() -> Option<std::path::PathBuf> {
    let dir = if cfg!(windows) {
        std::env::var_os("APPDATA").map(std::path::PathBuf::from)?
    } else {
        match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            Some(xdg) => std::path::PathBuf::from(xdg),
            None => std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config"),
        }
    };
    Some(dir.join("pressandhold").join("config.toml"))
}

impl Config {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("Config is always serializable")
    }

    pub fn excludes(&self, exe_name: &str) -> bool {
        self.excluded_apps
            .iter()
            .any(|a| a.eq_ignore_ascii_case(exe_name))
    }
}
