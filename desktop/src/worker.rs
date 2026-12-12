//! Translations off the main thread: Apple's on-device translator through
//! the bundled Swift helper (ccez-keys-translate), one sentence at a time,
//! always the newest asked for, answers kept for the session.

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

/// A sentence to show in `langs`, in order.
#[derive(Debug)]
pub struct Ask {
    /// A direct request keeps the chosen language even for familiar words.
    pub explicit: bool,
    pub seq: u64,
    pub text: String,
    pub from: String,
    pub langs: Vec<String>,
    /// How many lines the preview shows.
    pub max: usize,
}

/// What came back: each language's translation, in the order asked.
/// One language's line: its code and its words (with readings for Japanese
/// and Chinese, and each word's status).
#[derive(Clone)]
pub struct Line {
    pub lang: String,
    pub toks: Vec<crate::model::Tok>,
}

fn status(s: ccez_keys_core::WordStatus) -> u8 {
    match s {
        ccez_keys_core::WordStatus::Learning => 1,
        ccez_keys_core::WordStatus::Known => 2,
        _ => 0,
    }
}

/// Keyboard shorthand carried over from the source is still part of the
/// sentence for copying and replacement, but is not a vocabulary item.
fn mark_shortcuts(toks: &mut [crate::model::Tok], source: &str) {
    for t in toks.iter_mut().filter(|t| t.word) {
        if matches!(t.text.to_ascii_lowercase().as_str(), "cmd" | "ctrl" | "esc" | "fn")
            && source.split(|c: char| !c.is_alphanumeric()).any(|part| part.eq_ignore_ascii_case(&t.text))
        {
            t.word = false;
            t.status = 2;
        }
    }
}

fn show_translation(explicit: bool, source: &str, translated: &str, toks: &[crate::model::Tok]) -> bool {
    if translated.trim().is_empty() {
        return false;
    }
    if explicit {
        return true;
    }
    !translated.trim().eq_ignore_ascii_case(source.trim()) && toks.iter().any(|t| t.word && t.status != 2)
}

/// The translation as words with statuses: Japanese and Chinese by macOS's
/// words (readings over them), the rest through the dictionary (a form counts
/// as its word).
/// `ruby`: (text, reading, the word it's part of when a word is split up).
fn toks(engine: &ccez_keys_core::Engine, lang: &str, text: &str, ruby: &[(String, String, String)]) -> Vec<crate::model::Tok> {
    use crate::model::Tok;
    if !ruby.is_empty() {
        return ruby
            .iter()
            .map(|(t, r, whole)| {
                let word = t.chars().any(char::is_alphanumeric);
                // A piece of a word (a kanji, a hanzi) stands for the whole word.
                let key = if whole.is_empty() { t.clone() } else { whole.clone() };
                let s = if word { status(engine.word_status(lang.into(), key.clone())) } else { 0 };
                Tok { text: t.clone(), reading: r.clone(), word, key, status: s }
            })
            .collect();
    }
    let mut toks = Vec::new();
    for w in engine.strip_words(lang.into(), text.into()) {
        let key = if w.lemma.is_empty() { w.text.clone() } else { w.lemma.clone() };
        let st = status(w.status);
        // Japanese and Chinese from the core's dictionaries (where the engine gave
        // none): each piece with its reading, standing for the whole word.
        if w.ruby.iter().any(|r| !r.rt.is_empty()) {
            for r in w.ruby {
                toks.push(Tok { text: r.text, reading: r.rt, word: w.word, key: key.clone(), status: st });
            }
        } else {
            toks.push(Tok { text: w.text, reading: String::new(), word: w.word, key, status: st });
        }
    }
    toks
}

#[derive(Clone)]
pub struct Shown {
    pub seq: u64,
    pub lines: Vec<Line>,
    /// Languages still being translated, as many as there's room for: their
    /// lines are held open so the preview doesn't grow as they come.
    pub pending: Vec<String>,
}

pub struct Worker {
    tx: Sender<Option<Ask>>,
    pub out: Arc<Mutex<Option<Shown>>>,
    /// Languages the Mac couldn't translate into (not downloaded), for the menu.
    pub missing: Arc<Mutex<Vec<String>>>,
}

/// A translation and, for Japanese and Chinese, its pieces with readings:
/// (text, reading, the word it's part of when a word is split up).
pub type Translated = (String, Vec<(String, String, String)>);

/// An engine that translates one sentence at a time: Apple's on the Mac,
/// a local model elsewhere.
pub trait Translator: Send {
    fn translate(&mut self, from: &str, to: &str, text: &str) -> Result<Translated, String>;
}

/// Starts a translator (again, after it stopped); None when there's none.
pub type Start = Box<dyn Fn() -> Option<Box<dyn Translator>> + Send>;

impl Worker {
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn start(engine: std::sync::Arc<ccez_keys_core::Engine>, start: Start, log: impl Fn(&str, &str) + Send + 'static) -> Worker {
        Self::start_with_wake(engine, start, log, Arc::new(|| {}))
    }

    pub fn start_with_wake(
        engine: std::sync::Arc<ccez_keys_core::Engine>,
        start: Start,
        log: impl Fn(&str, &str) + Send + 'static,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Worker {
        let (tx, rx) = channel::<Option<Ask>>();
        let out: Arc<Mutex<Option<Shown>>> = Arc::default();
        let put = out.clone();
        let missing_out: Arc<Mutex<Vec<String>>> = Arc::default();
        let missing_put = missing_out.clone();
        std::thread::spawn(move || {
            let mut helper = start();
            if helper.is_none() {
                log("error", "translator helper didn't start");
            }
            let mut cache: HashMap<(String, String), Translated> = HashMap::new();
            let mut next = None;
            'requests: loop {
                let Some(mut request) = next.take().or_else(|| rx.recv().ok()) else { break };
                // Only the latest request matters. None stops a search between
                // languages as soon as the draft is edited or translation is off.
                while let Ok(newer) = rx.try_recv() {
                    request = newer;
                }
                let Some(ask) = request else { continue };
                let mut lines = Vec::new();
                for (i, lang) in ask.langs.iter().enumerate() {
                    if let Ok(newer) = rx.try_recv() {
                        next = Some(newer);
                        continue 'requests;
                    }
                    let key = (lang.clone(), ask.text.clone());
                    let got = if let Some(t) = cache.get(&key) {
                        Some(t.clone())
                    } else if let Some(h) = helper.as_mut() {
                        match h.translate(&ask.from, lang, &ask.text) {
                            Ok(t) => {
                                missing_put.lock().unwrap().retain(|l| l != lang);
                                cache.insert(key, t.clone());
                                Some(t)
                            }
                            Err(e) => {
                                if e.contains("Broken pipe") {
                                    helper = start();
                                } else {
                                    let mut missing = missing_put.lock().unwrap();
                                    if !missing.contains(lang) {
                                        missing.push(lang.clone());
                                        log("warn", &format!("{lang}: {e}"));
                                    }
                                }
                                None
                            }
                        }
                    } else {
                        None
                    };
                    if let Some((t, ruby)) = got {
                        let mut toks = toks(&engine, lang, t.trim(), &ruby);
                        mark_shortcuts(&mut toks, &ask.text);
                        if show_translation(ask.explicit, &ask.text, &t, &toks) {
                            lines.push(Line { lang: lang.clone(), toks });
                        }
                    }
                    // Each language as it comes (Apple's translator does one at a
                    // time, ~0.35 s each, even across processes).
                    let room = ask.max.saturating_sub(lines.len());
                    let pending = ask.langs[i + 1..].iter().take(room).cloned().collect();
                    *put.lock().unwrap() = Some(Shown { seq: ask.seq, lines: lines.clone(), pending });
                    wake();
                    if lines.len() >= ask.max {
                        break;
                    }
                }
                *put.lock().unwrap() = Some(Shown { seq: ask.seq, lines, pending: Vec::new() });
                wake();
                if cache.len() > 2000 {
                    cache.clear();
                }
            }
        });
        Worker { tx, out, missing: missing_out }
    }

    pub fn ask(&self, a: Ask) {
        let _ = self.tx.send(Some(a));
    }

    #[cfg(target_os = "macos")]
    pub fn cancel(&self) {
        let _ = self.tx.send(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tok;

    #[test]
    fn automatic_skips_known_french_and_manual_recovers_it_from_cache() {
        struct Local;
        impl Translator for Local {
            fn translate(&mut self, _: &str, to: &str, _: &str) -> Result<Translated, String> {
                let word = match to {
                    "fr" => "gare",
                    "de" => "Bahnhof",
                    _ => panic!("search should stop after a single result"),
                };
                Ok((word.into(), vec![(word.into(), String::new(), String::new())]))
            }
        }
        let dir = std::env::temp_dir().join(format!("ccez-keys-cycle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let engine = ccez_keys_core::Engine::new(dir.to_string_lossy().into_owned());
        engine.set_word_status("fr".into(), "gare".into(), ccez_keys_core::WordStatus::Known);
        let (tx, rx) = channel();
        let worker = Worker::start_with_wake(engine, Box::new(|| Some(Box::new(Local))), |_, _| {}, Arc::new(move || { let _ = tx.send(()); }));
        for (seq, explicit, expected) in [(1, false, "de"), (2, true, "fr")] {
            let langs = vec!["fr".into(), "de".into(), "ja".into()];
            worker.ask(Ask { explicit, seq, text: "estación".into(), from: "es".into(), langs, max: 1 });
            loop {
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
                let Some(result) = worker.out.lock().unwrap().take() else { continue };
                if result.seq == seq && result.pending.is_empty() {
                    assert_eq!(result.lines.len(), 1);
                    assert_eq!(result.lines[0].lang, expected);
                    break;
                }
            }
        }
        drop(worker);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn explicit_requests_keep_familiar_or_unchanged_translations() {
        let known = Tok { text: "gare".into(), word: true, reading: String::new(), key: "gare".into(), status: 2 };
        let words = [known];
        assert!(show_translation(true, "Bahnhof", "gare", &words));
        assert!(!show_translation(false, "Bahnhof", "gare", &words));
        assert!(show_translation(true, "Test", "test", &words));
        assert!(!show_translation(true, "Test", "", &words));
    }

    #[test]
    fn only_shortcuts_carried_over_from_the_source_are_dimmed() {
        let mut words = ["cmd", "une", "esc"].map(|s| Tok { text: s.into(), word: true, reading: String::new(), key: s.into(), status: 0 });
        mark_shortcuts(&mut words, "CMD+Z, une fois");
        assert!(!words[0].word && words[0].status == 2);
        assert_eq!(words[0].text, "cmd");
        assert!(words[1].word && words[2].word);
    }
}
