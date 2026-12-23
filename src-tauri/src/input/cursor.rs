//! Fallback without global events: only the cursor, polled slowly, so the cats stay clickable.

use std::thread;
use std::time::Duration;

use super::InputSink;

pub fn run(sink: &InputSink) {
    // Alt can't be read, so the cats stay solid as if it was held
    sink.alt(true);
    loop {
        thread::sleep(Duration::from_millis(100));
        if let Ok(p) = sink.app.cursor_position() {
            sink.cursor(p.x, p.y);
        }
    }
}
