//! What we last knew from Steam, so the cat shows dressed and with its score without it, and the taps made
//! meanwhile. Two files in the app data folder: `items.json` (big, changes with the inventory) and
//! `score.json`. Only to look at: nothing here goes into a Steam call, but the taps.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::Shared;
use crate::economy::{Owned, Score};
use crate::inventory::{self, Def, ItemDef};

#[derive(Default)]
pub struct Offline {
    items: Mutex<Option<Items>>,
    saved: Mutex<Saved>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Items {
    catalog: Vec<ItemDef>,
    owned: Vec<Owned>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The Steam account (raw id) we were last connected with; empty = never.
    account: String,
    score: Option<Score>,
    /// By account.
    taps: BTreeMap<String, Waiting>,
    #[serde(skip)]
    dirty: bool,
}

/// Taps an account's stats don't have yet.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Waiting {
    taps: i32,
    /// Lifetime taps before we added some, and how many: until Steam confirms, so they are neither
    /// lost nor added twice.
    sent: Option<(i32, i32)>,
}

impl Saved {
    /// Taps made without Steam.
    fn add(&mut self, n: i32) {
        let w = self.taps.entry(self.account.clone()).or_default();
        w.taps = w.taps.saturating_add(n);
        self.dirty = true;
    }

    /// Steam gave us `account`'s stats, `lifetime` taps: how many to add to them now.
    fn connect(&mut self, account: &str, lifetime: i32) -> i32 {
        let mut w = self.taps.remove(account).unwrap_or_default();
        if let Some((before, n)) = w.sent.take()
            && lifetime < before.saturating_add(n)
        {
            w.taps = w.taps.saturating_add(n); // never arrived
        }
        // made before we ever knew an account
        w.taps = w.taps.saturating_add(self.taps.remove("").map_or(0, |w| w.taps));
        let n = std::mem::take(&mut w.taps);
        if n > 0 {
            w.sent = Some((lifetime, n));
            self.taps.insert(account.into(), w);
        }
        self.account = account.into();
        self.dirty = true;
        n
    }

    fn score(&self) -> Option<Score> {
        Some(self.score?.plus(self.taps.get(&self.account).map_or(0, |w| w.taps)))
    }
}

// dev builds keep their own, like the prefs
const ITEMS: &str = if cfg!(debug_assertions) { "items.dev.json" } else { "items.json" };
const SCORE: &str = if cfg!(debug_assertions) { "score.dev.json" } else { "score.json" };

fn path(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(name))
}

fn read<T: serde::de::DeserializeOwned>(app: &AppHandle, name: &str) -> Option<T> {
    let bytes = fs::read(path(app, name).ok()?).ok()?;
    serde_json::from_slice(&bytes).inspect_err(|e| log::warn!("{name} unreadable: {e}")).ok()
}

fn write(app: &AppHandle, name: &str, value: &impl Serialize) -> bool {
    let to = path(app, name).and_then(|p| crate::write_whole(&p, &serde_json::to_vec(value).unwrap()));
    to.inspect_err(|e| log::warn!("{name} not saved: {e}")).is_ok()
}

pub fn load(app: &AppHandle, sh: &Shared) {
    *sh.offline.items.lock().unwrap() = read(app, ITEMS);
    *sh.offline.saved.lock().unwrap() = read(app, SCORE).unwrap_or_default();
}

/// Our score, live or as last known plus the taps since.
pub fn score(sh: &Shared) -> Option<Score> {
    sh.economy.live_score().or_else(|| sh.offline.saved.lock().unwrap().score())
}

pub fn catalog(sh: &Shared) -> Option<Vec<ItemDef>> {
    sh.offline.items.lock().unwrap().as_ref().map(|i| i.catalog.clone())
}

pub fn owned(sh: &Shared) -> Option<Vec<Owned>> {
    sh.offline.items.lock().unwrap().as_ref().map(|i| i.owned.clone())
}

/// Calls `f` with the item definitions and what tells if we own one, live or as last known.
pub fn with_items<T>(sh: &Shared, f: impl FnOnce(&[ItemDef], &dyn Fn(Def) -> bool) -> T) -> Option<T> {
    let (catalog, stacks) = sh.economy.items();
    let last = sh.offline.items.lock().unwrap();
    let catalog = catalog.as_deref().or(last.as_ref().map(|i| &*i.catalog))?;
    if let Some(stacks) = stacks.as_ref() {
        return Some(f(catalog, &|id| inventory::count(stacks, id) > 0));
    }
    let owned = &last.as_ref()?.owned;
    Some(f(catalog, &|id| owned.iter().any(|o| o.is(id))))
}

/// Items or definitions came in from Steam: keeps them, once both are there.
pub fn keep_items(app: &AppHandle, sh: &Shared) {
    let now = {
        let (catalog, stacks) = sh.economy.items();
        let (Some(catalog), Some(stacks)) = (catalog.as_ref(), stacks.as_ref()) else { return };
        Items { catalog: catalog.clone(), owned: crate::economy::owned(stacks) }
    };
    let mut last = sh.offline.items.lock().unwrap();
    if last.as_ref() != Some(&now) {
        write(app, ITEMS, &now);
        *last = Some(now);
    }
}

/// Counts taps Steam can't take now.
pub fn add_taps(app: &AppHandle, sh: &Shared, n: i32) {
    let score = {
        let mut saved = sh.offline.saved.lock().unwrap();
        saved.add(n);
        saved.score()
    };
    if let Some(s) = score {
        let _ = app.emit("score", s);
    }
}

/// Steam gave us `account`'s stats: the waiting taps to add to them. On disk as sent before that happens.
pub fn connect(app: &AppHandle, sh: &Shared, account: &str, lifetime: i32) -> i32 {
    let mut saved = sh.offline.saved.lock().unwrap();
    if saved.account != account {
        // someone else's
        *sh.offline.items.lock().unwrap() = None;
        saved.score = None;
    }
    let n = saved.connect(account, lifetime);
    saved.dirty = !write(app, SCORE, &*saved);
    n
}

/// Steam stored our stats, with the taps sent.
pub fn stored(app: &AppHandle, sh: &Shared) {
    let mut saved = sh.offline.saved.lock().unwrap();
    let account = saved.account.clone();
    if saved.taps.remove(&account).is_some() {
        saved.dirty = !write(app, SCORE, &*saved);
    }
}

/// Saves the score and the waiting taps, if they changed.
pub fn save(app: &AppHandle, sh: &Shared) {
    let live = sh.economy.live_score();
    let mut saved = sh.offline.saved.lock().unwrap();
    if live.is_some() && live != saved.score {
        saved.score = live;
        saved.dirty = true;
    }
    if saved.dirty {
        saved.dirty = !write(app, SCORE, &*saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_reach_steam_once() {
        let mut s = Saved::default();
        s.add(5); // before any account was known
        assert_eq!(s.connect("a", 100), 5);
        // restart before Steam confirmed; it did get them, 3 more were made since
        s.add(3);
        assert_eq!(s.connect("a", 105), 3);
        // restart, those never arrived
        let json = serde_json::to_string(&s).unwrap();
        let mut s: Saved = serde_json::from_str(&json).unwrap();
        assert_eq!(s.connect("a", 105), 3);
        assert_eq!(s.connect("a", 108), 0);
        assert!(s.taps.is_empty());
        // another account doesn't get them
        s.add(7);
        assert_eq!((s.connect("b", 0), s.connect("a", 108)), (0, 7));
    }
}
