//! Missing review meanings for saved phrases only. The worker reads disk,
//! asks the words server for DeepSeek through Command Code, then tries
//! Apple locally. Typed previews and contextual cards never use this path.
use crate::apple::Helper;
use crate::worker::{TranslateError, Translator};
use ccez_keys_core::Engine;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
    fn checked(&self, answer: &str) -> Option<String> {
        let meaning = keys_presentation::definition(answer, &self.text, false)?;
        (meaning.contains(char::is_alphabetic) && meaning.to_lowercase() != self.text.to_lowercase()).then(|| meaning.to_owned())
    }

    fn apple(&self, helper: &mut Helper) -> Option<String> {
        let answer = match helper.translate(&self.lang, &self.target, &self.text) {
            Ok((text, _)) => text,
            // The local glossary model can cover a missing translation pack.
            Err(TranslateError::Missing | TranslateError::Unsupported) => {
                let job = crate::meaning::Lookup { lang: self.lang.clone(), target: self.target.clone(), word: self.text.clone(), sentence: String::new(), noun: None };
                helper.meaning(&job, &|| true).ok()?
            }
            Err(_) => return None,
        };
        self.checked(&answer)
    }

    // One file per language pair and saved form. No raw phrases in paths,
    // no eviction on restart or when the in-memory queue fills up.
    fn path(&self, dir: &Path) -> PathBuf {
        let key = Sha256::new().chain_update(&self.lang).chain_update([0]).chain_update(&self.target).chain_update([0]).chain_update(&self.text).finalize();
        dir.join("phrase-meanings").join(format!("{key:x}.json"))
    }

    fn translate(&self, engine: &Engine, dir: &Path, helper: &mut Helper) -> Option<String> {
        // Unlisted --meaning diagnostics remain local and leave no files.
        if !engine.is_learning_phrase(&self.lang, &self.text) {
            return self.apple(helper);
        }
        let path = self.path(dir);
        if let Ok(bytes) = fs::read(&path)
            && let Ok(text) = serde_json::from_slice::<String>(&bytes)
            && let Some(hit) = self.checked(&text)
        {
            return Some(hit);
        }
        let answer = engine.phrase_translation(&self.lang, &self.target, &self.text).and_then(|s| self.checked(&s)).or_else(|| self.apple(helper))?;
        // A disk failure should not hide a valid answer from this review.
        let _ = save(&path, &answer);
        Some(answer)
    }
}

fn save(path: &Path, answer: &str) -> std::io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    let result = (|| {
        file.write_all(serde_json::to_string(answer)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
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
    resolve(engine, lang, word, |job| Some(job.translate(engine, &crate::paths::data(), &mut Helper::default()).unwrap_or_default())).unwrap()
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
    pub fn new(engine: Arc<Engine>, dir: PathBuf) -> Self {
        let mut helper = Helper::default();
        Self::start(move |job| job.translate(&engine, &dir, &mut helper))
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

    /// One request through the real client to a loopback stand-in. A second
    /// call fails the test instead of silently answering from the server.
    fn serve(engine: &Engine, status: u16, body: &'static str) -> std::thread::JoinHandle<()> {
        use std::io::{BufRead, BufReader, Read};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        engine.set_setting("words.server".into(), format!("\"http://{}\"", server.local_addr().unwrap())).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut input = BufReader::new(&stream);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            assert_eq!(line, "POST /review/phrase HTTP/1.1\r\n");
            let mut n = 0;
            loop {
                line.clear();
                assert!(input.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                let lower = line.to_lowercase();
                assert!(!lower.starts_with("authorization:"));
                if let Some(len) = lower.strip_prefix("content-length:") {
                    n = len.trim().parse().unwrap();
                }
            }
            let mut data = vec![0; n];
            input.read_exact(&mut data).unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&data).unwrap(), serde_json::json!({"lang":"fr","target":"de","phrase":"billet de train"}));
            write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        })
    }

    #[test]
    fn only_learning_phrases_use_the_hub_and_success_survives_restart() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("keys-phrase-disk-{}", std::process::id()));
        let open = || Engine::new(dir.to_string_lossy().into_owned());
        let engine = open();
        engine.set_setting("languages.default".into(), r#""de""#.into()).unwrap();
        let job = ticket();
        let mut helper = Helper::scripted(r#"read -r line; echo '{"id":1,"text":"Bahnfahrkarte"}'"#);
        assert_eq!(job.translate(&engine, &dir, &mut helper).as_deref(), Some("Bahnfahrkarte"));
        assert!(!job.path(&dir).exists());
        engine.learn_phrase("fr".into(), "billet de train").unwrap();
        let server = serve(&engine, 200, r#"{"translation":"Zugfahrkarte"}"#);
        let mut no_apple = Helper::scripted("exit 1");
        assert_eq!(job.translate(&engine, &dir, &mut no_apple).as_deref(), Some("Zugfahrkarte"));
        server.join().unwrap();
        assert_eq!(fs::metadata(job.path(&dir)).unwrap().permissions().mode() & 0o777, 0o600);
        assert_ne!(job.path(&dir), Phrase { target: "es".into(), ..ticket() }.path(&dir));
        assert_ne!(job.path(&dir), Phrase { lang: "it".into(), ..ticket() }.path(&dir));
        assert_ne!(job.path(&dir), Phrase { text: "billet de bus".into(), ..ticket() }.path(&dir));
        drop(engine);
        let engine = open();
        engine.set_setting("words.server".into(), r#""""#.into()).unwrap();
        assert_eq!(job.translate(&engine, &dir, &mut no_apple).as_deref(), Some("Zugfahrkarte"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_or_unusable_reply_falls_back_to_apple_and_only_success_is_kept() {
        let dir = std::env::temp_dir().join(format!("keys-phrase-fallback-{}", std::process::id()));
        let engine = Engine::new(dir.to_string_lossy().into_owned());
        engine.set_setting("languages.default".into(), r#""de""#.into()).unwrap();
        engine.learn_phrase("fr".into(), "billet de train").unwrap();
        let job = ticket();
        let mut apple = Helper::scripted(
            r#"
            read -r line; echo '{"id":1,"error":"temporary"}'
            read -r line; echo '{"id":2,"text":"Bahnfahrkarte"}'
        "#,
        );
        let server = serve(&engine, 503, r#"{"translation":"Fahrkarte"}"#);
        assert_eq!(job.translate(&engine, &dir, &mut apple), None);
        server.join().unwrap();
        assert!(!job.path(&dir).exists());
        let server = serve(&engine, 200, r#"{"translation":"Billet de train."}"#);
        assert_eq!(job.translate(&engine, &dir, &mut apple).as_deref(), Some("Bahnfahrkarte"));
        server.join().unwrap();
        assert_eq!(job.translate(&engine, &dir, &mut Helper::scripted("exit 1")).as_deref(), Some("Bahnfahrkarte"));
        fs::remove_dir_all(dir).unwrap();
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
        assert_eq!(ticket().apple(&mut helper).as_deref(), Some("Zugfahrkarte"));
        assert_eq!(ticket().apple(&mut helper), None);
        assert_eq!(ticket().apple(&mut helper).as_deref(), Some("Bahnfahrkarte"));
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
