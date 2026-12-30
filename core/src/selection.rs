//! Resolve explicit selections locally. Only the save step changes vocabulary.
use crate::{Engine, WordStatus};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

// Match the short phrases saved by ccez-lang and the Mac Service's NSWordLimit.
const PHRASE_WORDS: usize = 6;

#[derive(uniffi::Record)]
pub struct SelectedWord {
    pub word: String,
    /// Languages with a matching dictionary entry, in learning order.
    pub matches: Vec<String>,
    /// Languages without a dictionary or with only a partial phrase match.
    pub unchecked: Vec<String>,
}

fn clean(text: &str, limit: usize) -> Option<String> {
    if text.len() > 512 {
        return None;
    }
    let text = text
        .trim()
        .trim_matches(|c: char| "«»“”‘’„\"'()[]{}.,!?¡¿…:;。、《》「」".contains(c))
        .trim();
    // Browser selections can contain nonbreaking spaces. Keep line breaks
    // and control characters out, including the menu's language delimiter.
    if text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return None;
    }
    let parts: Vec<_> = text.split_whitespace().collect();
    if !(1..=limit).contains(&parts.len()) {
        return None;
    }
    let word: String = parts.join(" ").nfc().collect();
    if word.chars().count() > 64
        || !word.split(' ').all(valid_word)
        || crate::text::looks_secret(word.clone())
    {
        return None;
    }
    Some(word)
}

fn valid_word(word: &str) -> bool {
    if !word.starts_with(char::is_alphabetic) {
        return false;
    }
    let mut join = false;
    for c in word.chars() {
        if c.is_alphabetic() {
            join = false;
        } else if !join && matches!(c, '-' | '’' | '\'' | '‐' | '‑' | '\u{200c}' | '\u{200d}')
        {
            join = true;
        } else if join || !is_combining_mark(c) {
            return false;
        }
    }
    !join
}

// Android's selection and Share intents still accept one word.
#[uniffi::export]
impl Engine {
    pub fn selected_word(&self, text: String) -> Option<SelectedWord> {
        self.resolve_selection(&text, 1)
    }

    pub fn learn_selection(&self, lang: String, text: String) -> bool {
        self.save_selection(lang, &text, 1, None).is_some()
    }

    /// A deliberate save from a displayed example. The selected form stays
    /// separate from the dictionary headword when it goes to Words.
    pub fn learn_sentence_word(&self, lang: String, text: String, sentence: String) -> bool {
        self.save_selection(lang, &text, 1, Some(sentence))
            .is_some()
    }

    pub fn learn_usage(&self, lang: String, word: String, term: String, sentence: String) {
        if crate::text::looks_secret(sentence.clone()) {
            self.set_word_status(lang, word, WordStatus::Learning);
        } else if let Some(head) = self.learn.words.headword(&lang, &word, None) {
            if self
                .learn
                .statuses
                .learn_in(&lang, &head, &term, &sentence)
                .is_err()
            {
                self.set_word_status(lang, word, WordStatus::Learning);
            }
        }
    }
}

impl Engine {
    pub fn selected_phrase(&self, text: &str) -> Option<SelectedWord> {
        self.resolve_selection(text, PHRASE_WORDS)
    }

    /// Recheck queued and synced entries against the same rules as a new save.
    /// A matching form alone is insufficient. Only send the saved entry.
    pub fn is_learning_phrase(&self, lang: &str, phrase: &str) -> bool {
        phrase.contains(' ')
            && clean(phrase, PHRASE_WORDS).as_deref() == Some(phrase)
            && self.learn.statuses.status(lang, phrase) == ccez_lang_core::status::Status::Learning
    }

    /// Return the saved form so an early translation matches the later review.
    pub fn learn_phrase(&self, lang: String, text: &str) -> Option<String> {
        self.save_selection(lang, text, PHRASE_WORDS, None)
    }

    fn resolve_selection(&self, text: &str, limit: usize) -> Option<SelectedWord> {
        let word = clean(text, limit)?;
        let mut matches = Vec::new();
        let mut unchecked = Vec::new();
        let mut partial = Vec::new();
        let dict = &self.learn.words;
        for lang in self.setting_strings("languages.learning".into()) {
            if lang == "en" {
                continue;
            }
            if !dict.ready(&lang) {
                if word
                    .split(' ')
                    .all(|w| self.knows_word(lang.clone(), w.to_lowercase()))
                {
                    matches.push(lang);
                } else {
                    unchecked.push(lang);
                }
            } else if dict.headword(&lang, &word, None).is_some() {
                // headword can inflect just the first word. "se" alone would
                // make "se vantent" look like a match in a dozen languages.
                if let Some((_, rest)) = word.split_once(' ')
                    && dict.lookup(&lang, &word, None).is_none()
                    && rest
                        .split(' ')
                        .any(|w| dict.headword(&lang, w, None).is_none())
                {
                    partial.push(lang);
                } else {
                    matches.push(lang);
                }
            }
        }
        if matches.is_empty() {
            unchecked.extend(partial);
        }
        // An English homograph can still be a real match (le pain).
        if !unchecked.is_empty()
            && word.split(' ').all(|part| {
                include_str!("../../data/words/en.txt")
                    .lines()
                    .any(|w| w.eq_ignore_ascii_case(part))
            })
        {
            unchecked.clear();
        }
        Some(SelectedWord {
            word,
            matches,
            unchecked,
        })
    }

    /// Saving twice never toggles a word off or resets a review.
    fn save_selection(
        &self,
        lang: String,
        text: &str,
        limit: usize,
        sentence: Option<String>,
    ) -> Option<String> {
        let word = clean(text, limit)?;
        if lang == "en"
            || !self
                .setting_strings("languages.learning".into())
                .contains(&lang)
        {
            return None;
        }
        if self.word_status(lang.clone(), word.clone()) != WordStatus::Learning {
            if let Some(sentence) = sentence {
                self.learn_usage(lang.clone(), word.clone(), word.clone(), sentence);
            } else {
                self.set_word_status(lang.clone(), word.clone(), WordStatus::Learning);
            }
        }
        if self.word_status(lang.clone(), word.clone()) != WordStatus::Learning {
            return None;
        }
        Some(
            self.learn
                .words
                .headword(&lang, &word, None)
                .unwrap_or(word),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_one_word_only() {
        for (text, word) in [
            (" «e\u{301}pingle», ", "épingle"),
            ("s’attarder", "s’attarder"),
            ("「猫」", "猫"),
            ("après-midi", "après-midi"),
            ("भाषा", "भाषा"),
        ] {
            assert_eq!(clean(text, 1).as_deref(), Some(word));
        }
        for text in [
            "",
            "  ",
            "123",
            "un mot",
            "mot\nclé",
            "mot@clé",
            "test-42",
            "-a",
            "a--b",
            "mot/",
            "a\0b",
            &"é".repeat(65),
        ] {
            assert!(clean(text, 1).is_none());
        }
    }

    #[test]
    fn short_phrases_validate_every_word_and_keep_one_line() {
        for (text, phrase) in [
            (
                " « re\u{301}gimes\u{a0}de  retraite », ",
                "régimes de retraite",
            ),
            ("s’occuper de l’après-midi", "s’occuper de l’après-midi"),
            ("à la fin de la journée", "à la fin de la journée"),
        ] {
            assert_eq!(clean(text, PHRASE_WORDS).as_deref(), Some(phrase));
        }
        for text in [
            "à la fin de la journée suivante",
            "régimes\nde retraite",
            "régimes\tde retraite",
            "régimes\u{2028}de retraite",
            "régimes de- retraite",
            "régimes -de retraite",
            "régimes de 2026",
            "régimes de\0retraite",
            "régimes de@retraite",
            "régimes de sk-abcdefghijk",
            &format!("de {}", "é".repeat(62)),
            &format!("de {}retraite", " ".repeat(512)),
        ] {
            assert!(clean(text, PHRASE_WORDS).is_none());
        }
    }

    #[test]
    fn a_phrase_has_one_dictionary_form_and_leaves_its_words_alone() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("keys-phrase-{}", std::process::id()));
        let engine = Engine::new(root.to_string_lossy().into_owned());
        engine
            .set_setting("languages.learning".into(), r#"["fr","en"]"#.into())
            .unwrap();
        let path = root.join("fr.tsv.gz");
        let mut gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&path).unwrap(),
            flate2::Compression::default(),
        );
        writeln!(
            gz,
            "régimes\t[\"\",[],[[\"régime\",\"pluriel de régime\"]]]"
        )
        .unwrap();
        writeln!(gz, "régime\t[\"\",[[\"noun\",\"m\",[\"système\"]]],[]]").unwrap();
        writeln!(gz, "de\t[\"\",[[\"preposition\",\"\",[\"origine\"]]],[]]").unwrap();
        writeln!(gz, "retraite\t[\"\",[[\"noun\",\"f\",[\"pension\"]]],[]]").unwrap();
        gz.finish().unwrap();
        engine.learn.words.install("fr", &path).unwrap();

        let phrase = "régimes de retraite";
        assert!(engine.selected_word(phrase.into()).is_none());
        let selected = engine.selected_phrase(phrase).unwrap();
        assert_eq!(selected.matches, ["fr"]);
        assert!(selected.unchecked.is_empty());
        let partial = engine.selected_phrase("régimes ohne").unwrap();
        assert!(partial.matches.is_empty());
        assert_eq!(partial.unchecked, ["fr"]);
        assert!(engine.learn_phrase("en".into(), phrase).is_none());
        assert!(
            engine
                .learn_phrase("fr".into(), "régimes\nde retraite")
                .is_none()
        );
        assert!(engine.learning_words().is_empty());
        for text in [
            selected.word.as_str(),
            "régime de retraite",
            "régimes\u{a0}de  retraite",
        ] {
            assert_eq!(
                engine.learn_phrase("fr".into(), text).as_deref(),
                Some("régime de retraite")
            );
        }
        let words = engine.learning_words();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].word, "régime de retraite");
        assert_eq!(engine.word_face("fr", &words[0].word).1, "pension plan");
        // The dictionary knows "régime" alone. It cannot define this phrase.
        assert!(!engine.word_face("fr", "régime").1.is_empty());
        assert!(
            engine
                .card_meaning("fr".into(), "régime de travail".into())
                .is_empty()
        );
        assert_eq!(
            engine.word_status("fr".into(), phrase.into()),
            WordStatus::Learning
        );
        for part in phrase.split(' ') {
            assert_eq!(
                engine.word_status("fr".into(), part.into()),
                WordStatus::New
            );
        }
        drop(engine);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn requires_an_explicit_learning_language_and_does_not_toggle() {
        let root = std::env::temp_dir().join(format!("keys-selected-{}", std::process::id()));
        let engine = Engine::new(root.to_string_lossy().into_owned());
        let selected = engine.selected_word("«épingle»".into()).unwrap();
        assert!(selected.unchecked.contains(&"fr".into()));
        assert_eq!(
            engine.word_status("fr".into(), selected.word.clone()),
            WordStatus::New
        );
        assert!(!engine.learn_selection("en".into(), selected.word.clone()));
        assert!(!engine.learn_selection("xxx".into(), selected.word.clone()));
        assert!(!engine.learn_selection("fr".into(), "deux mots".into()));
        assert!(engine.learn_sentence_word(
            "fr".into(),
            selected.word.clone(),
            "Avant. Voici une épingle. Après.".into()
        ));
        let usage = std::fs::read_to_string(root.join("statuses/pending-usage.json")).unwrap();
        assert!(usage.contains("Voici une épingle."));
        assert!(!usage.contains("Avant") && !usage.contains("Après"));
        for _ in 0..2 {
            assert!(engine.learn_selection("fr".into(), selected.word.clone()));
        }
        assert_eq!(
            engine.word_status("fr".into(), selected.word),
            WordStatus::Learning
        );
        drop(engine);
        std::fs::remove_dir_all(root).unwrap();
    }
}
