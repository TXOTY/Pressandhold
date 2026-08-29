//! User-facing settings.
//!
//! The macOS original is a single boolean flipped with `defaults write`. We
//! keep that boolean as the headline setting (`mode`) and expose the rest as
//! things macOS hard-codes but people have always wanted to change.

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
    /// Accent tables to load, in order. Later entries override earlier ones.
    pub tables: Vec<String>,
    /// Executable names (case-insensitive, no path) where press-and-hold is
    /// disabled entirely — games being the obvious case, where swallowing key
    /// repeat would be actively harmful.
    pub excluded_apps: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::AccentMenu,
            hold_ms: 500,
            wrap_selection: false,
            tables: vec!["us".to_string()],
            excluded_apps: default_excluded_apps(),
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
