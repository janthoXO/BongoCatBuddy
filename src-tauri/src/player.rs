//! What our player does on their own, with or without a window: tells the lobby what we wear, goes
//! back to the last lobby, changes into random outfits, shares the outfit with the game and opens
//! the chests others pay for. The overlay only draws the result.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use steamworks::Client;
use tauri::{AppHandle, Manager};

use crate::inventory::{self, Def, ItemDef, Stack};
use crate::prefs::{self, Outfit, Prefs};
use crate::tray_cat::PARTS;
use crate::{Sh, Shared, art, gameprefs, lobby, offline, presets};

/// What the cat wears, one item each, like the game's `ItemSlots.Cosmetics`.
pub const COSMETICS: [&str; 3] = ["hat", "skin", "bongos"];
const MAX_WHEEL_EMOTES: usize = 8;

#[derive(Default)]
pub struct Player {
    /// Prefs, items or chests changed: what others see of us may have too.
    dirty: AtomicBool,
    /// The game's outfit and ours were compared (once per start), so ours may be written.
    game_synced: AtomicBool,
    /// Held while the game's prefs are written, so the last change wins.
    giving: Mutex<()>,
}

impl Player {
    pub fn touch(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }
}

/// The player's share of the main loop.
#[derive(Default)]
pub struct Ticker {
    started: bool,
    /// The random outfit interval (minutes) and when it began.
    random: (u32, Option<Instant>),
    /// What was last given to the game (outfit, emotes, favorites, hidden); what it refused is not tried again.
    given: Option<[Vec<Def>; 4]>,
    /// The outfit whose art is on disk.
    kept: Outfit,
}

impl Ticker {
    pub fn tick(&mut self, app: &AppHandle, sh: &Arc<Shared>, client: &Client) {
        let dirty = sh.player.dirty.swap(false, Ordering::Relaxed);
        let entered = lobby::entered_now(&sh.lobby);
        let timer = self.random.1.is_some_and(|t| t.elapsed() >= Duration::from_secs(self.random.0 as u64 * 60));
        if !(dirty || entered.is_some() || timer) {
            return;
        }
        let Some(p) = sh.prefs.get() else { return };
        if let Some(id) = entered {
            prefs::update(app, sh, |p| p.last_lobby = Some(id));
        }
        if p.random_outfit != self.random.0 {
            self.random = (p.random_outfit, (p.random_outfit > 0).then(Instant::now));
        } else if timer {
            self.random.1 = Some(Instant::now());
            wear_random(app, sh);
        }

        let me = {
            let (catalog, stacks) = sh.economy.items();
            let (Some(catalog), Some(stacks)) = (catalog.as_ref(), stacks.as_ref()) else { return };
            member_data(&p, catalog, stacks, sh.economy.chests_ready(stacks))
        };
        lobby::set_me(client, &sh.lobby, me);
        if !sh.online.load(Ordering::Relaxed) {
            return;
        }
        if !self.started {
            self.started = true;
            start(app, sh, &p);
        }
        if self.kept != p.equipped {
            self.kept = p.equipped.clone();
            let (app, sh, worn) = (app.clone(), sh.clone(), p.equipped.clone());
            thread::spawn(move || keep_art(&app, &sh, &worn));
        }
        let ours = [worn_ids(&p.equipped), p.emotes.clone(), p.favorites.clone(), p.hidden.clone()];
        if sh.player.game_synced.load(Ordering::Relaxed) && self.given.as_ref() != Some(&ours) {
            self.given = Some(ours);
            let (app, sh) = (app.clone(), sh.clone());
            // may start processes
            thread::spawn(move || give(&app, &sh));
        }
    }
}

/// Puts the art of what we wear on disk, for a start without Steam or network.
fn keep_art(app: &AppHandle, sh: &Shared, worn: &Outfit) {
    let Ok(data) = app.path().app_data_dir() else { return };
    let install = sh.install.get().map_or("", |d| d);
    for (slot, id) in worn {
        let Some(name) = sh.economy.items().0.iter().flatten().find(|d| d.id == *id).map(ItemDef::file_name) else { continue };
        let kept = match &**slot {
            "hat" => art::cdn(&data, &name).map(drop),
            "skin" => PARTS.iter().try_for_each(|part| art::cdn(&data, &format!("{name}{part}")).map(drop)),
            _ => PARTS.iter().try_for_each(|part| art::item(&data, install, &format!("{name}{part}")).map(drop).map_err(|e| e.to_string())),
        };
        if let Err(e) = kept {
            log::warn!("art of {name} not kept: {e}");
        }
    }
}

/// Writes to the game's prefs what it has different from ours.
fn give(app: &AppHandle, sh: &Shared) {
    let _one = sh.player.giving.lock().unwrap();
    let Some(p) = sh.prefs.get() else { return };
    if let Err(e) = give_changes(app, sh, &p) {
        log::warn!("not shared with the game: {e}");
    }
}

fn give_changes(app: &AppHandle, sh: &Shared, p: &Prefs) -> Result<(), String> {
    let ids = worn_ids(&p.equipped);
    if p.game_outfit.as_ref() != Some(&ids) {
        gameprefs::set_outfit(&ids)?;
        prefs::update(app, sh, |p| p.game_outfit = Some(ids));
    }
    if p.game_emotes.as_ref() != Some(&p.emotes) {
        gameprefs::set_emotes(&p.emotes)?;
        prefs::update(app, sh, |now| now.game_emotes = Some(p.emotes.clone()));
    }
    for (prefix, ours, game) in [(gameprefs::FAVORITE, &p.favorites, &p.game_favorites), (gameprefs::HIDDEN, &p.hidden, &p.game_hidden)] {
        for (id, on) in mark_changes(ours, game) {
            gameprefs::set_mark(prefix, id, on)?;
            prefs::update(app, sh, |p| {
                let game = if prefix == gameprefs::FAVORITE { &mut p.game_favorites } else { &mut p.game_hidden };
                game.retain(|f| *f != id);
                if on {
                    game.push(id);
                    game.sort();
                }
            });
        }
    }
    Ok(())
}

/// Favorites or hidden items to mark (true) or unmark in the game.
fn mark_changes(ours: &[Def], game: &[Def]) -> Vec<(Def, bool)> {
    let marked = ours.iter().filter(|id| !game.contains(id)).map(|id| (*id, true));
    marked.chain(game.iter().filter(|id| !ours.contains(id)).map(|id| (*id, false))).collect()
}

/// Once Steam gave us our items: back to the last lobby, and the outfit in step with the game.
fn start(app: &AppHandle, sh: &Arc<Shared>, p: &Prefs) {
    if let Some(id) = p.last_lobby.clone().filter(|_| p.join_last_lobby) {
        let (app, sh) = (app.clone(), sh.clone());
        thread::spawn(move || {
            if !lobby::rejoin(&sh, &id) {
                prefs::update(&app, &sh, |p| {
                    p.last_lobby.take_if(|l| *l == id);
                });
            }
        });
    }
    let (app, sh) = (app.clone(), sh.clone());
    thread::spawn(move || {
        presets::load(&app, &sh);
        // Not installed: ours stays local.
        if sh.game_installed.load(Ordering::Relaxed) {
            match take(&app, &sh) {
                Ok(()) => {
                    sh.player.game_synced.store(true, Ordering::Relaxed);
                    sh.player.touch();
                }
                // what we can't read we don't write either
                Err(e) => log::warn!("not shared with the game: {e}"),
            }
        }
    });
}

/// The game keeps outfit, emote wheel, favorites and hidden items in its own prefs; we share them. Takes the game's
/// where it changed since we last synced (used meanwhile), else it gets ours (see `give`).
fn take(app: &AppHandle, sh: &Shared) -> Result<(), String> {
    let (outfit, emotes) = (gameprefs::outfit()?, gameprefs::emotes()?);
    if let Some([favorites, hidden]) = gameprefs::marks() {
        prefs::update(app, sh, |p| {
            take_marks(&mut p.favorites, &mut p.game_favorites, favorites);
            take_marks(&mut p.hidden, &mut p.game_hidden, hidden);
        });
    }
    if let Some(mut ids) = outfit {
        ids.sort();
        ids.dedup();
        let equipped = outfit_of(&ids, sh.economy.items().0.as_deref().unwrap_or_default());
        prefs::update(app, sh, |p| {
            if p.game_outfit.as_ref() != Some(&ids) {
                p.equipped = equipped;
                p.game_outfit = Some(ids);
            }
        });
    }
    if let Some(ids) = emotes {
        prefs::update(app, sh, |p| take_emotes(p, ids));
    }
    Ok(())
}

/// The order counts. An empty wheel there before we ever synced doesn't clear ours.
fn take_emotes(p: &mut Prefs, game: Vec<Def>) {
    if p.game_emotes.as_ref().map_or(!game.is_empty(), |seen| *seen != game) {
        p.emotes = game.clone();
    }
    p.game_emotes = Some(game);
}

/// Follows what was marked or unmarked in the game since we last synced; what changed here stays.
fn take_marks(ours: &mut Vec<Def>, seen: &mut Vec<Def>, game: Vec<Def>) {
    ours.retain(|id| game.contains(id) || !seen.contains(id));
    for id in &game {
        if !seen.contains(id) && !ours.contains(id) {
            ours.push(*id);
        }
    }
    *seen = game;
}

/// These items by slot, those that can be worn.
fn outfit_of(ids: &[Def], catalog: &[ItemDef]) -> Outfit {
    ids.iter().filter_map(|id| Some((cosmetic(*id, catalog)?.to_string(), *id))).collect()
}

/// The slot an item is worn in.
pub fn cosmetic(id: Def, catalog: &[ItemDef]) -> Option<&str> {
    catalog.iter().find(|d| d.id == id)?.slot().filter(|s| COSMETICS.contains(s))
}

/// Sorted, as `game_outfit` keeps them.
fn worn_ids(o: &Outfit) -> Vec<Def> {
    let mut ids: Vec<Def> = o.values().copied().collect();
    ids.sort();
    ids
}

/// What others see of us, as lobby member data.
fn member_data(p: &Prefs, catalog: &[ItemDef], stacks: &[Stack], chests: [bool; 2]) -> BTreeMap<String, String> {
    let owned = |id: &Def| inventory::count(stacks, *id) > 0 && catalog.iter().any(|d| d.id == *id);
    let mut data: BTreeMap<String, String> = COSMETICS
        .iter()
        .map(|s| (s.to_string(), p.equipped.get(*s).copied().filter(owned).unwrap_or(-1).to_string()))
        .collect();
    // the game only shows emotes (and outfit items) it can check we own, see `lobby::publish_proof`
    let emotes: Vec<String> = p
        .emotes
        .iter()
        .filter(|id| owned(id))
        .take(MAX_WHEEL_EMOTES)
        .filter(|id| catalog.iter().any(|d| d.id == **id && d.slot() == Some("emote")))
        .map(Def::to_string)
        .collect();
    data.insert("item_proof_emotes".into(), emotes.join(","));
    data.insert("chest_ready".into(), chests[0].to_string());
    data.insert("emote_chest_ready".into(), chests[1].to_string());
    data
}

/// Another owned, not hidden hat, skin and bongos (only favorites if set), like the game's hat
/// randomizer; nothing to pick from keeps the current one. `pick(n)`: a number below n.
fn random_outfit(p: &Prefs, catalog: &[ItemDef], own: &dyn Fn(Def) -> bool, pick: impl Fn(usize) -> usize) -> Outfit {
    let mut out = p.equipped.clone();
    for slot in COSMETICS {
        let pool: Vec<Def> = catalog
            .iter()
            .filter(|d| d.slot() == Some(slot) && p.equipped.get(slot) != Some(&d.id))
            .map(|d| d.id)
            .filter(|id| own(*id) && !p.hidden.contains(id))
            .filter(|id| !p.random_favorites || p.favorites.contains(id))
            .collect();
        if !pool.is_empty() {
            out.insert(slot.into(), pool[pick(pool.len())]);
        }
    }
    out
}

/// None until we know our items.
fn roll(sh: &Shared) -> Option<Outfit> {
    let p = sh.prefs.get()?;
    // std seeds every RandomState differently
    offline::with_items(sh, |catalog, own| random_outfit(&p, catalog, own, |n| RandomState::new().build_hasher().finish() as usize % n))
}

fn wear_random(app: &AppHandle, sh: &Shared) {
    if let Some(outfit) = roll(sh) {
        prefs::update(app, sh, |p| p.equipped = outfit);
    }
}

/// A random outfit for the dice button, not worn yet: pointing at it tries it on, a click wears it.
#[tauri::command]
pub async fn roll_outfit(state: Sh<'_>) -> Result<Outfit, String> {
    roll(&state).ok_or_else(|| "Your items are not loaded yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(id: Def, slot: &str) -> ItemDef {
        ItemDef { id, name: String::new(), kind: "item".into(), tags: format!("quality:rare;itemslot:{slot}"), name_color: String::new() }
    }
    fn stack(def: Def) -> Stack {
        Stack { instance: def as u64, def, qty: 1 }
    }

    #[test]
    fn lobby_sees_only_what_we_own() {
        let catalog = [def(1, "hat"), def(2, "skin"), def(3, "emote"), def(4, "consumable"), def(5, "emote")];
        let p = Prefs {
            equipped: [("hat".into(), 1), ("skin".into(), 2)].into(),
            emotes: vec![3, 4, 5],
            ..Default::default()
        };
        let d = member_data(&p, &catalog, &[stack(1), stack(3), stack(4)], [true, false]);
        assert_eq!((&*d["hat"], &*d["skin"], &*d["bongos"], &*d["item_proof_emotes"]), ("1", "-1", "-1", "3"));
        assert_eq!((&*d["chest_ready"], &*d["emote_chest_ready"]), ("true", "false"));
    }

    #[test]
    fn random_outfit_skips_worn_hidden_and_missing() {
        let catalog = [def(1, "hat"), def(2, "hat"), def(3, "hat"), def(4, "hat"), def(5, "skin")];
        let mut p = Prefs { equipped: [("hat".into(), 1), ("skin".into(), 5)].into(), hidden: vec![2], ..Default::default() };
        let own = |id| [1, 2, 4, 5].contains(&id);
        let want: Outfit = [("hat".into(), 4), ("skin".into(), 5)].into();
        assert_eq!(random_outfit(&p, &catalog, &own, |n| n - 1), want);
        p.random_favorites = true; // none of them: stays
        assert_eq!(random_outfit(&p, &catalog, &own, |_| 0), p.equipped);
    }

    #[test]
    fn marks_follow_the_game() {
        let (mut ours, mut seen) = (vec![1], vec![]);
        take_marks(&mut ours, &mut seen, vec![2, 3]);
        assert_eq!(ours, [1, 2, 3]);
        ours = vec![1, 3]; // 2 unmarked here
        take_marks(&mut ours, &mut seen, vec![2, 4]); // 3 unmarked and 4 marked in the game
        assert_eq!((ours, seen), (vec![1, 4], vec![2, 4]));
    }

    #[test]
    fn marks_go_to_the_game() {
        assert_eq!(mark_changes(&[5, 1], &[1, 2]), [(5, true), (2, false)]);
        assert_eq!(mark_changes(&[7], &[]), [(7, true)]); // hidden here, not yet there
    }

    #[test]
    fn emotes_follow_the_game() {
        let mut p = Prefs { emotes: vec![3, 1], ..Default::default() };
        take_emotes(&mut p, vec![]); // never used there: ours go to it
        assert_eq!((&p.emotes, &p.game_emotes), (&vec![3, 1], &Some(vec![])));
        p.game_emotes = Some(vec![3, 1]);
        take_emotes(&mut p, vec![3, 1]);
        assert_eq!(p.emotes, [3, 1]);
        take_emotes(&mut p, vec![1, 3]); // reordered there
        assert_eq!(p.emotes, [1, 3]);
        take_emotes(&mut p, vec![]); // emptied there
        assert!(p.emotes.is_empty());
    }

    #[test]
    fn game_outfit_by_slot() {
        let catalog = [def(1, "hat"), def(2, "skin"), def(3, "emote")];
        assert_eq!(outfit_of(&[-1, 1, 2, 3], &catalog), [("hat".into(), 1), ("skin".into(), 2)].into());
    }
}
