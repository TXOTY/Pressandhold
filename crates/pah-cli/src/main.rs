//! `pah` — the control surface.
//!
//! Deliberately shaped like the macOS incantation people already know:
//!
//! ```text
//!   defaults write NSGlobalDomain ApplePressAndHoldEnabled -bool false
//!   pah set false
//! ```
//!
//! Unlike macOS, changes take effect immediately: the daemon watches the
//! config file, so there is no "restart the app / log out" step.

use std::process::ExitCode;

use pah_core::{config_path, AccentTable, Config, Mode};

const USAGE: &str = "\
pressandhold — macOS-style press-and-hold accents for Windows and Linux

USAGE:
    pah <COMMAND>

COMMANDS:
    get                     Print whether the accent menu is enabled (true|false)
    set <true|false>        true  = hold a key to get the accent menu (default)
                            false = hold a key to repeat the character
    reset                   Delete the config and go back to defaults
    show                    Print the effective configuration
    path                    Print the config file path
    tables                  List the accent tables built into this binary
    table <id>              Print one table's candidates
    help                    Show this message

The `get`/`set`/`reset` trio mirrors `defaults read|write|delete
NSGlobalDomain ApplePressAndHoldEnabled` on macOS.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&argv) {
        Ok(out) => {
            if !out.is_empty() {
                println!("{out}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("pah: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(argv: &[&str]) -> Result<String, String> {
    match argv {
        [] | ["help"] | ["--help"] | ["-h"] => Ok(USAGE.trim_end().to_string()),
        ["get"] => Ok(load()?.mode.as_bool().to_string()),
        ["set", value] => {
            let enabled = parse_bool(value)?;
            let mut config = load()?;
            config.mode = Mode::from_bool(enabled);
            save(&config)?;
            Ok(format!(
                "press-and-hold: {}",
                if enabled {
                    "accent menu"
                } else {
                    "repeat character"
                }
            ))
        }
        ["reset"] => {
            let path = config_path().ok_or("could not work out where the config lives")?;
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(format!("removed {}", path.display())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    Ok("already at defaults".to_string())
                }
                Err(e) => Err(format!("could not remove {}: {e}", path.display())),
            }
        }
        ["show"] => Ok(load()?.to_toml().trim_end().to_string()),
        ["path"] => Ok(config_path()
            .ok_or("could not work out where the config lives")?
            .display()
            .to_string()),
        ["tables"] => Ok(list_tables()),
        ["table", id] => show_table(id),
        [cmd, ..] => Err(format!("unknown command \"{cmd}\" — try `pah help`")),
    }
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "accent" | "accent-menu" => Ok(true),
        "false" | "no" | "off" | "0" | "repeat" | "repeat-character" => Ok(false),
        other => Err(format!("expected true or false, got \"{other}\"")),
    }
}

fn load() -> Result<Config, String> {
    let path = config_path().ok_or("could not work out where the config lives")?;
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            Config::from_toml(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

/// Write via a temporary file and rename.
///
/// The daemon polls this file's mtime once a second, so a plain `fs::write`
/// gives it a window in which it can read a half-written file, fail to parse
/// it, and stand down. A rename is atomic, so the daemon sees either the old
/// config or the new one.
fn save(config: &Config) -> Result<(), String> {
    let path = config_path().ok_or("could not work out where the config lives")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, config.to_toml())
        .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("could not replace {}: {e}", path.display()))
}

fn list_tables() -> String {
    let mut out = String::from("built-in accent tables:\n");
    for id in ["us", "extended"] {
        let mut table = AccentTable::new();
        let meta = AccentTable::bundled(id)
            .and_then(|src| table.merge_toml(src).ok())
            .map(|m| m.name)
            .unwrap_or_default();
        out.push_str(&format!("  {id:<10} {meta}\n"));
    }
    out.trim_end().to_string()
}

fn show_table(id: &str) -> Result<String, String> {
    let src = AccentTable::bundled(id).ok_or_else(|| format!("no table named \"{id}\""))?;
    let mut table = AccentTable::new();
    table.merge_toml(src).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for base in table.keys() {
        let list = table.candidates(base).unwrap().join(" ");
        out.push_str(&format!("  {base}   {list}\n"));
    }
    Ok(out.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bool_parsing_accepts_the_shapes_people_actually_type() {
        for yes in ["true", "TRUE", "yes", "on", "1", "accent-menu"] {
            assert!(parse_bool(yes).unwrap(), "{yes}");
        }
        for no in ["false", "No", "off", "0", "repeat"] {
            assert!(!parse_bool(no).unwrap(), "{no}");
        }
        assert!(parse_bool("maybe").is_err());
    }

    #[test]
    fn unknown_commands_fail_loudly() {
        assert!(run(&["frobnicate"]).is_err());
    }

    #[test]
    fn help_is_the_default_output() {
        assert!(run(&[]).unwrap().contains("USAGE"));
    }

    #[test]
    fn table_dump_lists_candidates() {
        let out = show_table("us").unwrap();
        assert!(out.contains("ñ"));
        assert!(show_table("nope").is_err());
    }

    #[test]
    fn config_round_trips_through_toml() {
        let c = Config {
            mode: Mode::RepeatCharacter,
            hold_ms: 350,
            ..Config::default()
        };
        let back = Config::from_toml(&c.to_toml()).unwrap();
        assert_eq!(back, c);
    }
}
