//! Launcher shows a single review at a time. Its language mix is separate
//! from the keyboard's simultaneous screen words and from the FSRS schedule.
use crate::{Engine, LearningWord, ScreenWord, review::Review};

#[uniffi::export]
impl Engine {
    /// The caller counts turns on home, not background refreshes or empty polls.
    pub fn home_review(&self, turn: u64, skip: Option<LearningWord>, day_start: u64) -> Option<ScreenWord> {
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
        let words = self.learning_words();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let (lang, word) = self.with_review(|r| pick(r, &languages, words, skip.as_ref(), turn, day_start, now))?;
        let (shown, meaning, tags) = self.word_face(&lang, &word);
        Some(ScreenWord { lang, word, shown, meaning, tags })
    }
}

fn pick(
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
    let mut skipped_due = None;
    for w in words {
        let Some(i) = languages.iter().position(|l| *l == w.lang) else { continue };
        let skip_this = Some(&w) == skip;
        if review.due(&w.lang, &w.word, now) {
            if skip_this {
                skipped_due = Some((w.lang, w.word));
            } else {
                due[i].push((w.lang, w.word));
            }
        } else if !skip_this && review.available(&w.lang, &w.word, day_start, now) {
            practice[i].push((w.lang, w.word));
        }
    }

    // Only fall back to practice after all due words (except a swipe) are exhausted.
    let has_due = due.iter().any(|group| !group.is_empty());
    let mut groups = if has_due { due } else { practice };
    groups.retain(|group| !group.is_empty());
    if groups.is_empty() {
        return skipped_due;
    }

    // Give the first available language two turns in three. Use a separate
    // offset within each language so a three-word list doesn't repeat one word.
    let (index, offset) = match groups.len() {
        1 => (0, turn),
        n if turn % 3 == 2 => {
            let others = (n - 1) as u64;
            (1 + ((turn / 3) % others) as usize, turn / 3 / others)
        }
        _ => (0, turn - turn / 3),
    };
    let group = &groups[index];
    if has_due {
        // FSRS picks the oldest overdue word before any unseen one.
        review.next(group, &[], 1, now, offset as usize).pop()
    } else {
        Some(group[offset as usize % group.len()].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Grade;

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
