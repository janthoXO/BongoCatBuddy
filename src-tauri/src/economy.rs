//! Score, inventory, chests, crafting and emotes, with the game's background timers.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use steamworks::Client;
use tauri::{AppHandle, Emitter, Manager};

use crate::inventory::{self, Def, ItemDef, Stack};
use crate::{Sh, Shared, lobby};

/// Same cap the game uses before an i32 stat would overflow.
const MAX_STAT: i32 = 2_147_483_646;
/// The game uploads stats once a minute.
const STORE_EVERY: Duration = Duration::from_secs(60);

// Timings and item ids as the game uses them.
const DROP_EVERY: Duration = Duration::from_secs(60);
const PROMO_EVERY: Duration = Duration::from_secs(900);
const MANUAL_TOKEN_EVERY: Duration = Duration::from_secs(420);
const DROP_GENERATOR: Def = 10;
const CHEST_TOKEN: Def = 98;
const EMOTE_CHEST_TOKEN: Def = 90;
const ACHIEVEMENT_TOKEN: Def = 97;
const MANUAL_TOKEN: Def = 96;
/// Drops stop once both chest token kinds reach this count.
const TOKEN_CAP: u32 = 10;
const CHEST_PRICE: i32 = 1000;
/// Duplicate exchanges: 10 items of one quality -> 1 item of the next.
/// cosmetics common..epic = 16..19, emotes common..epic = 30..33.
const CRAFT_RECIPES: [Def; 8] = [16, 17, 18, 19, 30, 31, 32, 33];
const CRAFT_INPUT: u32 = 10;

#[derive(Clone, Copy, Serialize)]
pub struct Score {
    current: i32,
    lifetime: i32,
}

/// Mirrors the game's three stats: taps earned, lifetime taps, taps spent.
struct Stats {
    tap: i32,
    beat: i32,
    minus: i32,
}

impl Stats {
    fn score(&self) -> Score {
        Score { current: (self.tap - self.minus).max(0), lifetime: self.beat }
    }
}

#[derive(Clone, Serialize)]
pub struct Owned {
    def: Def,
    qty: u32,
}

#[derive(Default)]
pub struct Economy {
    stats: Mutex<Option<Stats>>,
    catalog: Mutex<Option<Vec<ItemDef>>>,
    stacks: Mutex<Option<Vec<Stack>>>,
    /// Serializes inventory changes so two clicks can't spend the same items.
    busy: Mutex<()>,
}

impl Economy {
    /// Our item instances for `defs`, one each; items we don't own are left out.
    pub fn instances(&self, defs: &[Def]) -> Result<Vec<u64>, String> {
        let stacks = self.stacks.lock().unwrap();
        let stacks = stacks.as_ref().ok_or("inventory not loaded yet")?;
        Ok(defs.iter().filter_map(|&d| stacks.iter().find(|s| s.def == d && s.qty > 0)).map(|s| s.instance).collect())
    }
}

#[tauri::command]
pub fn get_score(state: Sh) -> Option<Score> {
    state.economy.stats.lock().unwrap().as_ref().map(Stats::score)
}

#[tauri::command]
pub fn get_catalog(state: Sh) -> Option<Vec<ItemDef>> {
    state.economy.catalog.lock().unwrap().clone()
}

#[tauri::command]
pub fn get_inventory(state: Sh) -> Option<Vec<Owned>> {
    state.economy.stacks.lock().unwrap().as_deref().map(owned)
}

/// An item out of a chest; `fresh` = we didn't own one before.
#[derive(Debug, PartialEq, Serialize)]
pub struct Won {
    id: Def,
    fresh: bool,
}

/// The items in a chest's exchange `result`, without the tokens that come back with it.
/// Can be several: events add a consumable to every chest. `before` = our stacks before it.
fn chest_items(result: &[Stack], before: &[Stack]) -> Vec<Won> {
    result
        .iter()
        .map(|s| s.def)
        .filter(|d| ![CHEST_TOKEN, EMOTE_CHEST_TOKEN, ACHIEVEMENT_TOKEN, MANUAL_TOKEN].contains(d))
        .map(|id| Won { id, fresh: inventory::count(before, id) == 0 })
        .collect()
}

/// Opens a chest ("cosmetic" or "emote") for CHEST_PRICE taps, or for free when another
/// player gifted it (they paid). Returns the items won.
#[tauri::command]
pub async fn open_chest(app: AppHandle, kind: String, gift: Option<bool>) -> Result<Vec<Won>, String> {
    let gift = gift.unwrap_or(false);
    blocking(app, move |app, sh| {
        let (recipe, token) = match kind.as_str() {
            "cosmetic" => (20, CHEST_TOKEN),
            "emote" => (34, EMOTE_CHEST_TOKEN),
            _ => return Err("unknown chest".into()),
        };
        if !gift && !affordable(sh) {
            return Err("Not enough taps".into());
        }
        let stacks = sh.economy.stacks.lock().unwrap().clone().ok_or("Inventory not loaded yet")?;
        let mut inputs = Vec::new();
        for def in [token, ACHIEVEMENT_TOKEN, MANUAL_TOKEN] {
            inputs.extend(inventory::pick(&stacks, def, 1).ok_or("No chest token yet")?);
        }
        log::info!("open {kind} chest: recipe {recipe}, inputs {inputs:?}");
        let result = inventory::exchange(recipe, &inputs);
        exchanged(app, sh, &inputs, &result);
        // `stacks` is from before the exchange (the inventory event already went out, so the UI can't tell)
        let won = chest_items(&result?, &stacks);
        if won.is_empty() {
            return Err("The chest was empty".into());
        }
        // Like the game: taps are only spent once Steam confirmed the exchange.
        if !gift {
            spend(app, sh, CHEST_PRICE);
        }
        for _ in &won {
            bump_stat(sh, "TotalItems");
        }
        Ok(won)
    })
    .await
}

/// Pays CHEST_PRICE taps to open another player's ready chest ("cosmetic" or "emote") for them.
#[tauri::command]
pub async fn gift_chest(app: AppHandle, target: String, kind: String) -> Result<(), String> {
    blocking(app, move |app, sh| {
        let kind = match kind.as_str() {
            "cosmetic" => 0,
            "emote" => 1,
            _ => return Err("unknown chest".into()),
        };
        if !affordable(sh) {
            return Err("Not enough taps".into());
        }
        if !lobby::send_current(sh.steam.get().unwrap(), &sh.lobby, 4, &format!("{target}:{kind}")) {
            return Err("Not in a lobby".into());
        }
        spend(app, sh, CHEST_PRICE);
        Ok(())
    })
    .await
}

fn affordable(sh: &Shared) -> bool {
    sh.economy.stats.lock().unwrap().as_ref().is_some_and(|s| s.score().current >= CHEST_PRICE)
}

/// Splits `items` into exchanges of CRAFT_INPUT units, spanning items as needed.
fn batches(items: Vec<(Def, u32)>) -> Vec<Vec<(Def, u32)>> {
    let mut out: Vec<Vec<(Def, u32)>> = Vec::new();
    let mut need = 0;
    for (def, mut qty) in items {
        while qty > 0 {
            if need == 0 {
                out.push(Vec::new());
                need = CRAFT_INPUT;
            }
            let take = qty.min(need);
            out.last_mut().unwrap().push((def, take));
            qty -= take;
            need -= take;
        }
    }
    out
}

/// Exchanges duplicates: `items` (def, qty) must add up to a multiple of 10 and all
/// share the quality the recipe expects (Steam enforces that). Returns items won.
#[tauri::command]
pub async fn craft(app: AppHandle, recipe: Def, items: Vec<(Def, u32)>) -> Result<Vec<Def>, String> {
    blocking(app, move |app, sh| {
        if !CRAFT_RECIPES.contains(&recipe) {
            return Err("unknown recipe".into());
        }
        let total: u32 = items.iter().map(|i| i.1).sum();
        if total == 0 || !total.is_multiple_of(CRAFT_INPUT) {
            return Err(format!("needs a multiple of {CRAFT_INPUT} items"));
        }
        let input_defs: Vec<Def> = items.iter().map(|i| i.0).collect();
        let mut won = Vec::new();
        for batch in batches(items) {
            let stacks = sh.economy.stacks.lock().unwrap().clone().ok_or("Inventory not loaded yet")?;
            let mut inputs = Vec::new();
            for (def, qty) in batch {
                inputs.extend(inventory::pick(&stacks, def, qty).ok_or("You don't own enough of that item")?);
            }
            let result = inventory::exchange(recipe, &inputs);
            exchanged(app, sh, &inputs, &result);
            let result = result?;
            bump_stat(sh, "Exchanges");
            won.extend(result.iter().map(|s| s.def).filter(|d| !input_defs.contains(d)).take(1));
        }
        Ok(won)
    })
    .await
}

/// Counts an emote use; consumables also lose one copy.
#[tauri::command]
pub async fn use_emote(app: AppHandle, def: Def) -> Result<(), String> {
    blocking(app, move |app, sh| {
        bump_stat(sh, "EmotesUsed");
        let consumable = sh
            .economy
            .catalog
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .any(|d| d.id == def && d.tags.split(';').any(|t| t == "itemslot:consumable"));
        if consumable {
            let stacks = sh.economy.stacks.lock().unwrap().clone().unwrap_or_default();
            let (instance, qty) = inventory::pick(&stacks, def, 1).ok_or("You don't own that item")?[0];
            let result = inventory::consume(instance, qty);
            refresh(app, sh);
            result?;
        }
        Ok(())
    })
    .await
}

/// Runs an inventory-changing operation off the async runtime, one at a time.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &Shared) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sh = app.state::<Arc<Shared>>().inner().clone();
        if sh.steam.get().is_none() {
            return Err("Steam not available".into());
        }
        let _guard = sh.economy.busy.lock().unwrap();
        let r = f(&app, &sh);
        if let Err(e) = &r {
            log::warn!("command failed: {e}");
        }
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

fn owned(stacks: &[Stack]) -> Vec<Owned> {
    let mut out: Vec<Owned> = Vec::new();
    for s in stacks {
        match out.iter_mut().find(|o| o.def == s.def) {
            Some(o) => o.qty += s.qty,
            None => out.push(Owned { def: s.def, qty: s.qty }),
        }
    }
    out
}

/// Updates our stacks from an exchange's own result. A GetAllItems right after can still return
/// the old items, and the next exchange would then send the helper tokens it just used up (fails).
fn exchanged(app: &AppHandle, sh: &Shared, inputs: &[(u64, u32)], result: &Result<Vec<Stack>, String>) {
    let Ok(items) = result else { return refresh(app, sh) };
    let now = {
        let mut stacks = sh.economy.stacks.lock().unwrap();
        let Some(s) = stacks.as_mut() else { return };
        inventory::apply(s, inputs, items);
        owned(s)
    };
    let _ = app.emit("inventory", now);
}

/// Reloads the inventory from Steam and tells the windows.
pub fn refresh(app: &AppHandle, sh: &Shared) {
    match inventory::all_items() {
        Ok(stacks) => {
            log::info!("inventory loaded: {} stacks", stacks.len());
            let _ = app.emit("inventory", owned(&stacks));
            *sh.economy.stacks.lock().unwrap() = Some(stacks);
        }
        Err(e) => log::warn!("inventory refresh failed: {e}"),
    }
}

fn spend(app: &AppHandle, sh: &Shared, amount: i32) {
    let mut stats = sh.economy.stats.lock().unwrap();
    let Some(s) = stats.as_mut() else { return };
    s.minus = s.minus.saturating_add(amount).min(MAX_STAT);
    if let Some(c) = sh.steam.get() {
        let us = c.user_stats();
        let _ = us.set_stat_i32("BongoMinus", s.minus);
        let _ = us.store_stats();
    }
    let _ = app.emit("score", s.score());
}

fn bump_stat(sh: &Shared, name: &str) {
    if let Some(c) = sh.steam.get() {
        let us = c.user_stats();
        if let Ok(v) = us.get_stat_i32(name) {
            let _ = us.set_stat_i32(name, v.saturating_add(1));
            let _ = us.store_stats();
        }
    }
}

/// The economy's share of the main loop.
pub struct Ticker {
    /// Taps not in the stats yet.
    pub pending: i32,
    last_store: Instant,
    // None = never ran, so everything fires right after start.
    last_drop: Option<Instant>,
    last_promo: Option<Instant>,
    last_manual: Option<Instant>,
}

impl Ticker {
    pub fn new() -> Self {
        Self { pending: 0, last_store: Instant::now(), last_drop: None, last_promo: None, last_manual: None }
    }

    /// Keeps the stats in sync and runs the game's background inventory timers.
    pub fn tick(&mut self, app: &AppHandle, sh: &Arc<Shared>, client: &Client) {
        let due = |t: Option<Instant>, every: Duration| t.is_none_or(|t| t.elapsed() >= every);
        let us = client.user_stats();

        if sh.economy.catalog.lock().unwrap().is_none()
            && let Some(defs) = inventory::definitions()
        {
            log::info!("item catalog loaded: {} definitions", defs.len());
            let _ = app.emit("catalog", &defs);
            *sh.economy.catalog.lock().unwrap() = Some(defs);
        }

        // Stats arrive shortly after init; taps made before that are kept in `pending`.
        let mut stats = sh.economy.stats.lock().unwrap();
        let mut changed = self.pending > 0;
        if stats.is_none() {
            let (Ok(tap), Ok(beat), Ok(minus)) = (
                us.get_stat_i32("BongoTap"),
                us.get_stat_i32("BongoBeat"),
                us.get_stat_i32("BongoMinus"),
            ) else {
                return;
            };
            log::info!("steam stats loaded: BongoTap={tap} BongoBeat={beat} BongoMinus={minus}");
            *stats = Some(Stats { tap: tap.max(minus), beat, minus });
            changed = true;
        }
        let s = stats.as_mut().unwrap();
        if changed {
            s.tap = s.tap.saturating_add(self.pending).min(MAX_STAT);
            s.beat = s.beat.saturating_add(self.pending).min(MAX_STAT);
            self.pending = 0;
            let _ = us.set_stat_i32("BongoTap", s.tap);
            let _ = us.set_stat_i32("BongoBeat", s.beat);
            let _ = app.emit("score", s.score());
        }
        if self.last_store.elapsed() >= STORE_EVERY {
            let _ = us.store_stats();
            log::info!("steam stats stored: BongoTap={} BongoBeat={}", s.tap, s.beat);
            self.last_store = Instant::now();
        }
        drop(stats);

        // Background inventory jobs, each on its own thread so taps never stall.
        let Some(stacks) = sh.economy.stacks.lock().unwrap().clone() else { return };
        if due(self.last_drop, DROP_EVERY) {
            self.last_drop = Some(Instant::now());
            inventory::heartbeat();
            if inventory::count(&stacks, CHEST_TOKEN) < TOKEN_CAP
                || inventory::count(&stacks, EMOTE_CHEST_TOKEN) < TOKEN_CAP
            {
                background(app, sh, || inventory::trigger_drop(DROP_GENERATOR));
            }
        }
        if due(self.last_promo, PROMO_EVERY) {
            self.last_promo = Some(Instant::now());
            background(app, sh, inventory::grant_promos);
        }
        if inventory::count(&stacks, MANUAL_TOKEN) == 0 && due(self.last_manual, MANUAL_TOKEN_EVERY) {
            self.last_manual = Some(Instant::now());
            background(app, sh, || inventory::add_promos(&[ACHIEVEMENT_TOKEN, MANUAL_TOKEN]));
        }
    }
}

/// Runs an inventory job on a thread and reloads the inventory if it granted anything.
fn background(
    app: &AppHandle,
    sh: &Arc<Shared>,
    job: impl FnOnce() -> Result<Vec<Stack>, String> + Send + 'static,
) {
    let (app, sh) = (app.clone(), sh.clone());
    thread::spawn(move || match job() {
        Ok(items) if !items.is_empty() => {
            let _guard = sh.economy.busy.lock().unwrap();
            refresh(&app, &sh);
        }
        Ok(_) => {}
        Err(e) => log::warn!("inventory job failed: {e}"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_gives_every_item() {
        let s = |def| Stack { instance: def as u64, def, qty: 1 };
        // event chest: consumable and cosmetic, plus the helper tokens that come back
        let result = [s(1850), s(MANUAL_TOKEN), s(21), s(ACHIEVEMENT_TOKEN), s(CHEST_TOKEN)];
        assert_eq!(chest_items(&result, &[s(1850)]), [Won { id: 1850, fresh: false }, Won { id: 21, fresh: true }]);
        assert!(chest_items(&[s(MANUAL_TOKEN)], &[]).is_empty());
    }

    #[test]
    fn craft_batches_span_items() {
        assert_eq!(batches(vec![(1, 4), (2, 0), (3, 16)]), [vec![(1, 4), (3, 6)], vec![(3, 10)]]);
        assert!(batches(vec![]).is_empty());
    }
}
