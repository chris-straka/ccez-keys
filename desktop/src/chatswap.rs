//! ⌥⏎ translates in place with the local helper. Only claim the shortcut
//! when the focused editor can supply a safe, writable target.

use crate::preview::Direction;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, mpsc};

/// Chat composers use whole drafts and special preview placement.
pub const APPS: [&str; 3] = ["com.openai.chat", "com.openai.codex", "com.anthropic.claudefordesktop"];

/// ⌥ alone held, on Return or the keypad's Enter.
pub fn is_swap_key(keycode: i64, flags: u64) -> bool {
    const ALT: u64 = 0x0008_0000;
    const OTHERS: u64 = 0x0002_0000 | 0x0004_0000 | 0x0010_0000; // shift, control, command
    matches!(keycode, 36 | 76) && flags & ALT != 0 && flags & OTHERS == 0
}

type Ref = *const c_void;
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: extern "C" fn(Ref, u32, Ref, *mut c_void) -> Ref, info: *mut c_void) -> Ref;
    fn CGEventTapEnable(tap: Ref, enable: bool);
    fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
    fn CGEventGetDoubleValueField(event: Ref, field: u32) -> f64;
    fn CGEventGetFlags(event: Ref) -> u64;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: Ref, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetMain() -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopRun();
    fn CFRunLoopAddSource(rl: Ref, source: Ref, mode: Ref);
    static kCFRunLoopCommonModes: Ref;
}

struct Tap {
    port: Ref,
    try_swap: Box<dyn Fn() -> bool + Send>,
    /// Wake an idle field reader without forwarding the key.
    activity: Box<dyn Fn() + Send>,
    /// ⇧⌘3, 4, 5 or 6 pressed (a screenshot coming); the key goes on.
    shot: Box<dyn Fn() + Send>,
    gesture: Box<dyn Fn(Gesture) + Send>,
    taps: std::cell::RefCell<ModifierTaps>,
    start: std::time::Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Toggle,
    Cycle(Direction),
}

#[derive(Default)]
struct ModifierTaps {
    mods: u64,
    down_at: Option<u64>,
    last_command: Option<u64>,
    shortcut: bool,
}

const COMMAND: u64 = 0x0010_0000;
const CONTROL: u64 = 0x0004_0000;
const SHIFT: u64 = 0x0002_0000;

impl ModifierTaps {
    const PRESS_MS: u64 = 300;
    const GAP_MS: u64 = 450;

    /// Commit on release so a screenshot or other shortcut can cancel the
    /// tap. Command can stay down through any number of Shift taps.
    fn flags(&mut self, flags: u64, now: u64) -> Option<Gesture> {
        const MODS: u64 = COMMAND | CONTROL | SHIFT | 0x0008_0000 | 0x0080_0000; // also Option, Fn
        let mods = flags & MODS;
        let old = std::mem::replace(&mut self.mods, mods);
        let short = self.down_at.take().is_some_and(|d| now.saturating_sub(d) < Self::PRESS_MS);
        if mods & COMMAND == 0 {
            self.shortcut = false;
        }
        if old == 0 && mods == COMMAND {
            self.down_at = Some(now);
            return None;
        }
        let last = self.last_command.take();
        if old == COMMAND && mods == 0 && short {
            if last.is_some_and(|t| now.saturating_sub(t) < Self::GAP_MS) {
                return Some(Gesture::Toggle);
            }
            self.last_command = Some(now);
        }
        // Control may be added or removed between taps, never during one.
        if !self.shortcut && (old ^ mods) == SHIFT && (mods & !(CONTROL | SHIFT)) == COMMAND {
            if mods & SHIFT != 0 {
                self.down_at = Some(now);
            } else if short {
                return Some(Gesture::Cycle(if mods & CONTROL == 0 { Direction::Next } else { Direction::Previous }));
            }
        }
        None
    }

    /// A real shortcut (including ⌘-Tab) owns this Command hold.
    fn key(&mut self) {
        self.down_at = None;
        self.last_command = None;
        self.shortcut = self.mods & COMMAND != 0;
    }
}

/// ⇧⌘ with 3, 4, 5 or 6: macOS's screenshot keys.
pub fn is_screenshot_key(keycode: i64, flags: u64) -> bool {
    matches!(keycode, 20 | 21 | 23 | 22) && flags & SHIFT != 0 && flags & COMMAND != 0
}

extern "C" fn callback(_proxy: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref {
    let tap = unsafe { &*(info as *const Tap) };
    // Turned off by the system for a slow answer, or by input: back on.
    if kind == 0xFFFF_FFFE || kind == 0xFFFF_FFFF {
        *tap.taps.borrow_mut() = ModifierTaps::default();
        unsafe { CGEventTapEnable(tap.port, true) };
        return event;
    }
    // Modifiers always go on to macOS.
    if kind == 12 {
        let now = tap.start.elapsed().as_millis() as u64;
        if let Some(gesture) = tap.taps.borrow_mut().flags(unsafe { CGEventGetFlags(event) }, now) {
            (tap.gesture)(gesture);
        }
        return event;
    }
    if kind == 10 {
        tap.taps.borrow_mut().key();
        (tap.activity)();
    }
    if kind == 10 && is_screenshot_key(unsafe { CGEventGetIntegerValueField(event, 9) }, unsafe { CGEventGetFlags(event) }) {
        (tap.shot)();
        return event;
    }
    // Key down only (10); the keycode field is 9.
    if kind == 10 && is_swap_key(unsafe { CGEventGetIntegerValueField(event, 9) }, unsafe { CGEventGetFlags(event) }) && (tap.try_swap)() {
        return std::ptr::null();
    }
    event
}

struct ScrollTap {
    port: Ref,
    on: Box<dyn Fn() -> bool>,
    step: Box<dyn Fn(f64, bool)>,
}

extern "C" fn scroll_callback(_proxy: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref {
    let tap = unsafe { &*(info as *const ScrollTap) };
    if kind == 0xFFFF_FFFE || kind == 0xFFFF_FFFF {
        unsafe { CGEventTapEnable(tap.port, true) };
        return event;
    }
    // A scroll (22) with Shift held, while the preview is up.
    if kind != 22 || unsafe { CGEventGetFlags(event) } & SHIFT == 0 || !(tap.on)() {
        return event;
    }
    // Precise (trackpad) scrolls count points, wheels lines; either axis
    // (macOS may already have turned a Shift + wheel sideways).
    let precise = unsafe { CGEventGetIntegerValueField(event, 88) } != 0;
    let (a, b) = if precise {
        (unsafe { CGEventGetDoubleValueField(event, 96) }, unsafe { CGEventGetDoubleValueField(event, 97) })
    } else {
        (unsafe { CGEventGetIntegerValueField(event, 11) } as f64, unsafe { CGEventGetIntegerValueField(event, 12) } as f64)
    };
    (tap.step)(if a.abs() >= b.abs() { a } else { b }, precise);
    std::ptr::null()
}

/// Watches scrolls on the main run loop: with Shift held and `on` true,
/// `step` gets the amount and the scroll goes no further.
pub fn scroll_tap(on: impl Fn() -> bool + 'static, step: impl Fn(f64, bool) + 'static) -> bool {
    let tap = Box::leak(Box::new(ScrollTap { port: std::ptr::null(), on: Box::new(on), step: Box::new(step) }));
    let port = unsafe { CGEventTapCreate(1, 0, 0, 1 << 22, scroll_callback, tap as *mut ScrollTap as *mut c_void) };
    if port.is_null() {
        return false;
    }
    tap.port = port;
    unsafe {
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(port, true);
    }
    true
}

/// Starts watching for ⌥⏎ on a run loop of its own (every key-down passes
/// through it: on the main one it waited on the app's Accessibility reads):
/// `try_swap` accepts a swap, `shot` runs before a screenshot and `gesture`
/// forwards the toggle and language taps. All run on the tap's thread.
pub fn start(try_swap: impl Fn() -> bool + Send + 'static, shot: impl Fn() + Send + 'static, gesture: impl Fn(Gesture) + Send + 'static, activity: impl Fn() + Send + 'static) -> bool {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("chat-swap tap".into()).spawn(move || {
        let tap = Box::leak(Box::new(Tap {
            port: std::ptr::null(),
            try_swap: Box::new(try_swap),
            activity: Box::new(activity),
            shot: Box::new(shot),
            gesture: Box::new(gesture),
            taps: Default::default(),
            start: std::time::Instant::now(),
        }));
        // Session tap, at the head, able to drop events; key downs and modifier changes.
        let port = unsafe { CGEventTapCreate(1, 0, 0, (1 << 10) | (1 << 12), callback, tap as *mut Tap as *mut c_void) };
        let _ = tx.send(!port.is_null());
        if port.is_null() {
            return;
        }
        tap.port = port;
        unsafe {
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
            CGEventTapEnable(port, true);
            CFRunLoopRun();
        }
    });
    spawned.is_ok() && rx.recv().unwrap_or(false)
}

struct SwapRequest {
    pid: i32,
    accepted: mpsc::SyncSender<()>,
}

/// The swaps' own translator: started at launch and kept running, its
/// language's model loaded by a first word, so a press answers in a moment
/// (owner, 2026-11-11: starting one per press was slow).
pub struct Swapper {
    tx: mpsc::SyncSender<SwapRequest>,
}

impl Swapper {
    pub fn start(to: String, done: Arc<Mutex<Option<String>>>, log: fn(&str, &str), wake: Arc<dyn Fn() + Send + Sync>, eligible: impl Fn() -> Option<i32> + Send + 'static) -> Swapper {
        let (tx, rx) = mpsc::sync_channel::<SwapRequest>(0);
        std::thread::spawn(move || {
            use crate::worker::Translator;
            let mut helper = crate::apple::Helper::start();
            if let Some(h) = helper.as_mut() {
                let _ = h.translate("en", &to, "Hello");
            }
            for SwapRequest { pid, accepted } in rx {
                objc2::rc::autoreleasepool(|_| {
                    if eligible() != Some(pid) {
                        return;
                    }
                    let Some(target) = crate::ax::SwapTarget::capture(pid) else { return };
                    // A timeout leaves the keystroke with its app. Never act on it later.
                    if eligible() != Some(pid) || accepted.send(()).is_err() {
                        return;
                    }
                    if helper.is_none() {
                        helper = crate::apple::Helper::start();
                    }
                    let result = helper.as_mut().map(|h| h.translate("en", &to, &target.text));
                    if eligible() != Some(pid) {
                        return;
                    }
                    let note = match result {
                        Some(Ok((out, _))) => {
                            if !target.replace(&out) {
                                return;
                            }
                            format!("Put into {}", to.to_uppercase())
                        }
                        _ => {
                            log("warn", "in-place translation failed");
                            helper = None;
                            "Couldn't translate".into()
                        }
                    };
                    *done.lock().unwrap() = Some(note);
                    wake();
                });
            }
        });
        Swapper { tx }
    }

    /// The event tap never waits for translation. Only the exact shortcut
    /// waits briefly for the worker to confirm a writable field.
    pub fn press(&self, pid: i32) -> bool {
        let (accepted, reply) = mpsc::sync_channel(0);
        self.tx.try_send(SwapRequest { pid, accepted }).is_ok() && reply.recv_timeout(std::time::Duration::from_millis(100)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_keys() {
        assert!(is_screenshot_key(21, 0x0012_0000));
        assert!(!is_screenshot_key(21, 0x0010_0000));
    }

    // Include a device-specific flag as macOS does.
    const CMD: u64 = COMMAND | 0x100;
    const BACK: u64 = CMD | CONTROL;

    fn gestures(events: &[u64]) -> Vec<Gesture> {
        let mut d = ModifierTaps::default();
        events.iter().enumerate().filter_map(|(i, &mods)| d.flags(mods, i as u64 * 45)).collect()
    }

    #[test]
    fn repeat_shift_and_change_direction_without_releasing_command() {
        use Direction::{Next, Previous};
        use Gesture::{Cycle, Toggle};
        let events = [CMD, CMD | SHIFT, CMD, CMD | SHIFT, CMD, BACK, BACK | SHIFT, BACK, BACK | SHIFT, BACK, CMD, CMD | SHIFT, CMD, 0, CMD, 0, CMD, 0];
        assert_eq!(gestures(&events), [Cycle(Next), Cycle(Next), Cycle(Previous), Cycle(Previous), Cycle(Next), Toggle]);
        assert_eq!(gestures(&[CONTROL, BACK, BACK | SHIFT, BACK, CONTROL, 0]), [Cycle(Previous)]);
        assert_eq!(gestures(&[CMD, 0, CMD, 0, CMD, 0]), [Toggle]);
    }

    #[test]
    fn holding_shift_first_or_changing_the_chord_does_nothing() {
        for events in [
            vec![SHIFT, CMD | SHIFT, SHIFT, 0],
            vec![SHIFT, CMD | SHIFT, CMD, 0],
            vec![CMD, CMD | SHIFT, SHIFT, 0],
            vec![CMD, CMD | SHIFT, BACK | SHIFT, BACK, CMD, 0],
            vec![BACK, BACK | SHIFT, CMD | SHIFT, CMD, 0],
            vec![CMD | 0x80000, CMD | 0x80000 | SHIFT, CMD | 0x80000, 0],
            vec![CMD, 0, CMD, SHIFT, 0],
        ] {
            assert!(gestures(&events).is_empty());
        }
        assert_eq!(gestures(&[CMD, 0, CMD, CMD | SHIFT, CMD, 0, CMD, 0]), [Gesture::Cycle(Direction::Next)]);
    }

    #[test]
    fn other_shortcuts_and_slow_taps_do_not_fire() {
        for base in [CMD, BACK] {
            let mut d = ModifierTaps::default();
            d.flags(base, 0);
            d.flags(base | SHIFT, 40);
            d.key();
            for (i, flags) in [base, base | SHIFT, base, 0, CMD, 0].into_iter().enumerate() {
                assert_eq!(d.flags(flags, 80 + i as u64 * 40), None);
            }
            d.flags(base, 400);
            d.flags(base | SHIFT, 440);
            assert_eq!(d.flags(base, 740), None);
        }
        let mut d = ModifierTaps::default();
        for (mods, ms) in [(CMD, 0), (0, 60), (CMD, 700), (0, 740), (CMD, 750), (0, 1060)] {
            assert_eq!(d.flags(mods, ms), None);
        }
        d.flags(CMD, 1100);
        d.flags(0, 1170);
        d.key();
        d.flags(CMD, 1200);
        assert_eq!(d.flags(0, 1240), None);
    }

    #[test]
    fn only_option_return() {
        assert!(is_swap_key(36, 0x0008_0000));
        assert!(is_swap_key(76, 0x0008_0100));
        assert!(!is_swap_key(36, 0));
        assert!(!is_swap_key(36, 0x0008_0000 | 0x0010_0000), "⌘⌥⏎ is the app's");
        assert!(!is_swap_key(0, 0x0008_0000));
    }
}
