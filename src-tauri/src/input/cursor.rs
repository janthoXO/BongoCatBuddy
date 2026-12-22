//! Fallback without global events: only the cursor, polled slowly, so the cats stay clickable.

use std::thread;
use std::time::Duration;

use tauri::Manager;

use super::InputSink;

pub fn run(sink: &InputSink) {
    loop {
        thread::sleep(Duration::from_millis(100));
        let sf = sink.app.get_webview_window("main").and_then(|w| w.scale_factor().ok());
        if let (Ok(p), Some(sf)) = (sink.app.cursor_position(), sf) {
            sink.cursor(p.x / sf, p.y / sf);
        }
    }
}
