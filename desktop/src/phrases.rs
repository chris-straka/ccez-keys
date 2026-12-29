//! Missing review meanings. Only a saved phrase goes to the on-device
//! translator. This queue is independent of typed previews and word cards.
use crate::apple::Helper;
use crate::worker::{TranslateError, Translator};
use ccez_keys_core::Engine;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

pub type Face = (String, String, Vec<String>);
const CAPACITY: usize = 128;
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq, Eq)]
struct Phrase {
    lang: String,
    target: String,
    text: String,
}

impl Phrase {
    fn translate(&self, helper: &mut Helper) -> Option<String> {
        let answer = match helper.translate(&self.lang, &self.target, &self.text) {
            Ok((text, _)) => text,
            // The local glossary model can cover a missing translation pack.
            Err(TranslateError::Missing | TranslateError::Unsupported) => {
                let job = crate::meaning::Lookup { lang: self.lang.clone(), target: self.target.clone(), word: self.text.clone(), sentence: String::new(), noun: None };
                helper.meaning(&job, &|| true).ok()?
            }
            Err(_) => return None,
        };
        let meaning = keys_presentation::definition(&answer, &self.text, false)?;
        (meaning.to_lowercase() != self.text.to_lowercase()).then(|| meaning.to_owned())
    }
}

/// None means the translation is in flight. An empty meaning lets the
/// scheduler try another candidate when no translation is available.
fn resolve(engine: &Engine, lang: &str, word: &str, fetch: impl FnOnce(Phrase) -> Option<String>) -> Option<Face> {
    let mut face = engine.word_face(lang, word);
    if face.1.is_empty() && word.split_whitespace().nth(1).is_some() && word.len() <= 512 && !ccez_keys_core::text::looks_secret(word.into()) {
        let target = engine.default_language();
        if lang.split(['-', '_']).next() != target.split(['-', '_']).next() {
            face.1 = fetch(Phrase { lang: lang.into(), target, text: word.into() })?;
        }
    }
    Some(face)
}

/// The command-line checks have no UI loop, so they can wait for the answer.
pub fn blocking(engine: &Engine, lang: &str, word: &str) -> Face {
    resolve(engine, lang, word, |job| Some(job.translate(&mut Helper::default()).unwrap_or_default())).unwrap()
}

// Time failures at completion. A prefetched answer might first be read days later.
type Reply = Result<String, Instant>;
enum Entry {
    Pending(Receiver<Reply>),
    Ready(String),
    Failed(Instant),
}

pub struct Phrases {
    jobs: SyncSender<(Phrase, SyncSender<Reply>)>,
    cache: RefCell<VecDeque<(Phrase, Entry)>>,
}

impl Phrases {
    pub fn new() -> Self {
        let mut helper = Helper::default();
        Self::start(move |job| job.translate(&mut helper))
    }

    fn start(mut translate: impl FnMut(&Phrase) -> Option<String> + Send + 'static) -> Self {
        let (jobs, rx) = mpsc::sync_channel::<(Phrase, SyncSender<Reply>)>(8);
        std::thread::spawn(move || {
            for (job, reply) in rx {
                let _ = reply.send(translate(&job).ok_or_else(Instant::now));
            }
        });
        Self { jobs, cache: RefCell::default() }
    }

    pub fn face(&self, engine: &Engine, lang: &str, word: &str) -> Option<Face> {
        resolve(engine, lang, word, |job| self.lookup(job))
    }

    fn lookup(&self, job: Phrase) -> Option<String> {
        let mut cache = self.cache.borrow_mut();
        if let Some((_, entry)) = cache.iter_mut().find(|(key, _)| key == &job) {
            if let Entry::Pending(reply) = entry {
                *entry = match reply.try_recv() {
                    Ok(Ok(text)) => Entry::Ready(text),
                    Ok(Err(at)) => Entry::Failed(at),
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => Entry::Failed(Instant::now()),
                };
            }
            match entry {
                Entry::Ready(text) => return Some(text.clone()),
                Entry::Failed(at) if at.elapsed() < RETRY => return Some(String::new()),
                _ => cache.retain(|(key, _)| key != &job),
            }
        }
        let (tx, reply) = mpsc::sync_channel(1);
        if self.jobs.try_send((job.clone(), tx)).is_err() {
            return Some(String::new());
        }
        if cache.len() == CAPACITY {
            cache.pop_front();
        }
        cache.push_back((job, Entry::Pending(reply)));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> Phrase {
        Phrase { lang: "fr".into(), target: "de".into(), text: "billet de train".into() }
    }

    #[test]
    fn a_saved_phrase_and_its_review_share_one_complete_translation() {
        let dir = std::env::temp_dir().join(format!("keys-phrase-review-{}", std::process::id()));
        let engine = Engine::new(dir.to_string_lossy().into_owned());
        engine.set_setting("languages.default".into(), r#""de""#.into()).unwrap();
        let saved = engine.learn_phrase("fr".into(), "billet\u{a0}de train").unwrap();
        let (tx, requests) = mpsc::channel();
        let phrases = Phrases::start(move |job| {
            tx.send(job.clone()).unwrap();
            Some("Zugfahrkarte".into())
        });
        let get = || phrases.face(&engine, "fr", &saved);
        assert!(get().is_none());
        assert!(requests.recv_timeout(Duration::from_secs(2)).unwrap() == ticket());
        let until = Instant::now() + Duration::from_secs(2);
        let face = loop {
            if let Some(face) = get() {
                break face;
            }
            assert!(Instant::now() < until);
            std::thread::yield_now();
        };
        assert_eq!(face, ("billet de train".into(), "Zugfahrkarte".into(), vec![]));
        assert_eq!(get(), Some(face));
        assert!(requests.try_recv().is_err());
        engine.set_setting("languages.default".into(), r#""es""#.into()).unwrap();
        assert!(get().is_none());
        assert_eq!(requests.recv_timeout(Duration::from_secs(2)).unwrap().target, "es");
        assert_eq!(engine.learning_words().len(), 1);
        drop(engine);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skips_known_meanings_single_words_and_private_text() {
        let dir = std::env::temp_dir().join(format!("keys-phrase-local-{}", std::process::id()));
        let engine = Engine::new(dir.to_string_lossy().into_owned());
        let local = |word| resolve(&engine, "fr", word, |_| panic!("unexpected translation")).unwrap().1;
        assert_eq!(local("régime de retraite"), "pension plan");
        assert!(local("carte").is_empty());
        assert!(local("ma clé sk-abcdefghijk").is_empty());
        engine.set_setting("languages.default".into(), r#""fr""#.into()).unwrap();
        assert!(local("billet de train").is_empty());
        drop(engine);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_helper_gets_the_whole_phrase_and_rejects_echoes() {
        let mut helper = Helper::scripted(
            r#"
            read -r line
            case "$line" in *'"text":"billet de train"'*) echo '{"id":1,"text":"Zugfahrkarte"}';; *) exit 1;; esac
            read -r line; echo '{"id":2,"text":"Billet de train."}'
            read -r line; echo '{"id":3,"error":"missing"}'
            read -r line
            case "$line" in *'"word":"billet de train"'*) echo '{"id":4,"text":"Bahnfahrkarte"}';; *) exit 1;; esac
        "#,
        );
        assert_eq!(ticket().translate(&mut helper).as_deref(), Some("Zugfahrkarte"));
        assert_eq!(ticket().translate(&mut helper), None);
        assert_eq!(ticket().translate(&mut helper).as_deref(), Some("Bahnfahrkarte"));
    }

    #[test]
    fn a_failed_lookup_cools_down_then_retries() {
        let phrases = Phrases::start(|_| None);
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Err(Instant::now())).unwrap();
        phrases.cache.borrow_mut().push_back((ticket(), Entry::Pending(rx)));
        assert_eq!(phrases.lookup(ticket()).as_deref(), Some(""));
        assert_eq!(phrases.lookup(ticket()).as_deref(), Some(""));
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Err(Instant::now() - RETRY)).unwrap();
        phrases.cache.borrow_mut()[0].1 = Entry::Pending(rx);
        assert!(phrases.lookup(ticket()).is_none());
        assert_eq!(phrases.cache.borrow().len(), 1);
    }
}
