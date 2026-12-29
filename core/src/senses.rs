//! Optional Launcher cards. One Learning headword can have several contexts.
//! Their content and FSRS steps live together on this device, outside word sync.
use crate::{Engine, Grade, HomeGrade, LearningWord, ScreenWord, home::pick, review::Review};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HomeCard {
    pub face: ScreenWord,
    pub sense: Option<HomeSense>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct HomeSense {
    pub id: u64,
    pub meaning: String,
    pub line: String,
    pub translation: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Deck {
    last_id: u64,
    words: HashMap<String, Vec<HomeSense>>,
}

pub(crate) struct Senses {
    path: PathBuf,
    deck: Deck,
    unreadable: bool,
    schedule: Review,
}

fn head(lang: &str, word: &str) -> String {
    format!("{lang}\t{word}")
}

// Used only inside the local scheduler. The dictionary, audio and chat
// always receive the original headword.
fn slot(id: u64) -> String {
    format!("\0sense/{id}")
}

impl Engine {
    fn senses(&self) -> MutexGuard<'_, Senses> {
        self.senses.get_or_init(|| {
            let dir = self.dir.join("home-senses");
            let path = dir.join("cards.json");
            let read = match std::fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes).ok(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Deck::default()),
                Err(_) => None,
            };
            Mutex::new(Senses {
                path, unreadable: read.is_none(), deck: read.unwrap_or_default(),
                schedule: Review::load(&dir),
            })
        }).lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Keep synonyms on the same card. Only the learner confirms a split.
#[uniffi::export]
pub fn sense_drafts(meaning: String) -> Vec<HomeSense> {
    let mut rows: Vec<_> = meaning.split([';', '；']).map(str::trim).filter(|s| !s.is_empty())
        .map(|s| HomeSense { id: 0, meaning: s.to_owned(), line: String::new(), translation: String::new() })
        .collect();
    rows.resize_with(rows.len().max(2), || HomeSense {
        id: 0, meaning: String::new(), line: String::new(), translation: String::new(),
    });
    rows
}

#[uniffi::export]
impl Engine {
    pub fn home_senses(&self, lang: String, word: String) -> Vec<HomeSense> {
        self.senses().deck.words.get(&head(&lang, &word)).cloned().unwrap_or_default()
    }

    /// An empty list restores the shared original with its grade intact.
    /// Existing ids follow edits and reorderings. Never reuse a removed id.
    pub fn save_home_senses(&self, lang: String, word: String, mut rows: Vec<HomeSense>) -> bool {
        if lang.is_empty() || word.trim().is_empty() || rows.len() == 1 {
            return false;
        }
        let mut local = self.senses();
        if local.unreadable {
            return false;
        }
        let mut next = local.deck.clone();
        let key = head(&lang, &word);
        let mut ids: HashSet<_> = next.words.remove(&key).unwrap_or_default().into_iter().map(|s| s.id).collect();
        let mut meanings = HashSet::new();
        let mut lines = HashSet::new();
        for row in &mut rows {
            row.meaning = row.meaning.trim().to_owned();
            row.line = row.line.trim().to_owned();
            row.translation = row.translation.trim().to_owned();
            if row.meaning.is_empty() || row.line.is_empty()
                || !meanings.insert(row.meaning.to_lowercase()) || !lines.insert(row.line.to_lowercase())
            {
                return false;
            }
            if row.id == 0 {
                let Some(id) = next.last_id.checked_add(1) else { return false };
                next.last_id = id;
                row.id = id;
            } else if !ids.remove(&row.id) {
                return false;
            }
        }
        if !rows.is_empty() {
            next.words.insert(key, rows);
        }
        let tmp = local.path.with_extension("tmp");
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(local.path.parent().unwrap())?;
            let file = std::fs::File::create(&tmp)?;
            serde_json::to_writer(&file, &next)?;
            file.sync_all()?;
            std::fs::rename(&tmp, &local.path)
        };
        if save().is_err() {
            return false;
        }
        local.deck = next;
        true
    }

    pub fn home_card(&self, turn: u64, skip: Option<HomeCard>, day_start: u64) -> Option<HomeCard> {
        let local = self.senses();
        if local.deck.words.is_empty() {
            drop(local);
            let skip = skip.map(|c| LearningWord { lang: c.face.lang, word: c.face.word });
            return self.home_review(turn, skip, day_start).map(|face| HomeCard { face, sense: None });
        }
        let languages = self.home_languages()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let skip = skip.map(|c| LearningWord {
            lang: c.face.lang, word: c.sense.map_or(c.face.word, |s| slot(s.id)),
        });
        let mut words = Vec::new();
        let mut parents = HashMap::new();
        for w in self.learning_words() {
            if let Some(rows) = local.deck.words.get(&head(&w.lang, &w.word)) {
                for row in rows {
                    let key = slot(row.id);
                    parents.insert(key.clone(), (w.word.clone(), row));
                    words.push(LearningWord { lang: w.lang.clone(), word: key });
                }
            } else {
                words.push(w);
            }
        }
        let schedule = self.with_review(|r| r.including(&local.schedule));
        let (lang, key) = pick(&schedule, &languages, words, skip.as_ref(), turn, day_start, now)?;
        let (word, sense) = match parents.remove(&key) {
            Some((word, row)) => (word, Some(row.clone())),
            None => (key, None),
        };
        drop(local);
        let (shown, meaning, tags) = self.word_face(&lang, &word);
        Some(HomeCard { face: ScreenWord { lang, word, shown, meaning, tags }, sense })
    }

    pub fn grade_home_sense(&self, lang: String, word: String, id: u64, grade: Grade,
        original: Option<Arc<HomeGrade>>) -> Option<Arc<HomeGrade>> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let mins = self.lock().settings.get("learning.comeback").and_then(|v| v.as_u64()).unwrap_or(2);
        let mut local = self.senses();
        if !local.deck.words.get(&head(&lang, &word))?.iter().any(|s| s.id == id) {
            return None;
        }
        let key = slot(id);
        if let Some(original) = original {
            if !original.matches(&lang, &key) {
                return None;
            }
            local.schedule.correct_home(&original, grade).ok()?.map(Arc::new)
        } else {
            local.schedule.grade_home(lang, key, grade, now, mins * 60).ok().map(Arc::new)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WordStatus;

    #[test]
    fn independent_senses_survive_edits_restart_and_restore() {
        let path = std::env::temp_dir().join(format!("keys-senses-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let open = || Engine::new(path.to_string_lossy().into_owned());
        let e = open();
        e.set_setting("languages.learning".into(), r#"["de"]"#.into()).unwrap();
        e.set_setting("learning.screen".into(), "1".into()).unwrap();
        let lang = || "de".to_owned();
        let word = || "beschließen".to_owned();
        e.set_word_status(lang(), word(), WordStatus::Learning);
        let mut rows = sense_drafts("to decide, to resolve; to end".into());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].meaning, "to decide, to resolve");
        assert!(!e.save_home_senses(lang(), word(), rows.clone()));
        rows[0].line = "Wir beschließen zu gehen.".into();
        rows[1].line = "Wir beschließen den Abend mit Musik.".into();
        let original = e.grade_home_word(lang(), word(), Grade::Easy).unwrap();
        let shared = std::fs::read(path.join("screen-words.json")).unwrap();
        assert!(e.save_home_senses(lang(), word(), rows));
        let mut rows = e.home_senses(lang(), word());
        let mut bad = rows.clone();
        bad[0].line = rows[1].line.clone();
        assert!(!e.save_home_senses(lang(), word(), bad));
        assert!(!e.save_home_senses(lang(), word(), vec![rows[0].clone()]));
        assert!(e.home_senses("fr".into(), word()).is_empty());
        let a = e.home_card(0, None, 0).unwrap();
        let id = a.sense.as_ref().unwrap().id;
        assert_eq!(a.face.word, word());
        let b = e.home_card(0, Some(a.clone()), 0).unwrap().sense.unwrap();
        assert_ne!(b.id, id);
        let grade = e.grade_home_sense(lang(), word(), id, Grade::Good, None).unwrap();
        assert!(e.grade_home_sense(lang(), word(), id, Grade::Easy, Some(original)).is_none());
        assert!(e.grade_home_sense(lang(), word(), b.id, Grade::Easy, Some(grade.clone())).is_none());
        assert!(e.grade_home_sense(lang(), word(), id, Grade::Easy, Some(grade)).is_some());
        rows.reverse();
        assert!(e.save_home_senses(lang(), word(), rows));
        drop(e);
        let e = open();
        assert_eq!(e.home_card(0, None, 0).unwrap().sense, Some(b.clone()));
        assert!(e.grade_home_sense(lang(), word(), b.id, Grade::Good, None).is_some());
        assert!(e.home_card(0, None, 0).is_none());
        assert_eq!(std::fs::read(path.join("screen-words.json")).unwrap(), shared);
        assert!(e.save_home_senses(lang(), word(), vec![]));
        assert!(e.grade_home_sense(lang(), word(), b.id, Grade::Easy, None).is_none());
        assert!(e.home_card(0, None, 0).is_none());
        let _ = std::fs::remove_dir_all(path);
    }
}
