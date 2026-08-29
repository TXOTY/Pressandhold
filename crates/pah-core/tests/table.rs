use pah_core::AccentTable;

#[test]
fn bundled_us_table_loads_and_is_sane() {
    let mut t = AccentTable::new();
    let meta = t
        .merge_toml(include_str!("../../../data/accents.us.toml"))
        .unwrap();
    assert_eq!(meta.id, "us");
    assert!(meta.windows_klids.contains(&"00000409".to_string()));

    // The lists people actually notice are missing.
    assert_eq!(t.candidates('n').unwrap(), ["ñ", "ń"]);
    assert_eq!(t.candidates('c').unwrap(), ["ç", "ć", "č"]);
    assert!(t.candidates('b').is_none());

    // Nothing may exceed nine candidates while digit selection is 1..9.
    for base in t.keys() {
        let n = t.candidates(base).unwrap().len();
        assert!(
            n <= 9,
            "'{base}' has {n} candidates; only 1-9 are reachable by digit"
        );
        assert!(n >= 1);
    }
}

#[test]
fn every_lowercase_key_has_an_uppercase_counterpart() {
    let mut t = AccentTable::new();
    t.merge_toml(include_str!("../../../data/accents.us.toml"))
        .unwrap();
    for base in t.keys().filter(|c| c.is_lowercase()) {
        let upper = base.to_uppercase().next().unwrap();
        assert!(
            t.candidates(upper).is_some(),
            "'{base}' has candidates but '{upper}' does not — holding Shift would do nothing"
        );
    }
}

#[test]
fn extended_table_is_purely_additive() {
    let mut base = AccentTable::new();
    base.merge_toml(include_str!("../../../data/accents.us.toml"))
        .unwrap();
    let us_keys: Vec<char> = base.keys().collect();

    let mut merged = AccentTable::new();
    merged
        .merge_toml(include_str!("../../../data/accents.us.toml"))
        .unwrap();
    merged
        .merge_toml(include_str!("../../../data/accents.extended.toml"))
        .unwrap();

    for k in us_keys {
        assert_eq!(
            base.candidates(k),
            merged.candidates(k),
            "the extended table must not change macOS-parity list for '{k}'"
        );
    }
    assert_eq!(merged.candidates('t').unwrap(), ["þ", "ť", "ţ"]);
}

#[test]
fn a_newer_schema_is_rejected_rather_than_half_read() {
    let mut t = AccentTable::new();
    let err = t
        .merge_toml("schema = 99\n[candidates]\na = [\"x\"]")
        .unwrap_err();
    assert!(err.to_string().contains("newer than this build"));
    assert!(t.is_empty());
}

#[test]
fn multi_character_keys_are_rejected() {
    let mut t = AccentTable::new();
    let err = t
        .merge_toml("schema = 1\n[candidates]\nae = [\"x\"]")
        .unwrap_err();
    assert!(err.to_string().contains("exactly one character"));
}
