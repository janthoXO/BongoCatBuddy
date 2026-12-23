//! macOS input without the Input Monitoring permission: polls system-wide state that says how
//! often something was pressed, never which key. macOS refreshes the counters only every 0.5 s,
//! so keys come late and in batches; buttons, modifiers and the cursor are live.

use std::ffi::c_void;
use std::thread;
use std::time::{Duration, Instant};

use super::InputSink;

const ACTIVE: Duration = Duration::from_millis(16);
const IDLE: Duration = Duration::from_millis(50);
const IDLE_AFTER: Duration = Duration::from_secs(3);
/// How often macOS refreshes the counters.
const REFRESH: Duration = Duration::from_millis(500);

/// kCGEventSourceStateCombinedSessionState
const SESSION: i32 = 0;
const KEY_DOWN: u32 = 10;
/// left, right, other: (CGMouseButton, its mouse-down CGEventType)
const BUTTONS: [(u32, u32); 3] = [(0, 1), (1, 3), (2, 25)];
const CAPS: u64 = 1 << 16;
const SHIFT: u64 = 1 << 17;
const ALT: u64 = 1 << 19;
/// shift, control, option, command
const MODIFIERS: u64 = SHIFT | 1 << 18 | ALT | 1 << 20;

#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGEventSourceCounterForEventType(state: i32, event: u32) -> u32;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Whether the user allowed Input Monitoring. Never prompts. macOS caches the answer per process.
pub fn listen_granted() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}

fn counter(event: u32) -> u32 {
    unsafe { CGEventSourceCounterForEventType(SESSION, event) }
}

/// Global points, like rdev's mouse moves.
fn cursor() -> Option<(f64, f64)> {
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return None;
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        Some((p.x, p.y))
    }
}

/// One mouse button: presses are seen live, the late counter only adds those between two polls.
#[derive(Default)]
struct Presses {
    down: bool,
    /// seen live, not in the counter yet
    ahead: u32,
}

impl Presses {
    /// New presses, given the button now and how far its counter moved.
    fn update(&mut self, down: bool, counted: u32) -> u32 {
        let live = (down && !self.down) as u32;
        self.down = down;
        self.ahead += live;
        let missed = counted.saturating_sub(self.ahead);
        self.ahead = self.ahead.saturating_sub(counted);
        live + missed
    }
}

/// Modifiers pressed between two flag states. Caps Lock is a toggle, so any change is a press.
fn modifiers_pressed(old: u64, new: u64) -> u32 {
    (new & !old & MODIFIERS | (new ^ old) & CAPS).count_ones()
}

/// Spreads a batch of keys over one refresh, so the paws keep moving while the user types.
struct Spread {
    left: u32,
    gap: Duration,
    next: Instant,
}

impl Spread {
    /// Keys to count now, given how many the counter just added.
    fn update(&mut self, now: Instant, added: u32) -> u32 {
        if added > 0 {
            self.left += added;
            self.gap = REFRESH / self.left;
            self.next = now;
        }
        let mut n = 0;
        while self.left > 0 && self.next <= now {
            self.left -= 1;
            self.next += self.gap;
            n += 1;
        }
        n
    }
}

pub fn run(sink: &InputSink) -> ! {
    let mut keys = counter(KEY_DOWN);
    let mut clicks = BUTTONS.map(|(_, event)| counter(event));
    let mut buttons: [Presses; 3] = Default::default();
    let mut flags = unsafe { CGEventSourceFlagsState(SESSION) };
    let mut at = None;
    let mut last_input = Instant::now();
    let mut spread = Spread { left: 0, gap: Duration::ZERO, next: last_input };

    loop {
        thread::sleep(if last_input.elapsed() < IDLE_AFTER { ACTIVE } else { IDLE });
        let now = Instant::now();

        let pos = cursor();
        let moved = pos != at;
        at = pos;
        if moved && let Some((x, y)) = pos {
            sink.cursor(x, y);
        }

        let old_flags = flags;
        flags = unsafe { CGEventSourceFlagsState(SESSION) };
        sink.alt(flags & ALT != 0);

        let count = counter(KEY_DOWN);
        let pressed = spread.update(now, count.wrapping_sub(keys)) + modifiers_pressed(old_flags, flags);
        keys = count;

        let was_down = buttons[0].down;
        let mut clicked = 0;
        for (i, (button, event)) in BUTTONS.into_iter().enumerate() {
            let count = counter(event);
            let down = unsafe { CGEventSourceButtonState(SESSION, button) };
            clicked += buttons[i].update(down, count.wrapping_sub(clicks[i]));
            clicks[i] = count;
        }
        if was_down && !buttons[0].down {
            sink.left_up(flags & SHIFT != 0);
        }

        sink.keys(pressed);
        sink.clicks(clicked);
        if moved || flags != old_flags || pressed > 0 || clicked > 0 {
            last_input = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_counts_once() {
        let mut p = Presses::default();
        // seen live, counter catches up later
        assert_eq!([p.update(true, 0), p.update(true, 0), p.update(false, 1)], [1, 0, 0]);
        // too fast to see: only the counter has it
        assert_eq!(p.update(false, 1), 1);
        // one live, one missed, same refresh
        assert_eq!([p.update(true, 0), p.update(false, 2)], [1, 1]);
    }

    #[test]
    fn modifier_presses_only() {
        assert_eq!(modifiers_pressed(0, ALT), 1);
        assert_eq!(modifiers_pressed(ALT, 0), 0);
        assert_eq!([modifiers_pressed(0, CAPS), modifiers_pressed(CAPS, 0)], [1, 1]);
    }

    #[test]
    fn batch_spreads_over_refresh() {
        let t = Instant::now();
        let mut s = Spread { left: 0, gap: Duration::ZERO, next: t };
        assert_eq!(s.update(t, 4), 1);
        assert_eq!(s.update(t + Duration::from_millis(16), 0), 0);
        assert_eq!(s.update(t + Duration::from_millis(130), 0), 1);
        // a late poll catches up, nothing is lost
        assert_eq!(s.update(t + Duration::from_millis(500), 0), 2);
        assert_eq!(s.update(t + Duration::from_millis(900), 0), 0);
    }
}
