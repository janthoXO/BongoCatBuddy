//! The real game's Unity PlayerPrefs, so our client and the game share what is worn, the emote wheel,
//! outfit presets and favorites:
//! - `EQUIPPED_ITEMS_3`: JSON array of the equipped item ids (hat, skin, bongos, any order; the game
//!   reads each one's slot from its item). Old saves repeat ids, or hold -1.
//! - `EQUIPPED_EMOTES_3`: JSON array of emote and consumable ids, in wheel order.
//! - `PRESETS`: see `presets.rs`.
//! - `Favorite_<item id>`: an int each, there or not.
//!
//! Unity stores them differently per system: each has one file with `read`, `write`, `write_flag` and
//! `dump` (all of them as text, a line each).

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "other.rs")]
mod os;

use crate::inventory::Def;

const OUTFIT: &str = "EQUIPPED_ITEMS_3";
const EMOTES: &str = "EQUIPPED_EMOTES_3";
const PRESETS: &str = "PRESETS";

/// The game's equipped item ids. None when the game has never stored any.
pub fn outfit() -> Result<Option<Vec<Def>>, String> {
    os::read(OUTFIT)?.map(|s| parse(&s)).transpose()
}

/// Stores the equipped item ids for the game.
pub fn set_outfit(ids: &[Def]) -> Result<(), String> {
    os::write(OUTFIT, &serde_json::to_string(ids).unwrap())
}

/// The game's emote wheel. None when the game has never stored any.
pub fn emotes() -> Result<Option<Vec<Def>>, String> {
    os::read(EMOTES)?.map(|s| parse(&s)).transpose()
}

pub fn set_emotes(ids: &[Def]) -> Result<(), String> {
    os::write(EMOTES, &serde_json::to_string(ids).unwrap())
}

/// The game's outfit presets as it stored them.
pub fn presets() -> Result<Option<String>, String> {
    os::read(PRESETS)
}

pub fn set_presets(json: &str) -> Result<(), String> {
    os::write(PRESETS, json)
}

pub fn set_favorite(id: Def, on: bool) -> Result<(), String> {
    os::write_flag(&format!("Favorite_{id}"), on)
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

fn parse(s: &str) -> Result<Vec<Def>, String> {
    serde_json::from_str(s.trim()).map_err(|e| e.to_string())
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
        assert_eq!(parse("[267,416,267,416]\n"), Ok(vec![267, 416, 267, 416]));
        assert!(parse("nope").is_err());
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
