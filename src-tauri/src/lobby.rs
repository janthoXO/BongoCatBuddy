//! Steam lobbies, wired exactly like the game so both clients see each other:
//! lobby data `LOBBY_NAME`, `LOBBYCODE`, `HIDE_LOBBY_CODE`, `PRIVATE_LOBBY`, `z_heathenMode`, member data
//! `hat`, `skin`, `bongos`, `chest_ready`, `emote_chest_ready`, the ownership proof
//! (`item_proof_*`, see `publish_proof`), and chat messages that are UTF-8 JSON
//! `{"Channel":n,"Message":"..."}`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use steamworks::{
    CallbackHandle, Client, DistanceFilter, FriendFlags, FriendState, GameLobbyJoinRequested,
    GameRichPresenceJoinRequested, LobbyChatMsg, LobbyDataUpdate, LobbyId, LobbyKey, LobbyListFilter, LobbyType,
    PersonaStateChange, SteamId, StringFilter, StringFilterKind,
};
use steamworks_sys as sys;
use tauri::{AppHandle, Emitter, Manager};

use crate::{Shared, economy, inventory, prefs};

const MAX_MEMBERS: u32 = 250;
const TIMEOUT: Duration = Duration::from_secs(15);
const NO_ANSWER: &str = "Steam didn't answer";
const MEMBER_POLL: Duration = Duration::from_millis(500);
/// Chat channels: 2 taps, 3 speech, 4 open chest for "<steamid>:<0 cosmetic|1 emote>",
/// 5 got item, 6 emote, 7 reset leaderboard, 8 pat "<steamid>".
const CH_TAPS: i32 = 2;
pub const CH_OPEN_CHEST: i32 = 4;
pub const CH_ITEM: i32 = 5;
/// The game drops a frame's taps instead of sending 8 or more.
const MAX_TAPS_PER_MSG: u32 = 7;

/// The game drops a proof older than an hour, and asks for a new one when someone joins.
const PROOF_REFRESH: Duration = Duration::from_secs(30 * 60);
const PROOF_RETRY: Duration = Duration::from_secs(30);
/// Base64 proof split into member data values of this size, at most `PROOF_CHUNKS` of them.
const PROOF_CHUNK: usize = 8000;
const PROOF_CHUNKS: usize = 4;

const BASE59: &[u8] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// Lobby id <-> the short code the game shows.
fn encode(mut n: u64) -> String {
    let mut out = Vec::new();
    while n != 0 {
        out.push(BASE59[(n % 59) as usize]);
        n /= 59;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn decode(s: &str) -> Option<u64> {
    s.bytes().try_fold(0u64, |n, b| {
        let d = BASE59.iter().position(|&c| c == b)? as u64;
        n.checked_mul(59)?.checked_add(d)
    })
}

#[derive(Default)]
pub struct Lobby {
    current: Mutex<Option<LobbyId>>,
    /// Our member data, applied to every lobby we enter.
    me: Mutex<BTreeMap<String, String>>,
    members: Mutex<Vec<SteamId>>,
    dirty: AtomicBool,
    /// We just entered `current` (see `entered_now`).
    entered: AtomicBool,
    /// What the last proof covered (`proof_key`) and when it is due again.
    proof: Mutex<Option<(String, Instant)>>,
}

impl Lobby {
    fn current(&self) -> Option<LobbyId> {
        *self.current.lock().unwrap()
    }
}

#[derive(Serialize, Clone)]
pub struct Member {
    id: String,
    name: String,
    hat: Option<i32>,
    skin: Option<i32>,
    bongos: Option<i32>,
    chest_ready: bool,
    emote_chest_ready: bool,
}

#[derive(Serialize, Clone)]
pub struct State {
    id: String,
    code: String,
    /// the host hides the code from members (we get an empty `code` then, unless we own it)
    code_hidden: bool,
    name: String,
    /// 0 private, 1 friends only, 2 public
    visibility: u8,
    owner: bool,
    me: String,
    members: Vec<Member>,
}

#[derive(Serialize)]
pub struct Listed {
    id: String,
    name: String,
    members: usize,
    max: usize,
}

#[derive(Serialize)]
pub struct Friend {
    id: String,
    name: String,
    /// playing the game (or this client) right now
    in_game: bool,
    /// raw id of the lobby they are in, if Steam tells us
    lobby: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Wire {
    #[serde(rename = "Channel")]
    channel: i32,
    #[serde(rename = "Message")]
    message: String,
}

#[derive(Serialize, Clone)]
struct Msg {
    from: String,
    channel: i32,
    message: String,
}

/// Starts an async Steam call and waits for its result (delivered by the main loop's run_callbacks).
fn wait<T: Send + 'static>(start: impl FnOnce(mpsc::Sender<T>)) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    start(tx);
    rx.recv_timeout(TIMEOUT).map_err(|_| NO_ANSWER.to_string())
}

fn data(c: &Client, id: LobbyId, key: &str) -> Option<String> {
    c.matchmaking().lobby_data(id, key).filter(|v| !v.is_empty())
}

fn member_data(c: &Client, id: LobbyId, user: SteamId, key: &str) -> Option<String> {
    c.matchmaking().get_lobby_member_data(id, user, key).filter(|v| !v.is_empty())
}

fn code(c: &Client, id: LobbyId) -> String {
    data(c, id, "LOBBYCODE").unwrap_or_else(|| encode(id.raw()))
}

fn lobby_type(visibility: u8) -> Result<LobbyType, String> {
    Ok(match visibility {
        0 => LobbyType::Private,
        1 => LobbyType::FriendsOnly,
        2 => LobbyType::Public,
        _ => return Err("unknown visibility".into()),
    })
}

fn state(c: &Client, lobby: &Lobby) -> Option<State> {
    let id = lobby.current()?;
    let mm = c.matchmaking();
    let me = c.user().steam_id();
    let flag = |u, k| member_data(c, id, u, k).as_deref() == Some("true");
    let num = |u, k| member_data(c, id, u, k).and_then(|v| v.parse().ok()).filter(|&v: &i32| v >= 0);
    let owner = mm.lobby_owner(id) == me;
    let code_hidden = data(c, id, "HIDE_LOBBY_CODE").as_deref() == Some("True");
    Some(State {
        id: id.raw().to_string(),
        code: if code_hidden && !owner { String::new() } else { code(c, id) },
        code_hidden,
        name: data(c, id, "LOBBY_NAME").unwrap_or_default(),
        visibility: data(c, id, "PRIVATE_LOBBY").and_then(|v| v.parse().ok()).unwrap_or(0),
        owner,
        me: me.raw().to_string(),
        members: mm
            .lobby_members(id)
            .into_iter()
            .map(|u| Member {
                id: u.raw().to_string(),
                name: c.friends().get_friend(u).name(),
                hat: num(u, "hat"),
                skin: num(u, "skin"),
                bongos: num(u, "bongos"),
                chest_ready: flag(u, "chest_ready"),
                emote_chest_ready: flag(u, "emote_chest_ready"),
            })
            .collect(),
    })
}

fn list_lobbies(c: &Client, filter: LobbyListFilter) -> Result<Vec<LobbyId>, String> {
    // Steam runs one list request at a time: a second one cancels the first, which then never answers.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mm = c.matchmaking();
    mm.set_lobby_list_filter(filter);
    wait(|tx| {
        mm.request_lobby_list(move |r| {
            let _ = tx.send(r);
        })
    })?
    .map_err(|e| e.to_string())
}

fn by_distance(distance: DistanceFilter) -> LobbyListFilter<'static> {
    LobbyListFilter::default().set_distance(Some(distance))
}

/// Resolves what the player typed: a custom lobby code, or the encoded lobby id.
fn find(c: &Client, code: &str) -> Result<LobbyId, String> {
    let code = code.trim();
    if code.len() < 5 {
        return Err("Lobby codes have at least 5 characters".into());
    }
    let custom = by_distance(DistanceFilter::Worldwide).set_string(Some(vec![StringFilter(
        LobbyKey::new("LOBBYCODE"),
        code,
        StringFilterKind::Equal,
    )]));
    if let Some(&id) = list_lobbies(c, custom)?.first() {
        return Ok(id);
    }
    decode(code).map(LobbyId::from_raw).ok_or_else(|| "No lobby with that code".into())
}

fn leave_current(c: &Client, lobby: &Lobby) {
    if let Some(id) = lobby.current.lock().unwrap().take() {
        c.matchmaking().leave_lobby(id);
        c.friends().clear_rich_presence();
        lobby.dirty.store(true, Ordering::Relaxed);
    }
}

fn join(c: &Client, lobby: &Lobby, id: LobbyId) -> Result<(), String> {
    if lobby.current() == Some(id) {
        return Ok(());
    }
    leave_current(c, lobby);
    let mm = c.matchmaking();
    wait(|tx| {
        mm.join_lobby(id, move |r| {
            let _ = tx.send(r);
        })
    })?
    .map_err(|_| "Couldn't join that lobby".to_string())?;
    // Same checks as the game: the owner can close a lobby or kick-list players.
    let me = format!("[{}]", c.user().steam_id().raw());
    if data(c, id, "LobbyClosed").is_some() || data(c, id, "z_heathenKick").is_some_and(|k| k.contains(&me)) {
        mm.leave_lobby(id);
        return Err("That lobby is closed".into());
    }
    entered(c, lobby, id);
    Ok(())
}

fn entered(c: &Client, lobby: &Lobby, id: LobbyId) {
    *lobby.current.lock().unwrap() = Some(id);
    for (k, v) in lobby.me.lock().unwrap().iter() {
        c.matchmaking().set_lobby_member_data(id, k, v);
    }
    // Lets friends join from their Steam friends list.
    let raw = id.raw().to_string();
    c.friends().set_rich_presence("connect", Some(&raw));
    c.friends().set_rich_presence("steam_player_group", Some(&raw));
    lobby.members.lock().unwrap().clear();
    lobby.dirty.store(true, Ordering::Relaxed);
    lobby.entered.store(true, Ordering::Relaxed);
}

/// The raw id of the lobby we are in, once each time we enter one.
pub fn entered_now(lobby: &Lobby) -> Option<String> {
    lobby.entered.swap(false, Ordering::Relaxed).then(|| lobby.current())?.map(|id| id.raw().to_string())
}

/// Joins the lobby we were in when the app closed; false when it is gone, not when Steam is.
pub fn rejoin(sh: &Shared, id: &str) -> bool {
    match (sh.steam.get(), id.parse()) {
        (Some(c), Ok(id)) => match join(c, &sh.lobby, LobbyId::from_raw(id)) {
            Ok(()) => true,
            Err(e) => e == NO_ANSWER || !c.user().logged_on(),
        },
        (None, _) => true,
        _ => false,
    }
}

/// Joins in the background (for Steam invites, which arrive inside a callback).
fn join_later(app: &AppHandle, id: LobbyId) {
    let app = app.clone();
    thread::spawn(move || {
        let sh = app.state::<Arc<Shared>>();
        if let Some(c) = sh.steam.get()
            && let Err(e) = join(c, &sh.lobby, id)
        {
            let _ = app.emit("lobby-error", e);
        }
    });
}

/// Hooks up the lobby callbacks. Keep the handles alive for as long as they should fire.
pub fn register(c: &Client, app: &AppHandle) -> Vec<CallbackHandle> {
    let sh = || app.state::<Arc<Shared>>().inner().clone();
    let (a, s, cc) = (app.clone(), sh(), c.clone());
    let chat = c.register_callback(move |m: LobbyChatMsg| {
        if s.lobby.current() != Some(m.lobby) || m.user == cc.user().steam_id() {
            return;
        }
        let mut buf = [0u8; 4096];
        let raw = cc.matchmaking().get_lobby_chat_entry(m.lobby, m.chat_id, &mut buf);
        let text = String::from_utf8_lossy(raw);
        if let Ok(w) = serde_json::from_str::<Wire>(text.trim_end_matches('\0')) {
            if w.channel == CH_OPEN_CHEST {
                economy::gifted(&a, &s, &cc.user().steam_id().raw().to_string(), &w.message);
            }
            let _ = a.emit("lobby-msg", Msg { from: m.user.raw().to_string(), channel: w.channel, message: w.message });
        }
    });
    let s = sh();
    let data = c.register_callback(move |u: LobbyDataUpdate| {
        if s.lobby.current() == Some(u.lobby) {
            s.lobby.dirty.store(true, Ordering::Relaxed);
        }
    });
    let s = sh();
    let persona = c.register_callback(move |p: PersonaStateChange| {
        if s.lobby.members.lock().unwrap().contains(&p.steam_id) {
            s.lobby.dirty.store(true, Ordering::Relaxed);
        }
    });
    let a = app.clone();
    let invite = c.register_callback(move |r: GameLobbyJoinRequested| join_later(&a, r.lobby_steam_id));
    let a = app.clone();
    let presence = c.register_callback(move |r: GameRichPresenceJoinRequested| {
        if let Ok(id) = r.connect.trim().parse() {
            join_later(&a, LobbyId::from_raw(id));
        }
    });
    vec![chat, data, persona, invite, presence]
}

/// Called every main loop tick: forwards our taps and publishes lobby changes.
pub fn tick(c: &Client, app: &AppHandle, lobby: &Lobby, taps: u32, last_poll: &mut Instant) {
    if let Some(id) = lobby.current() {
        if taps > 0 {
            send(c, id, CH_TAPS, &taps.min(MAX_TAPS_PER_MSG).to_string());
        }
        // Joins and leaves (LobbyChatUpdate panics in the crate on combined flags, so poll).
        if last_poll.elapsed() >= MEMBER_POLL {
            *last_poll = Instant::now();
            let now = c.matchmaking().lobby_members(id);
            let mut was = lobby.members.lock().unwrap();
            if *was != now {
                c.friends().set_rich_presence("steam_player_group_size", Some(&now.len().to_string()));
                // the game counts it too; Steam only lets it grow
                economy::raise_stat(c, "MaxMultiplayerLobbySize", now.len() as i32);
                *was = now;
                lobby.dirty.store(true, Ordering::Relaxed);
                // like the game: a new proof for whoever came in
                *lobby.proof.lock().unwrap() = None;
            }
        }
        let key = proof_key(lobby);
        let mut proof = lobby.proof.lock().unwrap();
        if proof.as_ref().is_none_or(|(k, due)| *k != key || Instant::now() >= *due) {
            *proof = Some((key, Instant::now() + PROOF_REFRESH));
            let (c, app) = (c.clone(), app.clone());
            thread::spawn(move || {
                if let Err(e) = publish_proof(&c, &app, id) {
                    log::warn!("item proof: {e}");
                    let sh = app.state::<Arc<Shared>>();
                    if let Some((_, due)) = sh.lobby.proof.lock().unwrap().as_mut() {
                        *due = Instant::now() + PROOF_RETRY;
                    }
                }
            });
        }
    }
    if lobby.dirty.swap(false, Ordering::Relaxed) {
        let _ = app.emit("lobby", state(c, lobby));
    }
}

/// What we wear and show (item ids from our member data); a new proof when it changes.
fn proof_key(lobby: &Lobby) -> String {
    let me = lobby.me.lock().unwrap();
    ["hat", "skin", "bongos", "item_proof_emotes"].map(|k| me.get(k).map_or("", |v| v)).join(";")
}

/// The game only shows another player's outfit and emotes once it has checked they own them:
/// each player puts a Steam-signed inventory snapshot of those items (SerializeResult, base64)
/// in member data `item_proof_0..3` (8000 chars each) and `item_proof_count`. Without it the
/// game shows our cat with no hat, skin or bongos.
fn publish_proof(c: &Client, app: &AppHandle, id: LobbyId) -> Result<(), String> {
    let sh = app.state::<Arc<Shared>>();
    let key = proof_key(&sh.lobby);
    let defs: Vec<inventory::Def> = key.split([';', ',']).filter_map(|v| v.parse().ok()).filter(|&d| d >= 0).collect();
    let instances = sh.economy.instances(&defs)?;
    let proof = if instances.is_empty() {
        String::new()
    } else {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(inventory::serialize(&instances)?)
    };
    let chunks = chunks(&proof)?;
    if sh.lobby.current() != Some(id) {
        return Ok(());
    }
    let mm = c.matchmaking();
    for i in 0..PROOF_CHUNKS {
        mm.set_lobby_member_data(id, &format!("item_proof_{i}"), chunks.get(i).copied().unwrap_or(""));
    }
    mm.set_lobby_member_data(id, "item_proof_count", &chunks.len().to_string());
    log::info!("item proof: {} items, {} chars", instances.len(), proof.len());
    Ok(())
}

/// Splits a base64 proof (ASCII) into member data values.
fn chunks(proof: &str) -> Result<Vec<&str>, String> {
    let out: Vec<&str> = proof.as_bytes().chunks(PROOF_CHUNK).map(|b| std::str::from_utf8(b).unwrap()).collect();
    if out.len() > PROOF_CHUNKS {
        return Err(format!("proof too big: {} chars", proof.len()));
    }
    Ok(out)
}

fn send(c: &Client, id: LobbyId, channel: i32, message: &str) -> bool {
    let json = serde_json::to_string(&Wire { channel, message: message.into() }).unwrap();
    c.matchmaking().send_lobby_chat_message(id, json.as_bytes()).is_ok()
}

/// Sends a chat message to the current lobby. Returns false when not in one.
pub fn send_current(c: &Client, lobby: &Lobby, channel: i32, message: &str) -> bool {
    lobby.current().is_some_and(|id| send(c, id, channel, message))
}

/// Runs a lobby operation off the async runtime; it may wait on Steam.
async fn run<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&Client, &Lobby) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sh = app.state::<Arc<Shared>>();
        let c = sh.steam.get().ok_or("Steam not available")?;
        f(c, &sh.lobby)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_lobby(app: AppHandle) -> Result<Option<State>, String> {
    run(app, |c, l| Ok(state(c, l))).await
}

/// Creates a lobby (visibility 0 private, 1 friends, 2 public), optionally under a custom code.
#[tauri::command]
pub async fn lobby_create(
    app: AppHandle,
    visibility: u8,
    code: Option<String>,
    name: Option<String>,
    hide_code: bool,
) -> Result<(), String> {
    run(app, move |c, l| create(c, l, visibility, code, name, hide_code).map(drop)).await
}

fn create(
    c: &Client,
    l: &Lobby,
    visibility: u8,
    code: Option<String>,
    name: Option<String>,
    hide_code: bool,
) -> Result<LobbyId, String> {
    let ty = lobby_type(visibility)?;
    let code = code.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(code) = &code {
        if !(5..=12).contains(&code.len()) {
            return Err("Lobby codes have 5 to 12 characters".into());
        }
        let taken = by_distance(DistanceFilter::Worldwide).set_string(Some(vec![StringFilter(
            LobbyKey::new("LOBBYCODE"),
            code,
            StringFilterKind::Equal,
        )]));
        if !list_lobbies(c, taken)?.is_empty() {
            return Err("That code is taken".into());
        }
    }
    leave_current(c, l);
    let mm = c.matchmaking();
    let id = wait(|tx| {
        mm.create_lobby(ty, MAX_MEMBERS, move |r| {
            let _ = tx.send(r);
        })
    })?
    .map_err(|e| e.to_string())?;
    mm.set_lobby_data(id, "PRIVATE_LOBBY", &visibility.to_string());
    mm.set_lobby_data(id, "z_heathenMode", "General");
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    mm.set_lobby_data(id, "LOBBY_NAME", &name.unwrap_or_else(|| format!("{}'s Lobby", c.friends().name())));
    mm.set_lobby_data(id, "HIDE_LOBBY_CODE", if hide_code { "True" } else { "False" });
    if let Some(code) = &code {
        mm.set_lobby_data(id, "LOBBYCODE", code);
    }
    entered(c, l, id);
    Ok(id)
}

/// Joins by lobby code (custom code or encoded id).
#[tauri::command]
pub async fn lobby_join(app: AppHandle, code: String) -> Result<(), String> {
    run(app, move |c, l| join(c, l, find(c, &code)?)).await
}

/// Joins a lobby from the list by its raw id.
#[tauri::command]
pub async fn lobby_join_id(app: AppHandle, id: String) -> Result<(), String> {
    run(app, move |c, l| join(c, l, LobbyId::from_raw(id.parse().map_err(|_| "bad lobby id")?))).await
}

/// Joins a random open lobby, widening the search like the game does.
#[tauri::command]
pub async fn lobby_join_random(app: AppHandle) -> Result<(), String> {
    run(app, |c, l| {
        for d in [DistanceFilter::Default, DistanceFilter::Far, DistanceFilter::Worldwide] {
            let found = list_lobbies(c, by_distance(d).set_open_slots(Some(1)))?;
            if !found.is_empty() {
                let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().subsec_nanos();
                return join(c, l, found[nanos as usize % found.len()]);
            }
        }
        Err("No open lobbies right now".into())
    })
    .await
}

/// Steam hands out at most this many lobbies per request, whatever count we ask for.
const PAGE: usize = 50;

#[derive(Serialize)]
pub struct LobbyPage {
    lobbies: Vec<Listed>,
    /// Steam gave a full page, so asking again with these names skipped may find more.
    more: bool,
}

/// Public lobbies worldwide, fullest first. Steam has no offset and caps a list at 50, so the
/// next page is the same request with every lobby name seen so far filtered out.
// ponytail: a lobby named like one already seen never shows up; fine while names are mostly "<name>'s Lobby"
#[tauri::command]
pub async fn lobby_list(app: AppHandle, skip: Vec<String>) -> Result<LobbyPage, String> {
    run(app, move |c, _| {
        let mm = c.matchmaking();
        let not = skip.iter().map(|n| StringFilter(LobbyKey::new("LOBBY_NAME"), n, StringFilterKind::NotEqual)).collect();
        let found = list_lobbies(c, by_distance(DistanceFilter::Worldwide).set_string(Some(not)))?;
        let more = found.len() >= PAGE;
        let mut out: Vec<Listed> = found
            .into_iter()
            .filter(|&id| data(c, id, "LobbyClosed").is_none())
            .map(|id| Listed {
                id: id.raw().to_string(),
                name: data(c, id, "LOBBY_NAME").unwrap_or_default(),
                members: mm.lobby_member_count(id),
                max: mm.lobby_member_limit(id).unwrap_or(MAX_MEMBERS as usize),
            })
            .collect();
        out.sort_by_key(|l| std::cmp::Reverse(l.members));
        Ok(LobbyPage { lobbies: out, more })
    })
    .await
}

#[tauri::command]
pub async fn lobby_leave(app: AppHandle) -> Result<(), String> {
    run(app.clone(), |c, l| Ok(leave_current(c, l))).await?;
    // left on purpose: not back there on the next start
    prefs::update(&app, &app.state::<Arc<Shared>>(), |p| p.last_lobby = None);
    Ok(())
}

/// Sets our member data (`hat`, `skin`, `chest_ready`, ...) now and for later lobbies.
pub fn set_me(c: &Client, l: &Lobby, data: BTreeMap<String, String>) {
    let id = l.current();
    let mut me = l.me.lock().unwrap();
    for (k, v) in data {
        if let Some(id) = id
            && me.get(&k) != Some(&v)
        {
            c.matchmaking().set_lobby_member_data(id, &k, &v);
        }
        me.insert(k, v);
    }
}

#[tauri::command]
pub async fn lobby_send(app: AppHandle, channel: i32, message: String) -> Result<bool, String> {
    run(app, move |c, l| Ok(send_current(c, l, channel, &message))).await
}

/// Owner only: lobby name, visibility and whether members see the code.
#[tauri::command]
pub async fn lobby_configure(
    app: AppHandle,
    name: Option<String>,
    visibility: Option<u8>,
    hide_code: Option<bool>,
) -> Result<(), String> {
    run(app, move |c, l| {
        let id = l.current().ok_or("Not in a lobby")?;
        let mm = c.matchmaking();
        if mm.lobby_owner(id) != c.user().steam_id() {
            return Err("Only the lobby owner can change that".into());
        }
        if let Some(name) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
            mm.set_lobby_data(id, "LOBBY_NAME", &name);
        }
        if let Some(h) = hide_code {
            mm.set_lobby_data(id, "HIDE_LOBBY_CODE", if h { "True" } else { "False" });
        }
        if let Some(v) = visibility {
            let ty = match lobby_type(v)? {
                LobbyType::Private => sys::ELobbyType::k_ELobbyTypePrivate,
                LobbyType::FriendsOnly => sys::ELobbyType::k_ELobbyTypeFriendsOnly,
                _ => sys::ELobbyType::k_ELobbyTypePublic,
            };
            // not wrapped by the steamworks crate
            unsafe {
                sys::SteamAPI_ISteamMatchmaking_SetLobbyType(sys::SteamAPI_SteamMatchmaking_v009(), id.raw(), ty)
            };
            mm.set_lobby_data(id, "PRIVATE_LOBBY", &v.to_string());
        }
        Ok(())
    })
    .await
}

/// Online friends, the ones playing first.
#[tauri::command]
pub async fn lobby_friends(app: AppHandle) -> Result<Vec<Friend>, String> {
    run(app, |c, _| {
        let app_id = c.utils().app_id();
        let mut out: Vec<Friend> = c
            .friends()
            .get_friends(FriendFlags::IMMEDIATE)
            .into_iter()
            .filter(|f| f.state() != FriendState::Offline)
            .map(|f| {
                let game = f.game_played().filter(|g| g.game.app_id() == app_id);
                // the game and Buddy both put the raw lobby id in `connect`
                let lobby = game.as_ref().map(|g| g.lobby.raw()).filter(|&id| id != 0).map(|id| id.to_string());
                Friend {
                    id: f.id().raw().to_string(),
                    name: f.name(),
                    in_game: game.is_some(),
                    lobby: lobby.or_else(|| f.rich_presence("connect").filter(|v| v.parse::<u64>().is_ok())),
                }
            })
            .collect();
        out.sort_by_key(|f| (!f.in_game, f.name.to_lowercase()));
        Ok(out)
    })
    .await
}

/// Invites a friend to our lobby, creating a friends-only one when we are in none. Returns the lobby id.
#[tauri::command]
pub async fn lobby_invite(
    app: AppHandle,
    friend: String,
    name: Option<String>,
    hide_code: bool,
) -> Result<String, String> {
    run(app, move |c, l| {
        let friend: u64 = friend.parse().map_err(|_| "bad friend id")?;
        let id = match l.current() {
            Some(id) => id,
            None => create(c, l, 1, None, name, hide_code)?,
        };
        // not wrapped by the steamworks crate
        let ok = unsafe {
            sys::SteamAPI_ISteamMatchmaking_InviteUserToLobby(sys::SteamAPI_SteamMatchmaking_v009(), id.raw(), friend)
        };
        if ok { Ok(id.raw().to_string()) } else { Err("Steam refused the invite".into()) }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base59_roundtrip() {
        // an id shaped like a real lobby id
        let id = 109775243415879337;
        assert_eq!(decode(&encode(id)), Some(id));
        assert_eq!(decode("0I"), None); // 'I' isn't in the alphabet
        assert_eq!(decode("zzzzzzzzzzzzzzzzzzzz"), None); // overflow
    }

    #[test]
    fn proof_chunks() {
        assert!(chunks("").unwrap().is_empty());
        let p = "a".repeat(PROOF_CHUNK + 1);
        assert_eq!(chunks(&p).unwrap().iter().map(|c| c.len()).collect::<Vec<_>>(), [PROOF_CHUNK, 1]);
        assert!(chunks(&"a".repeat(PROOF_CHUNK * PROOF_CHUNKS + 1)).is_err());
    }
}
