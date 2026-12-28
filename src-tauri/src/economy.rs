//! Score, inventory, chests, crafting and emotes, with the game's background timers.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use steamworks::{CallbackHandle, Client, UserStatsStored};
use tauri::{AppHandle, Emitter, Manager};

use crate::inventory::{self, Def, ItemDef, Stack};
use crate::{Sh, Shared, lobby, menu, offline, pawpass, player, prefs};

/// Same cap the game uses before an i32 stat would overflow.
const MAX_STAT: i32 = 2_147_483_646;
/// The game uploads stats once a minute.
const STORE_EVERY: Duration = Duration::from_secs(60);

/// A load can take `inventory`'s timeout of 30 s.
const LOAD_RETRY: Duration = Duration::from_secs(40);

// Timings and item ids as the game uses them.
const DROP_EVERY: Duration = Duration::from_secs(60);
const PROMO_EVERY: Duration = Duration::from_secs(900);
const MANUAL_TOKEN_EVERY: Duration = Duration::from_secs(420);
/// A PawPass reward that Steam refused is tried again after this.
const CLAIM_RETRY: Duration = Duration::from_secs(60);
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

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub current: i32,
    lifetime: i32,
}

impl Score {
    pub fn plus(self, taps: i32) -> Self {
        Self { current: self.current.saturating_add(taps), lifetime: self.lifetime.saturating_add(taps) }
    }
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

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Owned {
    def: Def,
    qty: u32,
}

impl Owned {
    pub fn is(&self, def: Def) -> bool {
        self.def == def && self.qty > 0
    }
}

#[derive(Default)]
pub struct Economy {
    stats: Mutex<Option<Stats>>,
    catalog: Mutex<Option<Vec<ItemDef>>>,
    stacks: Mutex<Option<Vec<Stack>>>,
    /// Serializes inventory changes so two clicks can't spend the same items.
    busy: Mutex<()>,
    /// Chests being opened right now, by `Kind`.
    opening: Mutex<[bool; 2]>,
}

/// The two chests; the number is how the game's lobby messages name them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cosmetic = 0,
    Emote = 1,
}

impl Kind {
    fn token(self) -> Def {
        [CHEST_TOKEN, EMOTE_CHEST_TOKEN][self as usize]
    }
}

impl Economy {
    /// The item definitions and our stacks, each None until Steam delivered it. Holds both locks:
    /// drop them before anything that changes items.
    pub fn items(&self) -> (MutexGuard<'_, Option<Vec<ItemDef>>>, MutexGuard<'_, Option<Vec<Stack>>>) {
        (self.catalog.lock().unwrap(), self.stacks.lock().unwrap())
    }

    /// Chests we have a token for and aren't opening already, by `Kind`.
    pub fn chests_ready(&self, stacks: &[Stack]) -> [bool; 2] {
        let opening = *self.opening.lock().unwrap();
        [Kind::Cosmetic, Kind::Emote].map(|k| !opening[k as usize] && inventory::count(stacks, k.token()) > 0)
    }

    /// None until Steam gave us our stats; see `offline::score` for what to show.
    pub fn live_score(&self) -> Option<Score> {
        self.stats.lock().unwrap().as_ref().map(Stats::score)
    }

    /// Taps we can spend.
    fn taps(&self) -> Option<i32> {
        self.live_score().map(|s| s.current)
    }

    /// Our item instances for `defs`, one each; items we don't own are left out.
    pub fn instances(&self, defs: &[Def]) -> Result<Vec<u64>, String> {
        let stacks = self.stacks.lock().unwrap();
        let stacks = stacks.as_ref().ok_or("inventory not loaded yet")?;
        Ok(defs.iter().filter_map(|&d| stacks.iter().find(|s| s.def == d && s.qty > 0)).map(|s| s.instance).collect())
    }
}

/// Ready chests we have the taps for, by `Kind`; none while offline.
pub fn openable(sh: &Shared) -> [bool; 2] {
    if !sh.online.load(Ordering::Relaxed) || !affordable(sh) {
        return [false; 2];
    }
    sh.economy.stacks.lock().unwrap().as_ref().map_or([false; 2], |s| sh.economy.chests_ready(s))
}

/// Opens a chest from the native menu, then shows what was in it in the panel.
pub fn open_and_show(app: &AppHandle, kind: Kind) {
    let app = app.clone();
    thread::spawn(move || {
        let sh = app.state::<Arc<Shared>>();
        // an error is in the log, and the chest still there
        if let Ok(won) = open(&app, &sh, kind, false) {
            menu::show_item(&app, won[0].id);
        }
    });
}

#[tauri::command]
pub fn get_score(state: Sh) -> Option<Score> {
    offline::score(&state)
}

#[tauri::command]
pub fn get_catalog(state: Sh) -> Option<Vec<ItemDef>> {
    let live = state.economy.catalog.lock().unwrap().clone();
    live.or_else(|| offline::catalog(&state))
}

#[tauri::command]
pub fn get_inventory(state: Sh) -> Option<Vec<Owned>> {
    let live = state.economy.stacks.lock().unwrap().as_deref().map(owned);
    live.or_else(|| offline::owned(&state))
}

/// An item out of a chest; `fresh` = we didn't own one before.
#[derive(Clone, Debug, PartialEq, Serialize)]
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

/// A chest starts to open (`busy`) or is done: with what was in it, or why not. The `chest` event.
#[derive(Clone, Serialize)]
struct Opening {
    kind: Kind,
    busy: bool,
    won: Vec<Won>,
    error: Option<String>,
}

/// Opens a chest for CHEST_PRICE taps, or for free when another player gifted it (they paid). The
/// lobby hears what we got, and we wear it if set to. Returns the items won, the cosmetic first.
fn open(app: &AppHandle, sh: &Shared, kind: Kind, gift: bool) -> Result<Vec<Won>, String> {
    if std::mem::replace(&mut sh.economy.opening.lock().unwrap()[kind as usize], true) {
        return Err("Already opening that chest".into());
    }
    let tell = |busy, r: &Result<Vec<Won>, String>| {
        sh.player.touch();
        let _ = app.emit(
            "chest",
            Opening { kind, busy, won: r.clone().unwrap_or_default(), error: r.as_ref().err().cloned() },
        );
    };
    tell(true, &Ok(vec![]));
    let won = locked(sh, || unpack(app, sh, kind, gift));
    sh.economy.opening.lock().unwrap()[kind as usize] = false;
    if let Ok(won) = &won {
        for w in won {
            lobby::send_current(sh.steam.get().unwrap(), &sh.lobby, lobby::CH_ITEM, &w.id.to_string());
        }
        let worn: Vec<(String, Def)> = {
            let catalog = sh.economy.catalog.lock().unwrap();
            let catalog = catalog.as_deref().unwrap_or_default();
            won.iter().filter_map(|w| Some((player::cosmetic(w.id, catalog)?.to_string(), w.id))).collect()
        };
        prefs::update(app, sh, |p| {
            if p.auto_equip_drops {
                p.equipped.extend(worn);
            }
        });
    }
    tell(false, &won);
    won
}

fn unpack(app: &AppHandle, sh: &Shared, kind: Kind, gift: bool) -> Result<Vec<Won>, String> {
    let recipe = [20, 34][kind as usize];
    if !gift && !affordable(sh) {
        return Err("Not enough taps".into());
    }
    let stacks = sh.economy.stacks.lock().unwrap().clone().ok_or("Inventory not loaded yet")?;
    let mut inputs = Vec::new();
    for def in [kind.token(), ACHIEVEMENT_TOKEN, MANUAL_TOKEN] {
        inputs.extend(inventory::pick(&stacks, def, 1).ok_or("No chest token yet")?);
    }
    log::info!("open {kind:?} chest: recipe {recipe}, inputs {inputs:?}");
    let result = inventory::exchange(recipe, &inputs);
    exchanged(app, sh, &inputs, &result);
    // `stacks` is from before the exchange (the inventory event already went out, so the UI can't tell)
    let mut won = chest_items(&result?, &stacks);
    if won.is_empty() {
        return Err("The chest was empty".into());
    }
    // the consumable an event adds goes last
    won.sort_by_key(|w| is_consumable(sh, w.id));
    // Like the game: taps are only spent once Steam confirmed the exchange.
    if !gift {
        spend(app, sh, CHEST_PRICE);
    }
    Ok(won)
}

#[tauri::command]
pub async fn open_chest(app: AppHandle, kind: Kind) -> Result<Vec<Won>, String> {
    off_main(app, move |app, sh| open(app, sh, kind, false)).await
}

/// "<steam id>:<0 cosmetic|1 emote>": the sender paid to open that player's chest.
fn parse_gift(message: &str, me: &str) -> Option<Kind> {
    let (target, kind) = message.split_once(':')?;
    (target == me).then_some(if kind == "1" { Kind::Emote } else { Kind::Cosmetic })
}

/// An `open chest` lobby message: opens ours, if it is meant for us and the chest is ready.
pub fn gifted(app: &AppHandle, sh: &Arc<Shared>, me: &str, message: &str) {
    let Some(kind) = parse_gift(message, me) else { return };
    let ready = sh.economy.stacks.lock().unwrap().as_ref().is_some_and(|s| sh.economy.chests_ready(s)[kind as usize]);
    if ready {
        let (app, sh) = (app.clone(), sh.clone());
        // waits for Steam, whose callbacks run on this thread
        thread::spawn(move || open(&app, &sh, kind, true));
    }
}

/// Pays CHEST_PRICE taps to open another player's ready chest for them.
#[tauri::command]
pub async fn gift_chest(app: AppHandle, target: String, kind: Kind) -> Result<(), String> {
    blocking(app, move |app, sh| {
        if !affordable(sh) {
            return Err("Not enough taps".into());
        }
        if !lobby::send_current(sh.steam.get().unwrap(), &sh.lobby, lobby::CH_OPEN_CHEST, &format!("{target}:{}", kind as i32)) {
            return Err("Not in a lobby".into());
        }
        spend(app, sh, CHEST_PRICE);
        Ok(())
    })
    .await
}

fn affordable(sh: &Shared) -> bool {
    sh.economy.taps().is_some_and(|t| t >= CHEST_PRICE)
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
    if !app.state::<Arc<Shared>>().online.load(Ordering::Relaxed) {
        return Ok(()); // only our own cat shows it
    }
    blocking(app, move |app, sh| {
        bump_stat(sh, "EmotesUsed");
        if is_consumable(sh, def) {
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

fn is_consumable(sh: &Shared, def: Def) -> bool {
    sh.economy.catalog.lock().unwrap().iter().flatten().any(|d| d.id == def && d.slot() == Some("consumable"))
}

/// Runs an inventory-changing operation, one at a time.
fn locked<T>(sh: &Shared, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if !sh.online.load(Ordering::Relaxed) {
        return Err("No connection to Steam".into());
    }
    let _guard = sh.economy.busy.lock().unwrap();
    f().inspect_err(|e| log::warn!("command failed: {e}"))
}

/// Runs `f` off the async runtime; it may wait on Steam.
async fn off_main<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &Shared) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sh = app.state::<Arc<Shared>>().inner().clone();
        f(&app, &sh)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Both: an inventory-changing command.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &Shared) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    off_main(app, move |app, sh| locked(sh, || f(app, sh))).await
}

pub fn owned(stacks: &[Stack]) -> Vec<Owned> {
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
    sh.player.touch();
    let _ = app.emit("inventory", now);
    offline::keep_items(app, sh);
}

/// Reloads the inventory from Steam and tells the windows.
pub fn refresh(app: &AppHandle, sh: &Shared) {
    match inventory::all_items() {
        Ok(stacks) => {
            log::info!("inventory loaded: {} stacks", stacks.len());
            let _ = app.emit("inventory", owned(&stacks));
            *sh.economy.stacks.lock().unwrap() = Some(stacks);
            sh.player.touch();
            offline::keep_items(app, sh);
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

/// Raises a stat to `v`; one that is higher stays.
pub fn raise_stat(client: &Client, name: &str, v: i32) {
    let us = client.user_stats();
    if us.get_stat_i32(name).is_ok_and(|now| v > now) {
        let _ = us.set_stat_i32(name, v);
    }
}

/// Steam says when it stored our stats. Keep the handle alive.
pub fn register(client: &Client, app: &AppHandle) -> CallbackHandle {
    let app = app.clone();
    client.register_callback(move |s: UserStatsStored| match s.result {
        Ok(()) => offline::stored(&app, &app.state::<Arc<Shared>>()),
        Err(e) => log::warn!("steam stats not stored: {e}"),
    })
}

/// The economy's share of the main loop.
pub struct Ticker {
    /// Taps not in the stats yet.
    pub pending: i32,
    /// Taps not in the PawPass yet: it waits for the inventory. Its active season, once known.
    pass_pending: i32,
    pass_active: Option<i32>,
    last_store: Instant,
    last_load: Option<Instant>,
    // None = never ran, so everything fires right after start.
    last_drop: Option<Instant>,
    last_promo: Option<Instant>,
    last_manual: Option<Instant>,
    last_claim: Option<Instant>,
}

impl Ticker {
    pub fn new() -> Self {
        Self {
            pending: 0,
            pass_pending: 0,
            pass_active: None,
            last_store: Instant::now(),
            last_load: None,
            last_drop: None,
            last_promo: None,
            last_manual: None,
            last_claim: None,
        }
    }

    /// Without Steam: its taps wait on disk.
    pub fn wait(&mut self, app: &AppHandle, sh: &Shared) {
        let n = std::mem::take(&mut self.pending);
        if n > 0 {
            offline::add_taps(app, sh, n);
        }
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
            sh.player.touch();
            offline::keep_items(app, sh);
        }
        let online = sh.online.load(Ordering::Relaxed);
        if online && sh.economy.stacks.lock().unwrap().is_none() && due(self.last_load, LOAD_RETRY) {
            self.last_load = Some(Instant::now());
            let (app, sh) = (app.clone(), sh.clone());
            thread::spawn(move || refresh(&app, &sh));
        }

        if let Some(game) = sh.pawpass.get()
            && let Some(stacks) = sh.economy.stacks.lock().unwrap().as_deref()
        {
            if self.pass_pending > 0 {
                let active = self.pass_active.get_or_insert(game.active);
                game.add_taps(client, stacks, active, std::mem::take(&mut self.pass_pending));
                if online && due(self.last_claim, CLAIM_RETRY) {
                    let claims = game.claims(client, stacks);
                    if !claims.is_empty() {
                        self.last_claim = Some(Instant::now());
                        let (app, sh) = (app.clone(), sh.clone());
                        thread::spawn(move || claim(&app, &sh, claims));
                    }
                }
            }
            if self.last_store.elapsed() >= STORE_EVERY
                && let Some(n) = game.total_items(stacks)
            {
                raise_stat(client, "TotalItems", n);
            }
        }

        // Stats arrive shortly after init; taps made before that wait like without Steam. After
        // that Steam takes them, also in its own offline mode.
        let mut stats = sh.economy.stats.lock().unwrap();
        let mut changed = self.pending > 0;
        if stats.is_none() {
            let (Ok(tap), Ok(beat), Ok(minus)) = (
                us.get_stat_i32("BongoTap"),
                us.get_stat_i32("BongoBeat"),
                us.get_stat_i32("BongoMinus"),
            ) else {
                drop(stats);
                return self.wait(app, sh);
            };
            log::info!("steam stats loaded: BongoTap={tap} BongoBeat={beat} BongoMinus={minus}");
            *stats = Some(Stats { tap: tap.max(minus), beat, minus });
            changed = true;
            let waited = offline::connect(app, sh, &client.user().steam_id().raw().to_string(), beat);
            if waited > 0 {
                log::info!("adding {waited} taps made without steam");
                self.pending = self.pending.saturating_add(waited);
                // stored right away, on this tick
                self.last_store = Instant::now().checked_sub(STORE_EVERY).unwrap_or(self.last_store);
            }
        }
        let s = stats.as_mut().unwrap();
        if changed {
            s.tap = s.tap.saturating_add(self.pending).min(MAX_STAT);
            s.beat = s.beat.saturating_add(self.pending).min(MAX_STAT);
            self.pass_pending = self.pass_pending.saturating_add(self.pending);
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
        if !online {
            return;
        }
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

/// Claims PawPass rewards one by one, up to the first that fails.
fn claim(app: &AppHandle, sh: &Shared, claims: Vec<pawpass::Claim>) {
    for (recipe, defs) in claims {
        let done = locked(sh, || {
            let stacks = sh.economy.stacks.lock().unwrap().clone().unwrap_or_default();
            let mut inputs = Vec::new();
            for def in defs {
                // gone = an earlier run still going has claimed it
                let Some(i) = inventory::pick(&stacks, def, 1) else { return Ok(()) };
                inputs.extend(i);
            }
            let result = inventory::exchange(recipe, &inputs);
            exchanged(app, sh, &inputs, &result);
            result.map(|_| log::info!("PawPass reward claimed: exchange {recipe}"))
        });
        if done.is_err() {
            return;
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
    fn gift_only_for_us() {
        assert_eq!(parse_gift("765:0", "765"), Some(Kind::Cosmetic));
        assert_eq!(parse_gift("765:1", "765"), Some(Kind::Emote));
        assert_eq!(parse_gift("766:1", "765"), None);
        assert_eq!(parse_gift("765", "765"), None);
    }

    #[test]
    fn craft_batches_span_items() {
        assert_eq!(batches(vec![(1, 4), (2, 0), (3, 16)]), [vec![(1, 4), (3, 6)], vec![(3, 10)]]);
        assert!(batches(vec![]).is_empty());
    }
}
