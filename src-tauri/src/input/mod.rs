//! Global input. A source turns what the OS tells it into `InputSink` calls; the app's own rules
//! live in the sink, so every source behaves the same. One adapter per kind of source; `run` picks.

#[cfg(not(target_os = "macos"))]
mod cursor;
#[cfg(target_os = "macos")]
mod poll;
mod rdev;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use tauri::{AppHandle, Emitter};

use crate::Shared;
use crate::overlay::{set_alt, update_hit};

/// Where every input source reports to.
#[derive(Clone)]
struct InputSink {
    app: AppHandle,
    shared: Arc<Shared>,
    taps: Arc<AtomicU32>,
}

impl InputSink {
    /// `n` keys pressed. A held key is one press.
    fn keys(&self, n: u32) {
        self.taps.fetch_add(n, Ordering::Relaxed);
    }

    /// `n` mouse buttons pressed.
    fn clicks(&self, n: u32) {
        if !self.shared.overlay.ignore_mouse.load(Ordering::Relaxed) {
            self.taps.fetch_add(n, Ordering::Relaxed);
        }
    }

    /// The cursor moved, to a global position as the OS counts it: physical px, but points on macOS.
    fn cursor(&self, x: f64, y: f64) {
        update_hit(&self.app, &self.shared.overlay, Some((x, y)));
    }

    /// Alt / Option pressed or released: held, the cats are solid (see `overlay`)
    fn alt(&self, down: bool) {
        set_alt(&self.app, &self.shared.overlay, down);
    }

    /// Left button released. Ends a native window drag, which the page itself never sees;
    /// `shift` held = no snapping.
    fn left_up(&self, shift: bool) {
        if self.shared.overlay.hovering() {
            let _ = self.app.emit_to("main", "mouse-up", shift);
        }
    }
}

/// Starts the input source for this system on its own thread.
pub fn spawn(app: AppHandle, shared: Arc<Shared>, taps: Arc<AtomicU32>) {
    thread::spawn(move || run(InputSink { app, shared, taps }));
}

/// rdev needs Input Monitoring on macOS. That is optional: we never ask, and poll without it.
#[cfg(target_os = "macos")]
fn run(sink: InputSink) {
    if !poll::listen_granted() {
        log::info!("no Input Monitoring: polling input");
    } else if let Err(e) = rdev::run(sink.clone()) {
        log::warn!("can't listen to input, polling: {e:?}");
    }
    poll::run(&sink);
}

#[cfg(not(target_os = "macos"))]
fn run(sink: InputSink) {
    let Err(e) = rdev::run(sink.clone()) else { return };
    crate::notify(&sink.app, &sink.shared, Some(format!("Can't read keys ({e:?}).")));
    cursor::run(&sink);
}
