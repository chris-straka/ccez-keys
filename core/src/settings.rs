//! Every setting, in one table: the keyboard's settings panel and the
//! `keys` CLI both read it, so a new setting shows up in both.

use serde_json::{Map, Value, json};

pub enum Kind {
    Bool,
    /// One language code.
    Lang,
    Int { min: i64, max: i64 },
    /// Language codes, in order.
    Langs,
    /// Plain strings (app package names).
    List,
    /// One string (a server address).
    Text,
}

pub struct Def {
    pub key: &'static str,
    pub kind: Kind,
    pub default: fn() -> Value,
    /// For people and agents reading `keys schema`.
    pub about: &'static str,
}

pub const CHAT_APPS: &[&str] = &[
    "com.google.android.apps.messaging",
    "com.samsung.android.messaging",
    "com.enflick.android.TextNow",
    "com.discord",
    "org.telegram.messenger",
    "com.tencent.mm",
    "com.whatsapp",
    "com.facebook.orca",
    "com.instagram.android",
    "com.facebook.katana",
    "com.instagram.barcelona",
    "jp.naver.line.android",
    "org.thoughtcrime.securesms",
];

pub const DEFS: &[Def] = &[
    Def { key: "buttons.clipboard", kind: Kind::Bool, default: || json!(true), about: "Paste on the left of the suggestion row. Hold for clipboard history." },
    Def { key: "buttons.face", kind: Kind::Bool, default: || json!(true), about: "The face key (emoji and kaomoji)." },
    Def { key: "buttons.camera", kind: Kind::Bool, default: || json!(true), about: "Camera text: read a sign, a menu or a screenshot." },
    Def { key: "buttons.mic", kind: Kind::Bool, default: || json!(true), about: "Tap the mic to dictate. Hold for Settings. Swipe the suggestions and hold the plain mic for Whisper." },
    Def { key: "dictation.cohere", kind: Kind::Bool, default: || json!(true), about: "Prefer offline Cohere Transcribe 2 Nano. Download once on an unmetered connection." },
    Def { key: "dictation.auto_send", kind: Kind::Int { min: 0, max: 2 }, default: || json!(0), about: "Send dictation in empty message fields with a Send action. 0 inserts only, 1 waits three seconds after a pause, 2 sends on a pause." },
    Def { key: "typing.autocorrect", kind: Kind::Bool, default: || json!(true), about: "Correct the word on space." },
    Def { key: "typing.capitals", kind: Kind::Bool, default: || json!(true), about: "Capital at the start of a sentence." },
    Def { key: "typing.double_space_period", kind: Kind::Bool, default: || json!(true), about: "Two spaces type a period." },
    Def { key: "typing.vibrate", kind: Kind::Bool, default: || json!(true), about: "Vibrate on each key." },
    Def { key: "typing.sound", kind: Kind::Bool, default: || json!(false), about: "Click on each key." },
    Def { key: "typing.telex", kind: Kind::Bool, default: || json!(true), about: "Vietnamese with Telex: aa → â, ow → ơ, dd → đ, s/f/r/x/j after the vowels for the tone." },
    Def { key: "typing.swipe", kind: Kind::Bool, default: || json!(false), about: "Swipe across the letters to type a word." },
    Def { key: "typing.numbers", kind: Kind::Bool, default: || json!(false), about: "A row of digits over the letters." },
    Def { key: "keyboard.height", kind: Kind::Int { min: 80, max: 130 }, default: || json!(100), about: "Key height, percent." },
    Def {
        key: "languages.default",
        kind: Kind::Lang,
        default: || json!("en"),
        about: "The language meanings and translations come in (as ccez-tube's Default language). Typed in too.",
    },
    Def {
        key: "languages.learning",
        kind: Kind::Langs,
        // The owner's order in ccez-tube (2026-11-08).
        default: || json!(["fr", "de", "es", "zh", "ja", "ko", "pt", "ar", "hi", "ru", "pl", "id", "tr", "it", "no", "cs", "el", "fa", "th", "vi", "ro", "bg", "hu", "hy"]),
        about: "Languages being learned, most wanted first: the learning strip's order. Each one with a layout is typed in too.",
    },
    Def { key: "learning.strip", kind: Kind::Bool, default: || json!(true), about: "The learning strip: what you type, in a language you're learning." },
    Def { key: "learning.strip_hidden", kind: Kind::Langs, default: || json!([]), about: "Learning languages the strip's previews leave out (empty: all of them)." },
    Def { key: "learning.strip_focus", kind: Kind::Bool, default: || json!(true), about: "Show only the first visible preview language, even when every word is known. Swipe to switch for this sentence." },
    Def { key: "learning.dim_known", kind: Kind::Bool, default: || json!(false), about: "Dim known words in the Android preview." },
    Def { key: "learning.copy_click", kind: Kind::Bool, default: || json!(true), about: "A word tapped in the strip is copied too (as the Mac's preview does). Never in a password or no-learning field." },
    Def { key: "learning.screen", kind: Kind::Int { min: 0, max: 12 }, default: || json!(4), about: "Learning words on screen over other apps (0: off). Needs Display over other apps and the accessibility service." },
    Def { key: "learning.screen_langs", kind: Kind::Int { min: 0, max: 24 }, default: || json!(0), about: "How many of the learning languages (in your order) screen words come from (0: all)." },
    Def { key: "learning.screen_typing", kind: Kind::Bool, default: || json!(true), about: "Screen words stay up while the keyboard is up." },
    Def { key: "learning.screen_video", kind: Kind::Bool, default: || json!(true), about: "Screen words stay up while a video plays full screen." },
    Def { key: "learning.screen_hide_shots", kind: Kind::Bool, default: || json!(true), about: "Screen words stay out of screenshots and screen recordings (off: they show, to share them)." },
    Def { key: "learning.comeback", kind: Kind::Int { min: 1, max: 5 }, default: || json!(2), about: "Minutes until a word comes back after Again (a new word's first Good stays 10 min, and FSRS's later intervals are unchanged)." },
    Def {
        key: "words.server",
        kind: Kind::Text,
        default: || json!(""),
        about: "Empty keeps vocabulary and reviews local. With a server set, paired Android keyboards use Connect. Unpaired clients use this address directly.",
    },
    // The AI is a chat-completions server: its address and model are
    // settings, so another model is a settings change (owner, 2026-11-16:
    // DeepSeek V4.1 Flash). The key is set with `keys ai-key` on the Mac.
    Def { key: "ai.url", kind: Kind::Text, default: || json!("https://api.deepseek.com"), about: "The AI's server (OpenAI-style chat completions). The key is set with `keys ai-key` on the Mac, or pasted in Settings." },
    Def { key: "ai.model", kind: Kind::Text, default: || json!("deepseek-flash"), about: "The AI's model on that server." },
    Def { key: "ai.tips", kind: Kind::Bool, default: || json!(true), about: "Corrections while typing in a language being learned (needs the AI key)." },
    Def { key: "apps.polite", kind: Kind::List, default: || json!([]), about: "Apps where the strip's translation is polite (tu→vous, だ→です); elsewhere casual. Hold 🔊 to switch." },
    Def { key: "learning.refine", kind: Kind::Bool, default: || json!(true), about: "When typing pauses, the AI rewords the strip's translation (needs the AI key)." },
    Def {
        key: "updates.server",
        kind: Kind::Text,
        default: || json!(""),
        about: "The owner's update service (it installs new releases over adb when the keyboard is closed). Empty: none.",
    },
    Def { key: "updates.self", kind: Kind::Bool, default: || json!(false), about: "The keyboard installs releases itself (Android's Play Protect may ask each time)." },
    Def { key: "apps.chat", kind: Kind::List, default: || json!(CHAT_APPS), about: "Apps where a message can suggest a matching kaomoji." },
];

pub fn def(key: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.key == key)
}

pub struct Settings {
    pub values: Map<String, Value>,
}

impl Settings {
    pub fn from_json(text: &str) -> Self {
        let saved: Map<String, Value> = serde_json::from_str(text).unwrap_or_default();
        let mut values = Map::new();
        for d in DEFS {
            let v = saved.get(d.key).filter(|v| check(d, v).is_ok()).cloned().unwrap_or_else(d.default);
            values.insert(d.key.into(), v);
        }
        Settings { values }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn bool(&self, key: &str) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn strings(&self, key: &str) -> Vec<String> {
        self.get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default()
    }

    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        let d = def(key).ok_or_else(|| format!("no setting called {key}; `keys schema` lists them"))?;
        check(d, &value)?;
        self.values.insert(key.into(), value);
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.values).unwrap_or_default()
    }
}

fn is_lang(s: &str) -> bool {
    (2..=3).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase())
}

fn check(d: &Def, v: &Value) -> Result<(), String> {
    let ok = match d.kind {
        Kind::Bool => v.is_boolean(),
        Kind::Lang => v.as_str().is_some_and(is_lang),
        Kind::Int { min, max } => v.as_i64().is_some_and(|n| (min..=max).contains(&n)),
        Kind::Langs => v.as_array().is_some_and(|a| a.iter().all(|x| x.as_str().is_some_and(is_lang))),
        Kind::List => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
        Kind::Text => v.is_string(),
    };
    if ok {
        Ok(())
    } else {
        Err(match d.kind {
            Kind::Bool => format!("{} takes true or false", d.key),
            Kind::Lang => format!("{} takes a language code, like \"fr\"", d.key),
            Kind::Int { min, max } => format!("{} takes a number from {min} to {max}", d.key),
            Kind::Langs => format!("{} takes a list of language codes, like [\"fr\",\"ja\"]", d.key),
            Kind::List => format!("{} takes a list of strings", d.key),
            Kind::Text => format!("{} takes a string", d.key),
        })
    }
}

pub fn schema() -> String {
    let v: Vec<Value> = DEFS
        .iter()
        .map(|d| {
            let kind = match d.kind {
                Kind::Bool => json!("bool"),
                Kind::Lang => json!("language"),
                Kind::Int { min, max } => json!({"int": [min, max]}),
                Kind::Langs => json!("languages"),
                Kind::List => json!("strings"),
                Kind::Text => json!("string"),
            };
            json!({"key": d.key, "kind": kind, "default": (d.default)(), "about": d.about})
        })
        .collect();
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_previews_default_to_one_language_with_known_words_bright() {
        for input in ["{}", r#"{"learning.strip_hidden":["de"],"learning.strip":true}"#] {
            let mut settings = Settings::from_json(input);
            assert!(settings.bool("learning.strip_focus"));
            assert!(!settings.bool("learning.dim_known"));
            settings.set("learning.dim_known", json!(true)).unwrap();
            assert!(settings.bool("learning.strip_focus"));
            settings.set("learning.strip_focus", json!(false)).unwrap();
            let saved = Settings::from_json(&settings.to_json());
            assert!(saved.bool("learning.dim_known"));
            assert!(!saved.bool("learning.strip_focus"));
        }
    }

    #[test]
    fn automatic_dictation_send_requires_opt_in() {
        let key = "dictation.auto_send";
        let mut settings = Settings::from_json("{}");
        assert_eq!(settings.get(key), Some(&json!(0)));
        for mode in [1, 2, 0] {
            settings.set(key, json!(mode)).unwrap();
            assert_eq!(Settings::from_json(&settings.to_json()).get(key), Some(&json!(mode)));
        }
        assert!(settings.set(key, json!(3)).is_err());
        assert_eq!(Settings::from_json(r#"{"dictation.auto_send":true}"#).get(key), Some(&json!(0)));
    }

    #[test]
    fn the_ai_is_deepseek_by_default_and_an_old_provider_choice_is_dropped() {
        let s = Settings::from_json(r#"{"ai.provider": "muse", "ai.tips": false}"#);
        assert_eq!(s.get("ai.url"), Some(&json!("https://api.deepseek.com")));
        assert_eq!(s.get("ai.model"), Some(&json!("deepseek-flash")));
        assert_eq!(s.get("ai.provider"), None);
        assert_eq!(s.get("ai.tips"), Some(&json!(false)));
        let moved = Settings::from_json(r#"{"ai.url": "https://z.example:8448/ai/deepseek", "ai.model": "deepseek-v4-pro"}"#);
        assert_eq!(moved.get("ai.model"), Some(&json!("deepseek-v4-pro")));
    }
}
