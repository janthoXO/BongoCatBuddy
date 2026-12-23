//! Outfit presets, shared with the game. It keeps them twice: PlayerPrefs `PRESETS` and the Steam Cloud
//! file `presets.json`, both a JSON array of `{"SkinItemId","HatItemId","BongosItemId"}`. On start it
//! merges the two, so a change has to go to both, or a deleted preset comes back.
//! The `presets` pref is our copy, to show them without Steam.

use std::ffi::CStr;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use steamworks_sys as sys;
use tauri::{AppHandle, Manager};

use crate::inventory::Def;
use crate::{Shared, gameprefs, prefs};
use std::sync::atomic::Ordering;

const CLOUD_FILE: &CStr = c"presets.json";

/// None worn = -1 for hat and skin, 0 for bongos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    #[serde(rename = "SkinItemId")]
    skin: Def,
    #[serde(rename = "HatItemId")]
    hat: Def,
    #[serde(rename = "BongosItemId")]
    bongos: Def,
    /// Whatever else a newer game stores: written back as it was.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Preset {
    fn same(&self, o: &Self) -> bool {
        (self.skin, self.hat, self.bongos) == (o.skin, o.hat, o.bongos)
    }
}

/// Nothing stored = no presets; something we can't read is an error, so it is never overwritten.
fn parse(stored: Option<&str>) -> Result<Vec<Preset>, String> {
    stored.map_or(Ok(vec![]), |s| serde_json::from_str(s.trim()).map_err(|e| format!("Saved presets are not readable: {e}")))
}

/// Like the game: the local ones first, each outfit once.
fn merge(local: Vec<Preset>, cloud: Vec<Preset>) -> Vec<Preset> {
    let mut out: Vec<Preset> = Vec::new();
    for p in local.into_iter().chain(cloud) {
        if !out.iter().any(|o| o.same(&p)) {
            out.push(p);
        }
    }
    out
}

/// A new one goes first, like in the game.
fn change(list: &mut Vec<Preset>, preset: Preset, keep: bool) {
    if !keep {
        list.retain(|p| !p.same(&preset));
    } else if !list.iter().any(|p| p.same(&preset)) {
        list.insert(0, preset);
    }
}

// Not through the steamworks crate: its reader spins until a callback, and its writer hides a failed write.
fn cloud_read() -> Result<Option<String>, String> {
    unsafe {
        let rs = sys::SteamAPI_SteamRemoteStorage_v016();
        if !sys::SteamAPI_ISteamRemoteStorage_FileExists(rs, CLOUD_FILE.as_ptr()) {
            return Ok(None);
        }
        let size = sys::SteamAPI_ISteamRemoteStorage_GetFileSize(rs, CLOUD_FILE.as_ptr());
        let mut buf = vec![0u8; size.max(0) as usize];
        let n = sys::SteamAPI_ISteamRemoteStorage_FileRead(rs, CLOUD_FILE.as_ptr(), buf.as_mut_ptr().cast(), size);
        if n != size {
            return Err("Steam Cloud didn't give the saved presets".into());
        }
        String::from_utf8(buf).map(Some).map_err(|e| e.to_string())
    }
}

fn cloud_write(json: &str) -> Result<(), String> {
    let ok = unsafe {
        let rs = sys::SteamAPI_SteamRemoteStorage_v016();
        sys::SteamAPI_ISteamRemoteStorage_FileWrite(rs, CLOUD_FILE.as_ptr(), json.as_ptr().cast(), json.len() as i32)
    };
    ok.then_some(()).ok_or_else(|| "Steam Cloud didn't take the presets".into())
}

/// Reads both copies into the pref, after `edit` was made to both (None: only read).
fn sync(app: &AppHandle, sh: &Shared, edit: Option<(Preset, bool)>) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    if sh.steam.get().is_none() {
        return Err("Steam not available".into());
    }
    let game = sh.game_installed.load(Ordering::Relaxed);
    let local = if game { gameprefs::presets()? } else { None };
    let mut list = merge(parse(local.as_deref())?, parse(cloud_read()?.as_deref())?);
    if let Some((preset, keep)) = edit {
        change(&mut list, preset, keep);
        let json = serde_json::to_string(&list).unwrap();
        cloud_write(&json)?;
        if game {
            gameprefs::set_presets(&json)?;
        }
    }
    prefs::update(app, sh, |p| p.presets = list);
    Ok(())
}

/// Takes over what the game has.
pub fn load(app: &AppHandle, sh: &Shared) {
    if let Err(e) = sync(app, sh, None) {
        log::warn!("presets: {e}");
    }
}

/// Saves (`keep`) or deletes a preset, here and for the game.
#[tauri::command]
pub async fn set_preset(app: AppHandle, preset: Preset, keep: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sh = app.state::<Arc<Shared>>();
        sync(&app, &sh, Some((preset, keep))).inspect_err(|e| log::warn!("presets: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = r#"[{"SkinItemId":5,"HatItemId":-1,"BongosItemId":0},{"SkinItemId":-1,"HatItemId":7,"BongosItemId":9}]"#;

    #[test]
    fn reads_and_writes_the_games_json() {
        let list = parse(Some(GAME)).unwrap();
        assert_eq!((list[0].skin, list[0].hat, list[1].bongos), (5, -1, 9));
        assert_eq!(serde_json::to_string(&list).unwrap(), GAME);
        let newer = r#"[{"SkinItemId":5,"HatItemId":-1,"BongosItemId":0,"Name":"x"}]"#;
        assert_eq!(serde_json::to_string(&parse(Some(newer)).unwrap()).unwrap(), newer);
        assert!(parse(None).unwrap().is_empty());
        assert!(parse(Some("[{")).is_err() && parse(Some("")).is_err() && parse(Some(r#"[{"SkinItemId":5}]"#)).is_err());
    }

    #[test]
    fn merges_and_changes() {
        let p = |skin, hat| Preset { skin, hat, bongos: 0, rest: Map::new() };
        let mut list = merge(vec![p(1, 1), p(2, 2)], vec![p(3, 3), p(1, 1)]);
        assert_eq!(list, [p(1, 1), p(2, 2), p(3, 3)]);
        change(&mut list, p(4, 4), true);
        change(&mut list, p(2, 2), true); // there already: stays where it is
        change(&mut list, p(1, 1), false);
        assert_eq!(list, [p(4, 4), p(2, 2), p(3, 3)]);
    }
}
