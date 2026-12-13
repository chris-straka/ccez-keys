//! An explicit text selection from another app. Resolve it locally and let the
//! learner choose the language before anything enters the shared word list.
use crate::{Engine, WordStatus};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(uniffi::Record)]
pub struct SelectedWord {
    pub word: String,
    /// Languages with a matching dictionary entry, in learning order.
    pub matches: Vec<String>,
    /// The learner can still choose a language with no dictionary installed.
    pub unchecked: Vec<String>,
}

fn clean(text: &str) -> Option<String> {
    if text.len() > 512 {
        return None;
    }
    let word: String = text
        .trim()
        .trim_matches(|c: char| "«»“”‘’„\"'()[]{}.,!?¡¿…:;。、《》「」".contains(c))
        .nfc()
        .collect();
    if !(1..=64).contains(&word.chars().count())
        || !word.starts_with(char::is_alphabetic)
        || crate::text::looks_secret(word.clone())
    {
        return None;
    }
    let mut join = false;
    for c in word.chars() {
        if c.is_alphabetic() {
            join = false;
        } else if !join && matches!(c, '-' | '’' | '\'' | '‐' | '‑' | '\u{200c}' | '\u{200d}')
        {
            join = true;
        } else if join || !is_combining_mark(c) {
            return None;
        }
    }
    (!join).then_some(word)
}

#[uniffi::export]
impl Engine {
    pub fn selected_word(&self, text: String) -> Option<SelectedWord> {
        let word = clean(&text)?;
        let mut matches = Vec::new();
        let mut unchecked = Vec::new();
        for lang in self.setting_strings("languages.learning".into()) {
            if lang == "en" {
                continue;
            }
            if !self.learn.words.ready(&lang) {
                if self.knows_word(lang.clone(), word.to_lowercase()) {
                    matches.push(lang);
                } else {
                    unchecked.push(lang);
                }
            } else if self.learn.words.headword(&lang, &word, None).is_some() {
                matches.push(lang);
            }
        }
        // An English homograph can still be a real match (le pain).
        if !unchecked.is_empty()
            && include_str!("../../data/words/en.txt")
                .lines()
                .any(|w| w.eq_ignore_ascii_case(&word))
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
    pub fn learn_selection(&self, lang: String, text: String) -> bool {
        let Some(word) = clean(&text) else {
            return false;
        };
        if lang == "en"
            || !self
                .setting_strings("languages.learning".into())
                .contains(&lang)
        {
            return false;
        }
        if self.word_status(lang.clone(), word.clone()) != WordStatus::Learning {
            self.set_word_status(lang.clone(), word.clone(), WordStatus::Learning);
        }
        self.word_status(lang, word) == WordStatus::Learning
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
            assert_eq!(clean(text).as_deref(), Some(word));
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
            assert!(clean(text).is_none());
        }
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
