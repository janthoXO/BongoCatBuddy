//! Reads and writes the real game's Unity PlayerPrefs `EQUIPPED_ITEMS_3`, so
//! our client and the game share the equipped outfit.
//!
//! The value is a JSON array of the equipped item ids (hat, skin, bongos, any order;
//! the game reads each one's slot from its item). Old saves repeat ids, or hold -1.
//!
//! Unity stores them differently per system: each has one file with `read(key)` and `write(key, value)`.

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
    fn hash_is_djb2_xor() {
        assert_eq!(hash(""), 5381);
        assert_eq!(hash("a"), 5381u32.wrapping_mul(33) ^ 97);
    }
}
