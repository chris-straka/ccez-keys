//! ⌥⏎ in the ChatGPT and Claude apps (owner, 2026-11-11): the English in the
//! message box is put into the first learning language, in place, so the
//! model reads the learning language and the owner sees it written. Plain ⏎
//! still sends as typed. A keyboard event tap catches the key (Accessibility
//! covers it); the translation runs off the main thread on its own helper.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

/// The apps it works in (ChatGPT's Mac app has shipped under both ids).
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
    on: Box<dyn Fn() -> bool + Send>,
    fire: Box<dyn Fn() + Send>,
    /// ⇧⌘3, 4, 5 or 6 pressed (a screenshot coming); the key goes on.
    shot: Box<dyn Fn() + Send>,
    /// Two bare ⌘ taps toggle, one tap with Shift cycles.
    summon: Box<dyn Fn(bool) + Send>,
    taps: std::cell::RefCell<DoubleTap>,
    start: std::time::Instant,
}

/// One short ⌘ press with Shift held throughout, or two bare presses.
#[derive(Default)]
pub struct DoubleTap {
    down_at: Option<u64>,
    clean: bool,
    last_tap: Option<u64>,
    shifted: bool,
}

impl DoubleTap {
    const PRESS_MS: u64 = 300;
    const GAP_MS: u64 = 450;

    /// The modifiers changed (`flags` as they are now, at `now` ms): true on a complete gesture.
    pub fn flags(&mut self, flags: u64, now: u64) -> bool {
        const CMD: u64 = 0x0010_0000;
        const MODS: u64 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000 | CMD | 0x0080_0000; // shift, control, option, command, fn
        const SHIFT: u64 = 0x0002_0000;
        let shifted = flags & SHIFT != 0;
        // Shift has to be held before ⌘ and through its release.
        // Changing it mid-press, or pressing a shortcut, invalidates the gesture.
        if shifted != self.shifted {
            self.shifted = shifted;
            self.key();
            if flags & CMD != 0 {
                self.down_at = Some(now);
                return false;
            }
        }
        let mods = flags & MODS & !SHIFT;
        if mods == CMD {
            if self.down_at.is_none() {
                self.down_at = Some(now);
                self.clean = true;
            }
            return false;
        }
        if mods == 0 {
            if let Some(d) = self.down_at.take() {
                if self.clean && now.saturating_sub(d) < Self::PRESS_MS {
                    if self.shifted || self.last_tap.is_some_and(|l| now.saturating_sub(l) < Self::GAP_MS) {
                        self.last_tap = None;
                        return true;
                    }
                    self.last_tap = Some(now);
                } else {
                    self.last_tap = None;
                }
            }
            return false;
        }
        // Another modifier with it, or alone: not a ⌘ tap.
        self.down_at = (flags & CMD != 0).then_some(now);
        self.key();
        false
    }

    /// A key went down: whatever ⌘ was doing, it was a shortcut.
    pub fn key(&mut self) {
        self.clean = false;
        self.last_tap = None;
    }
}

/// ⇧⌘ with 3, 4, 5 or 6: macOS's screenshot keys.
pub fn is_screenshot_key(keycode: i64, flags: u64) -> bool {
    const SHIFT: u64 = 0x0002_0000;
    const CMD: u64 = 0x0010_0000;
    matches!(keycode, 20 | 21 | 23 | 22) && flags & SHIFT != 0 && flags & CMD != 0
}

extern "C" fn callback(_proxy: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref {
    let tap = unsafe { &*(info as *const Tap) };
    // Turned off by the system for a slow answer, or by input: back on.
    if kind == 0xFFFF_FFFE || kind == 0xFFFF_FFFF {
        unsafe { CGEventTapEnable(tap.port, true) };
        return event;
    }
    // Modifiers changed (12): the double ⌘. The event always goes on.
    if kind == 12 {
        let now = tap.start.elapsed().as_millis() as u64;
        let mut taps = tap.taps.borrow_mut();
        if taps.flags(unsafe { CGEventGetFlags(event) }, now) {
            (tap.summon)(taps.shifted);
        }
        return event;
    }
    if kind == 10 {
        tap.taps.borrow_mut().key();
    }
    if kind == 10 && is_screenshot_key(unsafe { CGEventGetIntegerValueField(event, 9) }, unsafe { CGEventGetFlags(event) }) {
        (tap.shot)();
        return event;
    }
    // Key down only (10); the keycode field is 9.
    if kind == 10 && is_swap_key(unsafe { CGEventGetIntegerValueField(event, 9) }, unsafe { CGEventGetFlags(event) }) && (tap.on)() {
        (tap.fire)();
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
    const SHIFT: u64 = 0x0002_0000;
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
/// `on` says whether it applies now (the app in front, the switch); `fire`
/// does the swap; `shot` runs before a screenshot key goes on; `summon` on a
/// double ⌘ or Shift then ⌘. All run on the tap's thread.
pub fn start(on: impl Fn() -> bool + Send + 'static, fire: impl Fn() + Send + 'static, shot: impl Fn() + Send + 'static, summon: impl Fn(bool) + Send + 'static) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("chat-swap tap".into()).spawn(move || {
        let tap = Box::leak(Box::new(Tap {
            port: std::ptr::null(),
            on: Box::new(on),
            fire: Box::new(fire),
            shot: Box::new(shot),
            summon: Box::new(summon),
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

/// The swaps' own translator: started at launch and kept running, its
/// language's model loaded by a first word, so a press answers in a moment
/// (owner, 2026-11-11: starting one per press was slow).
pub struct Swapper {
    tx: std::sync::mpsc::Sender<String>,
}

impl Swapper {
    #[allow(dead_code)]
    pub fn start(to: String, done: Arc<Mutex<Option<String>>>, log: fn(&str, &str)) -> Swapper {
        Self::start_with_wake(to, done, log, Arc::new(|| {}))
    }

    pub fn start_with_wake(to: String, done: Arc<Mutex<Option<String>>>, log: fn(&str, &str), wake: Arc<dyn Fn() + Send + Sync>) -> Swapper {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            use crate::worker::Translator;
            let mut helper = crate::apple::Helper::start();
            if let Some(h) = helper.as_mut() {
                let _ = h.translate("en", &to, "Hello");
            }
            for _ in rx {
                if helper.is_none() {
                    helper = crate::apple::Helper::start();
                }
                let Some(h) = helper.as_mut() else {
                    log("warn", "swap: no translator");
                    continue;
                };
                if !swap(h, &to, &done, log) {
                    // A broken helper is started again on the next press.
                    helper = None;
                }
                wake();
            }
        });
        Swapper { tx }
    }

    pub fn press(&self) {
        let _ = self.tx.send(String::new());
    }
}

/// The swap itself: the box's text into `to`, put back in its place. `done`
/// gets the note for the toast. False when the translator broke.
fn swap(h: &mut crate::apple::Helper, to: &str, done: &Arc<Mutex<Option<String>>>, log: fn(&str, &str)) -> bool {
    use crate::worker::Translator;
    {
        let Some(text) = crate::ax::field_text().filter(|t| !t.trim().is_empty()) else { return true };
        if ccez_keys_core::text::looks_secret(text.clone()) {
            return true;
        }
        let out = match h.translate("en", to, &text) {
            Ok((t, _)) => t,
            Err(e) => {
                log("warn", &format!("swap into {to}: {e}"));
                *done.lock().unwrap() = Some("Couldn't translate".into());
                return !e.contains("Broken pipe");
            }
        };
        // Still the same text in front: else it moved on and is left alone.
        if crate::ax::field_text().as_deref() != Some(text.as_str()) {
            return true;
        }
        let len = text.encode_utf16().count();
        match crate::ax::replace_range(0, len, &out) {
            crate::ax::Put::Done => {}
            crate::ax::Put::Selected => crate::keys::type_text(&out),
            crate::ax::Put::Nothing => {
                log("info", "swap: the box took no text");
                return true;
            }
        }
        log("info", &format!("swapped the message box into {to}"));
        *done.lock().unwrap() = Some(format!("Put into {}", to.to_uppercase()));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_keys() {
        assert!(is_screenshot_key(21, 0x0012_0000));
        assert!(!is_screenshot_key(21, 0x0010_0000));
    }

    const CMD: u64 = 0x0010_0100;
    const CMD_SHIFT: u64 = 0x0012_0100;

    #[test]
    fn double_command() {
        let mut d = DoubleTap::default();
        assert!(!d.flags(CMD, 0));
        assert!(!d.flags(0, 80));
        assert!(!d.flags(CMD, 200));
        assert!(d.flags(0, 270), "two quick taps");
        // A third tap starts over.
        assert!(!d.flags(CMD, 350));
        assert!(!d.flags(0, 400));
    }

    #[test]
    fn each_command_tap_with_shift_cycles() {
        let mut d = DoubleTap::default();
        let shift = 0x0002_0000;
        for (i, flags) in [shift, CMD_SHIFT, shift, CMD_SHIFT, shift, 0, CMD, 0, CMD, 0].into_iter().enumerate() {
            if d.flags(flags, i as u64 * 65) {
                assert!(matches!(i, 2 | 4 | 9));
                assert_eq!(d.shifted, i != 9);
            } else {
                assert!(!matches!(i, 2 | 4 | 9));
            }
        }
    }

    #[test]
    fn mixed_taps_and_shift_command_shortcuts_do_nothing() {
        let shift = 0x0002_0000;
        let mut d = DoubleTap::default();
        // Screenshot or other shortcut, Shift released first, Command
        // pressed first, extra modifier, then one plain Command.
        for (i, flags) in [shift, CMD_SHIFT, shift, CMD_SHIFT, CMD, 0, CMD, CMD_SHIFT, shift, shift | 0x80000, CMD_SHIFT | 0x80000, CMD_SHIFT, shift, 0, CMD, 0].into_iter().enumerate() {
            if i == 2 {
                d.key();
            }
            assert!(!d.flags(flags, i as u64 * 45));
        }
    }

    #[test]
    fn not_double_command() {
        // Too far apart.
        let mut d = DoubleTap::default();
        d.flags(CMD, 0);
        d.flags(0, 80);
        d.flags(CMD, 700);
        assert!(!d.flags(0, 760));
        // Held too long.
        let mut d = DoubleTap::default();
        d.flags(CMD, 0);
        d.flags(0, 80);
        d.flags(CMD, 150);
        assert!(!d.flags(0, 600));
        // ⌘C then ⌘: a shortcut, not a tap.
        let mut d = DoubleTap::default();
        d.flags(CMD, 0);
        d.key();
        d.flags(0, 90);
        d.flags(CMD, 200);
        assert!(!d.flags(0, 260));
        // ⇧⌘ in between.
        let mut d = DoubleTap::default();
        d.flags(CMD, 0);
        d.flags(0, 80);
        d.flags(CMD, 150);
        d.flags(CMD_SHIFT, 170);
        d.flags(CMD, 190);
        assert!(!d.flags(0, 230));
        // A key typed between the taps.
        let mut d = DoubleTap::default();
        d.flags(CMD, 0);
        d.flags(0, 80);
        d.key();
        d.flags(CMD, 200);
        assert!(!d.flags(0, 260));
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
