//! The menu's choices, kept in ~/Library/Application Support/ccez-keys/mac.json.

use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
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
    /// A pending Open at login change from `keys mac set login`, applied by the app.
    pub login: Option<bool>,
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
    /// Where the owner dragged the preview to: its top-left in points from the
    /// top-left of the main screen. None: it follows the typed text.
    pub preview_position: Option<(f64, f64)>,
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
            login: None,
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
            preview_position: None,
        }
    }
}

pub fn path(dir: &std::path::Path) -> PathBuf {
    dir.join(if cfg!(target_os = "macos") { "mac.json" } else { "desktop.json" })
}

/// Every setting an agent can read or change with `keys mac`.
pub fn schema() -> String {
    let defs = json!([
        {"key": "shown", "kind": "int", "values": [0, 1, 2, 4, 6, 8], "default": 1, "about": "How many languages the preview shows at once (0: all)."},
        {"key": "readings", "kind": "bool", "default": true, "about": "Furigana and pinyin over Japanese and Chinese."},
        {"key": "off", "kind": "strings", "default": [], "about": "Apps turned off, as bundle identifiers."},
        {"key": "on", "kind": "strings", "default": [], "about": "Quiet-by-default apps turned back on, as bundle identifiers."},
        {"key": "paused", "kind": "bool", "default": false, "about": "Translate as I type is off."},
        {"key": "shortcut", "kind": "bool", "default": false, "about": "Only translate after double-tap Command."},
        {"key": "selection", "kind": "bool", "default": true, "about": "Preview selected text too."},
        {"key": "speak", "kind": "bool", "default": true, "about": "Pronounce words on left-click."},
        {"key": "chat_swap", "kind": "bool", "default": true, "about": "Option-Return translates in place."},
        {"key": "hide_menu_bar", "kind": "bool", "default": false, "about": "Hide the Keys Translate menu bar icon. Previews, shortcuts and Services stay on."},
        {"key": "preview_position", "kind": "array", "default": null, "about": "Where the preview was dragged to: [x, y] in points from the top-left of the main screen, or null to sit by the text."},
        {"key": "words_on_screen", "kind": "int", "min": 0, "max": 12, "default": 0, "about": "Learning words on screen at once (0: off)."},
        {"key": "words_break", "kind": "int", "min": 0, "max": 86400, "default": 0, "about": "Seconds to pause after the screen words are cleared (0: off)."},
        {"key": "words_langs", "kind": "int", "min": 0, "max": 24, "default": 0, "about": "Screen words come from the first N learning languages (0: all)."},
        {"key": "words_typing", "kind": "bool", "default": true, "about": "Keep screen words while typing."},
        {"key": "words_video", "kind": "bool", "default": true, "about": "Keep screen words while a video plays."},
        {"key": "words_hide_shots", "kind": "bool", "default": true, "about": "Keep screen words out of screenshots."},
        {"key": "words_comeback", "kind": "int", "min": 1, "max": 5, "default": 2, "about": "Minutes until a word answered Again comes back."},
        {"key": "login", "kind": "bool", "default": true, "about": "Open Keys Translate at login."}
    ]);
    serde_json::to_string_pretty(&defs).unwrap_or_default()
}

impl Prefs {
    /// Every preference as JSON, without the internal login-set flag.
    pub fn values(&self) -> Value {
        json!({
            "shown": self.shown,
            "readings": self.readings,
            "off": self.off,
            "on": self.on,
            "paused": self.paused,
            "shortcut": self.shortcut,
            "selection": self.selection,
            "speak": self.speak,
            "words_on_screen": self.words_on_screen,
            "words_break": self.words_break,
            "words_langs": self.words_langs,
            "words_typing": self.words_typing,
            "words_video": self.words_video,
            "words_hide_shots": self.words_hide_shots,
            "chat_swap": self.chat_swap,
            "hide_menu_bar": self.hide_menu_bar,
            "preview_position": self.preview_position.map(|(x, y)| json!([x, y]))
        })
    }

    pub fn get(&self, key: &str) -> Result<Value, String> {
        self.values().get(key).cloned().ok_or_else(|| format!("no setting called {key}; `keys mac schema` lists them"))
    }

    /// Validate and set one preference; returns its stored value as JSON.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<Value, String> {
        let bool_value = |key: &str| value.as_bool().ok_or_else(|| format!("{key} takes true or false"));
        let int_value = |key: &str, min: i64, max: i64| -> Result<i64, String> {
            let n = value.as_i64().ok_or_else(|| format!("{key} takes a whole number from {min} to {max}"))?;
            if !(min..=max).contains(&n) {
                return Err(format!("{key} takes a whole number from {min} to {max}"));
            }
            Ok(n)
        };
        match key {
            "shown" => {
                let n = int_value(key, 0, 8)?;
                if !matches!(n, 0 | 1 | 2 | 4 | 6 | 8) {
                    return Err("shown takes one of 0, 1, 2, 4, 6, 8".into());
                }
                self.shown = n as usize;
            }
            "readings" => self.readings = bool_value(key)?,
            "off" | "on" => {
                let list = value.as_array().ok_or_else(|| format!("{key} takes a list of app bundle identifiers"))?;
                if !list.iter().all(Value::is_string) {
                    return Err(format!("{key} takes a list of app bundle identifiers"));
                }
                let items: Vec<String> = list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
                if key == "off" {
                    self.off = items;
                } else {
                    self.on = items;
                }
            }
            "paused" => self.paused = bool_value(key)?,
            "shortcut" => self.shortcut = bool_value(key)?,
            "selection" => self.selection = bool_value(key)?,
            "speak" => self.speak = bool_value(key)?,
            "words_on_screen" => self.words_on_screen = int_value(key, 0, 12)? as usize,
            "words_break" => self.words_break = int_value(key, 0, 86400)? as u64,
            "words_langs" => self.words_langs = int_value(key, 0, 24)? as usize,
            "words_typing" => self.words_typing = bool_value(key)?,
            "words_video" => self.words_video = bool_value(key)?,
            "words_hide_shots" => self.words_hide_shots = bool_value(key)?,
            "chat_swap" => self.chat_swap = bool_value(key)?,
            "hide_menu_bar" => self.hide_menu_bar = bool_value(key)?,
            "preview_position" => {
                if value.is_null() {
                    self.preview_position = None;
                } else {
                    let pair = value.as_array().filter(|a| a.len() == 2).and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)));
                    let Some((x, y)) = pair.filter(|(x, y)| x.is_finite() && y.is_finite()) else {
                        return Err("preview_position takes [x, y] in points, or null".into());
                    };
                    self.preview_position = Some((x, y));
                }
            }
            _ => return Err(format!("no setting called {key}; `keys mac schema` lists them")),
        }
        self.get(key)
    }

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
            login: v.get("login").and_then(Value::as_bool),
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
            preview_position: v["preview_position"].as_array().filter(|a| a.len() == 2).and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?))),
        }
    }

    pub fn save(&self, dir: &std::path::Path) {
        let v = serde_json::json!({"shown": self.shown, "readings": self.readings, "off": self.off, "on": self.on, "paused": self.paused, "shortcut": self.shortcut, "login_set": self.login_set, "login": self.login, "selection": self.selection, "speak": self.speak, "words_on_screen": self.words_on_screen, "words_break": self.words_break, "words_langs": self.words_langs, "words_typing": self.words_typing, "words_video": self.words_video, "words_hide_shots": self.words_hide_shots, "chat_swap": self.chat_swap, "hide_menu_bar": self.hide_menu_bar, "preview_position": self.preview_position.map(|(x, y)| json!([x, y]))});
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

    #[test]
    fn agent_prefs_validate_and_round_trip() {
        let mut p = Prefs::default();
        assert_eq!(p.set("hide_menu_bar", &json!(true)).unwrap(), json!(true));
        assert_eq!(p.get("hide_menu_bar").unwrap(), json!(true));
        assert!(p.set("shown", &json!(3)).is_err());
        assert_eq!(p.set("shown", &json!(0)).unwrap(), json!(0));
        assert_eq!(p.set("shown", &json!(1)).unwrap(), json!(1));
        assert_eq!(p.set("off", &json!(["com.example.app"])).unwrap(), json!(["com.example.app"]));
        assert!(p.set("off", &json!([1])).is_err());
        assert!(p.set("words_comeback", &json!(2)).is_err());
        assert!(p.set("readings", &json!("yes")).is_err());
        let schema: Value = serde_json::from_str(&schema()).unwrap();
        for d in schema.as_array().unwrap() {
            let key = d["key"].as_str().unwrap();
            if !matches!(key, "login" | "words_comeback") {
                assert!(p.get(key).is_ok(), "schema key {key} is missing from values");
            }
        }
    }
}
