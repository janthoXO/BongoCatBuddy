//! What our player does on their own, with or without a window: tells the lobby what we wear, goes
//! back to the last lobby, changes into random outfits, shares the outfit with the game and opens
//! the chests others pay for. The overlay only draws the result.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use steamworks::Client;
use tauri::AppHandle;

use crate::inventory::{self, Def, ItemDef, Stack};
use crate::prefs::{self, Outfit, Prefs};
use crate::{Sh, Shared, gameprefs, lobby};

/// What the cat wears, one item each, like the game's `ItemSlots.Cosmetics`.
pub const COSMETICS: [&str; 3] = ["hat", "skin", "bongos"];
const MAX_WHEEL_EMOTES: usize = 8;

#[derive(Default)]
pub struct Player {
    /// Prefs, items or chests changed: what others see of us may have too.
    dirty: AtomicBool,
    /// The game's outfit and ours were compared (once per start), so ours may be written.
    game_synced: AtomicBool,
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
    /// The outfit last given to the game; one it refused is not tried again.
    given: Option<Vec<Def>>,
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
        if !self.started {
            self.started = true;
            start(app, sh, &p);
        }
        let ids = worn_ids(&p.equipped);
        if sh.player.game_synced.load(Ordering::Relaxed)
            && p.game_outfit.as_ref() != Some(&ids)
            && self.given.as_ref() != Some(&ids)
        {
            self.given = Some(ids.clone());
            let (app, sh) = (app.clone(), sh.clone());
            // may start a process
            thread::spawn(move || match gameprefs::set_outfit(&ids) {
                Ok(()) => prefs::update(&app, &sh, |p| p.game_outfit = Some(ids)),
                Err(e) => log::warn!("game outfit not saved: {e}"),
            });
        }
    }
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
    // The game keeps its outfit in its own prefs; we share it. Take the game's when it changed since
    // we last synced (worn in the game meanwhile), else it gets ours. Not installed: ours stays local.
    if sh.game_installed.load(Ordering::Relaxed) {
        let (app, sh) = (app.clone(), sh.clone());
        thread::spawn(move || {
            if let Some(ids) = gameprefs::favorites() {
                prefs::update(&app, &sh, |p| take_favorites(p, ids));
            }
            if let Some(mut ids) = gameprefs::outfit() {
                ids.sort();
                ids.dedup();
                let equipped = outfit_of(&ids, sh.economy.items().0.as_deref().unwrap_or_default());
                prefs::update(&app, &sh, |p| {
                    if p.game_outfit.as_ref() != Some(&ids) {
                        p.equipped = equipped;
                        p.game_outfit = Some(ids);
                    }
                });
            }
            sh.player.game_synced.store(true, Ordering::Relaxed);
            sh.player.touch();
        });
    }
}

/// Follows what was marked or unmarked in the game since we last looked. Ours never go to the game,
/// and one unmarked here stays so.
fn take_favorites(p: &mut Prefs, game: Vec<Def>) {
    let seen = std::mem::take(&mut p.game_favorites);
    p.favorites.retain(|id| game.contains(id) || !seen.contains(id));
    for id in &game {
        if !seen.contains(id) && !p.favorites.contains(id) {
            p.favorites.push(*id);
        }
    }
    p.game_favorites = game;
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
fn random_outfit(p: &Prefs, catalog: &[ItemDef], stacks: &[Stack], pick: impl Fn(usize) -> usize) -> Outfit {
    let mut out = p.equipped.clone();
    for slot in COSMETICS {
        let pool: Vec<Def> = catalog
            .iter()
            .filter(|d| d.slot() == Some(slot) && p.equipped.get(slot) != Some(&d.id))
            .map(|d| d.id)
            .filter(|id| inventory::count(stacks, *id) > 0 && !p.hidden.contains(id))
            .filter(|id| !p.random_favorites || p.favorites.contains(id))
            .collect();
        if !pool.is_empty() {
            out.insert(slot.into(), pool[pick(pool.len())]);
        }
    }
    out
}

/// None until Steam gave us our items.
fn roll(sh: &Shared) -> Option<Outfit> {
    let p = sh.prefs.get()?;
    let (catalog, stacks) = sh.economy.items();
    // std seeds every RandomState differently
    Some(random_outfit(&p, catalog.as_ref()?, stacks.as_ref()?, |n| RandomState::new().build_hasher().finish() as usize % n))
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
        let stacks = [stack(1), stack(2), stack(4), stack(5)];
        let want: Outfit = [("hat".into(), 4), ("skin".into(), 5)].into();
        assert_eq!(random_outfit(&p, &catalog, &stacks, |n| n - 1), want);
        p.random_favorites = true; // none of them: stays
        assert_eq!(random_outfit(&p, &catalog, &stacks, |_| 0), p.equipped);
    }

    #[test]
    fn favorites_follow_the_game() {
        let mut p = Prefs { favorites: vec![1], ..Default::default() };
        take_favorites(&mut p, vec![2, 3]);
        assert_eq!(p.favorites, [1, 2, 3]);
        p.favorites = vec![1, 3]; // 2 unmarked here
        take_favorites(&mut p, vec![2, 4]); // 3 unmarked and 4 marked in the game
        assert_eq!((p.favorites, p.game_favorites), (vec![1, 4], vec![2, 4]));
    }

    #[test]
    fn game_outfit_by_slot() {
        let catalog = [def(1, "hat"), def(2, "skin"), def(3, "emote")];
        assert_eq!(outfit_of(&[-1, 1, 2, 3], &catalog), [("hat".into(), 1), ("skin".into(), 2)].into());
    }
}
