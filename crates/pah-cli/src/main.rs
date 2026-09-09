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

use pah_core::{backup_dir, config_path, AccentTable, Config, Mode};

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

  Changing what a key offers:
    bindings                Show which keys you have customised
    bind <key> <chars...>   Set your own candidates, in order
                            e.g. pah bind e é è ê
    bind <key> off          No menu on that key — it just repeats.
                            Useful for a and s if you play games with WASD.
    unbind <key>            Go back to the built-in list for that key

  Changing your mind:
    history                 List saved versions of your settings
    undo                    Go back to the version before your last change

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
            // Snapshot first. Reset is the most destructive command here, so it
            // is the one that most needs to be reversible with `pah undo`.
            snapshot()?;
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(format!(
                    "removed {}\nBack to defaults. `pah undo` restores what you had.",
                    path.display()
                )),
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
        ["bindings"] => show_bindings(),
        ["bind", key, rest @ ..] if !rest.is_empty() => bind(key, rest),
        ["unbind", key] => unbind(key),
        ["history"] => history(),
        ["undo"] => undo(),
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
    snapshot()?;
    let path = config_path().ok_or("could not work out where the config lives")?;
    write_atomically(&path, &config.to_toml())
}

fn write_atomically(path: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("could not replace {}: {e}", path.display()))
}

/// Every write keeps the previous version, so a change that turns out to be
/// wrong is one command away from being undone.
fn snapshot() -> Result<(), String> {
    let path = config_path().ok_or("could not work out where the config lives")?;
    if !path.exists() {
        return Ok(());
    }
    let dir = backup_dir().ok_or("could not work out where backups go")?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    std::fs::copy(&path, dir.join(format!("config-{stamp}.toml")))
        .map_err(|e| format!("could not back up the config: {e}"))?;
    Ok(())
}

fn saved_versions() -> Result<Vec<std::path::PathBuf>, String> {
    let dir = backup_dir().ok_or("could not work out where backups go")?;
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<_> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    Ok(files)
}

fn history() -> Result<String, String> {
    let files = saved_versions()?;
    if files.is_empty() {
        return Ok("No saved versions yet — nothing has been changed.".to_string());
    }
    let mut out = String::from("Saved versions, oldest first. `pah undo` restores the last one.\n");
    for f in &files {
        out.push_str(&format!(
            "  {}\n",
            f.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(out.trim_end().to_string())
}

fn undo() -> Result<String, String> {
    let mut files = saved_versions()?;
    let newest = files
        .pop()
        .ok_or("Nothing has been changed yet, so there is nothing to undo.")?;
    let text = std::fs::read_to_string(&newest)
        .map_err(|e| format!("could not read {}: {e}", newest.display()))?;
    Config::from_toml(&text)
        .map_err(|e| format!("the saved version is not valid, so it was not restored: {e}"))?;
    // Snapshot the current state first, so undo is itself undoable.
    snapshot()?;
    let path = config_path().ok_or("could not work out where the config lives")?;
    write_atomically(&path, &text)?;
    Ok(format!(
        "Restored the settings from before your last change ({}).\nRun `pah undo` again to step back further.",
        newest.file_name().unwrap_or_default().to_string_lossy()
    ))
}

fn parse_key(key: &str) -> Result<String, String> {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(_), None) => Ok(key.to_string()),
        _ => Err(format!(
            "\"{key}\" is not a single key. Bind one character at a time, e.g. `pah bind e é è ê`"
        )),
    }
}

fn bind(key: &str, values: &[&str]) -> Result<String, String> {
    let key = parse_key(key)?;
    let mut config = load()?;

    // `off` reads better than an empty list on a command line, and it is the
    // thing people actually want for a and s when they play games.
    let off = values.len() == 1 && values[0].eq_ignore_ascii_case("off");
    let candidates: Vec<String> = if off {
        Vec::new()
    } else {
        values.iter().map(|s| s.to_string()).collect()
    };
    if candidates.len() > 9 {
        return Err(format!(
            "{} candidates given, but only the first nine are reachable by number key",
            candidates.len()
        ));
    }

    config.bindings.insert(key.clone(), candidates.clone());
    save(&config)?;
    Ok(if off {
        format!("'{key}' will now just repeat, like any other key.")
    } else {
        format!("'{key}' now offers: {}", candidates.join(" "))
    })
}

fn unbind(key: &str) -> Result<String, String> {
    let key = parse_key(key)?;
    let mut config = load()?;
    if config.bindings.remove(&key).is_none() {
        return Ok(format!("'{key}' was not customised; nothing to undo."));
    }
    save(&config)?;
    Ok(format!("'{key}' is back to the built-in list."))
}

fn show_bindings() -> Result<String, String> {
    let config = load()?;
    if config.bindings.is_empty() {
        return Ok(
            "No custom bindings — every key uses the built-in list.\nSee them with `pah table us`."
                .to_string(),
        );
    }
    let mut out = String::from("Your customised keys:\n");
    for (key, list) in &config.bindings {
        if list.is_empty() {
            out.push_str(&format!("  {key}   (menu off — the key just repeats)\n"));
        } else {
            out.push_str(&format!("  {key}   {}\n", list.join(" ")));
        }
    }
    out.push_str("\n`pah unbind <key>` restores one; `pah undo` reverses your last change.");
    Ok(out)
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
    fn a_key_must_be_a_single_character() {
        assert_eq!(parse_key("e").unwrap(), "e");
        assert_eq!(parse_key("é").unwrap(), "é");
        let err = parse_key("ae").unwrap_err();
        assert!(err.contains("single key"), "{err}");
        assert!(parse_key("").is_err());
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
