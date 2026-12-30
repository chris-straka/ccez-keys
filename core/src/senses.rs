//! Launcher cards. One Learning headword can have several contexts.
//! Keep review available offline and exchange saved meanings with Words.
mod study;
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
    #[uniffi(default = false)]
    pub other_meanings: bool,
    /// Index into the selected sense's examples, never a different review id.
    #[uniffi(default = None)]
    pub prompt_page: Option<u32>,
}

/// Reuse the selected meaning after a download or edit. Known siblings still
/// make a bare word ambiguous, even though they no longer need a grade.
#[uniffi::export]
pub fn home_card_with_senses(face: ScreenWord, id: u64, rows: Vec<HomeSense>) -> HomeCard {
    let active = rows.iter().filter(|s| !s.known);
    let sense = active.clone().find(|s| s.id == id).or_else(|| active.clone().next()).cloned();
    let other_meanings = active.count() > 1;
    let prompt_page = sense.as_ref().filter(|_| rows.len() > 1 && face.lang != "en").and_then(|s| {
        // Words uses the illustrated example first, then the first sentence.
        let usable = s.examples.iter().enumerate().filter(|(_, e)| {
            let form = if e.form.is_empty() { &face.word } else { &e.form };
            !form.is_empty() && e.line.to_lowercase().contains(&form.to_lowercase())
        });
        usable.clone().find(|(_, e)| e.art.is_some() || e.picture.is_some())
            .or_else(|| usable.into_iter().next()).map(|(i, _)| i as u32)
    });
    HomeCard { face, sense, other_meanings, prompt_page }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(from = "SavedSense")]
pub struct HomeSense {
    /// Zero uses the original word schedule. Split senses have their own ids.
    pub id: u64,
    pub meaning: String,
    pub examples: Vec<HomeExample>,
    #[uniffi(default = false)]
    pub known: bool,
    /// Cached from Words, scoped to this meaning's forward history.
    #[uniffi(default = false)]
    pub suggest_picture: bool,
}

#[derive(Debug, Clone, Default, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct HomeExample {
    pub line: String,
    pub translation: String,
    pub form: String,
    pub focus: String,
    #[serde(default)]
    #[uniffi(default = None)]
    pub picture: Option<u64>,
    #[serde(default)]
    #[uniffi(default = None)]
    pub art: Option<u64>,
}

#[derive(Deserialize)]
struct SavedSense {
    #[serde(default)]
    known: bool,
    #[serde(default)]
    suggest_picture: bool,
    id: u64,
    meaning: String,
    #[serde(flatten)]
    content: SavedExamples,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SavedExamples {
    Group { examples: Vec<HomeExample> },
    Legacy { line: String, translation: String },
}

impl From<SavedSense> for HomeSense {
    fn from(row: SavedSense) -> Self {
        let examples = match row.content {
            SavedExamples::Group { examples } => examples,
            SavedExamples::Legacy { line, translation } =>
                vec![HomeExample { line, translation, ..Default::default() }],
        };
        Self { id: row.id, meaning: row.meaning, examples, known: row.known, suggest_picture: row.suggest_picture }
    }
}

impl HomeSense {
    fn key(&self, word: &str) -> String {
        if self.id == 0 { word.to_owned() } else { slot(self.id) }
    }

    fn normalize(&mut self, meanings: &mut HashSet<String>, lines: &mut HashSet<String>) -> bool {
        let terms = sense_terms(self.meaning.clone());
        if terms.is_empty() || self.examples.is_empty() || terms.iter().any(|s| !meanings.insert(s.to_lowercase())) {
            return false;
        }
        self.meaning = terms.join(", ");
        for example in &mut self.examples {
            example.line = example.line.trim().to_owned();
            example.translation = example.translation.trim().to_owned();
            example.form = example.form.trim().to_owned();
            example.focus = example.focus.trim().to_owned();
            if example.line.is_empty() || !lines.insert(example.line.to_lowercase())
                || (!example.focus.is_empty() && !terms.contains(&example.focus))
                || (!example.form.is_empty() && !example.line.contains(&example.form))
            {
                return false;
            }
        }
        true
    }
}

#[uniffi::export]
pub fn sense_terms(meaning: String) -> Vec<String> {
    meaning.split([',', '，']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// A review asks for the label demonstrated by this example. Keep all
/// equivalent labels in the deck for editing and for the other examples.
#[uniffi::export]
pub fn home_sense_answer(meaning: String, focus: String) -> String {
    let labels = sense_terms(meaning);
    labels.iter().find(|s| *s == focus.trim()).or_else(|| labels.first()).cloned().unwrap_or_default()
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Deck {
    last_id: u64,
    #[serde(default)]
    shared: HashMap<String, study::Link>,
    // Unlinked edits and conflicts stay recoverable on this device. They
    // never participate in review selection or outgoing study requests.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    saved_drafts: HashMap<String, Vec<Vec<HomeSense>>>,
    words: HashMap<String, Vec<HomeSense>>,
    // If a short correction is saved from an original card that was
    // already on screen during import, it wins over an untouched set.
    #[serde(default)]
    generated: HashSet<String>,
    // Old automatically prepared sets need one refresh. Manual saves opt out.
    #[serde(default)]
    usage_checked: HashSet<String>,
    // An explicit restore is a lasting choice, even after another sync.
    #[serde(default)]
    restored: HashSet<String>,
    // Only automatically added siblings wait. MAX until the previous card
    // is graded, then its first grade time. Later grades never reset this.
    #[serde(default)]
    waiting: HashMap<u64, u64>,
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

/// Drafts for a manual edit. Commas group labels and semicolons divide senses.
#[uniffi::export]
pub fn sense_drafts(meaning: String) -> Vec<HomeSense> {
    let mut rows: Vec<_> = meaning.split([';', '；']).map(str::trim).filter(|s| !s.is_empty())
        .map(|s| HomeSense { id: 0, known: false, suggest_picture: false, meaning: s.to_owned(), examples: vec![HomeExample::default()] })
        .collect();
    if rows.is_empty() {
        rows.push(HomeSense { id: 0, known: false, suggest_picture: false, meaning: String::new(), examples: vec![HomeExample::default()] });
    }
    rows
}

#[derive(Deserialize)]
struct Prepared {
    lang: String,
    word: String,
    cards: Vec<HomeSense>,
    #[serde(default, rename = "usageVersion")]
    usage_version: u32,
    #[serde(default)]
    previous: Vec<HomeSense>,
}

impl Senses {
    fn commit(&mut self, next: Deck) -> bool {
        if self.unreadable { return false; }
        let tmp = self.path.with_extension("tmp");
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(self.path.parent().unwrap())?;
            let file = std::fs::File::create(&tmp)?;
            serde_json::to_writer(&file, &next)?;
            file.sync_all()?;
            std::fs::rename(&tmp, &self.path)
        };
        if save().is_err() {
            return false;
        }
        self.deck = next;
        true
    }

    fn release_after_grade(&mut self, key: &str, id: u64, now: u64) {
        let Some(rows) = self.deck.words.get(key) else { return };
        let Some(pair) = rows.windows(2).find(|pair| pair[0].id == id) else { return };
        let sibling = pair[1].id;
        if self.deck.waiting.get(&sibling) == Some(&u64::MAX) {
            let mut next = self.deck.clone();
            next.waiting.insert(sibling, now);
            self.commit(next);
        }
    }
}

impl Deck {
    fn missing(&self, key: &str) -> bool {
        !self.words.contains_key(key) && !self.restored.contains(key)
    }

    fn refresh(&self, key: &str) -> bool {
        !self.usage_checked.contains(key) && self.words.get(key).is_some_and(|rows|
            self.generated.contains(key) || rows.iter().any(|row| row.known))
    }

    fn ready(&self, id: u64, day_start: u64, now: u64) -> bool {
        self.waiting.get(&id).is_none_or(|&at| at < day_start || at.saturating_add(86_400) <= now)
    }

    fn prepare(&mut self, key: String, item: Prepared) -> bool {
        let modern = item.usage_version == 1;
        let refresh = modern && self.refresh(&key);
        let mut rows = item.cards;
        if !(self.missing(&key) || refresh) || !(1..=4).contains(&rows.len()) { return false; }
        let mut labels = HashSet::new();
        let mut lines = HashSet::new();
        for row in &rows {
            let terms = sense_terms(row.meaning.clone());
            let mut used = HashSet::new();
            if row.id != 0 || row.known || !(1..=3).contains(&terms.len()) ||
                !(1..=4).contains(&row.examples.len()) || terms.join(", ") != row.meaning ||
                terms.iter().any(|t| !labels.insert(t.to_lowercase())) ||
                row.examples.iter().any(|e| e.form.trim().is_empty() || !e.line.contains(&e.form) ||
                    e.translation.trim().is_empty() || !terms.contains(&e.focus) ||
                    (modern && !used.insert(&e.focus)) || !lines.insert(e.line.to_lowercase())) {
                return false;
            }
        }
        if refresh {
            let old = &self.words[&key];
            // Retiring a meaning used to clear the automatic flag. In that
            // case only update an exact copy of the old server content.
            if !self.generated.contains(&key) && !matches_original(old, &item.previous) {
                self.usage_checked.insert(key);
                return true;
            }
            if !inherit(old, &mut rows) { return false; }
        }
        let extra = rows.iter().skip(1).filter(|row| row.id == 0).count();
        if self.last_id.checked_add(extra as u64).is_none() { return false; }
        for row in rows.iter_mut().skip(1).filter(|row| row.id == 0) {
            self.last_id += 1;
            row.id = self.last_id;
            if !row.known { self.waiting.insert(row.id, u64::MAX); }
        }
        if !refresh { self.generated.insert(key.clone()); }
        if modern { self.usage_checked.insert(key.clone()); }
        self.words.insert(key, rows);
        true
    }
}

// The old server could prepend an illustrated example at download time.
fn matches_original(local: &[HomeSense], source: &[HomeSense]) -> bool {
    local.len() == source.len() && local.iter().zip(source).all(|(a, b)| {
        a.meaning == b.meaning && a.examples.iter()
            .filter(|e| e.picture.is_none() || b.examples.iter().any(|x| x.line == e.line))
            .map(|e| (&e.line, &e.form, &e.focus, &e.translation))
            .eq(b.examples.iter().map(|e| (&e.line, &e.form, &e.focus, &e.translation)))
    })
}

// The usage pass only selects existing examples and splits groups in
// place. Keep each old id on its first surviving use. Refuse a missing,
// merged or reordered meaning rather than attach its grades to another.
fn inherit(old: &[HomeSense], rows: &mut [HomeSense]) -> bool {
    if old.is_empty() || old[0].id != 0 { return false; }
    let mut next = 0;
    for row in rows {
        let source = old.iter().position(|source| {
            row.examples.iter().all(|e| source.examples.iter().any(|s| s.line == e.line || s.focus == e.focus))
        });
        // A later illustration can introduce a new usage absent from an
        // older download. With one original card its parent is unambiguous.
        let index = match source {
            Some(index) => index,
            None if old.len() == 1 && next == 1 && row.examples.iter().all(|e| e.picture.is_some()) => 0,
            None => return false,
        };
        if index == next {
            row.id = old[index].id;
            next += 1;
        } else if index + 1 != next {
            return false;
        }
        row.known = old[index].known;
    }
    next == old.len()
}

#[uniffi::export]
impl Engine {
    pub fn home_senses(&self, lang: String, word: String) -> Vec<HomeSense> {
        self.senses().deck.words.get(&head(&lang, &word)).cloned().unwrap_or_default()
    }

    pub fn missing_home_senses(&self) -> Vec<LearningWord> {
        let words = self.learning_words();
        let local = self.senses();
        if local.unreadable { return vec![]; }
        words.into_iter().filter(|w| {
            let key = head(&w.lang, &w.word);
            local.deck.missing(&key) || local.deck.refresh(&key)
        }).collect()
    }

    /// Re-check the learning list and local edits after the network trip.
    /// One atomic save per batch, never a write to the shared word schedule.
    pub fn import_home_senses(&self, json: String) -> u32 {
        let Ok(batch) = serde_json::from_str::<Vec<Prepared>>(&json) else { return 0 };
        let learning: HashSet<_> = self.learning_words().iter().map(|w| head(&w.lang, &w.word)).collect();
        let mut local = self.senses();
        let mut next = local.deck.clone();
        let mut count = 0;
        for item in batch {
            let key = head(&item.lang, &item.word);
            if learning.contains(&key) && next.prepare(key, item) { count += 1; }
        }
        if count > 0 && local.commit(next) { count } else { 0 }
    }

    /// Never discard a saved set or a retired meaning for a late correction.
    pub fn prefer_home_correction(&self, lang: String, word: String) -> bool {
        let mut local = self.senses();
        let key = head(&lang, &word);
        if !local.deck.generated.contains(&key) { return true; }
        let mut next = local.deck.clone();
        next.generated.remove(&key);
        for row in next.words.remove(&key).unwrap_or_default() {
            next.waiting.remove(&row.id);
        }
        local.commit(next)
    }

    /// Retire one card locally. The last active meaning uses Mark word known.
    pub fn mark_home_meaning_known(&self, lang: String, word: String, id: u64) -> bool {
        let mut local = self.senses();
        let mut next = local.deck.clone();
        let key = head(&lang, &word);
        next.generated.remove(&key);
        let Some(rows) = next.words.get_mut(&key) else { return false };
        if !rows.iter().any(|s| !s.known && s.id != id) { return false; }
        let Some(i) = rows.iter().position(|s| !s.known && s.id == id) else { return false };
        rows[i].known = true;
        next.shared.entry(key.clone()).or_default().mark_edited();
        if let Some(sibling) = rows[i + 1..].iter().find(|s| !s.known) {
            next.waiting.remove(&sibling.id);
        }
        local.commit(next)
    }

    /// A sync can change the set while the editor is open. Compare just the
    /// selected card and keep all other rows, metadata and clocks as they are.
    pub fn save_home_sense(&self, lang: String, word: String, original: HomeSense, mut edited: HomeSense) -> bool {
        let mut local = self.senses();
        let mut next = local.deck.clone();
        let key = head(&lang, &word);
        let Some(rows) = next.words.get_mut(&key) else { return false };
        let mut meanings = HashSet::new();
        let mut lines = HashSet::new();
        for other in rows.iter().filter(|s| s.id != original.id) {
            meanings.extend(sense_terms(other.meaning.clone()).iter().map(|s| s.to_lowercase()));
            lines.extend(other.examples.iter().map(|e| e.line.trim().to_lowercase()));
        }
        let Some(row) = rows.iter_mut().find(|s| s.id == original.id) else { return false };
        if edited.id != row.id || original.meaning != row.meaning || original.examples != row.examples
            || !edited.normalize(&mut meanings, &mut lines)
        {
            return false;
        }
        if row.meaning == edited.meaning && row.examples == edited.examples { return true; }
        row.meaning = edited.meaning;
        row.examples = edited.examples;
        next.generated.remove(&key);
        next.usage_checked.insert(key.clone());
        next.shared.entry(key).or_default().mark_edited();
        local.commit(next)
    }

    /// An empty list restores the shared original with its grade intact.
    /// Existing ids follow edits and reorderings. Never reuse a removed id.
    pub fn save_home_senses(&self, lang: String, word: String, rows: Vec<HomeSense>) -> bool {
        self.replace_home_senses(lang, word, None, rows)
    }

    /// Compare the whole overview with what was open, under the sync lock.
    pub fn replace_home_senses(&self, lang: String, word: String, expected: Option<Vec<HomeSense>>, mut rows: Vec<HomeSense>) -> bool {
        if lang.is_empty() || word.trim().is_empty() {
            return false;
        }
        let mut local = self.senses();
        if local.unreadable {
            return false;
        }
        let mut next = local.deck.clone();
        let key = head(&lang, &word);
        next.generated.remove(&key);
        next.usage_checked.insert(key.clone());
        let old = next.words.remove(&key).unwrap_or_default();
        if expected.as_ref().is_some_and(|snapshot| *snapshot != old) { return false; }
        let mut ids: HashSet<_> = old.iter().map(|s| s.id).collect();
        if !rows.is_empty() && rows.iter().all(|s| s.known) { return false; }
        let mut meanings = HashSet::new();
        let mut lines = HashSet::new();
        let split = rows.len() > 1;
        for row in &mut rows {
            if !row.normalize(&mut meanings, &mut lines) { return false; }
            if row.id == 0 {
                if !split || ids.remove(&0) { continue; }
                let Some(id) = next.last_id.checked_add(1) else { return false };
                next.last_id = id;
                row.id = id;
            } else if !ids.remove(&row.id) {
                return false;
            }
        }
        // Editing text keeps the spacing. Removing a prerequisite should
        // never leave a later meaning waiting for an impossible grade.
        for row in &old {
            if next.waiting.contains_key(&row.id) {
                let before = |set: &[HomeSense]| set.windows(2)
                    .find(|pair| pair[1].id == row.id && !pair[0].known).map(|pair| pair[0].id);
                if before(&rows).is_none() || before(&old) != before(&rows) {
                    next.waiting.remove(&row.id);
                }
            }
        }
        if !rows.is_empty() {
            next.restored.remove(&key);
            next.shared.entry(key.clone()).or_default().mark_edited();
            next.words.insert(key, rows);
        } else {
            next.shared.remove(&key);
            next.restored.insert(key);
        }
        local.commit(next)
    }

    pub fn home_card(&self, turn: u64, skip: Option<HomeCard>, day_start: u64) -> Option<HomeCard> {
        let local = self.senses();
        if local.deck.words.is_empty() {
            drop(local);
            let skip = skip.map(|c| LearningWord { lang: c.face.lang, word: c.face.word });
            return self.home_review(turn, skip, day_start).map(|face| home_card_with_senses(face, 0, vec![]));
        }
        let languages = self.home_languages()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let skip = skip.map(|c| LearningWord {
            lang: c.face.lang, word: c.sense.map_or_else(|| c.face.word.clone(), |s| s.key(&c.face.word)),
        });
        let mut words = Vec::new();
        let mut parents = HashMap::new();
        for w in self.learning_words() {
            if let Some(rows) = local.deck.words.get(&head(&w.lang, &w.word)) {
                for row in rows {
                    if row.known || !local.deck.ready(row.id, day_start, now) { continue; }
                    let key = row.key(&w.word);
                    parents.insert((w.lang.clone(), key.clone()), (w.word.clone(), row));
                    words.push(LearningWord { lang: w.lang.clone(), word: key });
                }
            } else {
                words.push(w);
            }
        }
        let schedule = self.with_review(|r| r.including(&local.schedule));
        let (lang, key) = pick(&schedule, &languages, words, skip.as_ref(), turn, day_start, now)?;
        let (word, id) = match parents.remove(&(lang.clone(), key.clone())) {
            Some((word, row)) => (word, row.id),
            None => (key, 0),
        };
        let rows = local.deck.words.get(&head(&lang, &word)).cloned().unwrap_or_default();
        drop(local);
        let (shown, meaning, tags) = self.word_face(&lang, &word);
        Some(home_card_with_senses(ScreenWord { lang, word, shown, meaning, tags }, id, rows))
    }

    pub fn grade_home_sense(&self, lang: String, word: String, id: u64, grade: Grade,
        original: Option<Arc<HomeGrade>>) -> Option<Arc<HomeGrade>> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let mins = self.lock().settings.get("learning.comeback").and_then(|v| v.as_u64()).unwrap_or(2);
        let mut local = self.senses();
        let parent = head(&lang, &word);
        if !local.deck.words.get(&parent)?.iter().any(|s| s.id == id && !s.known) {
            return None;
        }
        let grade = if id == 0 {
            if let Some(original) = original {
                if !original.matches(&lang, &word) { return None; }
                self.correct_home_grade(original, grade)?
            } else {
                self.grade_home_word(lang, word, grade)?
            }
        } else if let Some(original) = original {
            if !original.matches(&lang, &slot(id)) { return None; }
            Arc::new(local.schedule.correct_home(&original, grade).ok()??)
        } else {
            Arc::new(local.schedule.grade_home(lang, slot(id), grade, now, mins * 60).ok()?)
        };
        local.release_after_grade(&parent, id, now);
        Some(grade)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WordStatus;

    #[test]
    fn answer_uses_the_example_label_or_the_first_synonym() {
        let answer = |focus: &str| home_sense_answer("to hand in, to submit".into(), focus.into());
        assert_eq!(answer("to hand in"), "to hand in");
        assert_eq!(answer("to submit"), "to submit");
        assert_eq!(answer(""), "to hand in");
        assert_eq!(answer("unrelated"), "to hand in");
    }

    #[test]
    fn old_cards_keep_their_ids_and_sentence() {
        let row: HomeSense = serde_json::from_str(r#"{"id":7,"meaning":"to decide","line":"Nous décidons.","translation":"We decide."}"#).unwrap();
        assert_eq!(row.id, 7);
        assert_eq!(row.examples[0].line, "Nous décidons.");
        assert_eq!(serde_json::from_str::<HomeSense>(&serde_json::to_string(&row).unwrap()).unwrap(), row);
    }

    #[test]
    fn one_group_has_many_examples_and_keeps_the_word_schedule() {
        let path = std::env::temp_dir().join(format!("keys-groups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let open = || Engine::new(path.to_string_lossy().into_owned());
        let e = open();
        let l = || "fr".to_string();
        let w = || "entraver".to_string();
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into()).unwrap();
        e.set_setting("learning.screen".into(), "1".into()).unwrap();
        e.set_word_status(l(), w(), WordStatus::Learning);
        let mut rows = sense_drafts("to obstruct, to hinder".into());
        assert_eq!(rows.len(), 1);
        rows[0].examples = vec![
            HomeExample { art: None, picture: None, line: "Un arbre entrave la circulation.".into(), form: "entrave".into(),
                focus: "to obstruct".into(), translation: "A tree is obstructing traffic.".into() },
            HomeExample { art: None, picture: None, line: "La neige entrave les recherches.".into(), form: "entrave".into(),
                focus: "to hinder".into(), translation: "Snow is hindering the search.".into() },
        ];
        assert!(e.save_home_senses(l(), w(), rows.clone()));
        let mut bad = rows.clone();
        bad[0].examples[1].focus = "to decide".into();
        assert!(!e.save_home_senses(l(), w(), bad));
        drop(e);
        let e = open();
        let card = e.home_card(0, None, 0).unwrap();
        assert_eq!(card.sense.as_ref(), rows.first());
        assert_eq!(card.sense.as_ref().unwrap().id, 0);
        assert!(e.grade_home_word(l(), w(), Grade::Good).is_some());
        assert!(e.home_card(0, None, 0).is_none());
        assert!(e.save_home_senses(l(), w(), vec![]));
        assert!(!e.review_due(l(), w()));
        let _ = std::fs::remove_dir_all(path);
    }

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
        rows[0].examples[0].line = "Wir beschließen zu gehen.".into();
        rows[1].examples[0].line = "Wir beschließen den Abend mit Musik.".into();
        let original = e.grade_home_word(lang(), word(), Grade::Easy).unwrap();
        let shared = std::fs::read(path.join("screen-words.json")).unwrap();
        assert!(e.save_home_senses(lang(), word(), rows));
        let mut rows = e.home_senses(lang(), word());
        let mut bad = rows.clone();
        bad[0].examples[0].line = rows[1].examples[0].line.clone();
        assert!(!e.save_home_senses(lang(), word(), bad));
        let mut duplicate = rows.clone();
        duplicate[1].meaning = "to resolve".into();
        assert!(!e.save_home_senses(lang(), word(), duplicate));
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

    #[test]
    fn refresh_keeps_grades_and_known_flags_across_a_split_but_leaves_edits_alone() {
        use serde_json::json;
        let key = head("fr", "couverture");
        let ex = |focus: &str, line: &str| json!({
            "line": line, "form": "couverture", "focus": focus, "translation": focus
        });
        let blanket = ex("blanket", "Prends une couverture.");
        let cover = ex("cover", "La couverture du livre est bleue.");
        let coverage = ex("coverage", "La couverture médicale.");
        let first = json!({"id":0, "meaning":"blanket, cover", "examples":[
            blanket, ex("blanket", "Voici une couverture."), cover]});
        let last = json!({"id":0, "meaning":"coverage", "examples":[coverage]});
        let original = json!([first, last]);
        let mut deck = Deck::default();
        let input = |cards: serde_json::Value, version| serde_json::from_value(json!({
            "lang":"fr","word":"couverture","cards":cards,"previous":original,"usageVersion":version
        })).unwrap();
        assert!(deck.prepare(key.clone(), input(original.clone(), 0)));
        let new = json!([
            {"id":0,"meaning":"blanket","examples":[blanket]},
            {"id":0,"meaning":"cover","examples":[cover]}, last
        ]);
        let id = deck.words[&key][1].id;
        deck.waiting.insert(id, 45);
        assert!(deck.refresh(&key));
        assert!(!deck.prepare(key.clone(), input(original.clone(), 1)));
        assert!(!deck.prepare(key.clone(), input(json!([last]), 1)));
        let mut retired = deck.clone();
        assert!(deck.prepare(key.clone(), input(new.clone(), 1)));
        assert_eq!(deck.words[&key][0].id, 0);
        assert_eq!(deck.words[&key][2].id, id);
        assert_eq!(deck.waiting[&id], 45);
        assert_eq!(deck.waiting[&deck.words[&key][1].id], u64::MAX);
        assert!(!deck.refresh(&key));
        assert!(!deck.prepare(key.clone(), input(new.clone(), 1)));

        retired.generated.remove(&key);
        retired.words.get_mut(&key).unwrap()[0].known = true;
        let mut edited = retired.clone();
        edited.words.get_mut(&key).unwrap()[1].examples[0].translation = "my edit".into();
        let before = edited.words.clone();
        assert!(edited.prepare(key.clone(), input(new.clone(), 1)));
        assert_eq!(edited.words, before);
        assert!(!edited.refresh(&key));

        assert!(retired.prepare(key.clone(), input(new, 1)));
        assert_eq!(retired.words[&key].iter().map(|s| s.known).collect::<Vec<_>>(), [true,true,false]);
        assert_eq!(retired.words[&key][2].id, id);
        assert!(!retired.generated.contains(&key));
    }

    #[test]
    fn a_later_illustration_can_add_a_usage_to_an_older_download() {
        let mut source = sense_drafts("to redesign".into());
        source[0].examples[0].line = "Elle a refondu le site.".into();
        let mut next = source.clone();
        let mut split = sense_drafts("to recast".into()).remove(0);
        split.examples[0].line = "La cloche a été refondue.".into();
        split.examples[0].focus = "to recast".into();
        next.push(split);
        assert!(!inherit(&source, &mut next));
        next[1].examples[0].picture = Some(7);
        assert!(inherit(&source, &mut next));
    }

    #[test]
    fn prepared_cards_preserve_history_and_space_only_new_meanings() {
        let path = std::env::temp_dir().join(format!("keys-prepared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let open = || Engine::new(path.to_string_lossy().into_owned());
        let e = open();
        let l = || "fr".to_owned();
        let w = || "voler".to_owned();
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into()).unwrap();
        e.set_setting("learning.screen".into(), "1".into()).unwrap();
        let batch = serde_json::json!([{"lang":"fr","word":"voler","usageVersion":1,"cards":[
            {"id":0,"meaning":"to fly","examples":[
                {"form":"vole","focus":"to fly","line":"Un oiseau vole.","translation":"A bird is flying.","picture":5}]},
            {"id":0,"meaning":"to steal","examples":[
                {"form":"vole","focus":"to steal","line":"Elle vole une pomme.","translation":"She steals an apple."}]}]}]);
        assert_eq!(e.import_home_senses(batch.to_string()), 0);
        e.set_word_status(l(), w(), WordStatus::Learning);
        let mut bad = batch.clone();
        bad[0]["cards"][0]["examples"][0]["focus"] = serde_json::json!("to steal");
        assert_eq!(e.import_home_senses(bad.to_string()), 0);
        assert_eq!(e.missing_home_senses().len(), 1);
        assert_eq!(e.import_home_senses(batch.to_string()), 1);
        assert!(e.prefer_home_correction(l(), w()));
        assert!(e.home_senses(l(), w()).is_empty());
        assert_eq!(e.import_home_senses(batch.to_string()), 1);
        assert!(e.missing_home_senses().is_empty());
        assert_eq!(e.import_home_senses(batch.to_string()), 0);
        let first = e.home_card(0, None, 0).unwrap();
        assert!(first.other_meanings);
        assert_eq!(first.prompt_page, Some(0));
        let mut saved = e.home_senses(l(), w());
        let mislabeled = ScreenWord { lang: "en".into(), ..first.face.clone() };
        assert_eq!(home_card_with_senses(mislabeled, 0, saved.clone()).prompt_page, None);
        let illustrated = saved[0].examples[0].clone();
        saved[0].examples[0].picture = None;
        saved[0].examples.push(illustrated);
        let prompt = |rows| home_card_with_senses(first.face.clone(), 0, rows).prompt_page;
        assert_eq!(prompt(saved.clone()), Some(1));
        saved[0].examples[1].line.clear();
        assert_eq!(prompt(saved.clone()), Some(0));
        saved.pop();
        assert_eq!(prompt(saved), None);
        let rows = e.home_senses(l(), w());
        let id = rows[1].id;
        assert_ne!(id, 0);
        assert_eq!(first.sense.unwrap().id, 0);
        assert_eq!(rows[0].examples[0].picture, Some(5));
        assert!(!e.senses().deck.ready(id, 10, 11));
        let g = e.grade_home_sense(l(), w(), 0, Grade::Good, None).unwrap();
        assert!(!e.review_due(l(), w()));
        assert!(e.grade_home_sense(l(), w(), 0, Grade::Easy, Some(g)).is_some());
        let shared = std::fs::read(path.join("screen-words.json")).unwrap();
        assert!(e.home_card(1, None, 0).is_none());
        let at = e.senses().deck.waiting[&id];
        assert_ne!(at, u64::MAX);
        assert!(e.senses().deck.ready(id, at + 1, at + 2));
        let mut edit = rows.clone();
        edit[0].examples[0].translation = "A bird flies.".into();
        assert!(e.save_home_senses(l(), w(), edit.clone()));
        assert_eq!(e.import_home_senses(batch.to_string()), 0);
        assert!(e.prefer_home_correction(l(), w()));
        assert_eq!(e.home_senses(l(), w()), edit);
        assert!(e.home_card(1, None, 0).is_none());
        assert!(e.mark_home_meaning_known(l(), w(), 0));
        drop(e);
        let e = open();
        let second = e.home_card(1, None, 0).unwrap();
        assert!(!second.other_meanings);
        assert_eq!(second.prompt_page, Some(0));
        assert_eq!(second.sense.unwrap().id, id);
        assert!(!e.mark_home_meaning_known(l(), w(), id));
        assert!(e.grade_home_sense(l(), w(), id, Grade::Good, None).is_some());
        assert_eq!(e.word_status(l(), w()), WordStatus::Learning);
        assert_eq!(std::fs::read(path.join("screen-words.json")).unwrap(), shared);
        assert!(e.save_home_senses(l(), w(), vec![]));
        assert!(e.missing_home_senses().is_empty());
        assert_eq!(e.import_home_senses(batch.to_string()), 0);
        assert!(e.home_card(1, None, 0).is_none());
        let _ = std::fs::remove_dir_all(path);
    }
}
