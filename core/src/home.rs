//! Launcher shows a single review at a time. Its language mix is separate
//! from the keyboard's simultaneous screen words and from the FSRS schedule.
use crate::{Engine, LearningWord, ScreenWord, review::Review};

#[uniffi::export]
impl Engine {
    /// The caller counts turns on home, not background refreshes or empty polls.
    pub fn home_review(&self, turn: u64, skip: Option<LearningWord>, day_start: u64) -> Option<ScreenWord> {
        let languages = self.home_languages()?;
        let words = self.learning_words();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let (lang, word) = self.with_review(|r| pick(r, &languages, words, skip.as_ref(), turn, day_start, now))?;
        let (shown, meaning, tags) = self.word_face(&lang, &word);
        Some(ScreenWord { lang, word, shown, meaning, tags })
    }
}

impl Engine {
    pub(crate) fn home_languages(&self) -> Option<Vec<String>> {
        let mut languages = {
            let s = self.lock();
            if s.settings.get("learning.screen")?.as_u64()? == 0 {
                return None;
            }
            let limit = s.settings.get("learning.screen_langs")?.as_u64()? as usize;
            let mut langs = s.settings.strings("languages.learning");
            if limit > 0 {
                langs.truncate(limit);
            }
            langs
        };
        languages.dedup();
        Some(languages)
    }
}

pub(crate) fn pick(
    review: &Review,
    languages: &[String],
    words: Vec<LearningWord>,
    skip: Option<&LearningWord>,
    turn: u64,
    day_start: u64,
    now: u64,
) -> Option<(String, String)> {
    let mut due = vec![Vec::new(); languages.len()];
    let mut practice = vec![Vec::new(); languages.len()];
    let skipped = skip.map(|w| (w.lang.clone(), w.word.clone()));
    for w in words {
        let Some(i) = languages.iter().position(|l| *l == w.lang) else { continue };
        if review.due(&w.lang, &w.word, now) {
            due[i].push((w.lang, w.word));
        } else if review.available(&w.lang, &w.word, day_start, now) {
            practice[i].push((w.lang, w.word));
        }
    }

    // Leave the skipped word in its slot. Removing it shifts every later
    // word back one place, then forward again after a different language.
    let eligible = |group: &Vec<(String, String)>| !group.is_empty() && group.as_slice() != skipped.as_slice();
    let has_due = due.iter().any(eligible);
    let mut groups = if has_due {
        due
    } else if practice.iter().any(eligible) {
        practice
    } else {
        // The skipped word itself is the sole due word, or there is nothing.
        return due.into_iter().flatten().next();
    };
    let single_language = groups.iter().filter(|group| !group.is_empty()).count() == 1;
    groups.retain(eligible);

    // Give the first available language two turns in three. Use a separate
    // offset within each language so a three-word list doesn't repeat one word.
    let (index, offset) = match groups.len() {
        1 if single_language => (0, turn),
        1 => (0, turn - turn / 3),
        n if turn % 3 == 2 => {
            let others = (n - 1) as u64;
            (1 + ((turn / 3) % others) as usize, turn / 3 / others)
        }
        _ => (0, turn - turn / 3),
    };
    let group = &groups[index];
    if has_due {
        // FSRS picks the oldest overdue word before any unseen one.
        review.next(group, skipped.as_slice(), 1, now, offset as usize).pop()
    } else {
        let at = offset as usize % group.len();
        let step = usize::from(Some(&group[at]) == skipped.as_ref());
        Some(group[(at + step) % group.len()].clone())
    }
}

/// Grammar for the displayed review word. A form from another sense (a noun
/// that can also be a conjugated verb) or from an example doesn't describe it.
#[uniffi::export]
pub fn home_grammar(word: ScreenWord, card: Option<crate::Card>) -> Vec<String> {
    let mut facts = Vec::new();
    let mut add = |tag: &str| {
        let label = match tag {
            "n" | "proper noun" => "noun",
            "tr" => "transitive",
            "intr" => "intransitive",
            "m" => "masculine",
            "f" => "feminine",
            "refl" => "reflexive",
            "v" | "verb" | "suru verb" | "" => return,
            other => other,
        };
        if !facts.iter().any(|s| s == label) {
            facts.push(label.to_owned());
        }
    };
    if let Some(c) = card.filter(|c| c.word.to_lowercase() == word.word.to_lowercase()) {
        for label in c.gender.split_whitespace() {
            add(label);
        }
        if !c.lemma.is_empty() && c.lemma != c.word {
            if let Some((form, _)) = c.meanings.iter().filter_map(|m| crate::text::dictionary_form(m)).find(|(_, lemma)| *lemma == c.lemma) {
                let form = form.replace("past participle", "past-participle").replace("present participle", "present-participle");
                for label in form.split_whitespace() {
                    add(&label.replace('-', " "));
                }
            }
        } else if word.lang == "fr" && c.pos.first().is_some_and(|p| p.split([',', ';']).next() == Some("verb"))
            && ["er", "ir", "re"].iter().any(|ending| c.word.ends_with(ending))
        {
            add("infinitive");
        }
        for pos in &c.pos {
            for label in pos.split([',', ';']) {
                add(label.trim());
            }
        }
    }
    for tag in &word.tags {
        add(tag);
    }
    // Without context, picking one of two incompatible labels would mislead.
    for pair in [["transitive", "intransitive"], ["singular", "plural"], ["masculine", "feminine"]] {
        if pair.iter().all(|label| facts.iter().any(|s| s == label)) {
            facts.retain(|s| !pair.contains(&s.as_str()));
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Grade;

    #[test]
    fn review_grammar_follows_the_displayed_form_and_its_lemma() {
        let labels = |word: &str, lemma: &str, pos: &str, meaning: &str| {
            let screen = ScreenWord { lang: "fr".into(), word: word.into(), shown: word.into(), meaning: String::new(), tags: vec![] };
            let card = crate::Card {
                word: word.into(), lemma: lemma.into(), reading: String::new(), gender: String::new(), article: String::new(),
                pos: vec![pos.into()], meanings: vec![meaning.into()], credit: String::new(), status: crate::WordStatus::Learning,
            };
            home_grammar(screen, Some(card))
        };
        assert_eq!(labels("vendre", "", "verb", "to sell"), ["infinitive"]);
        assert_eq!(labels("vendu", "vendre", "verb", "past participle of vendre"), ["past participle"]);
        assert_eq!(labels("venaient", "venir", "verb", "third-person plural imperfect indicative of venir"), ["third person", "plural", "imperfect", "indicative"]);
        assert_eq!(labels("livre", "", "noun", "first-person singular present indicative of livrer"), ["noun"]);
        assert!(labels("suis", "être", "verb", "first-person singular present indicative of suivre").is_empty());
        assert_eq!(labels("monter", "", "verb, transitive, intransitive", "to go up"), ["infinitive"]);
    }

    fn word(lang: &str, word: &str) -> LearningWord {
        LearningWord { lang: lang.into(), word: word.into() }
    }

    #[test]
    fn first_active_language_has_two_turns_in_three_and_the_others_take_turns_in_order() {
        let r = Review::default();
        let words = vec![word("fr", "lune"), word("de", "Mond"), word("es", "luna"), word("it", "luna")];
        let turns = |order: &[&str]| {
            let langs = order.iter().map(|l| l.to_string()).collect::<Vec<_>>();
            (0..6).map(|i| pick(&r, &langs, words.clone(), None, i, 10, 20).unwrap().0).collect::<Vec<_>>()
        };
        assert_eq!(turns(&["fr", "de", "es"]), ["fr", "fr", "de", "fr", "fr", "es"]);
        assert_eq!(turns(&["ja", "es", "fr", "de"]), ["es", "es", "fr", "es", "es", "de"]);
        assert_eq!(turns(&["fr"]), ["fr"; 6]);
        assert!(pick(&r, &[], words, None, 0, 10, 20).is_none());
    }

    #[test]
    fn swiping_through_languages_preserves_each_lists_position() {
        let mut r = Review::default();
        let words = vec![
            word("fr", "livre"),
            word("fr", "lune"),
            word("fr", "maison"),
            word("fr", "soleil"),
            word("de", "Buch"),
            word("es", "libro"),
        ];
        let langs = ["fr".into(), "de".into(), "es".into()];
        let swipe = |r: &Review, langs: &[String]| {
            let mut skip = None;
            (0..6)
                .map(|turn| {
                    let (lang, text) = pick(r, langs, words.clone(), skip.as_ref(), turn, 1000, 1200).unwrap();
                    skip = Some(word(&lang, &text));
                    text
                })
                .collect::<Vec<_>>()
        };
        let expected = ["livre", "lune", "Buch", "maison", "soleil", "libro"];
        assert_eq!(swipe(&r, &langs), expected);
        assert_eq!(swipe(&r, &langs[..2]), ["livre", "lune", "Buch", "maison", "soleil", "Buch"]);
        for w in words.iter() {
            r.grade(&w.lang, &w.word, Grade::Easy, 900).unwrap();
        }
        assert_eq!(swipe(&r, &langs), expected);
        assert_eq!(swipe(&r, &langs[..2]), ["livre", "lune", "Buch", "maison", "soleil", "Buch"]);
    }

    #[test]
    fn swipes_do_not_grade_and_due_beats_practice_in_any_language() {
        let mut r = Review::default();
        r.grade("fr", "hier", Grade::Easy, 900).unwrap();
        r.grade("fr", "jour", Grade::Good, 1001).unwrap();
        let words = vec![word("fr", "jour"), word("fr", "hier"), word("de", "Tag")];
        let langs = ["fr".into(), "de".into()];
        let before = r.export();
        let next = |skip, now| pick(&r, &langs, words.clone(), skip, 0, 1000, now).unwrap().1;
        assert_eq!(next(None, 1005), "Tag");
        assert_eq!(next(Some(&words[2]), 1005), "hier");
        assert_eq!(next(None, r.due_at("fr", "jour").unwrap()), "jour");
        assert_eq!(r.export(), before);
        assert!(pick(&r, &langs, vec![words[0].clone()], None, 0, 1000, 1005).is_none());
        assert_eq!(pick(&r, &langs, vec![words[2].clone()], Some(&words[2]), 0, 1000, 1005).unwrap().1, "Tag");
    }

    #[test]
    fn overdue_first_and_other_languages_do_not_get_stuck_on_one_new_word() {
        let mut r = Review::default();
        r.grade("fr", "jour", Grade::Again, 1000).unwrap();
        let words = vec![word("fr", "mer"), word("fr", "jour"), word("de", "Tag"), word("de", "Meer"), word("de", "Weg")];
        let choose = |turn| pick(&r, &["fr".into(), "de".into()], words.clone(), None, turn, 1000, 3000).unwrap().1;
        assert_eq!(choose(0), "jour");
        assert_eq!([choose(2), choose(5), choose(8)], ["Tag", "Meer", "Weg"]);
    }
}
