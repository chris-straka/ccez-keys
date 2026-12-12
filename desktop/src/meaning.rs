//! Contextual meanings stay in memory. A single worker serves the newest
//! card first, with the dictionary still visible if the model is unavailable.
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

    // Only successful results belong in the cache. An error carries the
    // best available English meaning so a later click can try again.
    fn resolve(&self, helper: &mut crate::apple::Helper) -> Result<String, String> {
        let k = &self.key;
        let explain = k.target != "en" && self.same_language();
        if explain && let Some(text) = helper.meaning(&k.lang, &k.word, &k.sentence, &self.senses, Some(&k.target)) {
            return Ok(text);
        }
        // When a paraphrase is unavailable, translate the dictionary gloss
        // for a possible synonym. Avoid a second model call on that path.
        let picked = match self.senses.as_slice() {
            [only] => Some(only.clone()),
            _ if explain => None,
            _ => helper.meaning(&k.lang, &k.word, &k.sentence, &self.senses, None),
        };
        let english = crate::cards::card_text(picked.as_deref(), &self.dictionary);
        if english.is_empty() {
            return Err("—".into());
        }
        if k.target == "en" {
            return if picked.is_some() { Ok(english) } else { Err(english) };
        }
        let Some(translated) = helper.translate_definition(&k.target, &english) else {
            return Err(english);
        };
        // Apple sometimes doubles the line break after the selected sense.
        let text = translated.lines().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        if text.is_empty() || (explain && text.to_lowercase() == k.word.to_lowercase()) {
            return Err(english);
        }
        Ok(text)
    }
}

type Answer = (Key, String);

pub struct Meanings {
    cache: Arc<Mutex<Vec<Answer>>>,
    out: Arc<Mutex<Option<Answer>>>,
    tx: mpsc::Sender<Lookup>,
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
        let (tx, rx) = mpsc::channel::<Lookup>();
        let cache: Arc<Mutex<Vec<Answer>>> = Arc::default();
        let out = Arc::default();
        let service = Self { cache: cache.clone(), out: Arc::clone(&out), tx };
        std::thread::spawn(move || {
            let mut helper = crate::apple::Helper::default();
            while let Ok(job) = rx.recv() {
                let job = rx.try_iter().last().unwrap_or(job);
                let result = job.resolve(&mut helper);
                let k = job.key;
                // A missing language or transient failure should not pin the
                // English fallback in a different language's cache.
                if let Ok(text) = &result {
                    let mut c = cache.lock().unwrap();
                    c.retain(|(old, _)| *old != k);
                    c.push((k.clone(), text.clone()));
                    let over = c.len().saturating_sub(128);
                    c.drain(..over);
                }
                *out.lock().unwrap() = Some((k, result.unwrap_or_else(|fallback| fallback)));
                wake();
            }
        });
        service
    }

    /// A closed card discards its reply. An open card accepts only a reply
    /// for this word, sentence and current input source.
    pub fn update(&self, card: Option<&mut Lookup>, target: &str) -> Option<String> {
        let answer = self.out.lock().unwrap().take();
        let job = card?;
        if job.key.target != target {
            job.key.target = target.into();
            return Some(self.lookup(job));
        }
        answer.filter(|(key, _)| *key == job.key).map(|(_, text)| text)
    }

    pub fn lookup(&self, job: &Lookup) -> String {
        if let Some((_, value)) = self.cache.lock().unwrap().iter().find(|(k, _)| *k == job.key) {
            return value.clone();
        }
        if job.key.target == "en" && let [only] = job.senses.as_slice() {
            return crate::cards::card_text(Some(only), &job.dictionary);
        }
        if self.tx.send(job.clone()).is_err() {
            return job.dictionary.clone();
        }
        job.initial()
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

    fn service() -> (Meanings, mpsc::Receiver<Lookup>) {
        let (tx, rx) = mpsc::channel();
        (Meanings { cache: Arc::default(), out: Arc::default(), tx }, rx)
    }

    #[test]
    fn switching_keyboards_reuses_only_the_right_language_and_sentence() {
        let (service, rx) = service();
        let mut job = gare("en");
        assert_eq!(service.lookup(&job), "train station");
        assert!(rx.try_recv().is_err());
        service.cache.lock().unwrap().push((gare("ja").key, "駅".into()));
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        assert_eq!(service.update(Some(&mut job), "ko").as_deref(), Some("…"));
        assert_eq!(rx.try_recv().unwrap().key.target, "ko");
        assert_eq!(service.update(Some(&mut job), "ja").as_deref(), Some("駅"));
        job.key.sentence = "Je pars de la gare.".into();
        assert_eq!(service.lookup(&job), "…");
        assert_eq!(rx.try_recv().unwrap().key.sentence, job.key.sentence);
    }

    #[test]
    fn late_results_cannot_change_a_new_or_closed_card() {
        let (service, _rx) = service();
        let mut job = gare("ja");
        let answer = || *service.out.lock().unwrap() = Some((gare("ko").key, "기차역".into()));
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
    fn matching_language_uses_a_definition_and_worker_failure_keeps_the_dictionary() {
        let (service, rx) = service();
        let job = gare("fr-CA");
        assert!(job.same_language());
        assert!(!gare("ja").same_language());
        assert_eq!(service.lookup(&job), "…");
        drop(rx);
        assert_eq!(service.lookup(&job), "train station");
    }
}
