//! The full-screen overlay window: click-through and hover hit testing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WindowEvent};

use crate::{Sh, Shared, window};

#[derive(Default)]
pub struct Overlay {
    pub ignore_mouse: AtomicBool,
    hit: Mutex<Hit>,
}

impl Overlay {
    /// The cursor is over one of the hover boxes, or something is being dragged.
    pub fn hovering(&self) -> bool {
        let hit = self.hit.lock().unwrap();
        hit.hovered.is_some() || hit.hold
    }
}

/// Which parts of the full-screen overlay take the mouse; everywhere else clicks go through.
#[derive(Default)]
struct Hit {
    /// (id, x, y, w, h) in window-relative CSS px
    rects: Vec<(String, f64, f64, f64, f64)>,
    /// (x, y, w, h, also without Alt) parts that take clicks; hover still goes by `rects`
    solid: Vec<(f64, f64, f64, f64, bool)>,
    /// keep the mouse while something is dragged, even if the cursor outruns the rects
    hold: bool,
    /// Alt / Option is held: every solid part takes clicks
    alt: bool,
    /// (id of the hover box, `alt`) as last told to the page
    hovered: Option<(String, bool)>,
    passthrough: bool,
    /// last cursor position and the overlay's top-left corner, both global and in the unit the OS
    /// reports the mouse in: physical px, but points (= logical px) on macOS
    cursor: (f64, f64),
    origin: (f64, f64),
    /// that unit per CSS px of the overlay
    scale: f64,
}

impl Hit {
    /// (clicks go through, (id of the hover box, Alt held)) at the cursor.
    fn test(&self) -> (bool, Option<(String, bool)>) {
        // relative to the window first, so other screens' scaling doesn't matter
        let x = (self.cursor.0 - self.origin.0) / self.scale;
        let y = (self.cursor.1 - self.origin.1) / self.scale;
        let hovered = self
            .rects
            .iter()
            .find(|r| x >= r.1 && x < r.1 + r.3 && y >= r.2 && y < r.2 + r.4)
            .map(|r| (r.0.clone(), self.alt));
        let passthrough = !self.hold
            && !self
                .solid
                .iter()
                .any(|r| (self.alt || r.4) && x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3);
        (passthrough, hovered)
    }
}

/// Covers the screen; it only takes the mouse over a cat (see update_hit).
pub fn setup(w: &WebviewWindow, shared: &Arc<Shared>) -> tauri::Result<()> {
    window::over_fullscreen(w);
    w.set_ignore_cursor_events(true)?;
    shared.overlay.hit.lock().unwrap().passthrough = true;
    // Cache where the overlay is, so mouse moves need no window calls.
    let place = move |w: &WebviewWindow| -> Option<((f64, f64), f64)> {
        let (p, scale) = (w.outer_position().ok()?, w.scale_factor().ok()?);
        Some(if cfg!(target_os = "macos") {
            (p.to_logical::<f64>(scale).into(), 1.0)
        } else {
            ((p.x as f64, p.y as f64), scale)
        })
    };
    let (origin, scale) = place(w).unwrap_or(((0.0, 0.0), 1.0));
    {
        let mut hit = shared.overlay.hit.lock().unwrap();
        (hit.origin, hit.scale) = (origin, scale);
    }
    let (win, sh) = (w.clone(), shared.clone());
    w.on_window_event(move |e| {
        if matches!(e, WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. })
            && let Some(o) = place(&win)
        {
            let mut hit = sh.overlay.hit.lock().unwrap();
            (hit.origin, hit.scale) = o;
        }
    });
    Ok(())
}

#[tauri::command]
pub fn set_ignore_mouse(state: Sh, ignore: bool) {
    state.overlay.ignore_mouse.store(ignore, Ordering::Relaxed);
}

/// The overlay's hover boxes by id and its solid (click-taking) rects, window-relative CSS px, the
/// latter with whether they are solid without Alt too; `hold` while dragging.
#[tauri::command]
pub fn set_hit_rects(
    app: AppHandle,
    state: Sh,
    rects: Vec<(String, f64, f64, f64, f64)>,
    solid: Vec<(f64, f64, f64, f64, bool)>,
    hold: bool,
) {
    {
        let mut hit = state.overlay.hit.lock().unwrap();
        hit.rects = rects;
        hit.solid = solid;
        hit.hold = hold;
    }
    // a box may have moved under a resting cursor
    update_hit(&app, &state.overlay, None);
}

/// Alt / Option pressed or released. The window turns solid right then, before the click.
pub fn set_alt(app: &AppHandle, overlay: &Overlay, down: bool) {
    if std::mem::replace(&mut overlay.hit.lock().unwrap().alt, down) != down {
        update_hit(app, overlay, None);
    }
}

/// Turns click-through off only while the cursor is over a solid rect, and tells the overlay
/// what hover box it is in and whether Alt is held (CSS :hover can't see a click-through window).
/// Runs on every global mouse move (`cursor`), on Alt and when the rects change. Window calls go through the main thread, where
/// sync commands like set_hit_rects run too, so `hit` is never locked across them.
pub fn update_hit(app: &AppHandle, overlay: &Overlay, cursor: Option<(f64, f64)>) {
    let (passthrough, hovered) = {
        let mut hit = overlay.hit.lock().unwrap();
        if let Some(c) = cursor {
            hit.cursor = c;
        }
        let (passthrough, now) = hit.test();
        let changed = (passthrough != hit.passthrough, now != hit.hovered);
        hit.passthrough = passthrough;
        hit.hovered = now.clone();
        (changed.0.then_some(passthrough), changed.1.then_some(now))
    };
    if let Some(p) = passthrough
        && let Some(w) = app.get_webview_window("main")
    {
        let _ = w.set_ignore_cursor_events(p);
    }
    if let Some(now) = hovered {
        let _ = app.emit_to("main", "hover", &now);
    }
}

/// Dev only: cursor (window px), rects and state of the click-through hit testing.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_hit(state: Sh) -> String {
    let hit = state.overlay.hit.lock().unwrap();
    format!(
        "cursor {:?} origin {:?} scale {} alt {} rects {:?} solid {} ({} without Alt) hold {} hovered {:?} passthrough {}",
        hit.cursor,
        hit.origin,
        hit.scale,
        hit.alt,
        hit.rects,
        hit.solid.len(),
        hit.solid.iter().filter(|r| r.4).count(),
        hit.hold,
        hit.hovered,
        hit.passthrough
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test() {
        let mut hit = Hit {
            rects: vec![("cat".into(), 10.0, 10.0, 20.0, 20.0)],
            solid: vec![(10.0, 10.0, 5.0, 5.0, false), (20.0, 10.0, 5.0, 5.0, true)],
            origin: (100.0, 0.0),
            scale: 1.0,
            cursor: (112.0, 12.0),
            ..Default::default()
        };
        assert_eq!(hit.test(), (true, Some(("cat".into(), false)))); // a ghost without Alt
        hit.cursor = (122.0, 12.0); // a button
        assert_eq!(hit.test(), (false, Some(("cat".into(), false))));
        hit.alt = true;
        hit.cursor = (112.0, 12.0);
        assert_eq!(hit.test(), (false, Some(("cat".into(), true))));
        hit.cursor = (125.0, 25.0); // hover box, not solid
        assert_eq!(hit.test(), (true, Some(("cat".into(), true))));
        hit.cursor = (0.0, 0.0);
        assert_eq!(hit.test(), (true, None));
        hit.hold = true;
        assert_eq!(hit.test(), (false, None));
    }

    /// Windows at 150%: mouse and window in physical px, rects in CSS px.
    #[test]
    fn scaled_screen() {
        let mut hit = Hit {
            rects: vec![("cat".into(), 100.0, 100.0, 20.0, 20.0)],
            origin: (1500.0, 300.0),
            scale: 1.5,
            cursor: (1651.0, 451.0),
            ..Default::default()
        };
        assert!(hit.test().1.is_some());
        hit.cursor = (1649.0, 451.0);
        assert!(hit.test().1.is_none());
        hit.cursor = (1679.0, 479.0);
        assert!(hit.test().1.is_some());
        hit.cursor = (1681.0, 479.0);
        assert!(hit.test().1.is_none());
    }
}
