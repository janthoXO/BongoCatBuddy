//! Reads and writes the real game's Unity PlayerPrefs `EQUIPPED_ITEMS_3`, so
//! our client and the game share the equipped outfit. Also reads its favorites: a key
//! `Favorite_<item id>` each, there or not.
//!
//! The value is a JSON array of the equipped item ids (hat, skin, bongos, any order;
//! the game reads each one's slot from its item). Old saves repeat ids, or hold -1.
//!
//! Unity stores them differently per system: each has one file with `read(key)`, `write(key, value)` and
//! `dump()` (all of them as text, a line each).

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "other.rs")]
mod os;

use crate::inventory::Def;

const KEY: &str = "EQUIPPED_ITEMS_3";

/// The game's equipped item ids. None when the game has never stored any.
pub fn outfit() -> Option<Vec<Def>> {
    parse(&os::read(KEY)?)
}

/// Stores the equipped item ids for the game.
pub fn set_outfit(ids: &[Def]) -> Result<(), String> {
    os::write(KEY, &serde_json::to_string(ids).unwrap())
}

/// The items marked as favorite in the game, sorted. None when its prefs can't be read.
pub fn favorites() -> Option<Vec<Def>> {
    Some(parse_favorites(&os::dump()?))
}

/// macOS: `"Favorite_12" = 1;` (quotes only when needed), Windows: `Favorite_12_h<hash>  REG_DWORD  0x1`.
fn parse_favorites(dump: &str) -> Vec<Def> {
    let mut ids: Vec<Def> = dump
        .lines()
        .filter_map(|l| l.trim_start().trim_start_matches('"').strip_prefix("Favorite_"))
        .filter_map(|l| l.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
        .collect();
    ids.sort();
    ids
}

fn parse(s: &str) -> Option<Vec<Def>> {
    serde_json::from_str(s.trim()).ok()
}

/// Unity's PlayerPrefs value name: `<key>_h<djb2-xor hash of key>`.
#[cfg(any(target_os = "windows", test))]
fn hash(key: &str) -> u32 {
    key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format() {
        assert_eq!(parse("[267,416,267,416]\n"), Some(vec![267, 416, 267, 416]));
        assert_eq!(parse("nope"), None);
    }

    #[test]
    fn favorites_from_both_systems() {
        let mac = "{\n    \"EQUIPPED_ITEMS_3\" = \"[1]\";\n    \"Favorite_926\" = 1;\n    Favorite_12 = 1;\n    \"Hidden_7\" = 1;\n}";
        assert_eq!(parse_favorites(mac), [12, 926]);
        let win = "HKEY_CURRENT_USER\\Software\r\n    Favorite_30_h123456    REG_DWORD    0x1\r\n    Hidden_7_h1    REG_DWORD    0x1\r\n";
        assert_eq!(parse_favorites(win), [30]);
    }

    #[test]
    fn hash_is_djb2_xor() {
        assert_eq!(hash(""), 5381);
        assert_eq!(hash("a"), 5381u32.wrapping_mul(33) ^ 97);
    }
}
