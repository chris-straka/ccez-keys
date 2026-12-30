// Windows: no console window behind the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

//! ccez-keys on the desktop: while you type English anywhere, a small panel
//! by the cursor shows the sentence in the languages you're learning
//! (docs/mac.md). On the Mac a menu bar app (this file's `app`); on Linux and
//! Windows the same preview drawn with egui (pc/). On at login.
//!
//! AppKit owns the panel. A background reader polls the focused field
//! through Accessibility. A worker thread translates on the Mac (Apple's
//! on-device translator, through a small Swift helper).

#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
mod ax;
#[cfg(target_os = "macos")]
mod badges;
mod cards;
#[cfg(target_os = "macos")]
mod chatswap;
#[cfg(target_os = "macos")]
mod control;
#[cfg(not(target_os = "macos"))]
mod firefox;
#[cfg(target_os = "macos")]
mod float;
#[cfg(target_os = "macos")]
mod grammar;
#[allow(dead_code)]
mod idle;
#[cfg(target_os = "macos")]
mod keys;
mod learn;
#[cfg(target_os = "macos")]
mod meaning;
#[cfg(target_os = "macos")]
use keys_presentation::menu;
mod model;
mod paths;
#[cfg(target_os = "macos")]
mod phrases;
#[cfg(not(target_os = "macos"))]
mod pc;
mod prefs;
mod preview;
#[cfg(target_os = "macos")]
mod speak;
#[cfg(target_os = "macos")]
mod update;
#[cfg(target_os = "macos")]
mod view;
mod worker;
mod tap;

#[cfg(target_os = "macos")]
mod app {
    use std::cell::{Cell, RefCell};
    use std::io::Write;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventMask, NSEventType, NSRunningApplication, NSScreen, NSWorkspace,
        NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
        NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
        NSWorkspaceScreensDidSleepNotification, NSWorkspaceScreensDidWakeNotification,
    };
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationName, NSString, NSTimer};

    use crate::view::{Click, Editor, Press, View};
    use crate::worker::Worker;
    use crate::{ax, worker};

    use crate::chatswap::Gesture;
    use crate::preview::{Direction, PENDING};

    /// Apps where nothing shows (docs/mac.md, decision 4): terminals, code
    /// editors and password managers.
    const QUIET: &[&str] = &[
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty",
        "net.kovidgoyal.kitty",
        "dev.warp.Warp-Stable",
        "io.alacritty",
        "com.microsoft.VSCode",
        "com.todesktop.230313mzl4w4u92",
        "dev.zed.Zed",
        "com.apple.dt.Xcode",
        "com.sublimetext.4",
        "com.1password.1password",
        "com.bitwarden.desktop",
        "com.apple.keychainaccess",
        "com.apple.Passwords",
    ];

    struct OpenCard {
        tap: Option<crate::tap::Tap>,
        start: u32,
        lookup: crate::meaning::Lookup,
        meaning: String,
        dictionary: String,
        show_dictionary: bool,
    }

    impl OpenCard {
        fn toggle_dictionary(&mut self) -> (bool, &str) {
            self.show_dictionary = !self.show_dictionary;
            let text = match self.show_dictionary {
                false => self.meaning.as_str(),
                true if self.dictionary.is_empty() => "No dictionary entry",
                true => &self.dictionary,
            };
            (self.show_dictionary, text)
        }

        // The clicked form, even if the heading shows an article or lemma.
        fn copy_word(&self, pb: &objc2_app_kit::NSPasteboard) -> bool {
            put(pb, &self.lookup.word)
        }

        // A reply can arrive while the reader is browsing the dictionary.
        // Keep it for Back without disturbing the visible entry.
        fn receive(&mut self, text: String) -> Option<&str> {
            self.meaning = text;
            (!self.show_dictionary).then_some(&self.meaning)
        }
    }

    #[test]
    fn dictionary_stays_put_through_late_meanings_and_keyboard_switches() {
        let mut card = OpenCard {
            tap: None,
            start: 3,
            lookup: crate::meaning::Lookup { lang: "fr".into(), word: "vol".into(), noun: Some("le vol".into()), sentence: "Le vol décolle.".into(), target: "de".into() },
            meaning: "…".into(),
            dictionary: "flight\ntheft".into(),
            show_dictionary: false,
        };
        assert_eq!(card.toggle_dictionary(), (true, "flight\ntheft"));
        assert!(card.receive("Flug".into()).is_none());
        assert_eq!(card.toggle_dictionary(), (false, "Flug"));
        assert_eq!(card.toggle_dictionary(), (true, "flight\ntheft"));
        assert!(card.receive("…".into()).is_none());
        assert!(card.receive("飛行".into()).is_none());
        assert_eq!(card.toggle_dictionary(), (false, "飛行"));
        assert_eq!(card.receive("비행".into()), Some("비행"));
        card.dictionary.clear();
        assert_eq!(card.toggle_dictionary(), (true, "No dictionary entry"));
        assert_eq!(card.toggle_dictionary(), (false, "비행"));
    }

    struct App {
        view: View,
        worker: Worker,
        langs: Vec<String>,
        flags: std::collections::HashMap<String, String>,
        /// Preview enabled by ⌘⌘ in the foreground app.
        summoned: Cell<bool>,
        summoned_in: RefCell<Option<String>>,
        /// Preserve the order and count of taps between main-thread wakeups.
        gestures: std::sync::mpsc::Receiver<Gesture>,
        engine: std::sync::Arc<ccez_keys_core::Engine>,
        card: RefCell<Option<OpenCard>>,
        keyboard_language: RefCell<String>,
        meanings: crate::meaning::Meanings,
        phrases: crate::phrases::Phrases,
        prefs: RefCell<crate::prefs::Prefs>,
        /** The app being typed in (bundle id, name): the menu's "Off in …" is about it. */
        typing_in: RefCell<Option<(String, String)>>,
        /// The keyboard tap and the mouse monitors must agree on who owns Escape and clicks.
        selecting: Arc<AtomicBool>,
        /** When it shows and what it says (the same on every system). */
        preview: RefCell<crate::preview::Preview>,
        /** Learning words on screen (float.rs). */
        floaters: crate::float::Floaters,
        /** A ⌥⏎ swap's note for the toast, from its thread. */
        swapped: Arc<Mutex<Option<String>>>,
        awake: Arc<AtomicBool>,
        front_quiet: Arc<AtomicBool>,
        ax_paused: Arc<AtomicBool>,
        /** Chat-specific placement is independent of the global ⌥⏎ switch. */
        chat_front: Arc<AtomicBool>,
        chat_swap_on: Arc<AtomicBool>,
        ask_in_flight: Arc<AtomicBool>,
        ax_signal: Arc<(Mutex<AxWake>, Condvar)>,
        preview_element: Cell<u64>,
        click_timer: Cell<Option<objc2::rc::Retained<NSTimer>>>,
        ui_timer: Cell<Option<objc2::rc::Retained<NSTimer>>>,
        prefs_raw: RefCell<Vec<u8>>,
        settings_raw: RefCell<Vec<u8>>,
        prefs_timer: Cell<Option<objc2::rc::Retained<NSTimer>>>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Dismissal {
        OutsideClick,
        EndDraft,
    }

    #[derive(Default)]
    struct AxWake {
        front_pid: Option<i32>,
        dirty: bool,
        /// True only during the long wait between idle polls.
        idle: bool,
        /// A displayed or in-flight translation may become stale on the next edit.
        preview_active: bool,
        rechecks: u8,
        field: Option<crate::model::Field>,
        element: u64,
        /// A single left-click is valid only while its original draft is still current.
        pending_click: Option<isize>,
        edit: Option<ax::PreviewEdit>,
        replaced: Option<ax::PreviewEdit>,
        dismissed: Option<Dismissal>,
        /// Park the reader while Shot's nonactivating shield owns focus.
        shot_until: Option<Instant>,
    }

    impl AxWake {
        const EDIT_RECHECKS: u8 = 3;

        fn set_selection(&mut self, until: Option<Instant>, selecting: &AtomicBool) {
            self.pending_click = None;
            self.shot_until = until;
            // Discard any AX read already in progress on either transition.
            self.dirty = true;
            selecting.store(until.is_some(), Ordering::Release);
        }

        fn hold_frame(&self, now: Instant, enabled: bool) -> bool {
            enabled && self.shot_until.is_some_and(|until| now < until)
        }

        // The key tap fires before the editor handles the key. Recheck briefly
        // if the first read still sees the old draft, including after a send.
        fn key_activity(&mut self) -> bool {
            self.pending_click = None;
            if self.preview_active && self.dismissed.is_none() {
                self.rechecks = Self::EDIT_RECHECKS;
                return true;
            }
            self.idle
        }

        fn poll_delay(&mut self, active: bool) -> Duration {
            if self.rechecks > 0 {
                self.rechecks -= 1;
                return Duration::from_millis(25);
            }
            Duration::from_millis(if active { 150 } else { 1500 })
        }

        fn watch_preview(&mut self, active: bool) {
            self.preview_active = active;
            if !active && self.dismissed != Some(Dismissal::EndDraft) {
                self.rechecks = 0;
            }
        }

        // Treat the draft as empty immediately. Keep the last AX sample only
        // to recognize stale reads until the editor actually applies the key.
        fn end_draft(&mut self) -> bool {
            let has_text = self.field.as_ref().is_some_and(|f| !f.secure && (!f.before.is_empty() || !f.selected.is_empty()));
            if self.dismissed.is_some() || !(has_text || self.preview_active) {
                return false;
            }
            self.pending_click = None;
            self.dismissed = Some(Dismissal::EndDraft);
            self.dirty = true;
            self.rechecks = Self::EDIT_RECHECKS;
            true
        }

        fn visible(&self) -> Option<crate::model::Field> {
            match self.dismissed {
                // An empty field invalidates the translation and pending answers.
                // Losing focus instead keeps the translation for a click back.
                Some(Dismissal::EndDraft) => Some(crate::model::Field::default()),
                Some(Dismissal::OutsideClick) => None,
                None => self.field.clone(),
            }
        }

        // Some editors leave the insertion point focused when the user clicks
        // on surrounding content. Don't let the next poll undo that dismissal.
        fn mouse_down(&mut self, x: f64, y: f64) -> bool {
            let Some(r) = self.field.as_ref().and_then(|f| f.frame).filter(|r| r.w > 1.0 && r.h > 1.0) else {
                return false;
            };
            let inside = x >= r.x - 3.0 && x <= r.x + r.w + 3.0 && y >= r.y - 3.0 && y <= r.y + r.h + 3.0;
            if inside && self.dismissed.is_some() {
                // Wait for a fresh, checked sample before bringing the panel back.
                self.field = None;
            }
            self.dismissed = (!inside).then_some(Dismissal::OutsideClick);
            !inside
        }

        fn update(&mut self, field: Option<crate::model::Field>, element: u64) -> bool {
            if self.element == element && self.field == field {
                return false;
            }
            // A temporary AX failure doesn't confirm an edit. A later read
            // can still contain the sent text, even at a different position.
            if self.dismissed == Some(Dismissal::EndDraft) && self.element == element && field.is_none() {
                return false;
            }
            let same_draft = self.element == element
                && matches!((&self.field, &field), (Some(old), Some(new))
                    if !new.secure && old.before == new.before && old.selected == new.selected);
            if !same_draft {
                self.pending_click = None;
                self.dismissed = None;
            }
            if field.as_ref().is_none_or(|f| f.secure || (f.before.is_empty() && f.selected.is_empty())) {
                self.rechecks = 0;
            }
            self.field = field;
            self.element = element;
            true
        }
    }

    fn key_activity(signal: Arc<(Mutex<AxWake>, Condvar)>) -> impl Fn() + Send {
        move || {
            if let Ok(mut g) = signal.0.try_lock() && g.key_activity() {
                signal.1.notify_one();
            }
        }
    }

    #[cfg(test)]
    mod focus_tests {
        use super::{AxWake, Duration};
        use crate::model::{Field, Rect};

        #[test]
        fn pending_click_belongs_to_the_original_draft_and_focus() {
            let field = || Field { before: "Ça va ?".into(), ..Default::default() };
            let mut g = AxWake::default();
            g.update(Some(field()), 2);
            g.pending_click = Some(4);
            g.update(Some(Field { frame: Some(Rect::default()), ..field() }), 2);
            assert_eq!(g.pending_click, Some(4));
            g.key_activity();
            assert_eq!(g.pending_click, None);
            g.pending_click = Some(4);
            g.update(Some(field()), 3);
            assert_eq!(g.pending_click, None);
            g.pending_click = Some(4);
            g.update(Some(Field { selected: "Ça".into(), ..field() }), 3);
            assert_eq!(g.pending_click, None);
            g.pending_click = Some(4);
            g.update(None, 0);
            assert_eq!(g.pending_click, None);
        }

        #[test]
        fn typing_latency_with_active_or_busy_field_reader() {
            let signal: super::Arc<(super::Mutex<AxWake>, super::Condvar)> = Default::default();
            signal.0.lock().unwrap().watch_preview(true);
            let active = crate::chatswap::key_latency(super::key_activity(signal.clone()));
            let guard = signal.0.lock().unwrap();
            let busy = crate::chatswap::key_latency(super::key_activity(signal.clone()));
            drop(guard);
            eprintln!("key callback p99 over 10,000 presses each: active {active:?}, busy {busy:?}");
            assert!(active.max(busy) < Duration::from_millis(1));
        }

        fn sample() -> Field {
            let frame = Some(Rect { x: -600.0, y: 750.0, w: 350.0, h: 60.0 });
            Field { frame, before: "Bonjour".into(), ..Default::default() }
        }

        #[test]
        fn screenshot_parks_the_reader_until_cancel_sample_or_timeout() {
            let mut g = AxWake::default();
            let selecting = super::AtomicBool::default();
            let now = super::Instant::now();
            let later = now + Duration::from_secs(5);
            g.update(Some(sample()), 1);
            g.set_selection(Some(now + Duration::from_millis(750)), &selecting);
            assert!(g.hold_frame(now, true));
            assert!(!g.hold_frame(later, true)); // shortcut with no picker
            g.set_selection(Some(now + Duration::from_secs(120)), &selecting);
            assert!(g.dirty && selecting.load(super::Ordering::Acquire));
            assert!(g.hold_frame(later, true));
            assert!(!g.hold_frame(later, false)); // lock or translation turned off
            assert!(!g.hold_frame(now + Duration::from_secs(121), true));
            g.dirty = false;
            g.set_selection(None, &selecting);
            assert!(g.dirty && !selecting.load(super::Ordering::Acquire));
            assert!(!g.hold_frame(later, true));
            assert_eq!(g.visible(), Some(sample()));
            assert!(g.mouse_down(0.0, 0.0) && g.visible().is_none());
        }

        #[test]
        fn clearing_the_editor_wakes_the_reader_even_during_active_typing() {
            let mut g = AxWake::default();
            g.update(Some(sample()), 1);
            assert!(!g.key_activity());
            g.watch_preview(true);
            assert!(g.key_activity());
            // Key-down precedes the app's edit. A send may clear the input later.
            for _ in 0..2 {
                assert!(!g.update(Some(sample()), 1));
                assert_eq!(g.poll_delay(true), Duration::from_millis(25));
            }
            assert!(g.update(Some(Field::default()), 1));
            assert!(g.visible().unwrap().before.is_empty());
            assert_eq!(g.poll_delay(true), Duration::from_millis(150));
            g.watch_preview(false);
            assert!(!g.key_activity());
        }

        #[test]
        fn ending_the_draft_clears_before_the_editor_responds() {
            let mut g = AxWake::default();
            let mut draft = sample();
            g.update(Some(draft.clone()), 1);
            g.watch_preview(true);
            g.end_draft();
            let blank = Some(Field::default());
            assert!(g.dirty);
            assert_eq!(g.visible(), blank);
            g.watch_preview(false);
            // A slow send may outlast all of the quick polls, lose focus
            // briefly, or move the field without updating its contents.
            for _ in 0..3 {
                assert_eq!(g.poll_delay(true), Duration::from_millis(25));
                assert!(!g.update(Some(draft.clone()), 1));
            }
            assert_eq!(g.poll_delay(true), Duration::from_millis(150));
            g.update(None, 1);
            draft.frame.as_mut().unwrap().y += 12.0;
            g.update(Some(draft.clone()), 1);
            assert_eq!(g.visible(), blank);
            g.update(blank.clone(), 1);
            assert_eq!(g.visible(), blank);
            // The very same message can be typed again after the clear.
            g.update(Some(draft.clone()), 1);
            assert_eq!(g.visible(), Some(draft));
        }

        #[test]
        fn ending_the_draft_allows_an_edit_a_new_field_or_a_click_back() {
            let mut g = AxWake::default();
            let mut draft = Field { selected: "Bonjour".into(), before: String::new(), ..sample() };
            g.update(Some(draft.clone()), 1);
            g.end_draft();
            assert_eq!(g.visible(), Some(Field::default()));
            draft.selected = "Bonsoir".into();
            g.update(Some(draft.clone()), 1);
            assert_eq!(g.visible(), Some(draft.clone()));
            g.end_draft();
            g.update(Some(draft.clone()), 2);
            assert_eq!(g.visible(), Some(draft.clone()));
            g.end_draft();
            assert!(!g.mouse_down(-450.0, 775.0) && g.visible().is_none());
            g.update(Some(draft.clone()), 2);
            assert_eq!(g.visible(), Some(draft));
        }

        #[test]
        fn a_key_that_leaves_the_field_unchanged_keeps_the_preview_and_stops_rechecking() {
            let mut g = AxWake::default();
            g.update(Some(sample()), 1);
            g.watch_preview(true);
            assert!(g.key_activity());
            for _ in 0..3 {
                assert_eq!(g.poll_delay(true), Duration::from_millis(25));
                assert!(!g.update(Some(sample()), 1));
            }
            assert_eq!(g.visible(), Some(sample()));
            assert_eq!(g.poll_delay(true), Duration::from_millis(150));
            g.watch_preview(false);
            g.idle = true;
            assert!(g.key_activity());
            assert_eq!(g.poll_delay(false), Duration::from_millis(1500));
        }

        #[test]
        fn clicking_away_stays_hidden_until_a_fresh_inside_sample() {
            let mut g = AxWake::default();
            let mut f = sample();
            g.update(Some(f.clone()), 1);
            assert!(!g.mouse_down(-450.0, 775.0) && g.visible().is_some());
            assert!(g.mouse_down(-450.0, 700.0) && g.visible().is_none());
            assert!(!g.update(Some(f.clone()), 1));
            f.frame.as_mut().unwrap().y += 1.0;
            g.update(Some(f.clone()), 1);
            assert!(g.visible().is_none());
            assert!(!g.mouse_down(-450.0, 775.0) && g.visible().is_none());
            assert!(g.update(Some(f), 1) && g.visible().is_some());
        }

        #[test]
        fn dismissal_does_not_block_another_editor_or_an_edit() {
            let mut g = AxWake::default();
            g.update(Some(sample()), 1);
            assert!(g.mouse_down(0.0, 0.0));
            assert!(g.update(Some(sample()), 2) && g.visible().is_some());
            assert!(g.mouse_down(0.0, 0.0));
            let mut f = sample();
            f.before.push('!');
            assert!(g.update(Some(f), 2) && g.visible().is_some());
            g.update(None, 2);
            assert!(!g.mouse_down(0.0, 0.0));
            assert!(g.update(Some(sample()), 2) && g.visible().is_some());
        }
    }

    static WAKE_PENDING: AtomicBool = AtomicBool::new(false);
    thread_local! {
        static APP_REF: Cell<Option<&'static App>> = const { Cell::new(None) };
    }

    extern "C" fn on_wake(_ctx: *mut std::ffi::c_void) {
        WAKE_PENDING.store(false, Ordering::Release);
        if let Some(mtm) = MainThreadMarker::new() {
            APP_REF.with(|c| {
                if let Some(app) = c.get() {
                    autoreleasepool(|_| drain_and_tick(mtm, app));
                }
            });
        }
    }

    fn set_selection(app: &App, until: Option<Instant>) {
        if until.is_some() && !app.view.is_shown() && !app.view.card_open() {
            return;
        }
        let (lock, wake) = &*app.ax_signal;
        lock.lock().unwrap().set_selection(until, &app.selecting);
        wake.notify_one();
    }

    fn finish_selection(mtm: MainThreadMarker, app: &'static App) {
        if app.selecting.load(Ordering::Acquire) {
            set_selection(app, None);
            sync_front_app(app);
            drain_and_tick(mtm, app);
        }
    }

    extern "C" fn on_shot(_: *mut std::ffi::c_void) {
        APP_REF.with(|c| {
            if let Some(app) = c.get() {
                app.floaters.screenshot();
            }
        });
    }

    extern "C" fn on_picker(ctx: *mut std::ffi::c_void) {
        // Cover the gap before Shot announces its selection. If a
        // shortcut is unbound, the preview must not get stuck.
        APP_REF.with(|c| {
            if let Some(app) = c.get().filter(|app| !app.selecting.load(Ordering::Acquire)) {
                set_selection(app, Some(Instant::now() + Duration::from_millis(750)));
            }
        });
        on_shot(ctx);
    }

    /// The words on screen hidden for a screenshot, from the key tap's
    /// thread: waits for the main thread to do it, as the tap did when it
    /// ran there, so the picture is taken without them.
    fn screenshot_on_main(interactive: bool) {
        unsafe extern "C" {
            static _dispatch_main_q: u8;
            fn dispatch_sync_f(queue: *const u8, context: *mut std::ffi::c_void, work: extern "C" fn(*mut std::ffi::c_void));
        }
        unsafe { dispatch_sync_f(&_dispatch_main_q as *const u8, std::ptr::null_mut(), if interactive { on_picker } else { on_shot }) };
    }

    fn wake_main() {
        if !WAKE_PENDING.swap(true, Ordering::AcqRel) {
            unsafe extern "C" {
                static _dispatch_main_q: u8;
                fn dispatch_async_f(queue: *const u8, context: *mut std::ffi::c_void, work: extern "C" fn(*mut std::ffi::c_void));
            }
            unsafe { dispatch_async_f(&_dispatch_main_q as *const u8, std::ptr::null_mut(), on_wake) };
        }
    }

    pub fn log(level: &str, what: &str) {
        let dir = dirs();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("mac.log")) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "{t} {level} {what}");
        }
    }

    fn dirs() -> std::path::PathBuf {
        crate::paths::data()
    }

    fn flags() -> std::collections::HashMap<String, String> {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../data/languages.json")).unwrap_or_default();
        v["languages"].as_array().into_iter().flatten().filter_map(|l| Some((l[0].as_str()?.to_string(), l[3].as_str()?.to_string()))).collect()
    }

    fn frontmost() -> Option<String> {
        NSWorkspace::sharedWorkspace().frontmostApplication()?.bundleIdentifier().map(|s| s.to_string())
    }

    fn option_held() -> bool {
        unsafe extern "C" {
            fn CGEventSourceFlagsState(state: i32) -> u64;
        }
        (unsafe { CGEventSourceFlagsState(0) } & (1 << 19)) != 0
    }

    /// The typed field is read and previewed now: "Translate as I type" on,
    /// and with "Only after ⌘⌘", turned on by ⌘⌘.
    fn listening(app: &App) -> bool {
        app.prefs.borrow().listening(app.summoned.get())
    }

    /// The field reader told whether to read.
    fn sync_listening(app: &App) {
        app.ax_paused.store(!listening(app), Ordering::Relaxed);
        let (lock, cvar) = &*app.ax_signal;
        lock.lock().unwrap().dirty = true;
        cvar.notify_all();
    }

    fn end_session(app: &App) {
        app.summoned.set(false);
        *app.summoned_in.borrow_mut() = None;
        sync_listening(app);
    }

    /// The menu and double Command always use the same switch.
    fn toggle_translation(mtm: MainThreadMarker, app: &App) {
        sync_front_app(app);
        if app.front_quiet.load(Ordering::Relaxed) {
            return;
        }
        let mut p = app.prefs.borrow_mut();
        let paused = p.paused;
        let enabled = p.toggle_translation(app.summoned.get());
        let summoned = enabled && p.shortcut;
        if paused != p.paused {
            p.save(&dirs());
        }
        drop(p);
        app.summoned.set(summoned);
        *app.summoned_in.borrow_mut() = if summoned { frontmost() } else { None };
        if enabled {
            app.ax_signal.0.lock().unwrap().update(None, 0);
            app.preview.borrow_mut().activate(Instant::now());
        } else {
            app.card.take();
            app.view.dismiss();
        }
        sync_listening(app);
        app.view.toast(mtm, if enabled { "Translate on" } else { "Translate off" });
    }

    /// Off in this app: quiet by default (and not turned back on), or turned off from the menu.
    fn quiet(app: &App, bundle: &str) -> bool {
        let p = app.prefs.borrow();
        p.off.iter().any(|b| b == bundle) || (QUIET.contains(&bundle) && !p.on.iter().any(|b| b == bundle))
    }

    fn sync_front_app(app: &App) {
        let Some(a) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            app.front_quiet.store(true, Ordering::Relaxed);
            app.chat_front.store(false, Ordering::Relaxed);
            return;
        };
        let bundle = a.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
        if app.selecting.load(Ordering::Acquire) {
            if bundle == "uk.ccez.shot" {
                return;
            }
            if app.ax_signal.0.lock().unwrap().front_pid != Some(a.processIdentifier()) {
                set_selection(app, None);
            }
        }
        app.chat_front.store(crate::chatswap::APPS.contains(&bundle.as_str()), Ordering::Relaxed);
        let pid = a.processIdentifier();
        // Turned on in one app by ⌘⌘: another in front turns it off.
        if app.summoned.get() && bundle != "uk.ccez.keys.mac" && bundle != "uk.ccez.clip" && app.summoned_in.borrow().as_deref() != Some(bundle.as_str()) {
            end_session(app);
        }
        if bundle != "uk.ccez.keys.mac" && bundle != "uk.ccez.clip" && !bundle.is_empty() {
            let name = a.localizedName().map(|s| s.to_string()).unwrap_or_else(|| bundle.clone());
            *app.typing_in.borrow_mut() = Some((bundle.clone(), name));
        }
        let q = bundle == "uk.ccez.keys.mac" || bundle == "uk.ccez.clip" || (!bundle.is_empty() && quiet(app, &bundle));
        app.front_quiet.store(q, Ordering::Relaxed);
        let (lock, cvar) = &*app.ax_signal;
        {
            let mut g = lock.lock().unwrap();
            let next = (!q && pid > 0).then_some(pid);
            if g.front_pid != next {
                g.update(None, 0);
                g.front_pid = next;
            }
            g.dirty = true;
        }
        cvar.notify_all();
    }

    fn start_ax_thread(
        awake: Arc<AtomicBool>,
        front_quiet: Arc<AtomicBool>,
        chat_front: Arc<AtomicBool>,
        paused: Arc<AtomicBool>,
        ask_in_flight: Arc<AtomicBool>,
        signal: Arc<(Mutex<AxWake>, Condvar)>,
    ) {
        std::thread::Builder::new()
            .name("ax-field".into())
            .spawn(move || {
                let mut reader = ax::FocusReader::for_preview();
                let mut woken = None;
                let mut enhanced = None;
                let mut last_opt = false;
                let (lock, cvar) = &*signal;
                loop {
                    let (wake_pid, edit) = {
                        let mut g = lock.lock().unwrap();
                        while g.shot_until.is_some() {
                            g = cvar.wait(g).unwrap();
                        }
                        g.dirty = false;
                        (g.front_pid, g.edit.take())
                    };
                    let stopped = !awake.load(Ordering::Relaxed) || paused.load(Ordering::Relaxed) || front_quiet.load(Ordering::Relaxed);
                    // Wake once per listening session. Repeating the request on every
                    // poll postpones activation, but a later ⌘⌘ must work in the same PID.
                    let target = if stopped { None } else { wake_pid };
                    if target != woken {
                        drop(enhanced.take());
                        enhanced = autoreleasepool(|_| target.and_then(ax::wake));
                        woken = target;
                    }
                    if stopped {
                        let mut g = lock.lock().unwrap();
                        if g.update(None, 0) || last_opt {
                            last_opt = false;
                            wake_main();
                        }
                        while !g.dirty && (!awake.load(Ordering::Relaxed) || paused.load(Ordering::Relaxed) || front_quiet.load(Ordering::Relaxed)) {
                            g = cvar.wait(g).unwrap();
                        }
                        continue;
                    }
                    let replaced = edit.filter(|e| Some(e.pid) == wake_pid && autoreleasepool(|_| reader.replace_preview(e)));
                    let field = autoreleasepool(|_| reader.read_preview(chat_front.load(Ordering::Relaxed)));
                    let opt = option_held();
                    let active = crate::idle::input_idle() < Duration::from_secs(2) || opt || ask_in_flight.load(Ordering::Relaxed);
                    let mut g = lock.lock().unwrap();
                    // A click or app change during a slow AX call invalidates its result.
                    if g.dirty {
                        continue;
                    }
                    // Publish a successful edit alongside the next field sample.
                    // Otherwise the old draft could clear the replacement marker.
                    if replaced.is_some() {
                        g.replaced = replaced;
                    }
                    if g.update(field, reader.element_id) || opt != last_opt || g.replaced.is_some() {
                        last_opt = opt;
                        wake_main();
                    }
                    let wait = g.poll_delay(active);
                    g.idle = !active;
                    let (mut g, _) = cvar.wait_timeout(g, wait).unwrap();
                    g.idle = false;
                }
            })
            .ok();
    }

    fn tick(mtm: MainThreadMarker, app: &App, mut field: Option<crate::model::Field>) {
        let off = !app.awake.load(Ordering::Relaxed) || !listening(app) || app.front_quiet.load(Ordering::Relaxed);
        if off {
            field = None;
        }
        if !app.prefs.borrow().selection
            && let Some(f) = field.as_mut()
        {
            f.selected.clear();
        }
        let answer = app.worker.out.lock().unwrap().take();
        let received = answer.is_some();
        let langs = app.langs.clone();
        let shown = app.prefs.borrow().shown;
        let editor = if app.chat_front.load(Ordering::Relaxed) {
            field.as_ref().and_then(|f| f.attachments).map_or(Editor::Chat, Editor::Attached)
        } else {
            Editor::Standard
        };
        let inputs = crate::preview::Inputs { now: Instant::now(), off, field, held: option_held(), shown, langs: &langs };
        let was_translating = !app.preview.borrow().complete;
        let out = app.preview.borrow_mut().tick(inputs, answer, &|s| render(app, s));
        let loading = app.preview.borrow().loading();
        // An invalidated translation must leave immediately, before any other
        // UI work. This includes an empty field, a new line or a changed draft.
        if !out.show && !loading {
            app.card.take();
            app.view.dismiss();
        } else if out.close_card {
            close_card(app);
        }
        let watch = out.show || loading || !app.preview.borrow().complete;
        {
            let mut g = app.ax_signal.0.lock().unwrap();
            g.watch_preview(watch);
            let changed = received && g.pending_click.is_some_and(|tag| !app.view.keeps_click(tag, &app.preview.borrow().line));
            if !out.show || out.close_card || changed {
                g.pending_click = None;
            }
        }
        if let Some(ask) = out.ask {
            app.worker.ask(ask);
        } else if was_translating && out.close_card {
            app.worker.cancel();
        }
        // A linked preview only starts on Click::Word. An open dictionary
        // keeps its text when the Words reply arrives.
        if app.engine.words_linked() {
            if let Some(card) = app.card.borrow_mut().as_mut().filter(|_| app.view.card_open())
                && let Some((text, status)) = card.tap.as_mut().and_then(crate::tap::Tap::poll)
            {
                app.view.update_status(mtm, status);
                if let Some(visible) = card.receive(text) {
                    app.view.update_meaning(mtm, visible);
                }
            }
        } else {
            let mut open = app.card.borrow_mut();
            let mut card = open.as_mut().filter(|c| c.tap.is_none() && app.view.card_open());
            let result = {
                let p = app.preview.borrow();
                let rows = if out.show && p.complete && p.line_for == p.sentence { p.line.as_slice() } else { &[] };
                app.meanings.update(rows, card.as_deref_mut().map(|c| &mut c.lookup), &app.keyboard_language.borrow())
            };
            if let (Some(card), Some(text)) = (card, result)
                && let Some(visible) = card.receive(text)
            {
                app.view.update_meaning(mtm, visible);
            }
        }
        if let Some(note) = app.swapped.lock().unwrap().take() {
            app.view.toast(mtm, &note);
        }
        app.view.tick_feedback(Instant::now());
        let most = if !app.awake.load(Ordering::Relaxed) { 0 } else { app.prefs.borrow().words_on_screen };
        let (while_video, while_typing) = {
            let p = app.prefs.borrow();
            app.floaters.hide_in_shots.set(p.words_hide_shots);
            app.floaters.readings.set(p.readings);
            app.floaters.breather.set(std::time::Duration::from_secs(p.words_break));
            (p.words_video, p.words_typing)
        };
        app.floaters.tick(
            mtm,
            most,
            while_video,
            while_typing,
            || {
                // From the first few learning languages only, when the menu says so.
                let n = app.prefs.borrow().words_langs;
                let keep: Vec<&String> = if n == 0 { app.langs.iter().collect() } else { app.langs.iter().take(n).collect() };
                app.engine.learning_words().into_iter().filter(|w| keep.iter().any(|l| **l == w.lang)).map(|w| (w.lang, w.word)).collect()
            },
            |lang, word| app.phrases.face(&app.engine, lang, word),
        );
        let p = app.preview.borrow();
        if out.show {
            app.view.show(mtm, &p.line, p.place, editor);
        } else if loading {
            app.view.loading(mtm, p.place, editor);
        }
        app.ask_in_flight.store(!p.complete, Ordering::Relaxed);
    }

    /// Where words can go: only where no window is, on the bare desktop
    /// (owner, 2026-12-04: words over what's on screen is "not what I want";
    /// finding room inside a window through Accessibility kept missing text).
    /// With no window under a word, no video is either: a playing one is told
    /// by the display held awake (idle::video).
    fn spots(screen: crate::model::Rect) -> (Vec<crate::model::Rect>, bool) {
        let me = std::process::id() as i32;
        (crate::idle::free_cells(screen, &crate::idle::windows(me), 8, 6), false)
    }

    /// Whether a word at `r` (top-left coordinates) has any app's window
    /// under it now (opened, moved or grown there): it goes at once.
    fn under(r: crate::model::Rect) -> Option<bool> {
        let me = std::process::id() as i32;
        Some(crate::idle::windows(me).iter().any(|w| w.x < r.x + r.w && r.x < w.x + w.w && w.y < r.y + r.h && r.y < w.y + w.h))
    }

    /// Lets this app set the cursor while it isn't the front app (the
    /// window server's own switch, as Hammerspoon and others use it).
    fn cursor_in_background() {
        use std::ffi::c_void;
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn _CGSDefaultConnection() -> i32;
            fn CGSSetConnectionProperty(cid: i32, target: i32, key: *const c_void, value: *const c_void) -> i32;
            static kCFBooleanTrue: *const c_void;
        }
        let key = objc2_foundation::NSString::from_str("SetsCursorInBackground");
        let cid = unsafe { _CGSDefaultConnection() };
        let err = unsafe { CGSSetConnectionProperty(cid, cid, objc2::rc::Retained::as_ptr(&key) as *const c_void, kCFBooleanTrue) };
        if err != 0 {
            log("warn", &format!("cursor in background: {err}"));
        }
    }

    fn put(pb: &objc2_app_kit::NSPasteboard, text: &str) -> bool {
        pb.clearContents();
        pb.setString_forType(&objc2_foundation::NSString::from_str(text), unsafe { objc2_app_kit::NSPasteboardTypeString })
    }

    // AppKit can return the same pasteboard to concurrent callers on first use.
    #[cfg(test)]
    static PASTEBOARD_TEST: Mutex<()> = Mutex::new(());

    #[test]
    fn copies_any_script() {
        let _guard = PASTEBOARD_TEST.lock().unwrap();
        // A pasteboard of its own: the owner's clipboard is left alone.
        let pb = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        for text in ["Je vais à la gare", "間に合わせられますか？", "我们要去车站"] {
            assert!(put(&pb, text));
            let got = pb.stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString }).map(|s| s.to_string());
            assert_eq!(got.as_deref(), Some(text));
        }
    }

    #[test]
    fn copy_uses_the_clicked_form_even_in_dictionary_view() {
        let _guard = PASTEBOARD_TEST.lock().unwrap();
        let pb = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        assert!(put(&pb, "駅"));
        let mut card = OpenCard {
            tap: None,
            start: 9,
            lookup: crate::meaning::Lookup { lang: "fr".into(), word: "quelques".into(), noun: None, sentence: "Il reste quelques places.".into(), target: "de".into() },
            meaning: "…".into(),
            dictionary: "some".into(),
            show_dictionary: false,
        };
        card.toggle_dictionary();
        card.receive("einige".into());
        let value = || pb.stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString }).unwrap().to_string();
        assert_eq!(value(), "駅");
        assert!(card.copy_word(&pb));
        assert_eq!(value(), "quelques");
    }

    fn preview_edit(p: &crate::preview::Preview, row: usize, element: u64, g: &AxWake) -> Option<ax::PreviewEdit> {
        if !p.complete || p.sentence.is_empty() || p.line_for != p.sentence {
            return None;
        }
        let pid = g.front_pid?;
        if g.dismissed.is_some() || g.shot_until.is_some() || g.dirty || element == 0 || element != g.element || g.field.as_ref()?.secure {
            return None;
        }
        // Use every token, even if the view has scrolled or clipped the line.
        let r = p.line.get(row).filter(|r| !r.toks.iter().any(|t| t.key == PENDING))?;
        let translation = r.toks.iter().map(|t| t.text.as_str()).collect::<String>().trim().to_string();
        if translation.is_empty() || translation == p.sentence {
            return None;
        }
        Some(ax::PreviewEdit { element, pid, source: p.sentence.clone(), translation })
    }

    /// Queue a replacement on the reader that owns the exact field.
    fn swap(app: &App, row: usize) {
        let (lock, wake) = &*app.ax_signal;
        let mut g = lock.lock().unwrap();
        let Some(edit) = preview_edit(&app.preview.borrow(), row, app.preview_element.get(), &g) else { return };
        g.edit = Some(edit);
        g.dirty = true;
        wake.notify_one();
    }

    #[test]
    fn double_click_requires_a_current_draft_and_uses_the_full_chosen_translation() {
        use crate::model::{Field, Row, Tok};
        let mut p = crate::preview::Preview::new(Instant::now());
        p.sentence = "Où est la gare ?".into();
        p.line_for = p.sentence.clone();
        let row = |lang: &str, words: &[&str]| Row {
            lang: lang.into(),
            flag: String::new(),
            toks: words.iter().map(|text| Tok { text: (*text).into(), reading: String::new(), word: true, key: (*text).into(), status: 0 }).collect(),
        };
        p.line = vec![row("ja", &["駅はどこですか？"]), row("de", &["Wo", " ", "ist", " der Bahnhof", "?"])];
        let mut g = AxWake { front_pid: Some(17), ..Default::default() };
        g.update(Some(Field { selected: p.sentence.clone(), ..Default::default() }), 42);
        let edit = preview_edit(&p, 1, 42, &g).unwrap();
        assert_eq!((edit.pid, edit.element), (17, 42));
        assert_eq!(edit.source, "Où est la gare ?");
        assert_eq!(edit.translation, "Wo ist der Bahnhof?");
        assert!(preview_edit(&p, 1, 41, &g).is_none());
        assert!(preview_edit(&p, 2, 42, &g).is_none());
        g.dirty = true;
        assert!(preview_edit(&p, 1, 42, &g).is_none());
        g.dirty = false;
        g.field.as_mut().unwrap().secure = true;
        assert!(preview_edit(&p, 1, 42, &g).is_none());
        g.field.as_mut().unwrap().secure = false;
        p.complete = false;
        assert!(preview_edit(&p, 1, 42, &g).is_none());
        p.complete = true;
        p.line[1].toks[0].key = PENDING.into();
        assert!(preview_edit(&p, 1, 42, &g).is_none());
        p.sentence.push('!');
        assert!(preview_edit(&p, 0, 42, &g).is_none());
    }

    fn render(app: &App, shown: &worker::Shown) -> Vec<crate::view::Row> {
        crate::cards::rows(shown, &app.prefs.borrow(), &app.flags)
    }

    /// `--demo "line"`: the preview with that line at the screen's foot for a few
    /// seconds, for screenshots (no permission, no translation needed).
    fn demo(mtm: MainThreadMarker, line: String) {
        let nsapp = NSApplication::sharedApplication(mtm);
        nsapp.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let view: &'static View = Box::leak(Box::new(View::new(mtm)));
        let lines: Vec<crate::view::Row> = line
            .split('|')
            .map(|t| crate::view::Row {
                lang: "fr".into(),
                flag: String::new(),
                toks: vec![crate::view::Tok { text: t.to_string(), reading: String::new(), word: true, key: t.to_string(), status: 0 }],
            })
            .collect();
        view.show(mtm, &lines, ax::Place { caret: Some(ax::Rect { x: 300.0, y: 300.0, w: 2.0, h: 18.0 }), frame: None }, Editor::Standard);
        // Fades in, stays a moment, fades out, quits.
        let out = RcBlock::new(move |_t: NonNull<NSTimer>| view.hide());
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.5, false, &out) };
        let quit = RcBlock::new(move |_t: NonNull<NSTimer>| std::process::exit(0));
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.3, false, &quit) };
        nsapp.run();
    }

    /// `--type "text"`: types it into the frontmost app, a key at a time, and quits
    /// (for checks: the app has the Accessibility permission that needs).
    fn type_text(text: &str) {
        use std::ffi::c_void;
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
            fn CGEventKeyboardSetUnicodeString(event: *mut c_void, len: usize, chars: *const u16);
            fn CGEventPost(tap: u32, event: *mut c_void);
            fn CFRelease(r: *const c_void);
        }
        // Only into TextEdit: a key never lands in whatever else is in front.
        for ch in text.chars() {
            if frontmost().as_deref() != Some("com.apple.TextEdit") {
                return;
            }
            let units: Vec<u16> = ch.to_string().encode_utf16().collect();
            for down in [true, false] {
                unsafe {
                    let e = CGEventCreateKeyboardEvent(std::ptr::null(), 0, down);
                    CGEventKeyboardSetUnicodeString(e, units.len(), units.as_ptr());
                    CGEventPost(0, e);
                    CFRelease(e);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("main thread");
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).map(String::as_str) == Some("--prefs") {
            std::process::exit(prefs_command(&args[2..], &dirs()));
        }
        // `--click x y` (screen points, top-left): a click there, for checks.
        // `--probe`: what the focused field reports (frame, cursor, length), to
        // the log; reads only, never its text.
        if args.iter().any(|a| a == "--probe") {
            // The front app woken first, as the running app does (Chromium
            // apps share their fields only after that).
            let Some(front) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return };
            let pid = front.processIdentifier();
            let _enhanced = ax::wake(pid);
            // Chromium can take two seconds to publish the focused field.
            let start = Instant::now();
            let f = loop {
                if NSWorkspace::sharedWorkspace().frontmostApplication().is_none_or(|a| a.processIdentifier() != pid) {
                    return;
                }
                let f = ax::focused();
                if f.is_some() || start.elapsed() >= Duration::from_secs(3) {
                    break f;
                }
                std::thread::sleep(Duration::from_millis(150));
            };
            let line = match f {
                Some(f) => format!("probe front={:?} secure={} chars={} caret={:?} frame={:?}", frontmost(), f.secure, f.before.chars().count(), f.caret, f.frame),
                None => format!("probe front={:?} no text field: {}", frontmost(), ax::describe()),
            };
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(dirs().join("mac.log")) {
                use std::io::Write;
                let _ = writeln!(out, "{line}");
            }
            return;
        }
        // `--look <pid>`: that app's window as idle words see it (how much
        // content, what has a video's shape, the spots free with those
        // counted as videos), printed; reads only, never its text.
        if let Some(i) = args.iter().position(|a| a == "--look") {
            let pid = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(0);
            let look = ax::content_frames(pid, 4000, std::time::Duration::from_millis(250));
            println!("window={:?} content={} texts={} complete={} trusted={} videos={:?} url={:?}", look.window, look.content.len(), look.texts, look.complete, ax::layout_known(look.texts, look.complete), look.videos, look.url.as_deref().map(|u| u.split('?').next().unwrap_or("")));
            for c in &look.content {
                println!("  content {} {} {} {}", c.x as i64, c.y as i64, c.w as i64, c.h as i64);
            }
            if let Some(w) = look.window {
                let content: Vec<_> = look.content.iter().copied().chain(look.videos.iter().map(|v| v.frame)).collect();
                let free = crate::idle::free_spots(w, look.window, &content, &[], 8, 6);
                println!("spots={}: {:?}", free.len(), free.iter().map(|c| (c.x as i64, c.y as i64)).collect::<Vec<_>>());
            }
            return;
        }
        // `--guard-demo x y w h [noguard]`: one word up in that spot (top-left
        // coordinates) and the look under it the app makes every 0.3 s: it goes
        // the moment anything comes under it. With `noguard`, it stays (how it
        // was). Prints when it went; quits after 12 s. For checks.
        if let Some(i) = args.iter().position(|a| a == "--guard-demo") {
            let n = |k: usize| args.get(i + k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            let cell = crate::model::Rect { x: n(1), y: n(2), w: n(3), h: n(4) };
            let guard = !args.iter().any(|a| a == "noguard");
            let nsapp = NSApplication::sharedApplication(mtm);
            nsapp.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            let primary_h = objc2_app_kit::NSScreen::screens(mtm).firstObject().map(|p| p.frame().size.height).unwrap_or(0.0);
            let panel = crate::float::demo_word(mtm, cell, primary_h);
            let start = Instant::now();
            let up = std::rc::Rc::new(Cell::new(true));
            let unsure = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
            let look = RcBlock::new(move |_t: NonNull<NSTimer>| {
                if !guard || !up.get() {
                    return;
                }
                let f = panel.frame();
                let r = crate::model::Rect { x: f.origin.x, y: primary_h - (f.origin.y + f.size.height), w: f.size.width, h: f.size.height };
                if !crate::float::covered_words(&[(1, r)], under, &mut unsure.borrow_mut()).is_empty() {
                    up.set(false);
                    panel.orderOut(None);
                    println!("word off at {} ms: something under it at ({}, {}, {}, {})", start.elapsed().as_millis(), r.x as i64, r.y as i64, r.w as i64, r.h as i64);
                }
            });
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.3, true, &look) };
            let quit = RcBlock::new(move |_t: NonNull<NSTimer>| std::process::exit(0));
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(12.0, false, &quit) };
            println!("word up in ({}, {}, {}, {}){}", cell.x as i64, cell.y as i64, cell.w as i64, cell.h as i64, if guard { "" } else { ", no guard" });
            nsapp.run();
            return;
        }
        // `--spots`: the spots words may take right now, as the running app
        // finds them (the front app, the screen's visible frame, the busy map
        // over a few looks), left to right; reads only.
        if args.iter().any(|a| a == "--spots") {
            let Some(main) = objc2_app_kit::NSScreen::mainScreen(mtm) else { return };
            let vis = main.visibleFrame();
            let primary_h = objc2_app_kit::NSScreen::screens(mtm).firstObject().map(|p| p.frame().size.height).unwrap_or(vis.size.height);
            let screen = crate::model::Rect { x: vis.origin.x, y: primary_h - (vis.origin.y + vis.size.height), w: vis.size.width, h: vis.size.height };
            println!("screen {screen:?}");
            for _ in 0..3 {
                let (free, _) = spots(screen);
                let mut xs: Vec<(i64, i64)> = free.iter().map(|c| (c.x as i64, c.y as i64)).collect();
                xs.sort();
                println!("{} spots: {xs:?}", free.len());
            }
            return;
        }
        // `--update-now`: one look for a newer release, replacing this app if
        // there is one (not started again), for checks.
        if args.iter().any(|a| a == "--update-now") {
            let replaced = crate::update::check(&|l, w| println!("{l} {w}"), false).replaced();
            println!("replaced: {replaced}");
            return;
        }
        // `--rclick x y`: the same with the right button.
        if let Some(i) = args.iter().position(|a| a == "--click" || a == "--rclick") {
            let right = args[i] == "--rclick";
            use std::ffi::c_void;
            #[repr(C)]
            struct P {
                x: f64,
                y: f64,
            }
            #[link(name = "CoreGraphics", kind = "framework")]
            unsafe extern "C" {
                fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: P, button: u32) -> *mut c_void;
                fn CGEventPost(tap: u32, event: *mut c_void);
            }
            let x: f64 = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let y: f64 = args.get(i + 2).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let (kinds, button) = if right { ([3u32, 4u32], 1u32) } else { ([1u32, 2u32], 0u32) };
            for kind in kinds {
                unsafe { CGEventPost(0, CGEventCreateMouseEvent(std::ptr::null(), kind, P { x, y }, button)) };
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
            return;
        }
        // `--preview-words out.png word:status …`: preview words drawn to a file.
        if let Some(i) = args.iter().position(|a| a == "--preview-words") {
            let out = args.get(i + 1).cloned().unwrap_or_default();
            let words: Vec<(String, u8)> = args[i + 2..].iter().filter_map(|w| w.rsplit_once(':').map(|(t, s)| (t.to_string(), s.parse().unwrap_or(0)))).collect();
            println!("drawn: {}", crate::view::words_picture(mtm, &words, std::path::Path::new(&out)));
            return;
        }
        // `--word-picture lang word out.png`: a screen word as it looks with
        // the pointer on it, drawn to a file; nothing comes on screen.
        if let Some(i) = args.iter().position(|a| a == "--word-picture") {
            NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
            let engine = ccez_keys_core::Engine::new(dirs().to_string_lossy().into_owned());
            let arg = |n: usize| args.get(i + n).cloned().unwrap_or_default();
            let open = args.iter().all(|a| a != "--closed");
            println!("drawn: {}", crate::float::picture(mtm, &engine, &arg(1), &arg(2), open, std::path::Path::new(&arg(3))));
            return;
        }
        // `--say-time lang word…`: how long each word takes to start being
        // said, at volume 0; with `--warm`, after a first word has loaded the voice.
        if let Some(i) = args.iter().position(|a| a == "--say-time") {
            let lang = args.get(i + 1).cloned().unwrap_or_default();
            if args.iter().any(|a| a == "--warm") {
                println!("loading the voice: {} ms", crate::speak::time_to_start(&lang, "a").as_millis());
            }
            for w in args.iter().skip(i + 2).filter(|a| !a.starts_with("--")) {
                println!("{w}: {} ms", crate::speak::time_to_start(&lang, w).as_millis());
            }
            return;
        }
        // `--say-made lang word…`: each word's sound made ahead, and where it's kept.
        if let Some(i) = args.iter().position(|a| a == "--say-made") {
            let lang = args.get(i + 1).cloned().unwrap_or_default();
            for w in args.iter().skip(i + 2) {
                let t = std::time::Instant::now();
                println!("{w}: {:?} in {} ms", crate::speak::made(&lang, w), t.elapsed().as_millis());
            }
            return;
        }
        // `--meaning lang word`: what a screen word shows (word, meaning, tags).
        if let Some(i) = args.iter().position(|a| a == "--meaning") {
            let engine = ccez_keys_core::Engine::new(dirs().to_string_lossy().into_owned());
            let (lang, word) = (args.get(i + 1).cloned().unwrap_or_default(), args.get(i + 2).cloned().unwrap_or_default());
            println!("{:?}", crate::phrases::blocking(&engine, &lang, &word));
            if let Some(c) = engine.word_card(lang.clone(), word.clone(), String::new()) {
                println!("  card: word={} lemma={} gender={} article={} pos={:?}", c.word, c.lemma, c.gender, c.article, c.pos);
            }
            for m in engine.word_card(lang.clone(), word.clone(), String::new()).map(|c| c.meanings).unwrap_or_default().iter().take(6) {
                println!("  sense: {m}");
            }
            return;
        }
        if let Some(i) = args.iter().position(|a| a == "--type") {
            return type_text(args.get(i + 1).map(String::as_str).unwrap_or(""));
        }
        if let Some(i) = args.iter().position(|a| a == "--demo") {
            return demo(mtm, args.get(i + 1).cloned().unwrap_or_default());
        }
        // A flag none of the checks above knows (a newer one run by an older
        // build) never starts a second app: two put every word up twice
        // (2026-11-13).
        if let Some(a) = args.iter().skip(1).find(|a| a.starts_with("--")) {
            eprintln!("unknown flag {a}; not starting the app");
            std::process::exit(2);
        }
        let nsapp = NSApplication::sharedApplication(mtm);
        nsapp.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let trusted = ax::trusted(true);
        log("info", &format!("start; accessibility {}", if trusted { "granted" } else { "asked" }));

        let engine = ccez_keys_core::Engine::new(dirs().to_string_lossy().into_owned());
        let langs = engine.setting_strings("languages.learning".into());
        crate::learn::start(engine.clone(), dirs(), log);
        crate::update::running();
        crate::update::start(log);
        // On at login from the first start, as decided; the menu changes it after.
        {
            let mut p = crate::prefs::Prefs::load(&dirs());
            if !p.login_set {
                set_login(true);
                p.login_set = true;
                p.login = Some(login_on());
                p.save(&dirs());
            } else if let Some(want) = p.login {
                if login_on() != want {
                    set_login(want);
                }
            }
        }
        let awake = Arc::new(AtomicBool::new(true));
        let front_quiet = Arc::new(AtomicBool::new(false));
        let ask_in_flight = Arc::new(AtomicBool::new(false));
        let data_dir = dirs();
        let prefs = crate::prefs::Prefs::load(&data_dir);
        let prefs_raw = std::fs::read(crate::prefs::path(&data_dir)).unwrap_or_default();
        let settings_raw = std::fs::read(data_dir.join("settings.json")).unwrap_or_default();
        // "Translate as I type" is kept across restarts and updates; with
        // "Only after ⌘⌘" nothing is read until ⌘⌘.
        let ax_paused = Arc::new(AtomicBool::new(!prefs.listening(false)));
        let chat_swap_on = Arc::new(AtomicBool::new(prefs.chat_swap));
        let ax_signal: Arc<(Mutex<AxWake>, Condvar)> = Arc::default();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake_main);

        let (gesture_tx, gestures) = std::sync::mpsc::channel();
        let app: &'static App = Box::leak(Box::new(App {
            view: View::new(mtm),
            worker: Worker::start_with_wake(
                engine.clone(),
                Box::new(|| Some(Box::new(crate::apple::Helper::default()))),
                log,
                wake.clone(),
            ),
            engine: engine.clone(),
            card: RefCell::default(),
            keyboard_language: RefCell::new("en".into()),
            meanings: crate::meaning::Meanings::new(&dirs(), engine.clone(), wake.clone(), log),
            phrases: crate::phrases::Phrases::new(engine.clone(), dirs()),
            langs,
            flags: flags(),
            summoned: Cell::new(false),
            summoned_in: RefCell::default(),
            gestures,
            prefs: RefCell::new(prefs),
            typing_in: RefCell::default(),
            preview: RefCell::new(crate::preview::Preview::new(Instant::now())),
            floaters: crate::float::Floaters::new(engine.clone(), awake.clone(), wake.clone(), spots, crate::idle::video, under),
            swapped: Default::default(),
            awake,
            front_quiet,
            ax_paused,
            chat_front: Arc::default(),
            chat_swap_on,
            ask_in_flight,
            ax_signal,
            selecting: Arc::default(),
            preview_element: Cell::new(0),
            click_timer: Cell::new(None),
            ui_timer: Cell::new(None),
            prefs_raw: RefCell::new(prefs_raw),
            settings_raw: RefCell::new(settings_raw),
            prefs_timer: Cell::new(None),
        }));
        APP_REF.with(|c| c.set(Some(app)));
        app.view.pin(app.prefs.borrow().preview_position);
        crate::speak::set_on(app.prefs.borrow().speak);

        // Screenshot UI state without polling proc_listallpids.
        let cap_up = !NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str("com.apple.screencaptureui")).is_empty();
        crate::float::set_capturing_ui(cap_up);

        sync_front_app(app);
        // An independent status item. No shared settings, login or quit with Clip.
        let menu_bar_visible = !app.prefs.borrow().hide_menu_bar;
        unsafe { keys_start_menu(populate_menu, menu_action, menu_bar_visible as u8) };
        start_observers(app);
        start_ax_thread(
            app.awake.clone(),
            app.front_quiet.clone(),
            app.chat_front.clone(),
            app.ax_paused.clone(),
            app.ask_in_flight.clone(),
            app.ax_signal.clone(),
        );

        // The pointing finger over a word or the preview even while another
        // app is in front (owner, 2026-11-11): macOS lets only the front app
        // set the cursor unless a background one asks to.
        cursor_in_background();

        // Check eligibility both at the shortcut and before the worker writes.
        let eligible = {
            let on = app.chat_swap_on.clone();
            let quiet = app.front_quiet.clone();
            let awake = app.awake.clone();
            let signal = app.ax_signal.clone();
            move || {
                if on.load(Ordering::Relaxed) && awake.load(Ordering::Relaxed) && !quiet.load(Ordering::Relaxed) {
                    signal.0.try_lock().ok()?.front_pid
                } else {
                    None
                }
            }
        };
        let started = crate::chatswap::start(
            app.view.card_open.clone(),
            app.selecting.clone(),
            {
                let swapper = app.langs.first().map(|to| crate::chatswap::Swapper::start(to.clone(), app.swapped.clone(), log, wake.clone(), eligible.clone()));
                move || eligible().is_some_and(|pid| swapper.as_ref().is_some_and(|s| s.press(pid)))
            },
            // A screenshot key: the words on screen get out of the picture,
            // on the main thread, before the key goes on to macOS.
            |interactive| {
                screenshot_on_main(interactive);
                wake_main();
            },
            move |gesture| {
                let _ = gesture_tx.send(gesture);
                wake_main();
            },
            key_activity(app.ax_signal.clone()),
        );
        log("info", &format!("chat swap key {}", if started { "on" } else { "unavailable" }));

        // Shift + scroll anywhere while the preview is up (owner, 2026-11-11):
        // forward through a long sentence and back again, a word per notch;
        // the app under the pointer doesn't scroll sideways meanwhile.
        {
            let acc = Cell::new(0.0f64);
            let on = crate::chatswap::scroll_tap(
                move || !app.selecting.load(Ordering::Acquire) && app.view.is_shown() && app.view.interactive(),
                move |d: f64, precise: bool| {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    acc.set(acc.get() + d / if precise { 12.0 } else { 1.0 });
                    let n = acc.get().trunc();
                    if n != 0.0 {
                        acc.set(acc.get() - n);
                        app.ax_signal.0.lock().unwrap().pending_click = None;
                        app.view.scroll(mtm, n as isize);
                        app.preview.borrow_mut().touch(Instant::now());
                    }
                },
            );
            log("info", &format!("preview scroll {}", if on { "on" } else { "unavailable" }));
        }

        // A word on screen clicked: Good, Again or Easy (float.rs).
        crate::float::CLICK.with(|c| {
            *c.borrow_mut() = Some(Box::new(move |id: isize, kind: u8| {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let spoken = app.floaters.spoken(id);
                let Some(result) = app.floaters.clicked(mtm, id, kind) else { return };
                let Ok((answer, known)) = result else {
                    app.view.toast(mtm, "Review not saved. Check storage");
                    return;
                };
                // A left click says it too (owner, 2026-11-12), in its
                // language's voice, as a click on a preview word does; a
                // right click (Again) most of all (owner, 2026-11-13: "the
                // most important place to have TTS").
                if kind <= 1
                    && let Some((lang, text)) = spoken
                {
                    crate::speak::say(&lang, &text);
                }
                // Every answer shows, in its colour, with Undo (owner, 2026-11-11).
                app.view.toast_answer(mtm, &answer, crate::float::UNDO_FOR.as_secs_f64());
                if let Some((lang, word)) = known {
                    // Known: off the learning list on every device (ccez-words).
                    app.engine.set_word_status(lang, word, ccez_keys_core::WordStatus::Known);
                    let e = app.engine.clone();
                    std::thread::spawn(move || {
                        let _ = e.sync_words("ccez-keys-mac".into());
                    });
                }
                ensure_ui_timer(app, needs_ui_timer(app));
            }));
        });

        crate::view::CLICK.with(|c| {
            *c.borrow_mut() = Some(Box::new(move |tag, press| handle_press(app, tag, press)));
        });
        // The preview was dragged: keep it there (and remember it across
        // restarts). A drag that ends where the preview already sat (a click
        // on a word while it's pinned: moved's live updates are only sent when
        // the panel really moves) changes nothing.
        crate::view::MOVED.with(|m| {
            *m.borrow_mut() = Some(Box::new(move |x: f64, y: f64, done: bool| {
                app.view.pin(Some((x, y)));
                if let Some(mtm) = MainThreadMarker::new() {
                    app.view.preview_moved(mtm);
                }
                if done {
                    let mut p = app.prefs.borrow_mut();
                    p.preview_position = Some((x, y));
                    p.save(&dirs());
                }
            }));
        });

        drain_and_tick(mtm, app);
        nsapp.run();
    }

    fn handle_press(app: &'static App, tag: isize, press: Press) {
        if let Some(timer) = app.click_timer.take() {
            timer.invalidate();
        }
        let (action, waiting) = {
            let mut g = app.ax_signal.0.lock().unwrap();
            let action = crate::view::resolve_click(tag, press, &mut g.pending_click);
            (action, g.pending_click.is_some())
        };
        if waiting {
            if tag >= 0 {
                app.meanings.prioritize(((tag / crate::view::WORDS) as usize, (tag % crate::view::WORDS) as usize));
            }
            // One main-run-loop timer, never a sleep in the UI or keyboard tap.
            let callback = RcBlock::new(move |_: NonNull<NSTimer>| {
                app.click_timer.take();
                let pending = app.ax_signal.0.lock().unwrap().pending_click.take();
                if let Some(tag) = pending {
                    handle_click(app, Click::single(tag));
                }
            });
            let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(NSEvent::doubleClickInterval(), false, &callback) };
            app.click_timer.set(Some(timer));
        }
        if let Some(action) = action {
            handle_click(app, action);
        }
    }

    fn handle_click(app: &'static App, click: Click) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if app.selecting.load(Ordering::Acquire) {
            return;
        }
        if !matches!(click, Click::Control(_))
            && (!app.view.is_shown() || !app.view.interactive() || !listening(app) || app.front_quiet.load(Ordering::Relaxed))
        {
            return;
        }
        match click {
            Click::Control(crate::view::UNDO_TAG) => {
                if let Some(result) = app.floaters.undo(mtm) {
                    let Ok((lang, word, known)) = result else {
                        app.view.toast(mtm, "Couldn’t undo review. Check storage");
                        return;
                    };
                    if known {
                        // Back on the learning list everywhere.
                        app.engine.set_word_status(lang, word.clone(), ccez_keys_core::WordStatus::Learning);
                        let e = app.engine.clone();
                        std::thread::spawn(move || {
                            let _ = e.sync_words("ccez-keys-mac".into());
                        });
                    }
                    app.view.toast(mtm, &format!("Undone: {word}"));
                }
            }
            Click::Control(crate::view::DICTIONARY_TAG) => {
                if app.view.card_open() && let Some(card) = app.card.borrow_mut().as_mut() {
                    let (opening, text) = card.toggle_dictionary();
                    app.view.show_dictionary(mtm, opening, text);
                    app.preview.borrow_mut().touch(Instant::now());
                }
            }
            Click::Control(crate::view::COPY_TAG) => {
                if app.view.card_open() && let Some(card) = app.card.borrow().as_ref() {
                    app.view.copy_result(card.copy_word(&objc2_app_kit::NSPasteboard::generalPasteboard()));
                }
            }
            Click::Control(tag @ (-2 | -3)) => {
                if !app.card.borrow().as_ref().is_some_and(|c| crate::tap::Tap::ready(c.tap.as_ref(), &app.engine)) {
                    return;
                }
                let Some(OpenCard { start, lookup, tap, .. }) = app.card.take() else { return };
                let expected = tap.and_then(|t| t.reading);
                let lang = lookup.lang;
                let want = if tag == -2 { ccez_keys_core::WordStatus::Learning } else { ccez_keys_core::WordStatus::Known };
                let now = expected.as_ref().map(|r| r.status)
                    .unwrap_or_else(|| app.engine.occurrence_status(lang.clone(), lookup.word.clone(), lookup.sentence.clone(), start));
                let next = if now == want { ccez_keys_core::WordStatus::New } else { want };
                if !app.engine.save_with_preview(lang.clone(), lookup.word, lookup.sentence, start, next, expected) {
                    app.view.toast(mtm, "Couldn’t save");
                    close_card(app);
                    return;
                }
                let e = app.engine.clone();
                std::thread::spawn(move || {
                    let _ = e.sync_words("ccez-keys-mac".into());
                });
                log("info", &format!("status {lang} queued"));
                close_card(app);
                // Asked again: the cached translation comes back with the new status.
                app.preview.borrow_mut().redo();
            }
            Click::Replace(row) => swap(app, row),
            Click::Read(row) => {
                // Punctuation and gaps only pronounce the sentence.
                let rows = app.preview.borrow().line.clone();
                if let Some(r) = rows.get(row).filter(|r| !r.toks.iter().any(|t| t.key == PENDING)) {
                    let text: String = r.toks.iter().map(|t| t.text.as_str()).collect::<String>().trim().to_string();
                    crate::speak::say(&r.lang, &text);
                    app.preview.borrow_mut().touch(Instant::now());
                }
            }
            Click::Word { tag: t, speak } => {
                let rows = app.preview.borrow().line.clone();
                let (ri, ti) = ((t / crate::view::WORDS) as usize, (t % crate::view::WORDS) as usize);
                let Some(row) = rows.get(ri) else { return };
                let lang = row.lang.clone();
                let Some(clicked) = crate::grammar::click(&app.engine, &lang, &row.toks, ti) else { return };
                let mut lookup = crate::meaning::Lookup::for_word(row, &clicked, &app.keyboard_language.borrow());
                let (term, start) = crate::model::selected(row, ti, &lookup.word);
                lookup.word = term;
                let crate::grammar::Clicked { word, head, sub, dictionary, verb, hints, .. } = clicked;
                let tap = crate::tap::Tap::open(&app.engine, &lang, &lookup.word, &lookup.sentence, start, wake_main);
                let st = if tap.is_some() { 0 } else {
                    crate::tap::indicator(app.engine.occurrence_status(lang.clone(), lookup.word.clone(), lookup.sentence.clone(), start))
                };
                if speak {
                    crate::speak::say(&lang, &word);
                }
                let dictionary = crate::view::card_gloss(&sub, &dictionary).replace("; ", "\n");
                let meaning = if tap.is_some() { "…".into() } else { app.meanings.lookup(&lookup) };
                app.view.anchor_card(t);
                let form = crate::view::CardForm { sub: &sub, verb, hints: &hints, lang: &row.lang, readings: app.prefs.borrow().readings };
                app.view.open_card(mtm, &head, form, &meaning, st);
                *app.card.borrow_mut() = Some(OpenCard { start, lookup, meaning, dictionary, tap, show_dictionary: false });
                // The card stays as long as the preview, counted from the click.
                app.preview.borrow_mut().touch(Instant::now());
            }
            Click::Control(_) => {}
        }
        ensure_ui_timer(app, needs_ui_timer(app));
    }

    use std::ffi::{CStr, c_char, c_void};

    unsafe extern "C" {
        fn keys_start_menu(populate: extern "C" fn(*mut c_void), action: extern "C" fn(*const c_char, *const c_char), visible: u8);
        fn keys_set_menu_bar_visible(visible: u8);
        fn keys_show_words(bytes: *const u8, len: usize);
        fn keys_learn_word(bytes: *const u8, len: usize);
        fn keys_word_saved(bytes: *const u8, len: usize);
        fn keys_show_word_entry(bytes: *const u8, len: usize, detect: extern "C" fn(u64, *const c_char), save: extern "C" fn(*const c_char, *const c_char) -> bool);
        fn keys_word_matches(request: u64, bytes: *const u8, len: usize);
        fn keys_append_menu(menu: *mut c_void, bytes: *const u8, len: usize);
    }

    // AppKit calls these synchronously on the main thread. No pointers
    // cross the lifetime of the call that supplies them.
    extern "C" fn populate_menu(menu: *mut c_void) {
        let Some(app) = APP_REF.with(|c| c.get()) else { return };
        let state = menu_state(app);
        let mut items: Vec<_> = crate::menu::build_menu(&state).iter().map(crate::menu::Node::to_json).collect();
        for item in &mut items {
            match item["id"].as_str() {
                Some("translate") => item["shortcut"] = "⌘⌘".into(),
                Some("cycle") => item["shortcut"] = "⌘⇧".into(),
                Some("cycle_back") => item["shortcut"] = "⌘⌃⇧".into(),
                _ => {}
            }
            // Submenus have no id.
            if let Some(icon) = item["id"].as_str().or(item["title"].as_str()).and_then(menu_icon) {
                item["icon"] = icon.into();
            }
        }
        if let Ok(data) = serde_json::to_vec(&items) {
            unsafe { keys_append_menu(menu, data.as_ptr(), data.len()) };
        }
    }

    /// The SF Symbol for a row of the main menu.
    fn menu_icon(row: &str) -> Option<&'static str> {
        Some(match row {
            "translate" => "translate",
            "cycle" => "arrow.right",
            "cycle_back" => "arrow.left",
            "Translation settings" => "slider.horizontal.3",
            "Words on screen" => "textformat.abc",
            "keyboard_settings" => "gearshape",
            "login" => "person.crop.circle",
            "hide_menu_bar" => "eye.slash",
            "quit" => "power",
            _ => return None,
        })
    }

    fn show_words(nodes: Vec<crate::menu::Node>) {
        let items: Vec<_> = nodes.iter().map(crate::menu::Node::to_json).collect();
        if let Ok(data) = serde_json::to_vec(&items) {
            unsafe { keys_show_words(data.as_ptr(), data.len()) };
        }
    }

    fn language_title(names: &serde_json::Value, lang: &str) -> String {
        let name = names["languages"].as_array().and_then(|all| all.iter().find(|l| l[0] == lang));
        name.map(|l| format!("{} {}", l[3].as_str().unwrap_or(""), l[1].as_str().unwrap_or(lang))).unwrap_or_else(|| lang.to_owned())
    }

    fn word_languages(engine: &ccez_keys_core::Engine) -> Vec<serde_json::Value> {
        let names = serde_json::from_str(include_str!("../../data/languages.json")).unwrap_or_default();
        engine
            .setting_strings("languages.learning".into())
            .into_iter()
            .filter(|lang| lang != "en")
            .map(|lang| serde_json::json!({"id": lang, "title": language_title(&names, &lang)}))
            .collect()
    }

    #[test]
    fn word_entry_preserves_learning_order_and_normalizes_accents() {
        let root = std::env::temp_dir().join(format!("keys-word-entry-{}", std::process::id()));
        let engine = ccez_keys_core::Engine::new(root.to_string_lossy().into_owned());
        engine.set_setting("languages.learning".into(), r#"["de","en","fr"]"#.into()).unwrap();
        let languages = word_languages(&engine);
        assert_eq!(languages, [serde_json::json!({"id":"de","title":"🇩🇪 German"}), serde_json::json!({"id":"fr","title":"🇫🇷 French"})]);
        let lang = languages[1]["id"].as_str().unwrap();
        assert!(engine.learn_phrase(lang.into(), "deux\nmots").is_none());
        assert_eq!(engine.learn_phrase(lang.into(), "e\u{301}touffe\u{301}").as_deref(), Some("étouffé"));
        assert_eq!(engine.learn_phrase(lang.into(), "étouffé").as_deref(), Some("étouffé"));
        let words = engine.learning_words();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].lang, "fr");
        assert_eq!(words[0].word, "étouffé");
        drop(engine);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The language of a word with one possible: nothing to ask.
    pub(crate) fn only_language(selected: &ccez_keys_core::SelectedWord) -> Option<&str> {
        // A phrase inferred from its first word alone needs confirmation.
        if selected.word.contains(' ') && selected.matches.is_empty() {
            return None;
        }
        let mut langs = selected.matches.iter().chain(&selected.unchecked);
        let lang = langs.next()?;
        langs.next().is_none().then_some(lang)
    }

    fn learn_selected(engine: &ccez_keys_core::Engine, text: String) {
        let selected = engine.selected_phrase(&text);
        match selected.as_ref().and_then(|s| Some(format!("{}\n{}", only_language(s)?, s.word))) {
            // Saving belongs to the main thread. Swift calls menu_action there.
            Some(arg) => unsafe { keys_learn_word(arg.as_ptr(), arg.len()) },
            None => show_words(selection_menu(selected)),
        }
    }

    #[test]
    fn a_word_with_one_language_is_saved_without_asking() {
        let word = |matches: &[&str], unchecked: &[&str]| ccez_keys_core::SelectedWord {
            word: "envergure".into(),
            matches: matches.iter().map(|l| l.to_string()).collect(),
            unchecked: unchecked.iter().map(|l| l.to_string()).collect(),
        };
        assert_eq!(only_language(&word(&["fr"], &[])), Some("fr"));
        assert_eq!(only_language(&word(&[], &["it"])), Some("it"));
        let mut phrase = word(&["fr"], &[]);
        phrase.word = "régimes de retraite".into();
        assert_eq!(only_language(&phrase), Some("fr"));
        std::mem::swap(&mut phrase.matches, &mut phrase.unchecked);
        assert_eq!(only_language(&phrase), None);
        assert!(selection_menu(Some(phrase)).iter().any(|node| matches!(
            node, crate::menu::Node::Action { arg: Some(arg), .. } if arg == "fr\nrégimes de retraite"
        )));
        for (matches, unchecked) in [(&["fr", "es"][..], &[][..]), (&["fr"], &["it"]), (&[], &["it", "ro"]), (&[], &[])] {
            assert_eq!(only_language(&word(matches, unchecked)), None);
        }
    }

    fn selection_menu(selected: Option<ccez_keys_core::SelectedWord>) -> Vec<crate::menu::Node> {
        use crate::menu::Node;
        let Some(selected) = selected else {
            return vec![Node::Info { title: "Select a word or short phrase".into() }];
        };
        let names: serde_json::Value = serde_json::from_str(include_str!("../../data/languages.json")).unwrap_or_default();
        let mut items = vec![Node::Info { title: selected.word.clone() }];
        for langs in [selected.matches, selected.unchecked] {
            if langs.is_empty() {
                continue;
            }
            items.push(Node::Sep);
            for lang in langs {
                let title = language_title(&names, &lang);
                items.push(Node::Action { id: "learn_word".into(), title, arg: Some(format!("{lang}\n{}", selected.word)) });
            }
        }
        if items.len() == 1 {
            items.push(Node::Info { title: "No match".into() });
        }
        items
    }

    fn save_word(app: &App, lang: &str, word: &str) -> bool {
        let Some(saved) = app.engine.learn_phrase(lang.into(), word) else {
            return false;
        };
        if saved.contains(' ') {
            let _ = app.phrases.face(&app.engine, lang, &saved);
        }
        app.preview.borrow_mut().redo();
        let engine = app.engine.clone();
        std::thread::spawn(move || {
            let _ = engine.sync_words("ccez-keys-mac".into());
        });
        wake_main();
        true
    }

    /// Saves without a question and names the word in the menu bar for a moment.
    fn save_and_show(app: &App, lang: &str, word: &str) -> bool {
        if !save_word(app, lang, word) {
            return false;
        }
        let names = serde_json::from_str(include_str!("../../data/languages.json")).unwrap_or_default();
        let title = language_title(&names, lang);
        let saved = format!("✓ {word} {}", title.split(' ').next().unwrap_or_default());
        unsafe { keys_word_saved(saved.as_ptr(), saved.len()) };
        true
    }

    /// Answers `keys mac status` and `keys mac add`.
    fn answer_request(app: &App) {
        let dir = dirs();
        let Some(request) = crate::control::take(&dir) else { return };
        let mut answer = serde_json::json!({
            "pid": std::process::id(),
            "version": crate::update::running(),
            "accessibility": ax::trusted(false),
            "translating": listening(app),
        });
        if let (Some(lang), Some(word)) = (request["lang"].as_str(), request["word"].as_str()) {
            answer["saved"] = save_and_show(app, lang, word).into();
        }
        crate::control::reply(&dir, &request, &answer);
    }

    // Resolve the draft locally, off the menu thread. Only save_entry changes status or syncs.
    extern "C" fn detect_entry(request: u64, word: *const c_char) {
        let Some(app) = APP_REF.with(|c| c.get()) else { return };
        let Ok(word) = unsafe { CStr::from_ptr(word) }.to_str() else { return };
        let text = word.to_owned();
        let engine = app.engine.clone();
        std::thread::spawn(move || {
            let candidates = engine.selected_phrase(&text).map(|s| serde_json::json!({"word": s.word, "matches": s.matches, "unchecked": s.unchecked}));
            let data = serde_json::to_vec(&candidates).unwrap_or_default();
            unsafe { keys_word_matches(request, data.as_ptr(), data.len()) };
        });
    }

    extern "C" fn save_entry(lang: *const c_char, word: *const c_char) -> bool {
        let Some(app) = APP_REF.with(|c| c.get()) else { return false };
        // Only Save supplies a language alongside the word.
        let Ok(lang) = unsafe { CStr::from_ptr(lang) }.to_str() else { return false };
        let Ok(word) = unsafe { CStr::from_ptr(word) }.to_str() else { return false };
        save_word(app, lang, word)
    }

    extern "C" fn menu_action(id: *const c_char, arg: *const c_char) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some(app) = APP_REF.with(|c| c.get()) else { return };
        if id.is_null() {
            return;
        }
        let Ok(id) = unsafe { CStr::from_ptr(id) }.to_str() else { return };
        let arg = if arg.is_null() { None } else { unsafe { CStr::from_ptr(arg) }.to_str().ok() };
        if id == "add_word" {
            if let Ok(data) = serde_json::to_vec(&word_languages(&app.engine)) {
                unsafe { keys_show_word_entry(data.as_ptr(), data.len(), detect_entry, save_entry) };
            }
            return;
        }
        if id == "selected_word" {
            // A Service provides a selection separately from the preview.
            // Apply secure input protection before it can become a saved phrase.
            if ax::secure_input() || app.ax_signal.0.lock().unwrap_or_else(|e| e.into_inner()).field.as_ref().is_some_and(|f| f.secure) {
                return;
            }
            let engine = app.engine.clone();
            let text = arg.unwrap_or_default().to_owned();
            std::thread::spawn(move || learn_selected(&engine, text));
            return;
        }
        if id == "learn_word" {
            let Some((lang, word)) = arg.and_then(|s| s.split_once('\n')) else { return };
            if !save_and_show(app, lang, word) {
                show_words(vec![crate::menu::Node::Info { title: "Couldn't save".into() }]);
            }
            return;
        }
        if id == "input_language" {
            let target = keys_presentation::keyboard_language(arg.unwrap_or_default());
            if *app.keyboard_language.borrow() != target {
                app.keyboard_language.replace(target);
                wake_main();
            }
            return;
        }
        match apply_action(mtm, app, id, arg) {
            Ok(true) => std::process::exit(0),
            Ok(false) => wake_main(),
            Err(_) => log("warn", "menu action unavailable"),
        }
    }

    fn missing_flags(app: &App) -> Vec<String> {
        let missing = app.worker.missing.lock().unwrap().clone();
        missing.iter().map(|l| app.flags.get(l).cloned().unwrap_or_else(|| l.clone())).collect()
    }

    fn menu_state(app: &App) -> crate::menu::MenuState {
        let p = app.prefs.borrow();
        let comeback = app.engine.setting("learning.comeback".into()).ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(2);
        let front = app.typing_in.borrow().clone().map(|(b, n)| {
            let q = quiet(app, &b);
            (b, n, q)
        });
        crate::menu::MenuState {
            listening: listening(app) && !app.front_quiet.load(Ordering::Relaxed),
            can_cycle: app.preview.borrow().can_cycle(&app.langs),
            shortcut: p.shortcut,
            shown: p.shown,
            readings: p.readings,
            selection: p.selection,
            speak: p.speak,
            words_on_screen: p.words_on_screen,
            words_comeback: comeback,
            words_break: p.words_break,
            words_langs: p.words_langs,
            words_typing: p.words_typing,
            words_video: p.words_video,
            words_hide_shots: p.words_hide_shots,
            lang_count: app.langs.len(),
            chat_swap: p.chat_swap,
            preview_moved: p.preview_position.is_some(),
            front,
            missing_flags: missing_flags(app),
            login_on: login_on(),
        }
    }

    /// Returns Ok(true) for Quit.
    fn apply_action(mtm: MainThreadMarker, app: &'static App, id: &str, arg: Option<&str>) -> Result<bool, String> {
        match id {
            "translate" => toggle_translation(mtm, app),
            "cycle" => cycle_language(app, Direction::Next),
            "cycle_back" => cycle_language(app, Direction::Previous),
            "shortcut" => {
                {
                    let mut p = app.prefs.borrow_mut();
                    p.shortcut = !p.shortcut;
                    p.save(&dirs());
                }
                end_session(app);
                app.preview.borrow_mut().reset(Instant::now());
                sync_front_app(app);
            }
            "readings" => {
                let mut p = app.prefs.borrow_mut();
                p.readings = !p.readings;
                p.save(&dirs());
                app.preview.borrow_mut().redo();
            }
            "selection" => {
                let mut p = app.prefs.borrow_mut();
                p.selection = !p.selection;
                p.save(&dirs());
                app.preview.borrow_mut().redo();
            }
            "speak" => {
                let mut p = app.prefs.borrow_mut();
                p.speak = !p.speak;
                crate::speak::set_on(p.speak);
                p.save(&dirs());
            }
            "words.typing" => {
                let mut p = app.prefs.borrow_mut();
                p.words_typing = !p.words_typing;
                p.save(&dirs());
            }
            "words.video" => {
                let mut p = app.prefs.borrow_mut();
                p.words_video = !p.words_video;
                p.save(&dirs());
            }
            "words.shots" => {
                let mut p = app.prefs.borrow_mut();
                p.words_hide_shots = !p.words_hide_shots;
                p.save(&dirs());
            }
            "chat_swap" => {
                let mut p = app.prefs.borrow_mut();
                p.chat_swap = !p.chat_swap;
                app.chat_swap_on.store(p.chat_swap, Ordering::Relaxed);
                p.save(&dirs());
            }
            "off_in" => {
                let bundle = arg.map(str::to_string).or_else(|| app.typing_in.borrow().as_ref().map(|(b, _)| b.clone()));
                if let Some(bundle) = bundle {
                    let was_quiet = quiet(app, &bundle);
                    let mut p = app.prefs.borrow_mut();
                    p.off.retain(|b| *b != bundle);
                    p.on.retain(|b| *b != bundle);
                    let now_off = !was_quiet;
                    if now_off && !QUIET.contains(&bundle.as_str()) {
                        p.off.push(bundle);
                    } else if !now_off && QUIET.contains(&bundle.as_str()) {
                        p.on.push(bundle);
                    }
                    p.save(&dirs());
                    drop(p);
                    sync_front_app(app);
                }
            }
            "languages" => {
                let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.Localization-Settings.extension").spawn();
            }
            "login" => {
                let on = !login_on();
                set_login(on);
                let mut p = app.prefs.borrow_mut();
                p.login = Some(on);
                p.save(&dirs());
            }
            "hide_menu_bar" => {
                {
                    let mut p = app.prefs.borrow_mut();
                    p.hide_menu_bar = true;
                    p.save(&dirs());
                }
                unsafe { keys_set_menu_bar_visible(0) };
            }
            "put_preview_back" => {
                {
                    let mut p = app.prefs.borrow_mut();
                    p.preview_position = None;
                    p.save(&dirs());
                }
                app.view.pin(None);
                ensure_ui_timer(app, needs_ui_timer(app));
            }
            "quit" => return Ok(true),
            _ if id.starts_with("shown=") => {
                let n: usize = id.trim_start_matches("shown=").parse().map_err(|_| format!("bad {id}"))?;
                app.prefs.borrow_mut().shown = n;
                app.prefs.borrow().save(&dirs());
                app.preview.borrow_mut().redo();
            }
            _ if id.starts_with("words.count=") => {
                let n: usize = id.trim_start_matches("words.count=").parse().map_err(|_| format!("bad {id}"))?;
                app.prefs.borrow_mut().words_on_screen = n;
                app.prefs.borrow().save(&dirs());
            }
            _ if id.starts_with("words.comeback=") => {
                let n: u64 = id.trim_start_matches("words.comeback=").parse().map_err(|_| format!("bad {id}"))?;
                let _ = app.engine.set_setting("learning.comeback".to_string(), n.to_string());
            }
            _ if id.starts_with("words.break=") => {
                let n: u64 = id.trim_start_matches("words.break=").parse().map_err(|_| format!("bad {id}"))?;
                app.prefs.borrow_mut().words_break = n;
                app.prefs.borrow().save(&dirs());
            }
            _ if id.starts_with("words.langs=") => {
                let n: usize = id.trim_start_matches("words.langs=").parse().map_err(|_| format!("bad {id}"))?;
                app.prefs.borrow_mut().words_langs = n;
                app.prefs.borrow().save(&dirs());
            }
            _ => return Err(format!("unknown action {id}")),
        }
        Ok(false)
    }

    fn needs_ui_timer(app: &App) -> bool {
        (app.awake.load(Ordering::Relaxed) && app.prefs.borrow().words_on_screen > 0)
            || app.floaters.has_activity()
            || app.view.is_shown()
            || app.view.card_open()
            || app.preview.borrow().is_waiting()
    }

    fn ensure_ui_timer(app: &'static App, need: bool) {
        let cur = app.ui_timer.take();
        if need {
            if let Some(t) = cur {
                app.ui_timer.set(Some(t));
                return;
            }
            let cb = RcBlock::new(move |_t: NonNull<NSTimer>| {
                if let Some(mtm) = MainThreadMarker::new() {
                    autoreleasepool(|_| drain_and_tick(mtm, app));
                }
            });
            let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.15, true, &cb) };
            app.ui_timer.set(Some(timer));
        } else if let Some(t) = cur {
            t.invalidate();
        }
    }

    fn close_card(app: &App) {
        app.meanings.cancel();
        app.card.take();
        app.view.close_card();
    }

    fn cycle_language(app: &App, direction: Direction) {
        if listening(app) && !app.front_quiet.load(Ordering::Relaxed) {
            app.ax_signal.0.lock().unwrap().pending_click = None;
            app.preview.borrow_mut().cycle(&app.langs, direction);
            close_card(app);
        }
    }

    fn drain_and_tick(mtm: MainThreadMarker, app: &'static App) {
        for gesture in app.gestures.try_iter() {
            match gesture {
                Gesture::Toggle => toggle_translation(mtm, app),
                Gesture::EndDraft => {
                    let (lock, wake) = &*app.ax_signal;
                    if lock.lock().unwrap().end_draft() {
                        wake.notify_one();
                    }
                }
                Gesture::CloseCard => {
                    // The tap disarmed Escape. A later click may already have opened another card.
                    if !app.view.card_open() {
                        close_card(app);
                    }
                }
                Gesture::Cycle(direction) => cycle_language(app, direction),
            }
        }
        let (field, replaced) = {
            let mut g = app.ax_signal.0.lock().unwrap();
            if g.shot_until.is_some() {
                let enabled = app.awake.load(Ordering::Relaxed) && !app.front_quiet.load(Ordering::Relaxed) && listening(app);
                if g.hold_frame(Instant::now(), enabled) {
                    // Keep the exact frame, even if a definition arrives.
                    return;
                }
                g.set_selection(None, &app.selecting);
                app.ax_signal.1.notify_one();
            }
            app.preview_element.set(g.element);
            (g.visible(), g.replaced.take().filter(|e| e.element == g.element && Some(e.pid) == g.front_pid))
        };
        if let Some(edit) = replaced.filter(|e| app.preview.borrow().sentence == e.source) {
            app.preview.borrow_mut().swapped_in(edit.translation);
            close_card(app);
            app.view.hide();
        }
        tick(mtm, app, field);
        ensure_ui_timer(app, needs_ui_timer(app));
    }

    fn come_back(dir: &std::path::Path) -> u64 {
        std::fs::read_to_string(dir.join("settings.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["learning.comeback"].as_u64()).unwrap_or(2)
    }

    fn set_come_back(dir: &std::path::Path, n: u64) -> Result<u64, String> {
        if !(1..=5).contains(&n) {
            return Err("words_comeback takes a whole number from 1 to 5".into());
        }
        let path = dir.join("settings.json");
        let mut v: serde_json::Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
        v["learning.comeback"] = serde_json::json!(n);
        let tmp = path.with_extension("tmp");
        let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(n)
    }

    /// `keys mac ...`: read and change every Keys Translate setting without a menu.
    fn prefs_command(args: &[String], dir: &std::path::Path) -> i32 {
        let fail = |e: String| {
            eprintln!("{e}");
            1
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Some(code) = crate::control::command(&args, dir, login_on, log) {
            return code;
        }
        match args.as_slice() {
            ["help" | "--help" | "-h"] => {
                println!("{}", crate::control::USAGE);
                0
            }
            ["schema"] => {
                println!("{}", crate::prefs::schema());
                0
            }
            ["get"] => {
                let p = crate::prefs::Prefs::load(dir);
                let mut v = p.values();
                v["words_comeback"] = serde_json::json!(come_back(dir));
                v["login"] = serde_json::json!(login_on());
                println!("{v}");
                0
            }
            ["get", key] => {
                let p = crate::prefs::Prefs::load(dir);
                let v = match *key {
                    "login" => serde_json::json!(login_on()),
                    "words_comeback" => serde_json::json!(come_back(dir)),
                    k => match p.get(k) {
                        Ok(v) => v,
                        Err(e) => return fail(e),
                    },
                };
                println!("{v}");
                0
            }
            ["set", key, raw] => {
                let value: serde_json::Value = serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_string()));
                match *key {
                    "login" => {
                        let Some(on) = value.as_bool() else { return fail("login takes true or false".into()) };
                        let mut p = crate::prefs::Prefs::load(dir);
                        p.login = Some(on);
                        p.save(dir);
                        if login_on() != on {
                            set_login(on);
                        }
                        let mut got = login_on();
                        for _ in 0..15 {
                            if got == on {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            got = login_on();
                        }
                        if got != on {
                            return fail("couldn't change Open at login".into());
                        }
                        println!("{got}");
                    }
                    "words_comeback" => {
                        let Some(n) = value.as_u64().filter(|n| (1..=5).contains(n)) else {
                            return fail("words_comeback takes a whole number from 1 to 5".into());
                        };
                        match set_come_back(dir, n) {
                            Ok(n) => println!("{n}"),
                            Err(e) => return fail(e),
                        }
                    }
                    k => {
                        let mut p = crate::prefs::Prefs::load(dir);
                        let v = match p.set(k, &value) {
                            Ok(v) => v,
                            Err(e) => return fail(e),
                        };
                        p.save(dir);
                        println!("{v}");
                    }
                }
                0
            }
            _ => {
                eprintln!("{}", crate::control::USAGE);
                2
            }
        }
    }

    fn poll_prefs(app: &'static App) {
        let dir = dirs();
        let raw = std::fs::read(crate::prefs::path(&dir)).unwrap_or_default();
        let changed = {
            let mut seen = app.prefs_raw.borrow_mut();
            if *seen == raw {
                false
            } else {
                *seen = raw;
                true
            }
        };
        if changed {
            let new = crate::prefs::Prefs::load(&dir);
            if *app.prefs.borrow() != new {
                apply_prefs(app, new);
                log("info", "prefs reloaded");
            }
        }
        let raw = std::fs::read(dir.join("settings.json")).unwrap_or_default();
        let changed = {
            let mut seen = app.settings_raw.borrow_mut();
            if *seen == raw {
                false
            } else {
                *seen = raw.clone();
                true
            }
        };
        if changed {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                let n = v["learning.comeback"].as_u64().unwrap_or(2);
                let current = app.engine.setting("learning.comeback".into()).ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(2);
                if n != current {
                    let _ = app.engine.set_setting("learning.comeback".into(), n.to_string());
                    *app.settings_raw.borrow_mut() = std::fs::read(dir.join("settings.json")).unwrap_or_default();
                    log("info", "prefs reloaded");
                }
            }
        }
    }

    fn apply_prefs(app: &'static App, new: crate::prefs::Prefs) {
        let old = app.prefs.replace(new.clone());
        if old.preview_position != new.preview_position {
            app.view.pin(new.preview_position);
        }
        if old.readings != new.readings || old.shown != new.shown || old.selection != new.selection {
            app.preview.borrow_mut().redo();
        }
        if old.speak != new.speak {
            crate::speak::set_on(new.speak);
        }
        if old.chat_swap != new.chat_swap {
            app.chat_swap_on.store(new.chat_swap, Ordering::Relaxed);
        }
        if old.hide_menu_bar != new.hide_menu_bar {
            unsafe { keys_set_menu_bar_visible((!new.hide_menu_bar) as u8) };
        }
        if old.login != new.login {
            if let Some(on) = new.login {
                if login_on() != on {
                    set_login(on);
                }
            }
        }
        if old.shortcut != new.shortcut {
            end_session(app);
            app.preview.borrow_mut().reset(Instant::now());
            sync_front_app(app);
        } else if old.paused != new.paused {
            if new.paused {
                app.card.take();
                app.view.dismiss();
            } else {
                app.ax_signal.0.lock().unwrap().update(None, 0);
                app.preview.borrow_mut().activate(Instant::now());
            }
        }
        if old.paused != new.paused || old.shortcut != new.shortcut {
            sync_listening(app);
        }
        if old.off != new.off || old.on != new.on {
            sync_front_app(app);
        }
        wake_main();
    }

    fn start_observers(app: &'static App) {
        // Poll the settings file so an agent's `keys mac set` applies without a restart.
        let watch = RcBlock::new(move |_t: NonNull<NSTimer>| {
            if MainThreadMarker::new().is_some() {
                autoreleasepool(|_| {
                    poll_prefs(app);
                    answer_request(app);
                });
            }
        });
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.5, true, &watch) };
        app.prefs_timer.set(Some(timer));

        // Global monitors exclude our panels. A click on the preview,
        // including a different word, also dismisses the old card.
        let down_mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
        let local = RcBlock::new(move |event: NonNull<NSEvent>| {
            let window = unsafe { event.as_ref() }.windowNumber();
            if !app.view.is_preview_window(window) {
                app.ax_signal.0.lock().unwrap().pending_click = None;
            }
            if !app.selecting.load(Ordering::Acquire) && app.view.clicked_outside_card(window) {
                close_card(app);
            }
            event.as_ptr()
        });
        let token = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(down_mask, &local) };
        std::mem::forget((token, local));

        // Read focus on both sides of the click. Editors can commit on mouse-up.
        let clicks = RcBlock::new(move |event: NonNull<NSEvent>| {
            if app.selecting.load(Ordering::Acquire) {
                return;
            }
            let Some(mtm) = MainThreadMarker::new() else { return };
            let event = unsafe { event.as_ref() };
            let down = matches!(event.r#type(), NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown);
            if down {
                app.ax_signal.0.lock().unwrap().pending_click = None;
                if app.view.card_open() {
                    close_card(app);
                }
            }
            if !app.awake.load(Ordering::Relaxed) || app.ax_paused.load(Ordering::Relaxed) || app.front_quiet.load(Ordering::Relaxed) {
                return;
            }
            let point = down.then(|| {
                let pos = event.locationInWindow();
                NSScreen::screens(mtm).firstObject().map(|s| (pos.x, s.frame().size.height - pos.y))
            }).flatten();
            let (lock, cvar) = &*app.ax_signal;
            let dismiss = {
                let mut g = lock.lock().unwrap();
                g.dirty = true;
                point.is_some_and(|(x, y)| g.mouse_down(x, y))
            };
            cvar.notify_one();
            if dismiss {
                app.card.take();
                app.view.dismiss();
                wake_main();
            }
        });
        let mask = down_mask | NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp | NSEventMask::OtherMouseUp;
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &clicks);
        std::mem::forget((token, clicks));

        let nc = NSWorkspace::sharedWorkspace().notificationCenter();
        type WorkspaceObserver = Box<dyn Fn(MainThreadMarker, &NSNotification)>;
        let observe_ws = |name: &NSNotificationName, f: WorkspaceObserver| {
            let block = RcBlock::new(move |n: NonNull<NSNotification>| {
                if let Some(mtm) = MainThreadMarker::new() {
                    autoreleasepool(|_| f(mtm, unsafe { n.as_ref() }));
                }
            });
            let tok = unsafe { nc.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
            std::mem::forget((tok, block));
        };

        observe_ws(
            unsafe { NSWorkspaceDidActivateApplicationNotification },
            Box::new(move |mtm, _n| {
                sync_front_app(app);
                drain_and_tick(mtm, app);
            }),
        );

        let bundle_of = |n: &NSNotification| -> Option<String> {
            n.userInfo()?
                .objectForKey(unsafe { NSWorkspaceApplicationKey })?
                .downcast::<NSRunningApplication>()
                .ok()?
                .bundleIdentifier()
                .map(|b| b.to_string())
        };

        observe_ws(
            unsafe { NSWorkspaceDidLaunchApplicationNotification },
            Box::new(move |mtm, n| {
                let Some(b) = bundle_of(n) else { return };
                if b == "com.apple.screencaptureui" {
                    crate::float::set_capturing_ui(true);
                    drain_and_tick(mtm, app);
                }
            }),
        );

        observe_ws(
            unsafe { NSWorkspaceDidTerminateApplicationNotification },
            Box::new(move |mtm, n| {
                let Some(b) = bundle_of(n) else { return };
                if b == "uk.ccez.shot" {
                    finish_selection(mtm, app);
                }
                if b == "com.apple.screencaptureui" {
                    crate::float::set_capturing_ui(false);
                    drain_and_tick(mtm, app);
                }
            }),
        );

        observe_ws(
            unsafe { NSWorkspaceScreensDidSleepNotification },
            Box::new(move |mtm, _n| {
                app.awake.store(false, Ordering::Relaxed);
                let (lock, cvar) = &*app.ax_signal;
                lock.lock().unwrap().dirty = true;
                cvar.notify_all();
                drain_and_tick(mtm, app);
            }),
        );

        observe_ws(
            unsafe { NSWorkspaceScreensDidWakeNotification },
            Box::new(move |mtm, _n| {
                app.awake.store(true, Ordering::Relaxed);
                let (lock, cvar) = &*app.ax_signal;
                lock.lock().unwrap().dirty = true;
                cvar.notify_all();
                drain_and_tick(mtm, app);
            }),
        );

        let dnc = NSDistributedNotificationCenter::defaultCenter();
        // The Shot process runs all day. Only its selection owns input.
        // Bound the hold in case a cancellation or termination is missed.
        for (name, began) in [("uk.ccez.shot.selectionBegan", true), ("uk.ccez.shot.selectionEnded", false)] {
            let n = NSString::from_str(name);
            let block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if began {
                    set_selection(app, Some(Instant::now() + Duration::from_secs(120)));
                } else {
                    finish_selection(mtm, app);
                }
            });
            let tok = unsafe { dnc.addObserverForName_object_queue_usingBlock(Some(&n), None, None, &block) };
            std::mem::forget((tok, block));
        }
        for (name, woke) in [("com.apple.screenIsLocked", false), ("com.apple.screenIsUnlocked", true)] {
            let n = NSString::from_str(name);
            let block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                app.awake.store(woke, Ordering::Relaxed);
                let (lock, cvar) = &*app.ax_signal;
                lock.lock().unwrap().dirty = true;
                cvar.notify_all();
                if let Some(mtm) = MainThreadMarker::new() {
                    autoreleasepool(|_| drain_and_tick(mtm, app));
                }
            });
            let tok = unsafe { dnc.addObserverForName_object_queue_usingBlock(Some(&n), None, None, &block) };
            std::mem::forget((tok, block));
        }
    }

    fn launcher() -> Option<auto_launch::AutoLaunch> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?.to_string_lossy().into_owned();
        auto_launch::AutoLaunchBuilder::new().set_app_name("Keys Translate").set_app_path(&bundle).set_macos_launch_mode(auto_launch::MacOSLaunchMode::SMAppService).build().ok()
    }

    fn login_on() -> bool {
        if launcher().and_then(|l| l.is_enabled().ok()).unwrap_or(false) {
            return true;
        }
        // SMAppService status can read false from a direct helper invocation;
        // fall back to the registered login item's path.
        let bundle = std::env::current_exe().ok().and_then(|e| e.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).map(|p| p.to_string_lossy().into_owned()));
        let Some(bundle) = bundle else { return false };
        let out = std::process::Command::new("osascript").args(["-e", "tell application \"System Events\" to get the path of every login item"]).output();
        out.ok().filter(|o| o.status.success()).is_some_and(|o| String::from_utf8_lossy(&o.stdout).split(',').any(|p| p.trim() == bundle))
    }

    fn set_login(on: bool) {
        if let Some(l) = launcher() {
            let r = if on { l.enable() } else { l.disable() };
            if let Err(e) = r {
                log("warn", &format!("login: {e}"));
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    pc::run();
}
