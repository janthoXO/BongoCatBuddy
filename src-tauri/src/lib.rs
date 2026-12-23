mod art;
#[cfg(debug_assertions)]
mod devdriver;
mod economy;
mod gameprefs;
mod input;
mod inventory;
mod lobby;
mod menu;
mod offline;
mod opener;
mod overlay;
mod pawpass;
mod player;
mod prefs;
mod presets;
mod tray_cat;
mod tray_only;
mod unity;
mod window;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use steamworks::{AppId, Client};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

const APP_ID: u32 = 3419430;
const TICK: Duration = Duration::from_millis(16);
/// How often the score and taps made without Steam go to disk (see `offline`).
const SAVE_EVERY: Duration = Duration::from_secs(10);

/// State every part can reach. Each feature keeps its own in its module.
#[derive(Default)]
struct Shared {
    /// Set once Steam is up, which can be a while after start (see connect_steam).
    steam: OnceLock<Client>,
    art: OnceLock<PathBuf>,
    /// The game's install folder, once Steam is up (empty when not installed).
    install: OnceLock<String>,
    /// Steam says the game is installed: we share its outfit (see gameprefs).
    game_installed: AtomicBool,
    notice: Mutex<Option<String>>,
    /// Steam is connected to its servers. Else what we show may be from last time (see `offline`),
    /// and nothing that needs Steam may run.
    online: AtomicBool,
    offline: offline::Offline,
    /// Set once Steam is up, if the installed game could be read.
    pawpass: OnceLock<pawpass::Game>,
    economy: economy::Economy,
    lobby: lobby::Lobby,
    overlay: overlay::Overlay,
    menu: menu::SettingsMenu,
    player: player::Player,
    prefs: prefs::Store,
}

type Sh<'a> = State<'a, Arc<Shared>>;

#[tauri::command]
fn get_online(state: Sh) -> bool {
    state.online.load(Ordering::Relaxed)
}

/// Written aside and moved in, so a crash never leaves half a file.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e: std::io::Error| e.to_string())
}

#[tauri::command]
fn get_art(state: Sh) -> Option<String> {
    state.art.get().map(|p| p.to_string_lossy().into_owned())
}

/// Path of one of the game's item sprites the CDN lacks (bongo parts), see `art::item`.
#[tauri::command]
async fn item_art(app: AppHandle, state: Sh<'_>, name: String) -> Result<String, String> {
    // not known without Steam: what we extracted before is still there
    let install = state.install.get().map_or("", |d| d);
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    art::item(&data, install, &name).map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

/// Path of our copy of a CDN sprite, see `art::cdn`.
#[tauri::command]
async fn cdn_art(app: AppHandle, name: String) -> Result<String, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || art::cdn(&data, &name))
        .await
        .map_err(|e| e.to_string())?
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn get_notice(state: Sh) -> Option<String> {
    state.notice.lock().unwrap().clone()
}

const CDN: &str = "https://pub-d6170922fa31462fa15463d240b18424.r2.dev/";

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let mut res = ureq::get(url).call().map_err(|e| e.to_string())?;
    res.body_mut().read_to_vec().map_err(|e| e.to_string())
}

/// Bytes of a sprite on the game's item CDN (no CORS there, so the overlay can't read its
/// pixels itself). Only that CDN: the page can't use this to fetch anything else.
#[tauri::command]
async fn fetch_art(url: String) -> Result<tauri::ipc::Response, String> {
    if !url.starts_with(CDN) {
        return Err("not a CDN url".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || fetch(&url)).await.map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Shows (or with None clears) the overlay's notice.
fn notify(app: &AppHandle, shared: &Shared, msg: Option<String>) {
    if let Some(m) = &msg {
        log::info!("{m}");
    }
    *shared.notice.lock().unwrap() = msg.clone();
    let _ = app.emit("notice", msg);
}

const STARTING: &str = "Starting Steam…";
const NO_STEAM: &str = "Steam not available";

/// Shows the log file in Finder / Explorer, so users can attach it to a bug report.
fn open_logs(app: &AppHandle) -> Result<(), String> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    opener::reveal(&dir.join(format!("{}.log", app.package_info().name))).map_err(|e| e.to_string())
}

/// Connects to Steam, starting it through the steam:// handler if it isn't running.
/// Runs on its own thread so the windows show while Steam boots. Never gives up: after two minutes it
/// goes on quietly and slower.
fn connect_steam(app: &AppHandle, sh: &Shared) {
    const TRIES: u32 = 60;
    let mut n = 0;
    let client = loop {
        let e = match Client::init_app(APP_ID) {
            Ok(c) => break c,
            Err(e) => e,
        };
        if n == 0 {
            if opener::open("steam://").is_ok() {
                notify(app, sh, Some(STARTING.into()));
            } else {
                n = TRIES;
            }
        }
        if n == TRIES {
            log::warn!("{NO_STEAM}: {e:?}");
            // with a score from last time the cat is all there, nothing to explain
            notify(app, sh, offline::score(sh).is_none().then(|| format!("{NO_STEAM}: {e:?}")));
        }
        n += 1;
        thread::sleep(Duration::from_secs(if n <= TRIES { 2 } else { 30 }));
    };
    // Clear what we said about it, but not a notice that came in meanwhile.
    if sh.notice.lock().unwrap().as_ref().is_some_and(|m| m == STARTING || m.starts_with(NO_STEAM)) {
        notify(app, sh, None);
    }
    let install = client.apps().app_install_dir(AppId(APP_ID));
    let _ = sh.install.set(install.clone());
    sh.game_installed.store(client.apps().is_app_installed(AppId(APP_ID)), Ordering::Relaxed);
    // ponytail: a window that already asked for art keeps the placeholder until restart
    if sh.art.get().is_none()
        && let Ok(data) = app.path().app_data_dir()
        && let Some(art) = art::ensure(&data, Some(install.as_str()).filter(|d| !d.is_empty()))
    {
        let _ = sh.art.set(art);
    }
    let _ = sh.steam.set(client);
    match pawpass::load(&install) {
        Ok(g) => drop(sh.pawpass.set(g)),
        Err(e) => log::warn!("no PawPass progress, the game can't be read: {e}"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Log file in the OS log folder (tray menu > Show log file), also printed to stdout.
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        log::error!("{p}");
        prev(p);
    }));
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(1_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .build(),
        )
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .setup(move |app| {
            // No Dock app: tray only, and its windows can float over other apps' fullscreen spaces.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let shared = Arc::new(Shared::default());
            if let Some(art) = art::ensure(&app.path().app_data_dir()?, None) {
                let _ = shared.art.set(art);
            }
            prefs::load(&handle, &shared);
            offline::load(&handle, &shared);
            app.manage(shared.clone());
            let (h, sh) = (handle.clone(), shared.clone());
            thread::spawn(move || connect_steam(&h, &sh));

            menu::tray(&handle, &shared)?;
            if let Some(w) = app.get_webview_window("main") {
                overlay::setup(&w, &shared)?;
            }

            let taps = Arc::new(AtomicU32::new(0));
            input::spawn(handle.clone(), shared.clone(), taps.clone());
            #[cfg(debug_assertions)]
            devdriver::start(handle.clone());
            thread::spawn(move || main_loop(handle, shared, taps));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_art,
            get_online,
            cdn_art,
            presets::set_preset,
            economy::get_score,
            get_notice,
            economy::get_catalog,
            economy::get_inventory,
            prefs::get_prefs,
            prefs::set_prefs,
            player::roll_outfit,
            item_art,
            overlay::set_hit_rects,
            fetch_art,
            menu::open_menu,
            menu::open_settings,
            menu::take_focus,
            menu::toggle_autostart,
            menu::menu_action,
            economy::open_chest,
            economy::craft,
            economy::use_emote,
            economy::gift_chest,
            lobby::get_lobby,
            lobby::lobby_create,
            lobby::lobby_join,
            lobby::lobby_join_id,
            lobby::lobby_join_random,
            lobby::lobby_list,
            lobby::lobby_leave,
            lobby::lobby_send,
            lobby::lobby_configure,
            lobby::lobby_friends,
            lobby::lobby_invite,
            #[cfg(debug_assertions)]
            overlay::debug_hit,
            #[cfg(debug_assertions)]
            devdriver::dev_reply
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let sh = app.state::<Arc<Shared>>();
                offline::save(app, &sh);
                if let Some(c) = sh.steam.get() {
                    let _ = c.user_stats().store_stats();
                }
            }
        });
}

/// Pumps Steam callbacks and passes counted presses to the overlay, the lobby and the score.
fn main_loop(app: AppHandle, sh: Arc<Shared>, taps: Arc<AtomicU32>) {
    let mut last_poll = Instant::now();
    let mut looked: Option<Instant> = None;
    let mut saved = Instant::now();
    let mut callbacks = None;
    let mut economy = economy::Ticker::new();
    let mut player = player::Ticker::default();
    let mut tray_only = tray_only::Ticker::default();

    loop {
        thread::sleep(TICK);
        let n = taps.swap(0, Ordering::Relaxed).min(i32::MAX as u32) as i32;
        if n > 0 {
            let _ = app.emit("tap", n);
            economy.pending = economy.pending.saturating_add(n);
        }
        tray_only.tick(&app, &sh, n);
        menu::tick(&app, &sh);
        if saved.elapsed() >= SAVE_EVERY {
            saved = Instant::now();
            offline::save(&app, &sh);
        }
        let Some(client) = sh.steam.get() else {
            economy.wait(&app, &sh);
            continue;
        };
        if looked.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            looked = Some(Instant::now());
            let online = client.user().logged_on();
            if sh.online.swap(online, Ordering::Relaxed) != online {
                log::info!("steam {}", if online { "online" } else { "offline" });
                let _ = app.emit("online", online);
                sh.player.touch();
                sh.menu.touch();
            }
        }
        if callbacks.is_none() {
            let mut all = lobby::register(client, &app);
            all.push(economy::register(client, &app));
            callbacks = Some(all);
        }
        client.run_callbacks();
        lobby::tick(client, &app, &sh.lobby, n as u32, &mut last_poll);
        economy.tick(&app, &sh, client);
        player.tick(&app, &sh, client);
    }
}
