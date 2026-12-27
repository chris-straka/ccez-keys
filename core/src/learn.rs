//! The learning side, over ccez-lang-core: a sentence's words with their
//! readings and the owner's status for each (the strip), a word's card,
//! statuses set and synced with ccez-words. Never logs words.

use std::path::{Path, PathBuf};

use ccez_lang_core::status::{Status, Statuses};
use ccez_lang_core::words::Words;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WordStatus {
    New,
    Learning,
    Known,
}

impl From<Status> for WordStatus {
    fn from(s: Status) -> Self {
        match s {
            Status::New => WordStatus::New,
            Status::Learning => WordStatus::Learning,
            Status::Known => WordStatus::Known,
        }
    }
}

impl From<WordStatus> for Status {
    fn from(s: WordStatus) -> Self {
        match s {
            WordStatus::New => Status::New,
            WordStatus::Learning => Status::Learning,
            WordStatus::Known => Status::Known,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Ruby {
    pub text: String,
    /// Furigana or pinyin over `text`; empty when none.
    pub rt: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct StripWord {
    pub text: String,
    /// A word (not a space or a mark).
    pub word: bool,
    /// The dictionary form, when it differs.
    pub lemma: String,
    pub ruby: Vec<Ruby>,
    pub status: WordStatus,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Card {
    pub word: String,
    pub lemma: String,
    pub reading: String,
    pub gender: String,
    pub article: String,
    /// Parts of speech, in order, without repeats.
    pub pos: Vec<String>,
    /// The first few meanings.
    pub meanings: Vec<String>,
    pub credit: String,
    pub status: WordStatus,
}

pub struct Learn {
    pub words: Words,
    pub statuses: Statuses,
    rt: tokio::runtime::Runtime,
}

impl Learn {
    pub fn new(dir: &Path) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        Learn { words: Words::new(dir.join("dict")), statuses: Statuses::new(dir.join("statuses")), rt }
    }

    pub fn dict_dir(dir: &Path) -> PathBuf {
        dir.join("dict")
    }

    /// A word's status, by the form every app saves it under: its
    /// dictionary headword (`Words::headword`, ccez-lang-core v0.1.2), so
    /// "freiner" known covers "freinent". A status still kept under the
    /// form met (from before the move; ccez-words sends it on to the
    /// headword) is found too.
    pub(crate) fn status_of(&self, lang: &str, word: &str, lemma: &str) -> WordStatus {
        if let Some(head) = self.words.headword(lang, word, if lemma.is_empty() { None } else { Some(lemma) }) {
            let by_head = self.statuses.status(lang, &head);
            if by_head != Status::New {
                return by_head.into();
            }
        }
        let by_lemma = if lemma.is_empty() { Status::New } else { self.statuses.status(lang, lemma) };
        if by_lemma != Status::New { by_lemma.into() } else { self.statuses.status(lang, word).into() }
    }

    /// Sets a word's status under its headword, as every app saves it.
    /// None (a number, a name, a fragment): nothing to save. New clears
    /// the word under the form met and its headword alike.
    pub fn set_status(&self, lang: &str, word: &str, status: Status) {
        match status {
            Status::New => {
                self.statuses.set(lang, word, Status::New);
                if let Some(head) = self.words.headword(lang, word, None) {
                    self.statuses.set(lang, &head, Status::New);
                }
            }
            s => {
                let Some(head) = self.words.headword(lang, word, None) else { return };
                self.statuses.set(lang, &head, s);
            }
        }
    }

    pub fn tokens(&self, lang: &str, text: &str) -> Vec<StripWord> {
        self.words
            .tokens(lang, text)
            .into_iter()
            .map(|t| {
                let lemma = t.lemma.clone().unwrap_or_default();
                let status = if t.word { self.status_of(lang, &t.text, &lemma) } else { WordStatus::New };
                let ruby = if t.ruby.is_empty() {
                    vec![Ruby { text: t.text.clone(), rt: String::new() }]
                } else {
                    t.ruby.iter().map(|r| Ruby { text: r.text.clone(), rt: r.rt.clone().unwrap_or_default() }).collect()
                };
                StripWord { text: t.text, word: t.word, lemma, ruby, status }
            })
            .collect()
    }

    pub fn card(&self, lang: &str, word: &str, lemma: &str) -> Option<Card> {
        let e = self.words.lookup(lang, word, if lemma.is_empty() { None } else { Some(lemma) })?;
        let mut pos: Vec<String> = Vec::new();
        for s in &e.senses {
            if !s.pos.is_empty() && !pos.contains(&s.pos) {
                pos.push(s.pos.clone());
            }
        }
        // One meaning per sense first ("est": east, then "third-person singular
        // of être"), no repeats, then the rest.
        let mut meanings: Vec<String> = Vec::new();
        // A form's note carries its word's meaning along: "… of être (to be)".
        let first = |s: &ccez_lang_core::words::Sense| -> Option<String> {
            let m = s.meanings.first()?;
            match s.meanings.get(1) {
                Some(next) if m.contains(" of ") && !crate::text::form_tag(m.clone()).is_empty() => {
                    // Without a leading label: "(copulative) to be" → "to be".
                    let next = next.strip_prefix('(').and_then(|r| r.split_once(") ")).map_or(next.as_str(), |(_, rest)| rest);
                    Some(format!("{m} ({next})"))
                }
                _ => Some(m.clone()),
            }
        };
        let firsts: Vec<String> = e.senses.iter().filter_map(first).collect();
        let rest = e.senses.iter().flat_map(|s| s.meanings.iter().skip(1).cloned());
        for m in firsts.into_iter().chain(rest) {
            let m = &m;
            if meanings.len() == 8 {
                break;
            }
            if !meanings.iter().any(|x| x.eq_ignore_ascii_case(m)) {
                meanings.push(m.clone());
            }
        }
        let key_lemma = e.lemma.clone().unwrap_or_default();
        Some(Card {
            status: self.status_of(lang, word, &key_lemma),
            word: e.word,
            lemma: key_lemma,
            reading: e.reading.unwrap_or_default(),
            gender: e.gender.unwrap_or_default(),
            article: e.article.unwrap_or_default(),
            pos,
            meanings,
            credit: e.source,
        })
    }

    pub fn block_on<F: std::future::Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }

    /// Pulls and pushes statuses; returns how many came down.
    pub fn sync(&self, server: &str, from: &str) -> Result<u32, String> {
        self.rt.block_on(self.statuses.sync(server, from)).map(|v| v.len() as u32).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Small dictionaries on disk, the way the apps pack them.
    fn learn_with_dicts() -> (Learn, PathBuf) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ccez-keys-learn-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let learn = Learn::new(&dir);
        let pack = |lang: &str, lines: &[&str]| {
            let file = dir.join(format!("{lang}.tsv.gz"));
            let mut gz = flate2::write::GzEncoder::new(
                std::fs::File::create(&file).unwrap(),
                flate2::Compression::default(),
            );
            for line in lines {
                writeln!(gz, "{line}").unwrap();
            }
            gz.finish().unwrap();
            learn.words.install(lang, &file).unwrap();
        };
        pack(
            "fr",
            &[
                "freinent\t[\"\",[],[[\"freiner\",\"inflection of freiner: third-person plural present indicative\"]]]",
                "freiner\t[\"/fʁe.ne/\",[[\"verb\",\"\",[\"to brake\"]]],[]]",
                "maison\t[\"/mɛ.zɔ̃/\",[[\"noun\",\"f\",[\"house\"]]],[]]",
            ],
        );
        pack(
            "de",
            &[
                "Wasser\t[\"/ˈvasɐ/\",[[\"noun\",\"n\",[\"water\"]]],[]]",
                "häuser\t[\"\",[],[[\"Haus\",\"plural of Haus\"]]]",
                "Haus\t[\"/haʊ̯s/\",[[\"noun\",\"n\",[\"house\"]]],[]]",
            ],
        );
        pack(
            "ja",
            &[
                "#1328820\t[[\"種\"],[\"たね\"],1,[[[\"noun\"],[\"seed (e.g. of a plant)\",\"pip\"]]]]",
                "種\t[1328820]",
            ],
        );
        (learn, dir)
    }

    #[test]
    fn examples_do_not_turn_the_next_meaning_into_a_form_note() {
        let (learn, dir) = learn_with_dicts();
        let seed = learn.card("ja", "種", "").unwrap();
        assert_eq!(seed.meanings, ["seed (e.g. of a plant)", "pip"]);
        assert_eq!(crate::gloss::short_gloss("種", &seed.meanings, |_| vec![]).1, "seed; pip");
        let plural = learn.card("de", "häuser", "").unwrap();
        assert!(plural.meanings.iter().any(|m| m == "plural of Haus (house)"), "{:?}", plural.meanings);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn statuses_go_through_the_headword() {
        let (learn, dir) = learn_with_dicts();
        // Saved by its form, kept under its headword; the headword's
        // status covers every form.
        learn.set_status("fr", "freinent", Status::Learning);
        assert_eq!(learn.statuses.words("fr", Status::Learning), ["freiner"]);
        assert_eq!(learn.status_of("fr", "freinent", ""), WordStatus::Learning);
        assert_eq!(learn.status_of("fr", "freiner", ""), WordStatus::Learning);
        learn.set_status("fr", "freiner", Status::Known);
        assert_eq!(learn.status_of("fr", "freinent", ""), WordStatus::Known);
        // A German noun in lower case is its noun; a plural its word.
        learn.set_status("de", "wasser", Status::Learning);
        learn.set_status("de", "Häuser", Status::Known);
        assert_eq!(learn.statuses.words("de", Status::Learning), ["Wasser"]);
        assert_eq!(learn.status_of("de", "häuser", ""), WordStatus::Known);
        assert_eq!(learn.status_of("de", "Haus", ""), WordStatus::Known);
        // The strip sees it too: a form in a sentence takes its headword's status.
        let toks = learn.tokens("fr", "ils freinent");
        assert!(
            toks.iter()
                .any(|t| t.text == "freinent" && t.status == WordStatus::Known),
            "{toks:?}"
        );
        // New clears it, asked by either form.
        learn.set_status("fr", "freinent", Status::New);
        assert_eq!(learn.status_of("fr", "freiner", ""), WordStatus::New);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_word_with_no_headword_saves_nothing() {
        let (learn, dir) = learn_with_dicts();
        learn.set_status("fr", "2024", Status::Learning);
        learn.set_status("fr", "fre", Status::Known);
        learn.set_status("de", "Trump", Status::Learning);
        assert!(learn.statuses.words("fr", Status::Learning).is_empty());
        assert!(learn.statuses.words("fr", Status::Known).is_empty());
        assert!(learn.statuses.words("de", Status::Learning).is_empty());
        assert_eq!(learn.status_of("fr", "maison", ""), WordStatus::New);
        // Still kept from before the move, under its form: found, and
        // clearing by the form takes it out.
        learn.statuses.set("fr", "freinent", Status::Learning);
        assert_eq!(learn.status_of("fr", "freinent", ""), WordStatus::Learning);
        learn.set_status("fr", "freinent", Status::New);
        assert_eq!(learn.status_of("fr", "freinent", ""), WordStatus::New);
        let _ = std::fs::remove_dir_all(dir);
    }
}
