//! Loading and merging accent candidate tables.

use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug)]
pub enum TableError {
    Parse(String),
    UnsupportedSchema(u32),
    EmptyCandidates(char),
    MultiCharKey(String),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::Parse(e) => write!(f, "could not parse table: {e}"),
            TableError::UnsupportedSchema(v) => {
                write!(
                    f,
                    "table schema version {v} is newer than this build understands"
                )
            }
            TableError::EmptyCandidates(c) => {
                write!(
                    f,
                    "key '{c}' has an empty candidate list; remove the key instead"
                )
            }
            TableError::MultiCharKey(k) => {
                write!(f, "table key \"{k}\" must be exactly one character")
            }
        }
    }
}

impl std::error::Error for TableError {}

#[derive(Debug, Deserialize)]
struct RawTable {
    schema: u32,
    #[serde(default)]
    meta: Meta,
    #[serde(default)]
    candidates: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub windows_klids: Vec<String>,
}

/// A merged, lookup-ready set of candidate lists.
#[derive(Debug, Default, Clone)]
pub struct AccentTable {
    map: BTreeMap<char, Vec<String>>,
}

impl AccentTable {
    pub const SCHEMA: u32 = 1;

    pub fn new() -> Self {
        Self::default()
    }

    /// Parse one table file and merge it in. Keys already present are
    /// replaced wholesale, not appended to — a layout file that redefines `e`
    /// means "this is the list for `e`", not "add these too".
    pub fn merge_toml(&mut self, s: &str) -> Result<Meta, TableError> {
        let raw: RawTable = toml::from_str(s).map_err(|e| TableError::Parse(e.to_string()))?;
        if raw.schema > Self::SCHEMA {
            return Err(TableError::UnsupportedSchema(raw.schema));
        }
        for (key, list) in raw.candidates {
            let mut chars = key.chars();
            let (Some(base), None) = (chars.next(), chars.next()) else {
                return Err(TableError::MultiCharKey(key));
            };
            if list.is_empty() {
                return Err(TableError::EmptyCandidates(base));
            }
            self.map.insert(base, list);
        }
        Ok(raw.meta)
    }

    /// Layer the user's own bindings over the built-in lists.
    ///
    /// A key with candidates replaces the built-in list; a key with an **empty**
    /// list removes it, which is how someone switches the menu off for one
    /// letter without switching off the feature.
    ///
    /// Unparseable keys are reported rather than ignored: a binding that
    /// silently does nothing is worse than one that says why.
    pub fn apply_overrides<'a, I>(&mut self, overrides: I) -> Vec<String>
    where
        I: IntoIterator<Item = (&'a String, &'a Vec<String>)>,
    {
        let mut problems = Vec::new();
        for (key, list) in overrides {
            let mut chars = key.chars();
            let (Some(base), None) = (chars.next(), chars.next()) else {
                problems.push(format!("binding \"{key}\" must be exactly one character"));
                continue;
            };
            if list.is_empty() {
                self.map.remove(&base);
            } else if list.len() > 9 {
                problems.push(format!(
                    "binding for '{base}' has {} candidates; only the first nine are \
                     reachable by number key",
                    list.len()
                ));
                self.map.insert(base, list.clone());
            } else {
                self.map.insert(base, list.clone());
            }
        }
        problems
    }

    pub fn candidates(&self, base: char) -> Option<&[String]> {
        self.map.get(&base).map(|v| v.as_slice())
    }

    pub fn keys(&self) -> impl Iterator<Item = char> + '_ {
        self.map.keys().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The tables shipped inside the binary, by id.
    #[cfg(feature = "bundled-tables")]
    pub fn bundled(id: &str) -> Option<&'static str> {
        match id {
            "us" => Some(include_str!("../../../data/accents.us.toml")),
            "extended" => Some(include_str!("../../../data/accents.extended.toml")),
            _ => None,
        }
    }

    /// Build a table from a list of bundled table ids, in order.
    #[cfg(feature = "bundled-tables")]
    pub fn from_bundled(ids: &[String]) -> Result<Self, TableError> {
        let mut table = Self::new();
        for id in ids {
            let Some(src) = Self::bundled(id) else {
                return Err(TableError::Parse(format!(
                    "no bundled table named \"{id}\""
                )));
            };
            table.merge_toml(src)?;
        }
        Ok(table)
    }
}
