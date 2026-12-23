//! Player settings and local item state: one JSON file, owned here. The windows get a copy at start
//! (`get_prefs`) and after that only what changed, through the `prefs` event.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::inventory::Def;
use crate::{Sh, Shared};

type Pos = (f64, f64);

/// Defaults follow the game. Keep in sync with `Prefs` in src/lib/prefs.ts, which says what each one means.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub cat_scale: f64,
    pub lock_position: bool,
    pub always_solid: bool,
    pub alt_used: bool,
    pub flip: bool,
    pub ignore_mouse: bool,
    pub tray_only: bool,
    pub hide_counter: bool,
    pub auto_equip_drops: bool,
    pub random_outfit: u32,
    pub random_favorites: bool,
    pub join_last_lobby: bool,
    pub last_lobby: Option<String>,
    pub lobby_name: Option<String>,
    pub hide_lobby_code: bool,
    pub cat_layout: Layout,
    pub max_cats: u32,
    pub multiplayer_popups: bool,
    pub receive_pats: bool,
    pub mute_chats: bool,
    pub shown_names: Vec<String>,
    pub hidden_players: Vec<String>,
    pub monitor: Option<String>,
    pub my_pos: Option<Pos>,
    pub cat_pos: BTreeMap<String, Pos>,
    pub cat_order: Vec<String>,
    pub equipped: Outfit,
    pub game_outfit: Option<Vec<Def>>,
    pub emotes: Vec<Def>,
    pub favorites: Vec<Def>,
    pub game_favorites: Vec<Def>,
    pub hidden: Vec<Def>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Row,
    Column,
    Free,
}

/// Worn item id by slot ("hat", "skin", "bongos"); no entry = none.
pub type Outfit = BTreeMap<String, Def>;

impl Default for Prefs {
    fn default() -> Self {
        Self {
            cat_scale: 1.0,
            lock_position: false,
            always_solid: false,
            alt_used: false,
            flip: false,
            ignore_mouse: false,
            tray_only: false,
            hide_counter: false,
            auto_equip_drops: false,
            random_outfit: 0,
            random_favorites: false,
            join_last_lobby: true,
            last_lobby: None,
            lobby_name: None,
            hide_lobby_code: false,
            cat_layout: Layout::Row,
            max_cats: 8,
            multiplayer_popups: true,
            receive_pats: true,
            mute_chats: false,
            shown_names: vec![],
            hidden_players: vec![],
            monitor: None,
            my_pos: None,
            cat_pos: BTreeMap::new(),
            cat_order: vec![],
            equipped: Outfit::new(),
            game_outfit: None,
            emotes: vec![],
            favorites: vec![],
            game_favorites: vec![],
            hidden: vec![],
        }
    }
}

type Patch = Map<String, Value>;

impl Prefs {
    fn map(&self) -> Patch {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => unreachable!("a struct is an object"),
        }
    }

    /// These prefs with `patch` on top (null = back to none). A value that doesn't fit is skipped, alone.
    fn with(&self, patch: Patch) -> Self {
        let mut p = patch.into_iter().fold(self.clone(), |p, (k, v)| {
            let mut m = p.map();
            m.insert(k, v);
            serde_json::from_value(Value::Object(m)).unwrap_or(p)
        });
        p.cat_scale = p.cat_scale.clamp(0.5, 4.0);
        p.max_cats = p.max_cats.clamp(1, 50);
        p
    }

    /// What `self` has different from `old`.
    fn diff(&self, old: &Self) -> Patch {
        let old = old.map();
        self.map().into_iter().filter(|(k, v)| old.get(k) != Some(v)).collect()
    }
}

/// None until known: with no file yet they may still sit in the web view's storage (where they
/// lived before), which the first `get_prefs` hands over.
#[derive(Default)]
pub struct Store(Mutex<Option<Prefs>>);

impl Store {
    pub fn get(&self) -> Option<Prefs> {
        self.0.lock().unwrap().clone()
    }

    pub fn ignore_mouse(&self) -> bool {
        self.0.lock().unwrap().as_ref().is_some_and(|p| p.ignore_mouse)
    }

    pub fn tray_only(&self) -> bool {
        self.0.lock().unwrap().as_ref().is_some_and(|p| p.tray_only)
    }
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    // dev builds keep their own, so they don't touch the installed app's
    let name = if cfg!(debug_assertions) { "prefs.dev.json" } else { "prefs.json" };
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(name))
}

fn save(app: &AppHandle, p: &Prefs) {
    let write = || -> Result<(), String> {
        let path = path(app)?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        // written aside and moved in, so a crash never leaves half a file
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(p).unwrap()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    };
    if let Err(e) = write() {
        log::warn!("prefs not saved: {e}");
    }
}

/// Reads the file, if there is one.
pub fn load(app: &AppHandle, sh: &Shared) {
    let Some(text) = path(app).ok().and_then(|p| fs::read(p).ok()) else { return };
    let saved = serde_json::from_slice(&text).unwrap_or_else(|e| {
        log::warn!("prefs unreadable, using defaults: {e}");
        Patch::new()
    });
    *sh.prefs.0.lock().unwrap() = Some(Prefs::default().with(saved));
}

/// Changes the prefs, saves them and tells the windows what is new.
pub fn update(app: &AppHandle, sh: &Shared, f: impl FnOnce(&mut Prefs)) {
    change(app, sh, None, |p| {
        let mut p = p.clone();
        f(&mut p);
        p
    });
}

/// Sets one pref by its name in the file.
pub fn set(app: &AppHandle, sh: &Shared, key: &str, value: Value) {
    change(app, sh, None, |p| p.with(Patch::from_iter([(key.to_string(), value)])));
}

/// `from`: the window that asked, which shows the change already (see `usePrefs`).
fn change(app: &AppHandle, sh: &Shared, from: Option<&str>, f: impl FnOnce(&Prefs) -> Prefs) {
    let patch = {
        let mut prefs = sh.prefs.0.lock().unwrap();
        let Some(old) = prefs.as_ref() else { return };
        let new = f(old);
        let patch = new.diff(old);
        if patch.is_empty() {
            return;
        }
        save(app, &new);
        *prefs = Some(new);
        patch
    };
    sh.player.touch();
    sh.menu.touch();
    let _ = app.emit("prefs", (from, patch));
}

/// `old`: what the web view's storage holds from before the file, used only while there is none.
#[tauri::command]
pub fn get_prefs(app: AppHandle, state: Sh, old: Option<Patch>) -> Prefs {
    let mut prefs = state.prefs.0.lock().unwrap();
    if let Some(p) = prefs.as_ref() {
        return p.clone();
    }
    let p = Prefs::default().with(old.unwrap_or_default());
    save(&app, &p);
    *prefs = Some(p.clone());
    state.player.touch();
    state.menu.touch();
    p
}

// Sync, so it runs on the main thread and quick changes stay in order.
#[tauri::command]
pub fn set_prefs(app: AppHandle, state: Sh, window: WebviewWindow, patch: Patch) {
    change(&app, &state, Some(window.label()), |p| p.with(patch));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn patch(v: Value) -> Patch {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn patches_and_diffs() {
        let old = Prefs { last_lobby: Some("1".into()), ..Default::default() };
        let new = old.with(patch(json!({ "lastLobby": null, "catScale": 9, "equipped": { "hat": 5 }, "maxCats": "x", "gone": 1 })));
        assert_eq!((new.last_lobby.as_deref(), new.cat_scale, new.max_cats), (None, 4.0, 8));
        assert_eq!(Value::Object(new.diff(&old)), json!({ "lastLobby": null, "catScale": 4.0, "equipped": { "hat": 5 } }));
        // what is saved reads back the same
        assert_eq!(Prefs::default().with(new.map()), new);
    }

    /// What the web view stored before the file.
    #[test]
    fn takes_old_storage() {
        let p = Prefs::default().with(patch(json!({
            "catScale": 1.25, "myPos": [10, 20.5], "catPos": { "76561": [1, 2] }, "catLayout": "free",
            "gameOutfit": [21, 30], "emotes": [903], "remoteCatScale": 1
        })));
        assert_eq!((p.my_pos, p.cat_pos["76561"], p.cat_layout), (Some((10.0, 20.5)), (1.0, 2.0), Layout::Free));
        assert_eq!((p.game_outfit, p.emotes), (Some(vec![21, 30]), vec![903]));
    }
}
