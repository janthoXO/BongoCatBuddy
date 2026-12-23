//! Tray only: the overlay is hidden and the tray icon is the cat. It taps along, shows the taps, and
//! a dot when a chest can be opened. Everything else goes on as always, none of it needs the overlay.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::{AppHandle, Manager};

use crate::tray_cat::TrayCat;
use crate::{Shared, economy, offline, window};

/// A paw stays down this long, like on the overlay (`HIT_MS`).
const HIT: Duration = Duration::from_millis(100);

/// The tray icon: white cat lines on transparent, macOS recolors it to fit the menu bar.
static ICON: Image<'static> = tauri::include_image!("icons/tray.png");
/// Where its paws are (x from, to), the rows they fill above the table, and how far one drops on a tap.
const PAWS: [(usize, usize); 2] = [(0, 31), (79, 110)];
const PAW_ROWS: (usize, usize) = (34, 68);
const DROP: usize = 13;
/// The cheek line, inside the left paw's rows but not part of it: x from, y to.
const CHEEK: (usize, usize) = (24, 42);
/// The chest dot: center and radius.
const DOT: (f64, f64, f64) = (121.0, 10.0, 9.0);

/// The icon with paw `hit` (0 left, 1 right) on the table, and the chest dot.
fn icon(hit: Option<usize>, dot: bool) -> Image<'static> {
    let (w, h) = (ICON.width() as usize, ICON.height() as usize);
    let src = ICON.rgba();
    let mut out = src.to_vec();
    let px = |x: usize, y: usize| (y * w + x) * 4;
    if let Some(i) = hit {
        let (top, bottom) = PAW_ROWS;
        let cheek = |x, y| i == 0 && x >= CHEEK.0 && y < CHEEK.1;
        for y in top..bottom {
            for x in (PAWS[i].0..PAWS[i].1).filter(|&x| !cheek(x, y)) {
                let from = y.checked_sub(DROP).filter(|&f| f >= top && !cheek(x, f)).map(|f| px(x, f));
                out[px(x, y)..][..4].copy_from_slice(from.map_or(&[0; 4], |f| &src[f..f + 4]));
            }
        }
    }
    if dot {
        let (cx, cy, r) = DOT;
        for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let d = ((i % w) as f64 - cx).hypot((i / w) as f64 - cy);
            if d < r + 1.0 {
                // soft edge
                *px = [255, 255, 255, ((r + 1.0 - d).min(1.0) * 255.0) as u8];
            }
        }
    }
    Image::new_owned(out, w as u32, h as u32)
}

/// The icon before the first tick.
pub fn start_icon() -> Image<'static> {
    let i = icon(None, false);
    if cfg!(windows) { square(&i) } else { i }
}

/// Windows squeezes any icon into a square: center it in one instead.
fn square(i: &Image) -> Image<'static> {
    let (w, h) = (i.width() as usize, i.height() as usize);
    let n = w.max(h);
    let mut out = vec![0; n * n * 4];
    for (y, row) in i.rgba().chunks_exact(w * 4).enumerate() {
        out[((y + (n - h) / 2) * n + (n - w) / 2) * 4..][..w * 4].copy_from_slice(row);
    }
    Image::new_owned(out, n as u32, n as u32)
}

/// 12340 -> "12 340", like the score on the overlay.
fn grouped(n: i32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Its share of the main loop.
#[derive(Default)]
pub struct Ticker {
    /// None before the first tick: the overlay starts hidden.
    on: Option<bool>,
    /// The paw that is down, and since when.
    hit: Option<(usize, Instant)>,
    /// The paw for the next tap.
    next: usize,
    /// What the tray shows now: the icon (see `icon`), title and tooltip.
    icon: (Option<usize>, bool),
    title: String,
    tooltip: String,
    chests: [bool; 2],
    /// The cat in our own colors, if we want that.
    cat: TrayCat,
}

impl Ticker {
    pub fn tick(&mut self, app: &AppHandle, sh: &Arc<Shared>, taps: i32) {
        let on = sh.prefs.tray_only();
        if self.on != Some(on) {
            self.on = Some(on);
            if let Some(w) = app.get_webview_window("main") {
                if on {
                    let _ = w.hide();
                } else {
                    window::show_quietly(&w);
                }
            }
        }
        let mut chests = [false; 2];
        let (mut title, mut tooltip) = (String::new(), String::new());
        if on {
            if taps > 0 {
                self.hit = Some((self.next, Instant::now()));
                self.next = 1 - self.next;
            }
            chests = economy::openable(sh);
            title = offline::score(sh).map(|s| grouped(s.current)).unwrap_or_default();
            tooltip = match sh.notice.lock().unwrap().clone() {
                Some(n) => n,
                None if title.is_empty() => String::new(),
                None => format!("{title} taps"),
            };
        }
        self.hit.take_if(|(_, since)| !on || since.elapsed() >= HIT);
        if chests != self.chests {
            self.chests = chests;
            sh.menu.touch();
        }

        let Some(tray) = app.tray_by_id("tray") else { return };
        let now = (self.hit.map(|h| h.0), chests != [false; 2]);
        if self.cat.tick(app, sh, on) || now != self.icon {
            self.icon = now;
            // macOS recolors only the plain one
            let own = self.cat.icon(now.0, now.1);
            let plain = own.is_none();
            let i = own.unwrap_or_else(|| icon(now.0, now.1));
            let _ = tray.set_icon_with_as_template(Some(if cfg!(windows) { square(&i) } else { i }), plain);
        }
        // only macOS shows a title, next to the icon
        if title != self.title {
            let _ = tray.set_title(Some(&title));
            self.title = title;
        }
        if tooltip != self.tooltip {
            let _ = tray.set_tooltip(Some(&tooltip).filter(|t| !t.is_empty()));
            self.tooltip = tooltip;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_frames() {
        let idle = icon(None, false);
        let alpha = |i: &Image, x: u32, y: u32| i.rgba()[((y * i.width() + x) * 4 + 3) as usize];
        // top of the left paw is up when idle, gone when it is down; the table and the other paw stay
        let (l, r) = (icon(Some(0), false), icon(Some(1), false));
        let paw = |i: &Image, x: u32| (34..40).any(|y| alpha(i, x, y) > 0);
        assert_eq!([&idle, &l, &r].map(|i| (paw(i, 11), paw(i, 90))), [(true, true), (false, true), (true, false)]);
        assert!([&idle, &l, &r].iter().all(|i| alpha(i, 11, 70) == 255));
        assert_eq!((alpha(&idle, 121, 10), alpha(&icon(None, true), 121, 10)), (0, 255));
        let sq = square(&idle);
        assert_eq!((sq.width(), sq.height(), sq.rgba().len()), (131, 131, 131 * 131 * 4));
    }

    #[test]
    fn groups_thousands() {
        assert_eq!([0, 999, 1000, 1234567].map(grouped), ["0", "999", "1 000", "1 234 567"]);
    }
}
