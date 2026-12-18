//! The menu's choices, kept in ~/Library/Application Support/ccez-keys/mac.json.

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Prefs {
    /// How many languages the preview shows (0: all of them).
    pub shown: usize,
    /// Furigana and pinyin over Japanese and Chinese.
    pub readings: bool,
    /// Apps turned off from the menu, beyond the quiet ones by default.
    pub off: Vec<String>,
    /// Quiet-by-default apps turned back on.
    pub on: Vec<String>,
    /// "Translate as I type" off: no preview while typing or for a
    /// selection, and the typed field isn't read. Words on screen and ⌥⏎ have
    /// their own switches.
    pub paused: bool,
    /// "Only after ⌘⌘": nothing is read or shown until ⌘ is tapped twice,
    /// then preview while typing until the next ⌘⌘ or app change.
    pub shortcut: bool,
    /// "Open at login" was set on the first start (on, as decided); after
    /// that it's the owner's, from the menu.
    pub login_set: bool,
    /// Selected text gets a preview too.
    pub selection: bool,
    /// Speech for left-clicks in the preview and grades on screen words.
    pub speak: bool,
    /// Learning words on screen at once, where no window is (0: none, the
    /// default since 2026-12-04: the owner wants them off unless asked for).
    pub words_on_screen: usize,
    /// Once every word on screen is answered, none come for this long
    /// (seconds; 0: off, a word answered is replaced at once).
    pub words_break: u64,
    /// How many of the learning languages (in the owner's order) those words come from (0: all).
    pub words_langs: usize,
    /// Words come while keys are being typed, and while a video plays.
    pub words_typing: bool,
    pub words_video: bool,
    /// Words leave for screenshots (and stay out of captures).
    pub words_hide_shots: bool,
    /// ⌥⏎ translates in place into the first learning language. Retain the original preference key.
    pub chat_swap: bool,
    /// Hide the menu bar status item. Translation, shortcuts and Services stay on.
    pub hide_menu_bar: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            shown: if cfg!(target_os = "macos") { 1 } else { 6 },
            readings: true,
            off: vec![],
            on: vec![],
            paused: false,
            shortcut: false,
            login_set: false,
            selection: true,
            speak: true,
            words_on_screen: 0,
            words_break: 0,
            words_langs: 0,
            words_typing: true,
            words_video: true,
            words_hide_shots: true,
            chat_swap: true,
            hide_menu_bar: false,
        }
    }
}

pub fn path(dir: &std::path::Path) -> PathBuf {
    dir.join(if cfg!(target_os = "macos") { "mac.json" } else { "desktop.json" })
}

impl Prefs {
    #[cfg(target_os = "macos")]
    pub fn listening(&self, summoned: bool) -> bool {
        !self.paused && (!self.shortcut || summoned)
    }

    /// Automatic mode remembers a pause across apps and restarts. In
    /// shortcut mode only the foreground session changes.
    #[cfg(target_os = "macos")]
    pub fn toggle_translation(&mut self, summoned: bool) -> bool {
        let enabled = !self.listening(summoned);
        self.paused = !self.shortcut && !enabled;
        enabled
    }

    pub fn load(dir: &std::path::Path) -> Prefs {
        let d = Prefs::default();
        let Ok(t) = std::fs::read_to_string(path(dir)) else {
            return d;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
            return d;
        };
        let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        Prefs {
            shown: v["shown"].as_u64().map(|n| n as usize).unwrap_or(d.shown),
            readings: v["readings"].as_bool().unwrap_or(d.readings),
            off: list("off"),
            on: list("on"),
            paused: v["paused"].as_bool().unwrap_or(false),
            shortcut: v["shortcut"].as_bool().unwrap_or(d.shortcut),
            login_set: v["login_set"].as_bool().unwrap_or(false),
            selection: v["selection"].as_bool().unwrap_or(d.selection),
            speak: v["speak"].as_bool().unwrap_or(d.speak),
            words_on_screen: v["words_on_screen"].as_u64().map(|n| n as usize).unwrap_or(if v["idle_words"].as_bool() == Some(false) { 0 } else { d.words_on_screen }),
            words_break: v["words_break"].as_u64().unwrap_or(d.words_break),
            words_langs: v["words_langs"].as_u64().map(|n| n as usize).unwrap_or(d.words_langs),
            words_typing: v["words_typing"].as_bool().unwrap_or(d.words_typing),
            words_video: v["words_video"].as_bool().unwrap_or(d.words_video),
            words_hide_shots: v["words_hide_shots"].as_bool().unwrap_or(d.words_hide_shots),
            chat_swap: v["chat_swap"].as_bool().unwrap_or(d.chat_swap),
            hide_menu_bar: v["hide_menu_bar"].as_bool().unwrap_or(d.hide_menu_bar),
        }
    }

    pub fn save(&self, dir: &std::path::Path) {
        let v = serde_json::json!({"shown": self.shown, "readings": self.readings, "off": self.off, "on": self.on, "paused": self.paused, "shortcut": self.shortcut, "login_set": self.login_set, "selection": self.selection, "speak": self.speak, "words_on_screen": self.words_on_screen, "words_break": self.words_break, "words_langs": self.words_langs, "words_typing": self.words_typing, "words_video": self.words_video, "words_hide_shots": self.words_hide_shots, "chat_swap": self.chat_swap, "hide_menu_bar": self.hide_menu_bar});
        let tmp = path(dir).with_extension("tmp");
        if std::fs::write(&tmp, v.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, path(dir));
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn retire_automatic_copy_without_changing_pronunciation() {
        let dir = std::env::temp_dir().join(format!("keys-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir), r#"{"copy_click":true,"speak":false}"#).unwrap();
        let p = Prefs::load(&dir);
        assert!(!p.speak);
        p.save(&dir);
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path(&dir)).unwrap()).unwrap();
        assert!(saved.get("copy_click").is_none());
        assert_eq!(saved["speak"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn new_and_legacy_preferences_start_automatically_and_remember_a_pause() {
        let dir = std::env::temp_dir().join(format!("keys-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Prefs::default().listening(false));
        std::fs::write(path(&dir), r#"{"shown":1,"paused":false}"#).unwrap();
        let mut p = Prefs::load(&dir);
        assert!(p.listening(false));
        assert!(!p.toggle_translation(false));
        p.save(&dir);
        let mut p = Prefs::load(&dir);
        assert!(!p.listening(false));
        assert!(p.toggle_translation(false));
        assert!(p.listening(false));
        p.shortcut = true;
        p.save(&dir);
        let mut p = Prefs::load(&dir);
        assert!(!p.listening(false));
        assert!(p.toggle_translation(false));
        assert!(p.listening(true));
        assert!(!p.listening(false));
        assert!(!p.toggle_translation(true));
        assert!(!p.paused);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hide_menu_bar_defaults_off_and_remembers_true() {
        let dir = std::env::temp_dir().join(format!("keys-menu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!Prefs::default().hide_menu_bar);
        let mut p = Prefs::default();
        p.hide_menu_bar = true;
        p.save(&dir);
        assert!(Prefs::load(&dir).hide_menu_bar);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
