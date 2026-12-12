//! Contextual meanings stay in memory. A single worker serves the newest
//! card first, with the dictionary still visible if the model is unavailable.
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use crate::worker::TranslateError as Error;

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
        let sense = match self.senses.as_slice() {
            [only] if !explain => Ok(only.clone()),
            _ => helper.meaning(&k.lang, &k.word, &k.sentence, &self.senses, explain.then_some(&k.target), current),
        };
        let english = match sense {
            Ok(text) if explain => return Definition::Resolved(text),
            Ok(text) => crate::cards::card_text(Some(&text), &self.dictionary),
            Err(Error::Cancelled) => return Definition::Cancelled,
            Err(cause) if k.target == "en" && !self.dictionary.is_empty() => return self.fallback(cause),
            Err(cause) if self.dictionary.is_empty() && self.same_language() => return self.fallback(cause),
            Err(_) => self.dictionary.clone(),
        };

        // With neither a dictionary entry nor a contextual meaning, try
        // translating just the word. A same-language echo isn't a definition.
        let (from, source) = if english.is_empty() {
            (k.lang.as_str(), k.word.as_str())
        } else if k.target == "en" {
            return Definition::Resolved(english);
        } else {
            ("en", english.as_str())
        };
        let translated = match helper.translate_definition(from, &k.target, source, current) {
            Ok(text) => text,
            Err(Error::Cancelled) => return Definition::Cancelled,
            Err(cause) => return Definition::fallback(english, cause),
        };
        let text = translated.lines().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        if text.is_empty() || ((explain || english.is_empty()) && text.to_lowercase() == k.word.to_lowercase()) {
            return Definition::fallback(english, Error::NoDefinition);
        }
        Definition::Resolved(text)
    }

    fn fallback(&self, cause: Error) -> Definition {
        Definition::fallback(self.dictionary.clone(), cause)
    }
}

enum Definition {
    Resolved(String),
    Fallback { text: String, cause: Error },
    Cancelled,
}

fn or_dash(text: String) -> String {
    if text.trim().is_empty() { "—".into() } else { text }
}

impl Definition {
    fn fallback(text: String, cause: Error) -> Self {
        Self::Fallback { text: or_dash(text), cause }
    }
}

type Answer = (Key, String);
type Wake = Arc<dyn Fn() + Send + Sync>;
type Log = fn(&str, &str);

// A single slot coalesces requests. Replacing or clearing the slot also
// cancels the previous job, even if the next lookup has the very same key.
#[derive(Default)]
struct Slot {
    pending: Option<Lookup>,
    running: bool,
    ready: Option<(Key, Definition)>,
}

impl Slot {
    fn start(&mut self) -> Option<Lookup> {
        let job = self.pending.take()?;
        self.running = true;
        Some(job)
    }

    fn finish(&mut self, key: Key, result: Definition) -> bool {
        if !std::mem::take(&mut self.running) || matches!(result, Definition::Cancelled) {
            return false;
        }
        self.ready = Some((key, result));
        true
    }
}

struct Worker {
    tx: mpsc::SyncSender<()>,
    thread: std::thread::JoinHandle<()>,
}

pub struct Meanings {
    cache: RefCell<Vec<Answer>>,
    slot: Arc<Mutex<Slot>>,
    worker: RefCell<Option<Worker>>,
    wake: Wake,
    log: Log,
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

// Only slot transitions run under this lock. A failed worker must not
// propagate mutex poisoning into the AppKit callback.
fn lock_slot(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Meanings {
    pub fn new(dir: &Path, wake: Wake, log: Log) -> Self {
        if retire_cache(dir).is_err() {
            log("warn", "could not remove the old word-card cache");
        }
        Self { cache: RefCell::default(), slot: Arc::default(), worker: RefCell::default(), wake, log }
    }

    fn spawn(&self) -> std::io::Result<Worker> {
        let (tx, rx) = mpsc::sync_channel(1);
        let slot = self.slot.clone();
        let wake = self.wake.clone();
        let log = self.log;
        let thread = std::thread::Builder::new().name("word-cards".into()).spawn(move || {
            let mut helper = crate::apple::Helper::default();
            let mut last_failure = None;
            while rx.recv().is_ok() {
                let Some(job) = lock_slot(&slot).start() else { continue };
                let result = job.resolve(&mut helper, &|| lock_slot(&slot).running);
                // A failure category is safe to log. Neither the request nor
                // the model's response belongs in diagnostics.
                let failure = match &result {
                    Definition::Fallback { cause, .. } => Some(cause.clone()),
                    _ => None,
                };
                if lock_slot(&slot).finish(job.key, result) {
                    wake();
                    if failure != last_failure && let Some(cause) = &failure {
                        log("warn", &format!("word-card fallback: {cause:?}"));
                    }
                    last_failure = failure;
                }
            }
        })?;
        Ok(Worker { tx, thread })
    }

    pub fn cancel(&self) {
        *lock_slot(&self.slot) = Slot::default();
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
        // The open card's UI timer also polls here if a worker exited before
        // publishing a reply. Consume this failure once, without a retry loop.
        let stopped = self.worker.borrow().as_ref().is_some_and(|w| w.thread.is_finished());
        let mut slot = lock_slot(&self.slot);
        if stopped && (slot.pending.is_some() || slot.running) {
            *slot = Slot::default();
            drop(slot);
            self.worker.take();
            (self.log)("warn", "word-card worker stopped during lookup");
            return Some(or_dash(job.dictionary.clone()));
        }
        let (key, result) = slot.ready.take()?;
        drop(slot);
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
            Definition::Fallback { text, .. } => Some(text),
            Definition::Cancelled => None,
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
        if let Err(message) = self.submit(job.clone()) {
            self.cancel();
            self.worker.take();
            (self.log)("warn", message);
            return or_dash(job.dictionary.clone());
        }
        job.initial()
    }

    fn submit(&self, job: Lookup) -> Result<(), &'static str> {
        let mut worker = self.worker.borrow_mut();
        let active = match worker.as_ref() {
            Some(w) if !w.thread.is_finished() => w,
            _ => worker.insert(self.spawn().map_err(|_| "could not start the word-card worker")?),
        };
        lock_slot(&self.slot).pending = Some(job);
        // Only wakeups go through the channel. A full channel means the
        // worker is already due to read the most recent lookup.
        match active.tx.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => Err("word-card worker disconnected"),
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

    // Keep the worker alive while tests drive its mailbox deterministically.
    fn channel() -> (Meanings, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (tx, rx) = mpsc::sync_channel(1);
        let (hold, stop) = mpsc::channel();
        let thread = std::thread::spawn(move || { let _ = stop.recv(); });
        let service = Meanings {
            cache: RefCell::default(),
            slot: Arc::default(),
            worker: RefCell::new(Some(Worker { tx, thread })),
            wake: Arc::new(|| {}),
            log: |_, _| {},
        };
        (service, rx, hold)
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
        let (service, rx, _hold) = channel();
        let mut job = gare("en");
        assert_eq!(service.lookup(&job), "train station");
        assert!(rx.try_recv().is_err());
        service.cache.borrow_mut().push((gare("ja").key, "駅".into()));
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        assert_eq!(service.update(Some(&mut job), "ko").as_deref(), Some("…"));
        rx.try_recv().unwrap();
        assert_eq!(lock_slot(&service.slot).start().unwrap().key.target, "ko");
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        job.key.sentence = "Je pars de la gare.".into();
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        assert_eq!(lock_slot(&service.slot).start().unwrap().key.sentence, job.key.sentence);
    }

    #[test]
    fn late_results_cannot_change_a_new_or_closed_card() {
        let (service, _rx, _hold) = channel();
        let mut job = gare("ja");
        let answer = || lock_slot(&service.slot).ready = Some((gare("ko").key, Definition::Resolved("기차역".into())));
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
        let (service, rx, _hold) = channel();
        let mut job = gare("fr");
        service.lookup(&job);
        rx.try_recv().unwrap();
        let old = lock_slot(&service.slot).start().unwrap();
        for lang in ["ja", "ko", "fr", "zh-Hans"] {
            assert_eq!(service.update(Some(&mut job), lang).as_deref(), Some("…"));
        }
        assert!(!lock_slot(&service.slot).finish(old.key, Definition::Resolved("lieu de départ".into())));
        assert_eq!(rx.try_iter().count(), 1);
        let newest = lock_slot(&service.slot).start().unwrap();
        assert_eq!(newest.key.target, "zh-Hans");
        service.update(None, "zh-Hans");
        assert!(!lock_slot(&service.slot).finish(newest.key, Definition::Resolved("火车站".into())));
        assert!(service.cache.borrow().is_empty());
    }

    #[test]
    fn unavailable_translation_retries_on_the_next_click() {
        let (service, rx, _hold) = channel();
        let mut job = gare("ja");
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"missing"}'
            read -r line; echo '{"id":2,"text":"駅"}'
        "#);
        for expected in ["train station", "駅"] {
            assert_eq!(service.lookup(&job), "…");
            rx.try_recv().unwrap();
            let request = lock_slot(&service.slot).start().unwrap();
            let result = request.resolve(&mut helper, &|| true);
            assert!(lock_slot(&service.slot).finish(request.key, result));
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
        assert!(matches!(job.resolve(&mut helper, &|| true), Definition::Fallback { text, cause: Error::NoDefinition } if text == "train station"));
    }

    #[test]
    fn a_dead_worker_falls_back_once_and_restarts_on_the_next_click() {
        let (service, rx, hold) = channel();
        let mut job = gare("ja");
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        let _started = lock_slot(&service.slot).start().unwrap();
        drop(hold);
        let start = std::time::Instant::now();
        while !service.worker.borrow().as_ref().unwrap().thread.is_finished() {
            assert!(start.elapsed().as_secs() < 2);
            std::thread::yield_now();
        }
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("train station"));
        assert!(service.update(Some(&mut job), "ja").is_none());
        assert!(service.worker.borrow().is_none());
        assert_eq!(service.lookup(&job), "…");
        assert!(service.worker.borrow().as_ref().is_some_and(|w| !w.thread.is_finished()));
        service.cancel();
    }

    #[test]
    fn a_poisoned_slot_does_not_panic_on_the_ui_thread() {
        let (service, _rx, _hold) = channel();
        let slot = service.slot.clone();
        let failed = std::thread::spawn(move || {
            let _guard = lock_slot(&slot);
            panic!("simulated worker failure");
        });
        assert!(failed.join().is_err());
        service.cancel();
        assert_eq!(service.lookup(&gare("en")), "train station");
    }

    #[test]
    fn cancellation_stops_before_the_secondary_translation() {
        let mut helper = crate::apple::Helper::scripted("exit 2");
        let mut job = gare("ko");
        job.senses.clear();
        let checks = std::cell::Cell::new(0);
        let cancelled = || {
            checks.set(checks.get() + 1);
            false
        };
        assert!(matches!(job.resolve(&mut helper, &cancelled), Definition::Cancelled));
        assert_eq!(checks.get(), 1);
    }

    #[test]
    fn matching_language_uses_a_definition_and_worker_failure_keeps_the_dictionary() {
        let (service, rx, _hold) = channel();
        let job = gare("fr-CA");
        assert!(job.same_language());
        assert!(!gare("ja").same_language());
        assert_eq!(service.lookup(&job), "…");
        drop(rx);
        assert_eq!(service.lookup(&job), "train station");
    }
}
