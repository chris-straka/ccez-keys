//! Contextual meanings stay in memory. A single worker serves the newest
//! card first. The local dictionary stays separate from model requests.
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
pub struct Lookup {
    pub lang: String,
    pub word: String,
    /// The noun as it appears on the card, including any source article.
    pub noun: Option<String>,
    pub sentence: String,
    pub target: String,
}

// A noun can change gender across languages. Check only a single translated
// noun, leaving sentences, paraphrases and compound phrases intact. The
// dictionary provides grammar here, never a replacement definition.
type Article = dyn Fn(&str, &str) -> Option<(String, String)> + Send + Sync;

impl Lookup {
    fn with_article(&self, text: String, article: &Article) -> String {
        let target = self.target.split('-').next().unwrap_or_default();
        if self.noun.is_none() || self.lang.split('-').next() == Some(target) {
            return text;
        }
        let articles = match target {
            "en" => return text.strip_prefix("The ").map(|noun| format!("the {noun}")).unwrap_or(text),
            "de" => "der die das den dem des ein eine einen einem einer eines",
            "fr" => "le la les",
            "es" => "el la los las",
            "it" => "il la lo i gli le",
            "pt" => "o a os as",
            "nl" => "de het",
            _ => return text,
        };
        let noun = match text.split_once(' ') {
            Some((prefix, noun)) if articles.split_whitespace().any(|a| a.eq_ignore_ascii_case(prefix)) => noun,
            Some(_) => return text,
            None => &text,
        };
        if !noun.contains(char::is_whitespace)
            && let Some((a, word)) = article(target, noun)
            && articles.split_whitespace().any(|allowed| allowed == a)
            && word.to_lowercase() == noun.to_lowercase()
        {
            return format!("{a} {word}");
        }
        text
    }
}

type Definition = Result<String, Error>;
const UNAVAILABLE: &str = "Meaning unavailable";

fn failure_message(cause: Error) -> &'static str {
    match cause {
        Error::Unavailable => "On-device model unavailable",
        Error::Unsupported => "Language unsupported",
        Error::Timeout => "Meaning timed out",
        _ => UNAVAILABLE,
    }
}

type Answer = (Lookup, String);
type Wake = Arc<dyn Fn() + Send + Sync>;
type Log = fn(&str, &str);

// A single slot coalesces requests. Replacing or clearing the slot also
// cancels the previous job, even if the next lookup has the very same key.
#[derive(Default)]
struct Slot {
    pending: Option<Lookup>,
    running: bool,
    ready: Option<(Lookup, Definition)>,
}

impl Slot {
    fn start(&mut self) -> Option<Lookup> {
        let job = self.pending.take()?;
        self.running = true;
        Some(job)
    }

    fn finish(&mut self, key: Lookup, result: Definition) -> bool {
        if !std::mem::take(&mut self.running) || matches!(result, Err(Error::Cancelled)) {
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
    article: Arc<Article>,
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
    pub fn new(dir: &Path, engine: Arc<ccez_keys_core::Engine>, wake: Wake, log: Log) -> Self {
        if retire_cache(dir).is_err() {
            log("warn", "could not remove the old word-card cache");
        }
        let article = Arc::new(move |lang: &str, noun: &str| {
            let c = engine.word_card(lang.into(), noun.into(), String::new())?;
            (!c.article.is_empty() && c.pos.iter().any(|p| p == "noun")).then_some((c.article, c.word))
        });
        Self { cache: RefCell::default(), slot: Arc::default(), worker: RefCell::default(), wake, log, article }
    }

    fn spawn(&self) -> std::io::Result<Worker> {
        let (tx, rx) = mpsc::sync_channel(1);
        let slot = self.slot.clone();
        let wake = self.wake.clone();
        let log = self.log;
        let article = self.article.clone();
        let thread = std::thread::Builder::new().name("word-cards".into()).spawn(move || {
            let mut helper = crate::apple::Helper::default();
            let mut last_failure = None;
            while rx.recv().is_ok() {
                let Some(job) = lock_slot(&slot).start() else { continue };
                let result = helper.meaning(&job, &|| lock_slot(&slot).running).map(|s| job.with_article(s, &*article));
                // A failure category is safe to log. Neither the request nor
                // the model's response belongs in diagnostics.
                let failure = result.as_ref().err().cloned();
                if lock_slot(&slot).finish(job, result) {
                    wake();
                    if failure != last_failure && let Some(cause) = &failure {
                        log("warn", &format!("word-card meaning: {cause:?}"));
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
        if job.target != target {
            job.target = target.into();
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
            return Some(UNAVAILABLE.into());
        }
        let (key, result) = slot.ready.take()?;
        drop(slot);
        if key != *job {
            return None;
        }
        match result {
            Ok(text) => {
                let mut cache = self.cache.borrow_mut();
                if cache.len() == 128 {
                    cache.remove(0);
                }
                cache.push((key, text.clone()));
                Some(text)
            }
            Err(Error::Cancelled) => None,
            Err(cause) => Some(failure_message(cause).into()),
        }
    }

    pub fn lookup(&self, job: &Lookup) -> String {
        self.cancel();
        if let Some((_, value)) = self.cache.borrow().iter().find(|(k, _)| *k == *job) {
            return value.clone();
        }
        if let Err(message) = self.submit(job.clone()) {
            self.cancel();
            self.worker.take();
            (self.log)("warn", message);
            return UNAVAILABLE.into();
        }
        "…".into()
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
            article: Arc::new(|_, _| None),
        };
        (service, rx, hold)
    }

    fn gare(target: &str) -> Lookup {
        Lookup { lang: "fr".into(), word: "gare".into(), noun: Some("la gare".into()), sentence: "Où est la gare ?".into(), target: target.into() }
    }

    #[test]
    fn target_article_follows_the_translated_noun_and_its_number() {
        let mut job = gare("de-AT");
        let article = |lang: &str, noun: &str| {
            assert_eq!(lang, "de");
            let a = match noun {
                "Flug" | "Bahnhof" => "der",
                "Bank" | "Kinder" => "die",
                "Haus" => "das",
                _ => return None,
            };
            Some((a.to_string(), noun.to_owned()))
        };
        for (text, expected) in [
            ("Flug", "der Flug"), ("die Flug", "der Flug"), ("der Bank", "die Bank"), ("das Kinder", "die Kinder"),
            ("die Haus", "das Haus"), ("der Bahnhof", "der Bahnhof"), ("ein neuer Bahnhof", "ein neuer Bahnhof"), ("Ort am Meer", "Ort am Meer"),
        ] {
            assert_eq!(job.with_article(text.into(), &article), expected);
        }
        job.target = "en".into();
        assert_eq!(job.with_article("The flight".into(), &article), "the flight");
        job.target = "fr-CA".into();
        assert_eq!(job.with_article("bâtiment".into(), &article), "bâtiment");
        job.target = "de".into();
        job.noun = None;
        assert_eq!(job.with_article("Flug".into(), &article), "Flug");
    }

    #[test]
    fn switching_keyboards_reuses_only_the_right_language_and_sentence() {
        let (service, rx, _hold) = channel();
        let mut job = gare("en");
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        service.cache.borrow_mut().push((gare("ja"), "駅".into()));
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        assert_eq!(service.update(Some(&mut job), "ko").as_deref(), Some("…"));
        rx.try_recv().unwrap();
        assert_eq!(lock_slot(&service.slot).start().unwrap().target, "ko");
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        job.sentence = "Je pars de la gare.".into();
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        assert_eq!(lock_slot(&service.slot).start().unwrap().sentence, job.sentence);
    }

    #[test]
    fn late_results_cannot_change_a_new_or_closed_card() {
        let (service, _rx, _hold) = channel();
        let mut job = gare("ja");
        let answer = || lock_slot(&service.slot).ready = Some((gare("ko"), Ok("기차역".into())));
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
        assert!(!lock_slot(&service.slot).finish(old, Ok("lieu de départ".into())));
        assert_eq!(rx.try_iter().count(), 1);
        let newest = lock_slot(&service.slot).start().unwrap();
        assert_eq!(newest.target, "zh-Hans");
        service.update(None, "zh-Hans");
        assert!(!lock_slot(&service.slot).finish(newest, Ok("火车站".into())));
        assert!(service.cache.borrow().is_empty());
    }

    #[test]
    fn failed_meanings_retry_only_on_the_next_click() {
        let (service, rx, _hold) = channel();
        let mut job = gare("ja");
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"unavailable"}'
            read -r line; echo '{"id":2,"text":"駅"}'
        "#);
        for expected in ["On-device model unavailable", "駅"] {
            assert_eq!(service.lookup(&job), "…");
            rx.try_recv().unwrap();
            let request = lock_slot(&service.slot).start().unwrap();
            let result = helper.meaning(&request, &|| true);
            assert!(lock_slot(&service.slot).finish(request, result));
            assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some(expected));
            assert!(service.update(Some(&mut job), "ja").is_none());
        }
        assert_eq!(service.lookup(&job), "駅");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn one_model_request_uses_sentence_and_keyboard_without_dictionary_or_translation() {
        let mut helper = crate::apple::Helper::scripted(r#"
            read -r line
            case "$line" in *senses*|*dictionary*|*'"from"'*) exit 1 ;; esac
            for field in '"target":"fr-CA"' '"word":"gare"' '"sentence":"Où est la gare ?"'; do
                case "$line" in *"$field"*) ;; *) exit 1 ;; esac
            done
            echo '{"id":1,"text":"lieu de départ des trains"}'
        "#);
        let response = helper.meaning(&gare("fr-CA"), &|| true).unwrap();
        assert_eq!(response, "lieu de départ des trains");
    }

    #[test]
    fn a_dead_worker_reports_failure_once_and_restarts_on_the_next_click() {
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
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some(UNAVAILABLE));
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
        assert_eq!(service.lookup(&gare("en")), "…");
    }

    #[test]
    fn cancellation_stops_before_the_model_request() {
        let mut helper = crate::apple::Helper::scripted("exit 2");
        assert_eq!(helper.meaning(&gare("ko"), &|| false), Err(Error::Cancelled));
    }

    #[test]
    fn worker_disconnect_is_visible_and_allows_retry() {
        let (service, rx, _hold) = channel();
        let job = gare("fr-CA");
        assert_eq!(service.lookup(&job), "…");
        drop(rx);
        assert_eq!(service.lookup(&job), UNAVAILABLE);
        assert!(service.worker.borrow().is_none());
    }
}
