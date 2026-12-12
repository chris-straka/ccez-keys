//! Contextual meanings stay in memory. A single worker serves the newest
//! card first, with the dictionary still visible if the model is unavailable.
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    lang: String,
    word: String,
    sentence: String,
}

pub fn key(lang: &str, word: &str, sentence: &str) -> Key {
    Key { lang: lang.into(), word: word.into(), sentence: sentence.into() }
}

type Answer = (Key, String);

pub struct Meanings {
    cache: Arc<Mutex<Vec<Answer>>>,
    pub out: Arc<Mutex<Option<Answer>>>,
    tx: mpsc::Sender<(Key, Vec<String>)>,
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
        let (tx, rx) = mpsc::channel::<(Key, Vec<String>)>();
        let cache: Arc<Mutex<Vec<Answer>>> = Arc::default();
        let out = Arc::default();
        let service = Self { cache: cache.clone(), out: Arc::clone(&out), tx };
        std::thread::spawn(move || {
            let mut helper = crate::apple::Helper::default();
            while let Ok(job) = rx.recv() {
                let (k, senses) = rx.try_iter().last().unwrap_or(job);
                let Some(text) = helper.meaning(&k.lang, &k.word, &k.sentence, &senses) else { continue };
                {
                    let mut c = cache.lock().unwrap();
                    c.retain(|(old, _)| *old != k);
                    c.push((k.clone(), text.clone()));
                    let over = c.len().saturating_sub(128);
                    c.drain(..over);
                }
                *out.lock().unwrap() = Some((k, text));
                wake();
            }
        });
        service
    }

    pub fn known(&self, key: &Key) -> Option<String> {
        self.cache.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    pub fn ask(&self, key: Key, senses: Vec<String>) {
        let _ = self.tx.send((key, senses));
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
