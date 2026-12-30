//! Validate explicit selections. Only Words chooses a base form for sync.
use crate::{Engine, WordStatus};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

// Match the short phrases saved by ccez-lang and the Mac Service's NSWordLimit.
const PHRASE_WORDS: usize = 6;

#[derive(uniffi::Record)]
pub struct SelectedWord {
    pub word: String,
    /// Likely languages in learning order.
    pub matches: Vec<String>,
    /// All other learning languages remain available.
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
        self.save_selection(lang, &text, 1).is_some()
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
        self.save_selection(lang, text, PHRASE_WORDS)
    }

    fn resolve_selection(&self, text: &str, limit: usize) -> Option<SelectedWord> {
        let word = clean(text, limit)?;
        let mut matches = Vec::new();
        let mut unchecked = Vec::new();
        // The language picker can rank suggestions using typing word lists.
        // It must never filter a selection or rewrite its spelling.
        for lang in self.setting_strings("languages.learning".into()) {
            if lang == "en" {
                continue;
            }
            if word
                .split(' ')
                .all(|w| self.knows_word(lang.clone(), w.to_lowercase()))
            {
                matches.push(lang);
            } else {
                unchecked.push(lang);
            }
        }
        Some(SelectedWord {
            word,
            matches,
            unchecked,
        })
    }

    /// Saving twice never toggles a word off or resets a review.
    fn save_selection(&self, lang: String, text: &str, limit: usize) -> Option<String> {
        let word = clean(text, limit)?;
        if lang == "en"
            || !self
                .setting_strings("languages.learning".into())
                .contains(&lang)
        {
            return None;
        }
        self.save_occurrence(lang, word.clone(), word.clone(), 0, WordStatus::Learning)
            .then_some(word)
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
    fn a_phrase_keeps_its_spelling_and_leaves_its_words_alone() {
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
        assert_eq!(
            selected
                .matches
                .iter()
                .chain(&selected.unchecked)
                .collect::<Vec<_>>(),
            ["fr"]
        );
        let partial = engine.selected_phrase("régimes ohne").unwrap();
        assert_eq!(
            partial
                .matches
                .iter()
                .chain(&partial.unchecked)
                .collect::<Vec<_>>(),
            ["fr"]
        );
        assert!(engine.learn_phrase("en".into(), phrase).is_none());
        assert!(
            engine
                .learn_phrase("fr".into(), "régimes\nde retraite")
                .is_none()
        );
        assert!(engine.learning_words().is_empty());
        // With no sentence or server a chosen phrase stays exactly as selected.
        assert_eq!(
            engine.learn_phrase("fr".into(), phrase).as_deref(),
            Some(phrase)
        );
        let words = engine.learning_words();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].word, phrase);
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
