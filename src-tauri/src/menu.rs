//! The tray icon, the native settings menu and the panel hanging off the icon.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt;

use crate::economy::{self, Kind};
use crate::inventory::Def;
use crate::prefs::{self, Layout, Prefs};
use crate::{Sh, Shared, tray_only, window};

const PANEL: (f64, f64) = (380.0, 600.0);
/// When the panel last hid on blur. A tray click blurs it first, so that click must not reopen it.
static PANEL_HID: Mutex<Option<Instant>> = Mutex::new(None);

/// The native menu with all settings (right click on the tray icon or a cat) and when it is stale.
#[derive(Default)]
pub struct SettingsMenu {
    stale: AtomicBool,
    /// What the tray's menu was built from.
    shown: Mutex<Vec<Entry>>,
    /// The item the panel should show, until it took it.
    focus: Mutex<Option<Def>>,
}

impl SettingsMenu {
    /// Something it shows may have changed.
    pub fn touch(&self) {
        self.stale.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Entry {
    /// id, label, can be clicked
    Item(String, String, bool),
    Check(String, String, bool),
    Sub(String, Vec<Entry>),
    Line,
}

/// Item id that sets a pref: `set:<key>:<json value>`.
fn set_id(key: &str, value: &Value) -> String {
    format!("set:{key}:{value}")
}

fn parse_set(id: &str) -> Option<(&str, Value)> {
    let (key, value) = id.strip_prefix("set:")?.split_once(':')?;
    Some((key, serde_json::from_str(value).ok()?))
}

/// `screens`: monitor names, the primary one first. `chests`: can be opened, by `Kind`.
fn entries(p: &Prefs, screens: &[String], autostart: bool, chests: [bool; 2]) -> Vec<Entry> {
    let item = |id: &str, label: &str| Entry::Item(id.into(), label.into(), true);
    // clicking sets the pref to the other value; `on` is what the label says, some prefs are the opposite
    let check = |label: &str, key: &str, value: bool, on: bool| Entry::Check(set_id(key, &json!(!value)), label.into(), on);
    let toggle = |label: &str, key: &str, value: bool| check(label, key, value, value);
    // a value between the steps stays, with none checked
    let choice = |key: &str, now: Value, options: Vec<(String, Value)>| -> Vec<Entry> {
        options.into_iter().map(|(label, v)| Entry::Check(set_id(key, &v), label, v == now)).collect()
    };
    let sub = |label: &str, items| Entry::Sub(label.into(), items);

    let mut out = vec![item("menu", "Open menu")];
    if p.tray_only {
        // else they are on the cat
        out.push(Entry::Item("chest".into(), "Open chest".into(), chests[0]));
        out.push(Entry::Item("emote-chest".into(), "Open emote chest".into(), chests[1]));
    }
    out.extend([Entry::Line, toggle("Tray only", "trayOnly", p.tray_only)]);
    if p.tray_only {
        let mut cat = choice("traySkin", json!(p.tray_skin), vec![("Default icon".into(), json!(false)), ("My skin".into(), json!(true))]);
        if p.tray_skin {
            cat.extend([Entry::Line, toggle("Hat", "trayHat", p.tray_hat), toggle("Bongos", "trayBongos", p.tray_bongos)]);
        }
        out.push(sub("Tray cat", cat));
    }
    let sizes = [50, 75, 100, 125, 150, 200, 300, 400].map(|s| (format!("{s}%"), json!(f64::from(s) / 100.0)));
    out.push(sub("Size", choice("catScale", json!(p.cat_scale), sizes.into())));
    if screens.len() > 1 {
        let now = p.monitor.as_ref().filter(|m| screens.contains(m)).unwrap_or(&screens[0]);
        out.push(sub("Screen", choice("monitor", json!(now), screens.iter().map(|s| (s.clone(), json!(s))).collect())));
    }
    let every = [("Off", 0), ("Every 15 min", 15), ("Every 30 min", 30), ("Every hour", 60)];
    let mut random = choice("randomOutfit", json!(p.random_outfit), every.map(|(l, v)| (l.into(), json!(v))).into());
    random.extend([Entry::Line, toggle("Only favorites", "randomFavorites", p.random_favorites)]);
    let layouts = [("Row", Layout::Row), ("Column", Layout::Column), ("Free", Layout::Free)];
    let cats = [1, 2, 4, 8, 12, 16, 25, 50].map(|n| (n.to_string(), json!(n)));
    out.extend([
        toggle("Flip", "flip", p.flip),
        toggle("Lock position", "lockPosition", p.lock_position),
        toggle("Always solid", "alwaysSolid", p.always_solid),
        Entry::Line,
        toggle("Wear new items", "autoEquipDrops", p.auto_equip_drops),
        sub("Random outfit", random),
        Entry::Line,
        sub("Layout", choice("catLayout", json!(p.cat_layout), layouts.map(|(l, v)| (l.into(), json!(v))).into())),
        sub("Max cats", choice("maxCats", json!(p.max_cats), cats.into())),
        toggle("Rejoin last lobby", "joinLastLobby", p.join_last_lobby),
        check("Chat bubbles", "muteChats", p.mute_chats, !p.mute_chats),
        toggle("Pats", "receivePats", p.receive_pats),
        toggle("Others' new items", "multiplayerPopups", p.multiplayer_popups),
        Entry::Line,
        Entry::Check("autostart".into(), "Start with system".into(), autostart),
        item("logs", "Show log file"),
        item("quit", "Quit"),
    ]);
    out
}

fn build(app: &AppHandle, entries: &[Entry]) -> tauri::Result<Menu<Wry>> {
    fn native(app: &AppHandle, e: &Entry) -> tauri::Result<Box<dyn IsMenuItem<Wry>>> {
        Ok(match e {
            Entry::Item(id, label, on) => Box::new(MenuItem::with_id(app, id, label, *on, None::<&str>)?),
            Entry::Check(id, label, on) => Box::new(CheckMenuItem::with_id(app, id, label, true, *on, None::<&str>)?),
            Entry::Line => Box::new(PredefinedMenuItem::separator(app)?),
            Entry::Sub(label, items) => {
                let sub = Submenu::new(app, label, true)?;
                for e in items {
                    sub.append(&*native(app, e)?)?;
                }
                Box::new(sub)
            }
        })
    }
    let menu = Menu::new(app)?;
    for e in entries {
        menu.append(&*native(app, e)?)?;
    }
    Ok(menu)
}

fn current(app: &AppHandle, sh: &Shared) -> Vec<Entry> {
    let primary = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    let mut screens: Vec<String> =
        app.available_monitors().unwrap_or_default().iter().filter_map(|m| m.name().cloned()).collect();
    screens.sort_by_key(|n| Some(n) != primary.as_ref());
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    entries(&sh.prefs.get().unwrap_or_default(), &screens, autostart, economy::openable(sh))
}

/// The menu's share of the main loop: a new tray menu when what it shows changed.
pub fn tick(app: &AppHandle, sh: &Shared) {
    if !sh.menu.stale.swap(false, Ordering::Relaxed) {
        return;
    }
    let now = current(app, sh);
    if *sh.menu.shown.lock().unwrap() == now {
        return;
    }
    if let Some(tray) = app.tray_by_id("tray")
        && let Ok(menu) = build(app, &now)
        && tray.set_menu(Some(menu)).is_ok()
    {
        *sh.menu.shown.lock().unwrap() = now;
    }
}

/// A click in the native menu, wherever it was opened.
fn clicked(app: &AppHandle, id: &str) {
    let sh = app.state::<Arc<Shared>>();
    match id {
        "menu" => {
            let _ = show_menu(app, false);
        }
        "quit" => app.exit(0),
        "chest" => economy::open_and_show(app, Kind::Cosmetic),
        "emote-chest" => economy::open_and_show(app, Kind::Emote),
        "logs" => {
            let _ = crate::open_logs(app);
        }
        "autostart" => {
            if let Err(e) = toggle_autostart(app.clone()) {
                log::warn!("start with system: {e}");
            }
        }
        _ => {
            if let Some((key, value)) = parse_set(id) {
                prefs::set(app, &sh, key, value);
            }
        }
    }
    // The system flips a check mark by itself, also where nothing changed (the chosen size again).
    sh.menu.shown.lock().unwrap().clear();
    sh.menu.touch();
}

/// Returns whether it is on now.
#[tauri::command]
pub fn toggle_autostart(app: AppHandle) -> Result<bool, String> {
    let auto = app.autolaunch();
    let on = auto.is_enabled().unwrap_or(false);
    if on { auto.disable() } else { auto.enable() }.map_err(|e| e.to_string())?;
    Ok(!on)
}

/// A menu item by its id, for the chat input's commands.
#[tauri::command]
pub fn menu_action(app: AppHandle, id: String) {
    clicked(&app, &id)
}

pub fn tray(app: &AppHandle, sh: &Shared) -> tauri::Result<()> {
    let now = current(app, sh);
    TrayIconBuilder::with_id("tray")
        .icon(tray_only::start_icon())
        .icon_as_template(true)
        .menu(&build(app, &now)?)
        // left click: the panel; right click: this menu
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, e| match e {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                let _ = show_menu(tray.app_handle(), true);
            }
            // about to open: screens and autostart change without telling us
            TrayIconEvent::Enter { .. } => tray.app_handle().state::<Arc<Shared>>().menu.touch(),
            _ => {}
        })
        .on_menu_event(|app, e| clicked(app, e.id.as_ref()))
        .build(app)?;
    *sh.menu.shown.lock().unwrap() = now;
    Ok(())
}

/// Opens the panel, on `item` if given.
#[tauri::command]
pub fn open_menu(app: AppHandle, state: Sh, item: Option<Def>) -> Result<(), String> {
    if item.is_some() {
        // the panel may not exist yet: it asks for this when it loads, and on the event
        *state.menu.focus.lock().unwrap() = item;
        let _ = app.emit("focus-item", ());
    }
    show_menu(&app, false).map_err(|e| e.to_string())
}

/// Same, from any thread.
pub fn show_item(app: &AppHandle, item: Def) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = open_menu(a.clone(), a.state(), Some(item));
    });
}

#[tauri::command]
pub fn take_focus(state: Sh) -> Option<Def> {
    state.menu.focus.lock().unwrap().take()
}

/// Right click on a cat: the tray's menu, at the cursor.
#[tauri::command]
pub fn open_settings(app: AppHandle, state: Sh, window: WebviewWindow) -> Result<(), String> {
    build(&app, &current(&app, &state)).and_then(|m| window.popup_menu(&m)).map_err(|e| e.to_string())
}

/// The menu is a panel hanging off the tray icon (above it when the tray is at the bottom,
/// like on Windows). It hides when it loses focus. `toggle`: a tray click, which also closes it.
fn show_menu(app: &AppHandle, toggle: bool) -> tauri::Result<()> {
    let w = match app.get_webview_window("menu") {
        Some(w) => w,
        None => {
            let w = WebviewWindowBuilder::new(app, "menu", WebviewUrl::App("index.html".into()))
                .title("BongoCatBuddy")
                .inner_size(PANEL.0, PANEL.1)
                .decorations(false)
                .transparent(true)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .build()?;
            window::over_fullscreen(&w);
            let win = w.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::Focused(false) = e {
                    *PANEL_HID.lock().unwrap() = Some(Instant::now());
                    let _ = win.hide();
                    // the pointer never leaves the tile it was on
                    let _ = win.emit("try-on", ());
                }
            });
            w
        }
    };
    if w.is_visible()? {
        return if toggle { w.hide() } else { w.set_focus() };
    }
    if toggle && PANEL_HID.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
        return Ok(());
    }
    match app.tray_by_id("tray").and_then(|t| t.rect().ok().flatten()) {
        Some(r) => {
            let sf = w.scale_factor()?;
            let p = r.position.to_physical::<f64>(sf);
            let s = r.size.to_physical::<f64>(sf);
            let (pw, ph) = (PANEL.0 * sf, PANEL.1 * sf);
            let (mut x, mut y) = (p.x + s.width / 2.0 - pw / 2.0, p.y + s.height + 4.0 * sf);
            if let Some(m) = app.monitor_from_point(p.x, p.y)? {
                let (mp, ms) = (m.position(), m.size());
                if p.y > mp.y as f64 + ms.height as f64 / 2.0 {
                    y = p.y - ph - 4.0 * sf;
                }
                x = x.clamp(mp.x as f64 + 8.0 * sf, (mp.x + ms.width as i32) as f64 - pw - 8.0 * sf);
            }
            w.set_position(tauri::PhysicalPosition::new(x, y))?;
        }
        None => w.center()?,
    }
    w.show()?;
    w.set_focus()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(entries: &[Entry], sub: &str) -> Vec<String> {
        let items = entries.iter().find_map(|e| match e {
            Entry::Sub(l, items) if l == sub => Some(items),
            _ => None,
        });
        items.unwrap().iter().filter_map(|e| matches!(e, Entry::Check(_, _, true)).then(|| format!("{e:?}"))).collect()
    }

    #[test]
    fn marks_follow_prefs() {
        let p = Prefs { cat_scale: 1.25, max_cats: 7, mute_chats: true, ..Default::default() };
        let e = entries(&p, &["A".into(), "B".into()], false, [true, false]);
        assert_eq!(checked(&e, "Size"), [r#"Check("set:catScale:1.25", "125%", true)"#]);
        assert!(checked(&e, "Max cats").is_empty()); // between the steps
        assert_eq!(checked(&e, "Screen"), [r#"Check("set:monitor:\"A\"", "A", true)"#]);
        assert_eq!(checked(&e, "Layout").len(), 1);
        assert!(e.contains(&Entry::Check("set:muteChats:false".into(), "Chat bubbles".into(), false)));
        assert!(!entries(&p, &["A".into()], false, [true, false]).iter().any(|e| matches!(e, Entry::Sub(l, _) if l == "Screen")));
    }

    #[test]
    fn chests_only_in_tray_mode() {
        let chests = |tray_only| -> Vec<bool> {
            let e = entries(&Prefs { tray_only, ..Default::default() }, &[], false, [true, false]);
            e.iter().filter_map(|e| matches!(e, Entry::Item(id, ..) if id.ends_with("chest")).then(|| matches!(e, Entry::Item(_, _, true)))).collect()
        };
        assert_eq!((chests(true), chests(false)), (vec![true, false], vec![]));
    }

    #[test]
    fn tray_cat_only_in_tray_mode() {
        let p = Prefs { tray_only: true, tray_skin: true, tray_hat: true, ..Default::default() };
        let e = entries(&p, &[], false, [false; 2]);
        assert_eq!(checked(&e, "Tray cat"), [r#"Check("set:traySkin:true", "My skin", true)"#, r#"Check("set:trayHat:false", "Hat", true)"#]);
        // the default icon wears nothing
        let e = entries(&Prefs { tray_skin: false, ..p.clone() }, &[], false, [false; 2]);
        assert_eq!(checked(&e, "Tray cat"), [r#"Check("set:traySkin:false", "Default icon", true)"#]);
        let sub = |e: &Entry| matches!(e, Entry::Sub(l, _) if l == "Tray cat");
        assert!(!entries(&Prefs { tray_only: false, ..p }, &[], false, [false; 2]).iter().any(sub));
    }

    #[test]
    fn ids_read_back() {
        assert_eq!(parse_set(&set_id("monitor", &json!("a:b \"c\""))), Some(("monitor", json!("a:b \"c\""))));
        assert_eq!(parse_set("quit"), None);
    }
}
