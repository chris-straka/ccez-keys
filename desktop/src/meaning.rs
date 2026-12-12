//! Contextual meanings stay in memory. A single worker serves the newest
//! card first, with the dictionary still visible if the model is unavailable.
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};

/// The input source reports a language tag, not a country or the badge text.
pub fn keyboard_language(code: &str) -> String {
    let tag = code.trim().replace('_', "-");
    let base = tag.split('-').next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(base.len(), 2 | 3) || !base.bytes().all(|b| b.is_ascii_alphabetic()) || matches!(base.as_str(), "en" | "und" | "zxx" | "mul") {
        return "en".into();
    }
    if base == "zh" {
        for part in tag.split('-').skip(1) {
            match part.to_ascii_lowercase().as_str() {
                "hant" | "tw" | "hk" | "mo" => return "zh-Hant".into(),
                "hans" | "cn" | "sg" => return "zh-Hans".into(),
                _ => {}
            }
        }
        return "zh-Hans".into();
    }
    tag
}

#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    pub lang: String,
    pub word: String,
    pub sentence: String,
    pub target: String,
}

#[derive(Clone)]
pub struct Lookup {
    pub key: Key,
    pub dictionary: String,
    pub senses: Vec<String>,
}

impl Lookup {
    fn same_language(&self) -> bool {
        let base = |s: &str| s.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        base(&self.key.lang) == base(&self.key.target)
    }

    fn initial(&self) -> String {
        if self.key.target == "en" && !self.dictionary.is_empty() {
            self.dictionary.clone()
        } else {
            "…".into()
        }
    }

    fn resolve(&self, helper: &mut crate::apple::Helper, current: &dyn Fn() -> bool) -> Definition {
        let k = &self.key;
        let explain = k.target != "en" && self.same_language();
        if explain && let Some(text) = helper.meaning(&k.lang, &k.word, &k.sentence, &self.senses, Some(&k.target), current) {
            return Definition::Resolved(text);
        }
        // When a paraphrase is unavailable, try a synonym from the dictionary.
        let picked = match self.senses.as_slice() {
            [only] => Some(only.clone()),
            _ if explain => None,
            _ => helper.meaning(&k.lang, &k.word, &k.sentence, &self.senses, None, current),
        };
        let english = crate::cards::card_text(picked.as_deref(), &self.dictionary);
        // A dictionary miss and an unavailable language model need not rule
        // out Apple Translation. Send just the clicked word to the local helper.
        let (from, source) = if english.trim().is_empty() {
            if self.same_language() {
                return Definition::fallback(english);
            }
            (k.lang.as_str(), k.word.as_str())
        } else if k.target == "en" {
            return if picked.is_some() { Definition::Resolved(english) } else { Definition::Fallback(english) };
        } else {
            ("en", english.as_str())
        };
        let Some(translated) = helper.translate_definition(from, &k.target, source, current) else {
            return Definition::fallback(english);
        };
        // Apple sometimes doubles the line break after the selected sense.
        let text = translated.lines().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        if text.is_empty() || ((explain || english.is_empty()) && text.to_lowercase() == k.word.to_lowercase()) {
            return Definition::fallback(english);
        }
        Definition::Resolved(text)
    }
}

// A fallback is useful now but must never suppress another attempt later.
enum Definition {
    Resolved(String),
    Fallback(String),
}

impl Definition {
    fn fallback(english: String) -> Self {
        Self::Fallback(if english.trim().is_empty() { "—".into() } else { english })
    }
}

type Answer = (Key, String);

// One worker owns the helper. Only that worker can enter Running, so any
// other state means the UI has replaced or dismissed its request.
#[derive(Default)]
enum State {
    #[default]
    Idle,
    Pending(Lookup),
    Running,
    Ready(Key, Definition),
}

pub struct Meanings {
    cache: RefCell<Vec<Answer>>,
    state: Arc<Mutex<State>>,
    tx: mpsc::SyncSender<()>,
}

fn retire_cache(dir: &Path) -> std::io::Result<()> {
    for name in ["meanings.json", "meanings.tmp"] {
        if let Err(e) = std::fs::remove_file(dir.join(name))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e);
        }
    }
    Ok(())
}

impl Meanings {
    pub fn new(dir: &Path, wake: Arc<dyn Fn() + Send + Sync>, log: fn(&str, &str)) -> Self {
        if retire_cache(dir).is_err() {
            log("warn", "could not remove the old word-card cache");
        }
        let (service, rx) = Self::channel();
        let state = service.state.clone();
        let worker = std::thread::Builder::new().name("word-cards".into()).spawn(move || {
            let mut helper = crate::apple::Helper::default();
            while rx.recv().is_ok() {
                let Some(job) = state.lock().unwrap().start() else { continue };
                let result = job.resolve(&mut helper, &|| matches!(*state.lock().unwrap(), State::Running));
                if state.lock().unwrap().finish(job.key, result) {
                    wake();
                }
            }
        });
        if worker.is_err() {
            log("warn", "could not start the word-card worker");
        }
        service
    }

    fn channel() -> (Self, mpsc::Receiver<()>) {
        // Queue a wakeup, never a backlog of sentences. A newer click
        // replaces the pending request even while the helper is busy.
        let (tx, rx) = mpsc::sync_channel(1);
        (Self { cache: RefCell::default(), state: Arc::default(), tx }, rx)
    }

    pub fn cancel(&self) {
        *self.state.lock().unwrap() = State::Idle;
    }

    pub fn update(&self, card: Option<&mut Lookup>, target: &str) -> Option<String> {
        let Some(job) = card else {
            self.cancel();
            return None;
        };
        if job.key.target != target {
            job.key.target = target.into();
            return Some(self.lookup(job));
        }
        let (key, result) = self.state.lock().unwrap().take_ready()?;
        if key != job.key {
            return None;
        }
        match result {
            Definition::Resolved(text) => {
                let mut cache = self.cache.borrow_mut();
                if cache.len() == 128 {
                    cache.remove(0);
                }
                cache.push((key, text.clone()));
                Some(text)
            }
            Definition::Fallback(text) => Some(text),
        }
    }

    pub fn lookup(&self, job: &Lookup) -> String {
        self.cancel();
        if let Some((_, value)) = self.cache.borrow().iter().find(|(k, _)| *k == job.key) {
            return value.clone();
        }
        if job.key.target == "en" && let [only] = job.senses.as_slice() {
            return crate::cards::card_text(Some(only), &job.dictionary);
        }
        *self.state.lock().unwrap() = State::Pending(job.clone());
        match self.tx.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => job.initial(),
            Err(mpsc::TrySendError::Disconnected(())) => {
                self.cancel();
                if job.dictionary.is_empty() { "—".into() } else { job.dictionary.clone() }
            }
        }
    }
}

impl State {
    fn start(&mut self) -> Option<Lookup> {
        match std::mem::replace(self, Self::Running) {
            Self::Pending(job) => Some(job),
            other => {
                *self = other;
                None
            }
        }
    }

    fn finish(&mut self, key: Key, result: Definition) -> bool {
        if !matches!(self, Self::Running) {
            return false;
        }
        *self = Self::Ready(key, result);
        true
    }

    fn take_ready(&mut self) -> Option<(Key, Definition)> {
        match std::mem::take(self) {
            Self::Ready(key, result) => Some((key, result)),
            other => {
                *self = other;
                None
            }
        }
    }
}

#[test]
fn retires_only_the_old_card_cache() {
    let dir = std::env::temp_dir().join(format!("keys-cache-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for f in ["meanings.json", "meanings.tmp", "words.json"] {
        std::fs::write(dir.join(f), "gare").unwrap();
    }
    retire_cache(&dir).unwrap();
    retire_cache(&dir).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("words.json")).unwrap(), "gare");
    std::fs::remove_file(dir.join("words.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_tags_preserve_chinese_script_and_default_to_english() {
        for (tag, want) in [
            ("en-US", "en"), ("fr", "fr"), ("fr_CA", "fr-CA"), ("ja", "ja"), ("ko", "ko"),
            ("zh-Hans", "zh-Hans"), ("zh_Hant_TW", "zh-Hant"), ("zh-HK", "zh-Hant"),
            ("zh-Hans-TW", "zh-Hans"), ("und", "en"), ("", "en"), ("?", "en"),
        ] {
            assert_eq!(keyboard_language(tag), want, "{tag}");
        }
    }

    fn gare(target: &str) -> Lookup {
        Lookup {
            key: Key { lang: "fr".into(), word: "gare".into(), sentence: "Où est la gare ?".into(), target: target.into() },
            dictionary: "train station".into(),
            senses: vec!["train station".into()],
        }
    }

    #[test]
    fn switching_keyboards_reuses_only_the_right_language_and_sentence() {
        let (service, rx) = Meanings::channel();
        let mut job = gare("en");
        assert_eq!(service.lookup(&job), "train station");
        assert!(rx.try_recv().is_err());
        service.cache.borrow_mut().push((gare("ja").key, "駅".into()));
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        assert_eq!(service.update(Some(&mut job), "ko").as_deref(), Some("…"));
        rx.try_recv().unwrap();
        assert_eq!(service.state.lock().unwrap().start().unwrap().key.target, "ko");
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        job.key.sentence = "Je pars de la gare.".into();
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        assert_eq!(service.state.lock().unwrap().start().unwrap().key.sentence, job.key.sentence);
    }

    #[test]
    fn late_results_cannot_change_a_new_or_closed_card() {
        let (service, _rx) = Meanings::channel();
        let mut job = gare("ja");
        let answer = || *service.state.lock().unwrap() = State::Ready(gare("ko").key, Definition::Resolved("기차역".into()));
        answer();
        assert!(service.update(Some(&mut job), "ja").is_none());
        answer();
        assert!(service.update(None, "ko").is_none());
        job = gare("ko");
        assert!(service.update(Some(&mut job), "ko").is_none());
        answer();
        assert_eq!(service.update(Some(&mut job), "ko").as_deref(), Some("기차역"));
    }

    #[test]
    fn rapid_switches_keep_only_the_latest_lookup_and_cancel_on_close() {
        let (service, rx) = Meanings::channel();
        let mut job = gare("fr");
        service.lookup(&job);
        rx.try_recv().unwrap();
        let old = service.state.lock().unwrap().start().unwrap();
        for lang in ["ja", "ko", "fr", "zh-Hans"] {
            assert_eq!(service.update(Some(&mut job), lang).as_deref(), Some("…"));
        }
        assert!(!service.state.lock().unwrap().finish(old.key, Definition::Resolved("lieu de départ".into())));
        assert_eq!(rx.try_iter().count(), 1);
        let newest = service.state.lock().unwrap().start().unwrap();
        assert_eq!(newest.key.target, "zh-Hans");
        service.update(None, "zh-Hans");
        assert!(!service.state.lock().unwrap().finish(newest.key, Definition::Resolved("火车站".into())));
        assert!(service.cache.borrow().is_empty());
    }

    #[test]
    fn unavailable_translation_retries_on_the_next_click() {
        let (service, rx) = Meanings::channel();
        let mut job = gare("ja");
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"missing"}'
            read -r line; echo '{"id":2,"text":"駅"}'
        "#);
        for expected in ["train station", "駅"] {
            assert_eq!(service.lookup(&job), "…");
            rx.try_recv().unwrap();
            let request = service.state.lock().unwrap().start().unwrap();
            let result = request.resolve(&mut helper, &|| true);
            assert!(service.state.lock().unwrap().finish(request.key, result));
            assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some(expected));
        }
        assert_eq!(service.lookup(&job), "駅");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_dictionary_miss_can_translate_the_word_directly_without_the_sentence() {
        let mut job = gare("ja");
        job.dictionary.clear();
        job.senses.clear();
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"unavailable"}'
            read -r line
            case "$line" in *sentence*|*'Où'*|*'train station'*) exit 1 ;; esac
            for field in '"from":"fr"' '"text":"gare"' '"to":"ja"'; do
                case "$line" in *"$field"*) ;; *) exit 1 ;; esac
            done
            echo '{"id":2,"text":"駅"}'
        "#);
        assert!(matches!(job.resolve(&mut helper, &|| true), Definition::Resolved(text) if text == "駅"));
    }

    #[test]
    fn repeated_word_and_missing_local_model_leave_a_useful_fallback() {
        let job = gare("fr");
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"unavailable"}'
            read -r line; echo '{"id":2,"text":"Gare"}'
        "#);
        assert!(matches!(job.resolve(&mut helper, &|| true), Definition::Fallback(text) if text == "train station"));
    }

    #[test]
    fn matching_language_uses_a_definition_and_worker_failure_keeps_the_dictionary() {
        let (service, rx) = Meanings::channel();
        let job = gare("fr-CA");
        assert!(job.same_language());
        assert!(!gare("ja").same_language());
        assert_eq!(service.lookup(&job), "…");
        drop(rx);
        assert_eq!(service.lookup(&job), "train station");
    }
}
