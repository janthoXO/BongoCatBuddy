mod art;
#[cfg(debug_assertions)]
mod devdriver;
mod economy;
mod gameprefs;
mod input;
mod inventory;
mod lobby;
mod menu;
mod opener;
mod overlay;
mod window;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use steamworks::{AppId, Client};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

const APP_ID: u32 = 3419430;
const TICK: Duration = Duration::from_millis(16);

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
    economy: economy::Economy,
    lobby: lobby::Lobby,
    overlay: overlay::Overlay,
}

type Sh<'a> = State<'a, Arc<Shared>>;

#[tauri::command]
fn get_art(state: Sh) -> Option<String> {
    state.art.get().map(|p| p.to_string_lossy().into_owned())
}

/// Path of one of the game's item sprites the CDN lacks (bongo parts), see `art::item`.
#[tauri::command]
async fn item_art(app: AppHandle, state: Sh<'_>, name: String) -> Result<String, String> {
    let install = state.install.get().filter(|d| !d.is_empty()).ok_or("game not installed")?;
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    art::item(&data, install, &name).map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_notice(state: Sh) -> Option<String> {
    state.notice.lock().unwrap().clone()
}

/// The game's equipped item ids; None when it has none stored. Err: game not installed.
#[tauri::command]
async fn game_outfit(state: Sh<'_>) -> Result<Option<Vec<i64>>, String> {
    if !state.game_installed.load(Ordering::Relaxed) {
        return Err("game not installed".into());
    }
    Ok(gameprefs::outfit())
}

#[tauri::command]
async fn set_game_outfit(state: Sh<'_>, ids: Vec<i64>) -> Result<(), String> {
    if !state.game_installed.load(Ordering::Relaxed) {
        return Err("game not installed".into());
    }
    gameprefs::set_outfit(&ids).inspect_err(|e| log::warn!("game outfit not saved: {e}"))
}

const CDN: &str = "https://pub-d6170922fa31462fa15463d240b18424.r2.dev/";

/// Bytes of a sprite on the game's item CDN (no CORS there, so the overlay can't read its
/// pixels itself). Only that CDN: the page can't use this to fetch anything else.
#[tauri::command]
async fn fetch_art(url: String) -> Result<tauri::ipc::Response, String> {
    if !url.starts_with(CDN) {
        return Err("not a CDN url".into());
    }
    tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut res = ureq::get(&url).call().map_err(|e| e.to_string())?;
        res.body_mut().read_to_vec().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
    .map(tauri::ipc::Response::new)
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

/// Shows the log file in Finder / Explorer, so users can attach it to a bug report.
#[tauri::command]
fn open_logs(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    opener::reveal(&dir.join(format!("{}.log", app.package_info().name))).map_err(|e| e.to_string())
}

/// Connects to Steam, starting it through the steam:// handler if it isn't running.
/// Runs on its own thread so the windows show while Steam boots.
fn connect_steam(app: &AppHandle, sh: &Shared) {
    let mut res = Client::init_app(APP_ID);
    if res.is_err() {
        if opener::open("steam://").is_ok() {
            notify(app, sh, Some(STARTING.into()));
            for _ in 0..60 {
                thread::sleep(Duration::from_secs(2));
                res = Client::init_app(APP_ID);
                if res.is_ok() {
                    break;
                }
            }
        }
    }
    let client = match res {
        Ok(c) => c,
        Err(e) => return notify(app, sh, Some(format!("Steam not available: {e:?}"))),
    };
    // Clear "Starting Steam…", but not a notice that came in meanwhile.
    if sh.notice.lock().unwrap().as_deref() == Some(STARTING) {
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
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Log file in the OS log folder (Settings > Show log file), also printed to stdout.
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
            app.manage(shared.clone());
            let (h, sh) = (handle.clone(), shared.clone());
            thread::spawn(move || connect_steam(&h, &sh));

            menu::tray(&handle)?;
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
            economy::get_score,
            get_notice,
            economy::get_catalog,
            economy::get_inventory,
            overlay::set_ignore_mouse,
            game_outfit,
            item_art,
            set_game_outfit,
            overlay::set_hit_rects,
            fetch_art,
            menu::open_menu,
            economy::open_chest,
            economy::craft,
            economy::use_emote,
            economy::gift_chest,
            open_logs,
            lobby::get_lobby,
            lobby::lobby_create,
            lobby::lobby_join,
            lobby::lobby_join_id,
            lobby::lobby_join_random,
            lobby::lobby_list,
            lobby::lobby_leave,
            lobby::lobby_set_me,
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
            if let (RunEvent::Exit, Some(c)) = (event, app.state::<Arc<Shared>>().steam.get()) {
                let _ = c.user_stats().store_stats();
            }
        });
}

/// Pumps Steam callbacks and passes counted presses to the overlay, the lobby and the score.
fn main_loop(app: AppHandle, sh: Arc<Shared>, taps: Arc<AtomicU32>) {
    let mut last_poll = Instant::now();
    let mut callbacks = None;
    let mut economy = economy::Ticker::new();

    loop {
        thread::sleep(TICK);
        let n = taps.swap(0, Ordering::Relaxed).min(i32::MAX as u32) as i32;
        if n > 0 {
            let _ = app.emit("tap", n);
            economy.pending = economy.pending.saturating_add(n);
        }
        let Some(client) = sh.steam.get() else { continue };
        if callbacks.is_none() {
            callbacks = Some(lobby::register(client, &app));
            let (app, sh) = (app.clone(), sh.clone());
            thread::spawn(move || economy::refresh(&app, &sh));
        }
        client.run_callbacks();
        lobby::tick(client, &app, &sh.lobby, n as u32, &mut last_poll);
        economy.tick(&app, &sh, client);
    }
}
