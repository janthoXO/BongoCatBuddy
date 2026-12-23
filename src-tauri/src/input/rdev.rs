//! Live input events. Windows, and macOS with Input Monitoring.

use std::collections::HashSet;

use ::rdev::{Button, EventType, Key, ListenError, listen};

use super::InputSink;

/// Blocks while it works; returns only when it can't listen.
pub fn run(sink: InputSink) -> Result<(), ListenError> {
    // auto-repeat sends more presses of a key that is already held
    let mut held = HashSet::new();
    listen(move |e| match e.event_type {
        EventType::KeyPress(k) => {
            if held.insert(k) {
                sink.keys(1);
            }
            if matches!(k, Key::Alt | Key::AltGr) {
                sink.alt(true);
            }
        }
        EventType::KeyRelease(k) => {
            held.remove(&k);
            if matches!(k, Key::Alt | Key::AltGr) {
                sink.alt(held.contains(&Key::Alt) || held.contains(&Key::AltGr));
            }
        }
        EventType::ButtonPress(_) => sink.clicks(1),
        EventType::MouseMove { x, y } => sink.cursor(x, y),
        EventType::ButtonRelease(Button::Left) => {
            sink.left_up(held.contains(&Key::ShiftLeft) || held.contains(&Key::ShiftRight));
        }
        _ => {}
    })
}
