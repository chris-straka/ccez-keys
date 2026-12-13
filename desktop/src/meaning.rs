//! Two background workers share the visible translation and a bounded,
//! in-memory cache. Only explicit word clicks can update the open card.
use crate::model::Row;
use std::collections::{HashSet, VecDeque};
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

// Each worker has its own cancellable helper. Only the completed, visible
// translation supplies background work. The queue holds token positions,
// not a copy of the whole sentence per token.
const WORKERS: usize = 2;
const CACHE_SIZE: usize = 128;
type Position = (usize, usize);

struct Batch {
    rows: Vec<Row>,
    target: String,
}

impl Batch {
    fn row_for(&self, key: &Lookup) -> Option<usize> {
        if self.target != key.target {
            return None;
        }
        self.rows.iter().position(|r| r.lang == key.lang && r.toks.iter().flat_map(|t| t.text.chars()).eq(key.sentence.chars()))
    }

    fn positions(&self) -> VecDeque<Position> {
        let mut unfamiliar = VecDeque::new();
        let mut known = VecDeque::new();
        for (r, row) in self.rows.iter().enumerate() {
            if row.toks.iter().any(|t| t.key == crate::preview::PENDING) {
                continue;
            }
            for (i, tok) in row.toks.iter().enumerate() {
                if tok.word {
                    let queue = if tok.status == 2 { &mut known } else { &mut unfamiliar };
                    queue.push_back((r, i));
                }
            }
        }
        unfamiliar.append(&mut known);
        unfamiliar
    }
}

impl Lookup {
    pub fn for_word(row: &Row, clicked: &crate::grammar::Clicked, target: &str) -> Self {
        Self {
            lang: row.lang.clone(),
            word: clicked.word.clone(),
            noun: clicked.noun.then(|| clicked.head.clone()),
            sentence: row.toks.iter().map(|t| t.text.as_str()).collect(),
            target: target.into(),
        }
    }
}

type Prepare = dyn Fn(&Row, usize, &str) -> Option<Lookup> + Send + Sync;

#[derive(Default)]
struct Queue {
    batch: Option<Arc<Batch>>,
    pending: VecDeque<Position>,
    preloads_stopped: bool,
    // Several pieces of one Japanese or Chinese word can resolve to one card.
    seen: HashSet<(usize, String, Option<String>)>,
    active: [Option<Lookup>; WORKERS],
    wanted: Option<Lookup>,
    ready: Option<(Lookup, Definition)>,
    cache: VecDeque<Answer>,
}

impl Queue {
    fn set_preview(&mut self, rows: &[Row], target: &str) -> bool {
        if rows.is_empty() {
            if self.batch.is_some() {
                self.reset(None);
            }
            return false;
        }
        if self.batch.as_ref().is_some_and(|b| b.rows == rows && b.target == target) {
            return false;
        }
        self.reset(Some(Arc::new(Batch { rows: rows.to_vec(), target: target.into() })));
        !self.pending.is_empty()
    }

    fn reset(&mut self, batch: Option<Arc<Batch>>) {
        let pending = batch.as_ref().map(|b| b.positions()).unwrap_or_default();
        let mut next = Self { batch, pending, cache: std::mem::take(&mut self.cache), ..Self::default() };
        // Holding Option can expose one finished row before the others.
        // Keep its clicked card alive when the full preview arrives.
        if let Some(batch) = &next.batch {
            next.ready = self.ready.take().filter(|(job, _)| batch.row_for(job).is_some());
            next.wanted = self.wanted.take().filter(|job| batch.row_for(job).is_some());
            if let Some(job) = &next.wanted {
                for (i, active) in self.active.iter_mut().enumerate() {
                    if active.as_ref() == Some(job) {
                        next.active[i] = active.take();
                    }
                }
            }
        }
        *self = next;
    }

    fn cached(&self, key: &Lookup) -> Option<&str> {
        self.cache.iter().rev().find(|(k, _)| k == key).map(|(_, s)| s.as_str())
    }

    fn running(&self, key: &Lookup) -> bool {
        self.active.iter().flatten().any(|k| k == key)
    }

    fn close_card(&mut self) {
        self.ready = None;
        let Some(old) = self.wanted.take() else { return };
        if self.batch.is_none() {
            for active in &mut self.active {
                if active.as_ref() == Some(&old) {
                    *active = None;
                }
            }
        }
    }

    fn request(&mut self, key: &Lookup) -> Option<String> {
        self.close_card();
        if let Some(text) = self.cached(key) {
            return Some(text.into());
        }
        self.wanted = Some(key.clone());
        None
    }

    fn start_card(&mut self, id: usize) -> Option<Lookup> {
        let key = self.wanted.as_ref()?;
        if self.running(key) {
            return None;
        }
        // An explicit lookup also counts as this word's preload, even if
        // the model returns no definition. A future click can still retry.
        if let Some(row) = self.batch.as_ref().and_then(|b| b.row_for(key)) {
            self.seen.insert((row, key.word.clone(), key.noun.clone()));
        }
        self.active[id] = Some(key.clone());
        Some(key.clone())
    }

    fn finish(&mut self, id: usize, key: Lookup, result: Definition) -> bool {
        if self.active[id].take().as_ref() != Some(&key) || matches!(result, Err(Error::Cancelled)) {
            return false;
        }
        if let Ok(text) = &result {
            if self.cache.len() == CACHE_SIZE {
                self.cache.pop_front();
            }
            self.cache.push_back((key.clone(), text.clone()));
        } else if !matches!(result, Err(Error::NoDefinition)) {
            // Don't repeat a model or transport failure for every remaining
            // word. A click can always retry, even for this same sentence.
            self.pending.clear();
            // Another worker may have popped a position and released the
            // lock to look up its grammar. Stop that preload as well.
            self.preloads_stopped = true;
        }
        if self.wanted.as_ref() != Some(&key) {
            return false;
        }
        self.wanted = None;
        self.ready = Some((key, result));
        true
    }
}

struct Worker {
    tx: mpsc::SyncSender<()>,
    thread: std::thread::JoinHandle<()>,
}

pub struct Meanings {
    queue: Arc<Mutex<Queue>>,
    workers: RefCell<[Option<Worker>; WORKERS]>,
    wake: Wake,
    log: Log,
    article: Arc<Article>,
    prepare: Arc<Prepare>,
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

// No model requests, dictionary reads or callbacks run with the lock held.
fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn next_job(queue: &Mutex<Queue>, id: usize, prepare: &Prepare) -> Option<Lookup> {
    loop {
        let (batch, (r, i)) = {
            let mut q = lock(queue);
            if let Some(job) = q.start_card(id) {
                return Some(job);
            }
            let position = q.pending.pop_front()?;
            (q.batch.clone()?, position)
        };
        let Some(key) = prepare(&batch.rows[r], i, &batch.target) else { continue };
        let mut q = lock(queue);
        if q.preloads_stopped || !q.batch.as_ref().is_some_and(|current| Arc::ptr_eq(current, &batch)) {
            continue;
        }
        // A click may have arrived while resolving grammar or articles.
        if let Some(job) = q.start_card(id) {
            q.pending.push_front((r, i));
            return Some(job);
        }
        if !q.seen.insert((r, key.word.clone(), key.noun.clone())) || q.running(&key) || q.cached(&key).is_some() {
            continue;
        }
        q.active[id] = Some(key.clone());
        return Some(key);
    }
}

impl Meanings {
    pub fn new(dir: &Path, engine: Arc<ccez_keys_core::Engine>, wake: Wake, log: Log) -> Self {
        if retire_cache(dir).is_err() {
            log("warn", "could not remove the old word-card cache");
        }
        let dict = engine.clone();
        let article = Arc::new(move |lang: &str, noun: &str| {
            let c = dict.word_card(lang.into(), noun.into(), String::new())?;
            (!c.article.is_empty() && c.pos.iter().any(|p| p == "noun")).then_some((c.article, c.word))
        });
        let prepare = Arc::new(move |row: &Row, i, target: &str| {
            let clicked = crate::grammar::click(&engine, &row.lang, &row.toks, i)?;
            Some(Lookup::for_word(row, &clicked, target))
        });
        Self { queue: Arc::default(), workers: RefCell::default(), wake, log, article, prepare }
    }

    fn spawn(&self, id: usize) -> std::io::Result<Worker> {
        let (tx, rx) = mpsc::sync_channel(1);
        let queue = self.queue.clone();
        let wake = self.wake.clone();
        let log = self.log;
        let article = self.article.clone();
        let prepare = self.prepare.clone();
        let thread = std::thread::Builder::new().name(format!("word-cards-{id}")).spawn(move || {
            let mut helper = crate::apple::Helper::default();
            let mut last_failure = None;
            while rx.recv().is_ok() {
                while let Some(job) = next_job(&queue, id, &*prepare) {
                    // Only this worker can claim slot id. A reset clears it
                    // even if the next preview contains an identical word.
                    let result = helper.meaning(&job, &|| lock(&queue).active[id].is_some()).map(|s| job.with_article(s, &*article));
                    let failure = result.as_ref().err().cloned();
                    if lock(&queue).finish(id, job, result) {
                        wake();
                        if failure != last_failure && let Some(cause) = &failure {
                            log("warn", &format!("word-card meaning: {cause:?}"));
                        }
                        last_failure = failure;
                    }
                }
            }
        })?;
        Ok(Worker { tx, thread })
    }

    fn notify(&self) -> bool {
        let mut workers = self.workers.borrow_mut();
        let mut sent = false;
        for (id, worker) in workers.iter_mut().enumerate() {
            if worker.as_ref().is_none_or(|w| w.thread.is_finished()) {
                lock(&self.queue).active[id] = None;
                *worker = self.spawn(id).ok();
            }
            if let Some(w) = worker {
                match w.tx.try_send(()) {
                    Ok(()) | Err(mpsc::TrySendError::Full(())) => sent = true,
                    Err(mpsc::TrySendError::Disconnected(())) => {
                        lock(&self.queue).active[id] = None;
                        *worker = None;
                    }
                }
            }
        }
        sent
    }

    /// Use the system double-click interval to move a likely word click
    /// ahead in the queue. This never opens a card or plays audio.
    pub fn prioritize(&self, pos: Position) {
        let mut q = lock(&self.queue);
        if let Some(i) = q.pending.iter().position(|p| *p == pos) {
            q.pending.remove(i);
            q.pending.push_front(pos);
        }
    }

    pub fn cancel(&self) {
        lock(&self.queue).close_card();
    }

    /// Publish the preview and any change to the open card together. On
    /// keyboard changes, even a worker already awake must see the card first.
    pub fn update(&self, rows: &[Row], mut card: Option<&mut Lookup>, target: &str) -> Option<String> {
        let mut q = lock(&self.queue);
        let mut start = q.set_preview(rows, target);
        let mut changed = None;
        match card.as_deref_mut() {
            Some(job) if job.target != target => {
                job.target = target.into();
                changed = Some(q.request(job).unwrap_or_else(|| {
                    start = true;
                    "…".into()
                }));
            }
            None => q.close_card(),
            _ => {}
        }
        drop(q);
        if start && !self.notify() {
            (self.log)("warn", "could not start word-card workers");
            let mut q = lock(&self.queue);
            if q.wanted.is_some() {
                q.close_card();
                return Some(UNAVAILABLE.into());
            }
        }
        if changed.is_some() {
            return changed;
        }
        let job = card?;
        let mut workers = self.workers.borrow_mut();
        let mut q = lock(&self.queue);
        let mut lost = false;
        for (id, worker) in workers.iter_mut().enumerate() {
            if worker.as_ref().is_some_and(|w| w.thread.is_finished()) {
                *worker = None;
                lost |= q.active[id].take().as_ref() == Some(job);
            }
        }
        if q.wanted.as_ref() == Some(job) && (lost || workers.iter().all(Option::is_none)) {
            q.close_card();
            drop(q);
            (self.log)("warn", "word-card worker stopped during lookup");
            return Some(UNAVAILABLE.into());
        }
        let (key, result) = q.ready.take()?;
        if key != *job {
            return None;
        }
        match result {
            Ok(text) => Some(text),
            Err(Error::Cancelled) => None,
            Err(cause) => Some(failure_message(cause).into()),
        }
    }

    pub fn lookup(&self, job: &Lookup) -> String {
        if let Some(text) = lock(&self.queue).request(job) {
            return text;
        }
        if !self.notify() {
            self.cancel();
            (self.log)("warn", "word-card worker unavailable");
            return UNAVAILABLE.into();
        }
        "…".into()
    }
}

impl Drop for Meanings {
    fn drop(&mut self) {
        lock(&self.queue).reset(None);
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
        let stop = Arc::new(Mutex::new(stop));
        let workers = std::array::from_fn(|_| {
            let stop = stop.clone();
            let thread = std::thread::spawn(move || { let _ = stop.lock().unwrap().recv(); });
            Some(Worker { tx: tx.clone(), thread })
        });
        let service = Meanings {
            queue: Arc::default(),
            workers: RefCell::new(workers),
            wake: Arc::new(|| {}),
            log: |_, _| {},
            article: Arc::new(|_, _| None),
            prepare: Arc::new(|row, i, target| {
                let word = row.toks[i].key.clone();
                Some(Lookup {
                    word, lang: row.lang.clone(), noun: None, target: target.into(),
                    sentence: row.toks.iter().map(|t| t.text.as_str()).collect(),
                })
            }),
        };
        (service, rx, hold)
    }

    fn gare(target: &str) -> Lookup {
        Lookup { lang: "fr".into(), word: "gare".into(), noun: Some("la gare".into()), sentence: "Où est la gare ?".into(), target: target.into() }
    }

    fn row(lang: &str, words: &[(&str, u8)]) -> Row {
        let toks = words.iter().map(|&(text, status)| crate::model::Tok {
            text: text.into(), key: text.into(), word: text.chars().any(char::is_alphanumeric), reading: String::new(), status,
        }).collect();
        Row { lang: lang.into(), toks, flag: String::new() }
    }

    fn next(service: &Meanings, id: usize) -> Option<Lookup> {
        next_job(&service.queue, id, &*service.prepare)
    }

    #[test]
    fn completed_translation_queues_unfamiliar_words_first_once_each() {
        let (service, rx, _hold) = channel();
        let rows = [row("fr", &[("Le", 2), (" ", 2), ("train", 1), (" ", 2), ("part", 0), ("…", 2), ("train", 1)])];
        service.update(&rows, None, "de");
        rx.try_recv().unwrap();
        let train = next(&service, 0).unwrap();
        let part = next(&service, 1).unwrap();
        assert_eq!((&*train.word, &*part.word), ("train", "part"));
        assert_eq!(train.sentence, "Le train part…train");
        service.update(&rows, None, "de");
        assert!(rx.try_recv().is_err());
        assert!(!lock(&service.queue).finish(1, part, Ok("fährt ab".into())));
        let article = next(&service, 1).unwrap();
        assert_eq!(article.word, "Le");
        assert!(!lock(&service.queue).finish(0, train.clone(), Ok("der Zug".into())));
        assert!(next(&service, 0).is_none());
        assert_eq!(service.lookup(&train), "der Zug");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn split_characters_share_the_running_lookup_and_only_the_clicked_card_wakes() {
        let (service, _rx, _hold) = channel();
        let mut line = row("zh-Hans", &[("火", 0), ("车", 0), ("站", 0), ("。", 2)]);
        for piece in &mut line.toks[..3] {
            piece.key = "火车站".into();
        }
        let rows = [line];
        service.update(&rows, None, "fr");
        let mut job = next(&service, 0).unwrap();
        assert_eq!(job.word, "火车站");
        assert_eq!(service.lookup(&job), "…");
        assert!(next(&service, 1).is_none());
        assert!(lock(&service.queue).finish(0, job.clone(), Ok("la gare".into())));
        assert_eq!(service.update(&rows, Some(&mut job), "fr").as_deref(), Some("la gare"));
        assert_eq!(service.lookup(&job), "la gare");
    }

    #[test]
    fn a_click_jumps_the_queue_and_closing_the_card_keeps_the_preview_warm() {
        let (service, _rx, _hold) = channel();
        let line = row("fr", &[("Où", 0), ("est", 0), ("la", 2), ("gare", 2), ("?", 2)]);
        let rows = std::slice::from_ref(&line);
        service.update(rows, None, "ja");
        service.prioritize((0, 2));
        let first = next(&service, 0).unwrap();
        assert_eq!(first.word, "la");
        let clicked = (service.prepare)(&line, 3, "ja").unwrap();
        assert_eq!(service.lookup(&clicked), "…");
        let urgent = next(&service, 1).unwrap();
        assert!(urgent == clicked);
        service.update(rows, None, "ja");
        assert!(!lock(&service.queue).finish(1, urgent, Ok("駅".into())));
        assert_eq!(service.lookup(&clicked), "駅");
        assert_eq!(next(&service, 1).unwrap().word, "Où");
    }

    #[test]
    fn changing_text_language_keyboard_or_focus_discards_both_jobs_and_pending_words() {
        let (service, _rx, _hold) = channel();
        let rows = [row("fr", &[("Où", 0), ("est", 0), ("la", 2), ("gare", 1)])];
        for (new_rows, target) in [
            (vec![row("fr", &[("Quand", 1)])], "de"),
            (vec![row("ja", &[("駅", 0)])], "de"),
            (rows.to_vec(), "ja"),
            (vec![], "de"),
        ] {
            service.update(&rows, None, "de");
            let a = next(&service, 0).unwrap();
            let b = next(&service, 1).unwrap();
            service.update(&new_rows, None, target);
            let mut q = lock(&service.queue);
            assert!(q.active.iter().all(Option::is_none));
            assert!(!q.finish(0, a, Ok("wo".into())));
            assert!(!q.finish(1, b, Ok("ist".into())));
            assert!(q.cache.is_empty());
            assert_eq!(q.pending.len(), new_rows.first().map_or(0, |r| r.toks.len()));
        }
    }

    #[test]
    fn a_card_opened_on_a_partial_preview_survives_completion() {
        let rows = [row("fr", &[("gare", 0)]), row("ja", &[("駅", 0)])];
        for reply_first in [true, false] {
            let (service, _rx, _hold) = channel();
            let mut job = (service.prepare)(&rows[0], 0, "de").unwrap();
            assert_eq!(service.lookup(&job), "…");
            let active = next(&service, 0).unwrap();
            if !reply_first {
                assert!(service.update(&rows, Some(&mut job), "de").is_none());
            }
            assert!(lock(&service.queue).finish(0, active, Ok("Bahnhof".into())));
            assert_eq!(service.update(&rows, Some(&mut job), "de").as_deref(), Some("Bahnhof"));
            assert_eq!(next(&service, 1).unwrap().word, "駅");
        }
    }

    #[test]
    fn a_failed_priority_click_is_not_automatically_queued_again() {
        let (service, _rx, _hold) = channel();
        let rows = [row("fr", &[("la", 2), ("gare", 0)])];
        service.update(&rows, None, "de");
        let mut job = (service.prepare)(&rows[0], 0, "de").unwrap();
        assert_eq!(service.lookup(&job), "…");
        let active = next(&service, 0).unwrap();
        assert!(lock(&service.queue).finish(0, active, Err(Error::NoDefinition)));
        assert_eq!(service.update(&rows, Some(&mut job), "de").as_deref(), Some(UNAVAILABLE));
        assert_eq!(next(&service, 0).unwrap().word, "gare");
        assert!(next(&service, 1).is_none());
        assert_eq!(service.lookup(&job), "…");
        assert!(next(&service, 1).unwrap() == job);
    }

    #[test]
    fn a_model_failure_stops_a_preload_still_preparing_grammar() {
        let (service, _rx, _hold) = channel();
        let rows = [row("fr", &[("Où", 0), ("gare", 0)])];
        service.update(&rows, None, "de");
        let active = next(&service, 0).unwrap();
        let queue = service.queue.clone();
        let resolve = service.prepare.clone();
        let failed = active.clone();
        let prepare = move |row: &Row, i, target: &str| {
            assert!(!lock(&queue).finish(0, failed.clone(), Err(Error::Unavailable)));
            resolve(row, i, target)
        };
        assert!(next_job(&service.queue, 1, &prepare).is_none());
        // A click can retry, but not the rest of this failed batch.
        assert_eq!(service.lookup(&active), "…");
        assert!(next(&service, 0).unwrap() == active);
        assert!(next(&service, 1).is_none());
    }

    #[test]
    fn a_keyboard_switch_queues_the_open_card_before_waking_the_workers() {
        let (service, rx, _hold) = channel();
        let rows = [row("fr", &[("Où", 0), ("est", 0), ("la", 2), ("gare", 2)])];
        service.update(&rows, None, "de");
        let mut card = (service.prepare)(&rows[0], 3, "de").unwrap();
        assert_eq!(service.lookup(&card), "…");
        let old = next(&service, 0).unwrap();
        assert!(old == card);
        rx.try_recv().unwrap();
        assert_eq!(service.update(&rows, Some(&mut card), "ja").as_deref(), Some("…"));
        rx.try_recv().unwrap();
        let first = next(&service, 1).unwrap();
        assert!(first == card);
        assert!(!lock(&service.queue).finish(0, old, Ok("Bahnhof".into())));
        assert!(lock(&service.queue).finish(1, first, Ok("駅".into())));
        assert_eq!(service.update(&rows, Some(&mut card), "ja").as_deref(), Some("駅"));
    }

    #[test]
    fn failure_does_not_retry_the_entire_batch_or_poison_the_cache() {
        let (service, _rx, _hold) = channel();
        let rows = [row("fr", &[("le", 2), ("train", 0)])];
        service.update(&rows, None, "de");
        let job = next(&service, 0).unwrap();
        assert!(!lock(&service.queue).finish(0, job.clone(), Err(Error::Unavailable)));
        service.update(&rows, None, "de");
        assert!(next(&service, 1).is_none());
        assert_eq!(service.lookup(&job), "…");
        assert!(next(&service, 0).unwrap() == job);
        assert!(lock(&service.queue).finish(0, job.clone(), Ok("der Zug".into())));
        assert_eq!(service.lookup(&job), "der Zug");
    }

    #[test]
    fn old_batch_cannot_restart_after_grammar_preparation() {
        let (service, _rx, _hold) = channel();
        service.update(&[row("fr", &[("gare", 0)])], None, "de");
        let queue = service.queue.clone();
        let prepare = move |_: &Row, _: usize, _: &str| {
            lock(&queue).reset(None);
            Some(gare("de"))
        };
        assert!(next_job(&service.queue, 0, &prepare).is_none());
        assert!(lock(&service.queue).active[0].is_none());
    }

    #[test]
    fn memory_cache_is_bounded_even_across_previews() {
        let mut q = Queue::default();
        for n in 0..=CACHE_SIZE {
            let mut job = gare("de");
            job.sentence = format!("Train {n}");
            q.active[0] = Some(job.clone());
            assert!(!q.finish(0, job, Ok("der Bahnhof".into())));
        }
        assert_eq!(q.cache.len(), CACHE_SIZE);
        assert_eq!(q.cache.front().unwrap().0.sentence, "Train 1");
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
        lock(&service.queue).cache.push_back((gare("ja"), "駅".into()));
        assert_eq!(service.update(&[], Some(&mut job), "ja").as_deref(), Some("駅"));
        assert_eq!(service.update(&[], Some(&mut job), "ko").as_deref(), Some("…"));
        rx.try_recv().unwrap();
        assert_eq!(lock(&service.queue).start_card(0).unwrap().target, "ko");
        assert_eq!(service.update(&[], Some(&mut job), "ja").as_deref(), Some("駅"));
        job.sentence = "Je pars de la gare.".into();
        assert_eq!(service.lookup(&job), "…");
        rx.try_recv().unwrap();
        assert_eq!(lock(&service.queue).start_card(0).unwrap().sentence, job.sentence);
    }

    #[test]
    fn late_results_cannot_change_a_new_or_closed_card() {
        let (service, _rx, _hold) = channel();
        let mut job = gare("ja");
        let answer = || lock(&service.queue).ready = Some((gare("ko"), Ok("기차역".into())));
        answer();
        assert!(service.update(&[], Some(&mut job), "ja").is_none());
        answer();
        assert!(service.update(&[], None, "ko").is_none());
        job = gare("ko");
        assert!(service.update(&[], Some(&mut job), "ko").is_none());
        answer();
        assert_eq!(service.update(&[], Some(&mut job), "ko").as_deref(), Some("기차역"));
    }

    #[test]
    fn rapid_switches_keep_only_the_latest_lookup_and_cancel_on_close() {
        let (service, rx, _hold) = channel();
        let mut job = gare("fr");
        service.lookup(&job);
        rx.try_recv().unwrap();
        let old = lock(&service.queue).start_card(0).unwrap();
        for lang in ["ja", "ko", "fr", "zh-Hans"] {
            assert_eq!(service.update(&[], Some(&mut job), lang).as_deref(), Some("…"));
        }
        assert!(!lock(&service.queue).finish(0, old, Ok("lieu de départ".into())));
        assert_eq!(rx.try_iter().count(), 1);
        let newest = lock(&service.queue).start_card(0).unwrap();
        assert_eq!(newest.target, "zh-Hans");
        service.update(&[], None, "zh-Hans");
        assert!(!lock(&service.queue).finish(0, newest, Ok("火车站".into())));
        assert!(lock(&service.queue).cache.is_empty());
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
            let request = lock(&service.queue).start_card(0).unwrap();
            let result = helper.meaning(&request, &|| true);
            assert!(lock(&service.queue).finish(0, request, result));
            assert_eq!(service.update(&[], Some(&mut job), "ja").as_deref(), Some(expected));
            assert!(service.update(&[], Some(&mut job), "ja").is_none());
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
        let _started = lock(&service.queue).start_card(0).unwrap();
        drop(hold);
        let start = std::time::Instant::now();
        while !service.workers.borrow().iter().flatten().all(|w| w.thread.is_finished()) {
            assert!(start.elapsed().as_secs() < 2);
            std::thread::yield_now();
        }
        assert_eq!(service.update(&[], Some(&mut job), "ja").as_deref(), Some(UNAVAILABLE));
        assert!(service.update(&[], Some(&mut job), "ja").is_none());
        assert!(service.workers.borrow().iter().all(Option::is_none));
        assert_eq!(service.lookup(&job), "…");
        assert!(service.workers.borrow().iter().flatten().any(|w| !w.thread.is_finished()));
        service.cancel();
    }

    #[test]
    fn a_poisoned_slot_does_not_panic_on_the_ui_thread() {
        let (service, _rx, _hold) = channel();
        let slot = service.queue.clone();
        let failed = std::thread::spawn(move || {
            let _guard = lock(&slot);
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
        assert!(service.workers.borrow().iter().all(Option::is_none));
    }
}
