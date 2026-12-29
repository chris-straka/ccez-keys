//! When each learning word comes back on screen: FSRS, the scheduler Anki
//! uses (FSRS-5, its published default weights; owner, 2026-11-11: "is it
//! using the anki algorithm anywhere?"). Each word keeps a stability (days
//! until recall falls to 90%) and a difficulty, updated by every answer;
//! the next review is set for 90% recall. Again sends a word to a short
//! relearning step (`learning.comeback`, 2 min by default); Good on a new
//! word to a 10 min learning step, then it graduates (the maths is
//! ccez-lang-core's `fsrs`, shared with ccez-words, which grades what the
//! owner watches). Kept in screen-words.json beside the settings, on the
//! Mac and the phone alike.
//!
//! Synced through ccez-words with the word statuses ([`sync`]): `GET
//! /review` answers `{"cards": {"<lang>\t<word>": {…card…}}}`, `POST
//! /review` takes the same shape; the later answer (`at`) wins per word, so
//! a word answered on one device isn't asked on another. The server keeps
//! each card as it comes; only `at` matters to it. A server without
//! `/review` (404) leaves each device its own schedule.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ccez_lang_core::fsrs::{self, Card};
#[cfg(test)]
use ccez_lang_core::fsrs::DAY;

/// An answer on a screen word (the shared FSRS's, for Kotlin).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum Grade {
    Good,
    Easy,
    Again,
}

impl From<Grade> for fsrs::Grade {
    fn from(g: Grade) -> fsrs::Grade {
        match g {
            Grade::Good => fsrs::Grade::Good,
            Grade::Easy => fsrs::Grade::Easy,
            Grade::Again => fsrs::Grade::Again,
        }
    }
}

/// A word's schedule kept for Undo (see [Review::snapshot]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot(Option<Card>);

/// One successful answer on Home. Keep both snapshots inside the scheduler
/// so the caller cannot apply an undo to another word or a later answer.
#[derive(uniffi::Object)]
pub struct HomeGrade {
    lang: String,
    word: String,
    before: Snapshot,
    after: Snapshot,
    come_back: u64,
}

#[derive(Default)]
pub struct Review {
    cards: HashMap<String, Card>,
    path: Option<PathBuf>,
    unreadable: bool,
}

fn key(lang: &str, word: &str) -> String {
    format!("{lang}\t{word}")
}

fn cards_of(v: &serde_json::Value) -> HashMap<String, Card> {
    v.as_object().map(|o| o.iter().map(|(k, c)| (k.clone(), Card::from_json(c))).collect()).unwrap_or_default()
}

fn json_of(cards: &HashMap<String, Card>) -> serde_json::Value {
    serde_json::Value::Object(cards.iter().map(|(k, c)| (k.clone(), c.to_json())).collect())
}

impl HomeGrade {
    pub(crate) fn matches(&self, lang: &str, word: &str) -> bool {
        self.lang == lang && self.word == word
    }
}

impl Review {
    /// Temporary view for picking Home cards. Local sense grades must never
    /// be written into the shared word schedule or its sync payload.
    pub(crate) fn including(&self, local: &Self) -> Self {
        let mut cards = self.cards.clone();
        cards.extend(local.cards.iter().map(|(k, v)| (k.clone(), *v)));
        Self { cards, ..Self::default() }
    }

    pub fn load(dir: &Path) -> Review {
        let path = dir.join("screen-words.json");
        let loaded = Self::read(&path);
        Review { path: Some(path), unreadable: loaded.is_err(), cards: loaded.unwrap_or_default() }
    }

    fn read(path: &Path) -> std::io::Result<HashMap<String, Card>> {
        let data = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(e) => return Err(e),
        };
        let v: serde_json::Value = serde_json::from_slice(&data)?;
        // Old ladder cards predate the answer timestamp but have a due date.
        if !v.as_object().is_some_and(|rows| rows.iter().all(|(k, c)| {
            k.contains('\t') && c["due"].is_u64() && c.get("at").is_none_or(|at| at.is_u64())
        })) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(cards_of(&v))
    }

    fn save(&self, cards: &HashMap<String, Card>) -> std::io::Result<()> {
        use std::io::Write;
        if self.unreadable {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let Some(path) = &self.path else { return Ok(()) };
        let tmp = path.with_extension("tmp");
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(json_of(cards).to_string().as_bytes())?;
        file.sync_all()?;
        std::fs::rename(tmp, path)
    }

    fn commit(&mut self, cards: HashMap<String, Card>) -> std::io::Result<()> {
        self.save(&cards)?;
        self.cards = cards;
        Ok(())
    }

    /// The whole schedule as kept on disk (and as sent to ccez-words).
    pub fn export(&self) -> String {
        json_of(&self.cards).to_string()
    }

    /// Takes in another device's schedule: a word graded there later than
    /// here keeps its later card. Returns how many cards changed.
    pub fn merge(&mut self, json: &str) -> Result<usize, String> {
        let v = serde_json::from_str::<serde_json::Value>(json).map_err(|_| "invalid review data")?;
        // The server wraps it as {"cards": …}; a bare map is taken too.
        let incoming = v.get("cards").unwrap_or(&v);
        let rows = incoming.as_object().ok_or("missing review cards")?;
        if rows.iter().any(|(k, c)| !k.contains('\t') || !c["due"].is_u64()) {
            return Err("invalid review cards".into());
        }
        self.merge_cards(cards_of(incoming))
    }

    /// Pull first and only send grades newer than the remote copy. A lost
    /// acknowledgement is harmless because the next pull contains that card.
    pub(crate) fn merge_for_sync(&mut self, json: &str) -> Result<(usize, Vec<String>), String> {
        if self.unreadable {
            return Err("local review schedule unreadable".into());
        }
        let bad = || "invalid review response".to_string();
        let v: serde_json::Value = serde_json::from_str(json).map_err(|_| bad())?;
        let rows = v["cards"].as_object().ok_or_else(bad)?;
        if rows.iter().any(|(k, c)| !k.contains('\t') || !c["at"].is_u64() || !c["due"].is_u64()) {
            return Err(bad());
        }
        let incoming = cards_of(&v["cards"]);
        let mut batch = serde_json::Map::new();
        let mut batches = Vec::new();
        for (key, card) in &self.cards {
            if incoming.get(key).is_some_and(|c| c.at >= card.at) {
                continue;
            }
            batch.insert(key.clone(), card.to_json());
            if batch.len() == 256 {
                batches.push(serde_json::json!({"cards": batch}).to_string());
                batch.clear();
            }
        }
        if !batch.is_empty() {
            batches.push(serde_json::json!({"cards": batch}).to_string());
        }
        Ok((self.merge_cards(incoming)?, batches))
    }

    fn merge_cards(&mut self, mut incoming: HashMap<String, Card>) -> Result<usize, String> {
        incoming.retain(|k, c| self.cards.get(k).is_none_or(|l| c.at > l.at));
        let took = incoming.len();
        if took > 0 {
            // Keep the previous schedule on failure so a retry still sees the changes.
            let mut next = self.cards.clone();
            next.extend(incoming);
            self.commit(next).map_err(|e| format!("saving reviews: {e}"))?;
        }
        Ok(took)
    }

    /// FSRS's own short steps: Again in 2 min, a new word's first Good in
    /// 10 min.
    pub fn grade(&mut self, lang: &str, word: &str, g: Grade, now: u64) -> std::io::Result<()> {
        self.answer(lang, word, g, now, None)
    }

    /// As [Review::grade], but Again comes back after `come_back` (the
    /// `learning.comeback` setting, 1-5 min) instead of FSRS's 2 min. A new
    /// word's first Good stays at 10 min (Anki's `1m 10m`), and graduating
    /// and every later interval are FSRS's, unchanged.
    pub fn grade_with_come_back(&mut self, lang: &str, word: &str, g: Grade, now: u64, come_back: u64) -> std::io::Result<()> {
        self.answer(lang, word, g, now, Some(come_back))
    }

    fn answer(&mut self, lang: &str, word: &str, g: Grade, now: u64, come_back: Option<u64>) -> std::io::Result<()> {
        let mut next = self.cards.clone();
        let k = key(lang, word);
        // Sync compares whole seconds. A corrected answer can follow its
        // undo in the same second. Keep FSRS's actual answer time in last.
        let at = next.get(&k).map_or(now, |c| now.max(c.at.saturating_add(1)));
        let card = next.entry(k).or_default();
        Self::apply_grade(card, g, now, come_back);
        card.at = at;
        self.commit(next)
    }

    fn apply_grade(card: &mut Card, g: Grade, now: u64, come_back: Option<u64>) {
        card.answer(g.into(), now);
        if let Some(secs) = come_back
            && g == Grade::Again
        {
            card.due = now + secs.clamp(60, 300);
        }
    }

    pub(crate) fn grade_home(&mut self, lang: String, word: String, grade: Grade, now: u64, come_back: u64) -> std::io::Result<HomeGrade> {
        let before = self.snapshot(&lang, &word);
        self.grade_with_come_back(&lang, &word, grade, now, come_back)?;
        let after = self.snapshot(&lang, &word);
        Ok(HomeGrade { lang, word, before, after, come_back })
    }

    /// Replay one answer from its original schedule and time. Only the
    /// sync timestamp advances. A failed write leaves the answer intact.
    pub(crate) fn correct_home(&mut self, original: &HomeGrade, grade: Grade) -> std::io::Result<Option<HomeGrade>> {
        let HomeGrade { lang, word, before, after, come_back } = original;
        let Some(answer) = after.0 else { return Ok(None) };
        if self.snapshot(lang, word) != *after {
            return Ok(None);
        }
        let mut card = before.0.unwrap_or_default();
        Self::apply_grade(&mut card, grade, answer.last, Some(*come_back));
        self.restore(lang, word, Snapshot(Some(card)), answer.at.saturating_add(1))?;
        Ok(Some(HomeGrade {
            lang: lang.clone(), word: word.clone(), before: *before,
            after: self.snapshot(lang, word), come_back: *come_back,
        }))
    }

    pub(crate) fn undo_home(&mut self, grade: &HomeGrade) -> std::io::Result<bool> {
        let HomeGrade { lang, word, before, after, .. } = grade;
        let Some(answer) = after.0 else { return Ok(false) };
        if self.snapshot(lang, word) != *after {
            return Ok(false);
        }
        // An absent card would be pulled straight back after sync. Send a
        // fresh, zero-repetition card for a first answer. Supersede only
        // this answer, even if the user waited before going back.
        let restored = Snapshot(Some(before.0.unwrap_or_default()));
        self.restore(lang, word, restored, answer.at.saturating_add(1))?;
        Ok(true)
    }

    /// A word's schedule as it is now, to put back after a mistaken answer.
    pub fn snapshot(&self, lang: &str, word: &str) -> Snapshot {
        Snapshot(self.cards.get(&key(lang, word)).copied())
    }

    /// Puts a word's schedule back as [Review::snapshot] took it (Undo).
    /// Stamped now, so the putting back wins the next sync.
    pub fn restore(&mut self, lang: &str, word: &str, snap: Snapshot, now: u64) -> std::io::Result<()> {
        let mut next = self.cards.clone();
        match snap.0 {
            Some(c) => {
                next.insert(key(lang, word), Card { at: now, ..c });
            }
            None => {
                next.remove(&key(lang, word));
            }
        }
        self.commit(next)
    }

    /// When it may show again (Unix seconds), once graded.
    pub fn due_at(&self, lang: &str, word: &str) -> Option<u64> {
        self.cards.get(&key(lang, word)).map(|c| c.due)
    }

    /// A wait as a toast says it: "2 min", "1 h", "3 days".
    pub fn wait_words(secs: u64) -> String {
        match secs {
            s if s < 3_600 => format!("{} min", (s / 60).max(1)),
            s if s < 86_400 => format!("{} h", s / 3_600),
            s if s < 2 * 86_400 => "1 day".to_string(),
            s => format!("{} days", s / 86_400),
        }
    }

    /// May it show now (never graded, or its time has come)?
    pub fn due(&self, lang: &str, word: &str, now: u64) -> bool {
        self.cards.get(&key(lang, word)).is_none_or(|c| c.due <= now)
    }

    /// Extra practice may use yesterday's cards. A real due step (e.g. Again)
    /// always wins, including on the day of the last answer.
    pub fn available(&self, lang: &str, word: &str, day_start: u64, now: u64) -> bool {
        self.cards.get(&key(lang, word)).is_none_or(|c| c.due <= now || c.last < day_start)
    }

    /// Up to `n` of `words` (lang, word) that may show now and aren't up
    /// already. The language with the fewest words up goes first (owner,
    /// 2026-11-13: one language's due cards filled the screen; the screen
    /// should mix them), and within it the overdue first (longest waiting),
    /// then the never seen, in list order from `seed`.
    pub fn next(&self, words: &[(String, String)], up: &[(String, String)], n: usize, now: u64, seed: usize) -> Vec<(String, String)> {
        let len = words.len().max(1);
        let mut ready: Vec<(u64, usize, &(String, String))> = words
            .iter()
            .enumerate()
            .filter(|(_, w)| !up.contains(w) && self.due(&w.0, &w.1, now))
            .map(|(i, w)| (self.cards.get(&key(&w.0, &w.1)).map_or(u64::MAX, |c| c.due), (i + len - seed % len) % len, w))
            .collect();
        ready.sort();
        let mut count: HashMap<String, usize> = HashMap::new();
        for (l, _) in up {
            *count.entry(l.clone()).or_default() += 1;
        }
        let mut out = Vec::new();
        while out.len() < n && !ready.is_empty() {
            // Ready is in order, so the first with the fewest up is its language's best.
            let at = (0..ready.len()).min_by_key(|&i| (count.get(&ready[i].2.0).copied().unwrap_or(0), i)).unwrap_or(0);
            let (_, _, w) = ready.remove(at);
            *count.entry(w.0.clone()).or_default() += 1;
            out.push(w.clone());
        }
        out
    }
}

/// One round with ccez-words at `server`: what was graded elsewhere comes
/// down (newest grade per word wins), then missing or newer grades go up.
/// Returns how many cards changed here. A server without `/review` is not
/// an error: nothing syncs.
pub async fn sync(server: &str, review: &std::sync::Mutex<Review>) -> Result<u32, String> {
    let base = server.trim_end_matches('/');
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().unwrap_or_default();
    let res = http.get(format!("{base}/review")).send().await.map_err(|e| e.to_string())?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(0);
    }
    if !res.status().is_success() {
        return Err(format!("review: {}", res.status()));
    }
    let down = res.text().await.map_err(|e| e.to_string())?;
    let (took, batches) = review.lock().unwrap_or_else(|e| e.into_inner()).merge_for_sync(&down)?;
    for body in batches {
        let r = http.post(format!("{base}/review")).header("content-type", "application/json")
            .body(body).send().await.map_err(|e| e.to_string())?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            break;
        }
        if !r.status().is_success() {
            return Err(format!("review: {}", r.status()));
        }
    }
    Ok(took as u32)
}

/// The words with the languages taking turns (fr, de, ja, fr, de, …), each
/// language's own order kept: a few on screen show more than one language.
pub fn mixed(words: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut langs: Vec<String> = Vec::new();
    let mut by: std::collections::HashMap<String, std::collections::VecDeque<(String, String)>> = Default::default();
    for w in words {
        if !langs.contains(&w.0) {
            langs.push(w.0.clone());
        }
        by.entry(w.0.clone()).or_default().push_back(w);
    }
    let mut out = Vec::new();
    loop {
        let before = out.len();
        for l in &langs {
            if let Some(w) = by.get_mut(l).and_then(|q| q.pop_front()) {
                out.push(w);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn practice_skips_todays_answers_including_synced_ones_until_due() {
        let midnight = 10 * DAY;
        let mut local = Review::default();
        local.grade("fr", "lune", Grade::Easy, midnight - 1).unwrap();
        assert!(local.available("fr", "lune", midnight, midnight + 1));
        let mut remote = Review::default();
        remote.grade("fr", "lune", Grade::Easy, midnight).unwrap();
        remote.grade("fr", "ciel", Grade::Again, midnight + 5).unwrap();
        local.merge(&remote.export()).unwrap();
        assert!(!local.available("fr", "lune", midnight, midnight + 6));
        assert!(local.available("es", "luna", midnight, midnight + 6));
        assert!(!local.available("fr", "ciel", midnight, midnight + 6));
        assert!(local.available("fr", "ciel", midnight, local.due_at("fr", "ciel").unwrap()));
        assert!(local.available("fr", "lune", midnight + DAY, midnight + DAY));
    }

    #[test]
    fn failed_grades_and_undo_never_change_the_schedule() {
        let dir = std::env::temp_dir().join(format!("keys-review-write-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let block = dir.join("screen-words.tmp");
        let mut r = Review::load(&dir);
        let before = r.snapshot("fr", "lune");
        r.grade("fr", "lune", Grade::Good, 1000).unwrap();
        let saved = r.export();
        std::fs::create_dir(&block).unwrap();
        assert!(r.grade_with_come_back("fr", "lune", Grade::Again, 1200, 120).is_err());
        assert!(r.restore("fr", "lune", before, 1300).is_err());
        assert_eq!(r.export(), saved);
        assert_eq!(Review::load(&dir).export(), saved);
        std::fs::remove_dir(block).unwrap();
        r.restore("fr", "lune", before, 1400).unwrap();
        assert_eq!(Review::load(&dir).snapshot("fr", "lune"), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn broken_schedules_are_preserved_and_never_synced_as_empty() {
        let dir = std::env::temp_dir().join(format!("keys-review-read-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("screen-words.json");
        for bad in ["{", "[]", r#"{"de\tMond":{}}"#] {
            std::fs::write(&path, bad).unwrap();
            let mut r = Review::load(&dir);
            assert!(r.grade("de", "Mond", Grade::Easy, 1000).is_err());
            assert!(r.merge_for_sync(r#"{"cards":{}}"#).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        std::fs::write(&path, r#"{"de\tMond":{"due":1300,"step":2}}"#).unwrap();
        let r = Review::load(&dir);
        assert!(!r.due("de", "Mond", 1200));
        std::fs::remove_dir_all(dir).unwrap();
    }


    #[test]
    fn the_screen_mixes_languages_even_when_one_has_all_the_due_cards() {
        let mut r = Review::default();
        let w = |l: &str, x: &str| (l.to_string(), x.to_string());
        let words = vec![w("zh", "过去"), w("zh", "谈话"), w("zh", "关于"), w("fr", "balayer"), w("de", "Urteil")];
        // The Chinese seen before and due again; the others never seen.
        for (_, x) in &words[..3] {
            r.grade("zh", x, Grade::Again, 0).unwrap();
        }
        let now = 10_000_000;
        let first = r.next(&words, &[], 3, now, 0);
        assert_eq!(first.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["zh", "fr", "de"]);
        // Chinese already up: the next is another language.
        assert_eq!(r.next(&words, &[w("zh", "过去")], 1, now, 0)[0].0, "fr");
        // Only Chinese left to show: Chinese.
        assert_eq!(r.next(&words[..3], &[w("fr", "balayer")], 1, now, 0)[0].0, "zh");
    }

    #[test]
    fn home_correction_replaces_one_answer_even_after_sync() {
        let mut home = Review::default();
        let mut peer = Review::default();
        let first = home.grade_home("fr".into(), "lune".into(), Grade::Easy, 100, 180).unwrap();
        home.grade("fr", "chat", Grade::Good, 102).unwrap();
        let other = home.snapshot("fr", "chat");
        peer.merge(&home.export()).unwrap();
        let correction = home.correct_home(&first, Grade::Again).unwrap().unwrap();
        let card = correction.after.0.unwrap();
        assert_eq!((card.reps, card.last, card.due, card.at), (1, 100, 280, 101));
        assert_eq!(peer.merge(&home.export()).unwrap(), 1);
        assert_eq!(peer.snapshot("fr", "lune"), correction.after);
        assert!(home.correct_home(&first, Grade::Good).unwrap().is_none());
        let again = home.correct_home(&correction, Grade::Good).unwrap().unwrap();
        let card = again.after.0.unwrap();
        assert_eq!((card.reps, card.last, card.due, card.at), (1, 100, 700, 102));
        assert_eq!(home.snapshot("fr", "chat"), other);
    }

    #[test]
    fn home_correction_preserves_the_previous_schedule_and_protects_newer_answers() {
        let mut home = Review::default();
        let mut peer = Review::default();
        home.grade("fr", "lune", Grade::Good, 1000).unwrap();
        peer.merge(&home.export()).unwrap();
        let mistake = home.grade_home("fr".into(), "lune".into(), Grade::Again, 1600, 120).unwrap();
        home.unreadable = true;
        assert!(home.correct_home(&mistake, Grade::Easy).is_err());
        assert_eq!(home.snapshot("fr", "lune"), mistake.after);
        home.unreadable = false;
        let fix = home.correct_home(&mistake, Grade::Easy).unwrap().unwrap();
        peer.grade("fr", "lune", Grade::Easy, 1600).unwrap();
        assert_eq!(fix.after.0, Some(Card { at: 1601, ..peer.snapshot("fr", "lune").0.unwrap() }));
        peer.grade("fr", "lune", Grade::Good, 1700).unwrap();
        home.merge(&peer.export()).unwrap();
        let latest = home.export();
        assert!(home.correct_home(&fix, Grade::Again).unwrap().is_none());
        assert_eq!(home.export(), latest);
    }

    #[test]
    fn undo_of_a_synced_first_grade_and_a_fast_correction_both_sync() {
        let mut home = Review::default();
        let mut peer = Review::default();
        let first = home.grade_home("fr".into(), "lune".into(), Grade::Easy, 100, 120).unwrap();
        peer.merge(&home.export()).unwrap();
        assert!(home.undo_home(&first).unwrap());
        assert!(!home.undo_home(&first).unwrap());
        let wire = |r: &Review| format!(r#"{{"cards":{}}}"#, r.export());
        let (changed, out) = home.merge_for_sync(&wire(&peer)).unwrap();
        assert_eq!(changed, 0);
        assert_eq!(peer.merge(&out[0]).unwrap(), 1);
        let fresh = peer.snapshot("fr", "lune").0.unwrap();
        assert_eq!(fresh, Card { at: 101, ..Card::default() });
        home.grade_home("fr".into(), "lune".into(), Grade::Again, 100, 180).unwrap();
        assert_eq!(peer.merge(&home.export()).unwrap(), 1);
        let corrected = peer.snapshot("fr", "lune").0.unwrap();
        assert_eq!((corrected.reps, corrected.last, corrected.due), (1, 100, 280));
        assert!(corrected.at > fresh.at);
    }

    #[test]
    fn home_undo_restores_the_prior_card_and_never_overwrites_a_newer_review() {
        let mut home = Review::default();
        home.grade("fr", "lune", Grade::Good, 1000).unwrap();
        let before = home.snapshot("fr", "lune").0.unwrap();
        let mistake = home.grade_home("fr".into(), "lune".into(), Grade::Again, 1600, 120).unwrap();
        home.grade("fr", "chat", Grade::Easy, 1601).unwrap();
        let other = home.snapshot("fr", "chat");
        assert!(home.undo_home(&mistake).unwrap());
        assert_eq!(home.snapshot("fr", "lune").0, Some(Card { at: 1601, ..before }));
        assert_eq!(home.snapshot("fr", "chat"), other);
        let retry = home.grade_home("fr".into(), "lune".into(), Grade::Good, 1700, 120).unwrap();
        let mut peer = Review::default();
        peer.grade("fr", "lune", Grade::Easy, 1702).unwrap();
        home.merge(&peer.export()).unwrap();
        let latest = home.export();
        assert!(!home.undo_home(&retry).unwrap());
        assert_eq!(home.export(), latest);
    }

    #[test]
    fn undo_puts_the_schedule_back() {
        let mut r = Review::default();
        let before = r.snapshot("fr", "cap");
        r.grade("fr", "cap", Grade::Good, 1000).unwrap();
        assert!(!r.due("fr", "cap", 1100));
        r.restore("fr", "cap", before, 1200).unwrap();
        assert!(r.due("fr", "cap", 1200), "never graded again");
        r.grade("fr", "cap", Grade::Good, 2000).unwrap();
        let graded = r.snapshot("fr", "cap");
        r.grade("fr", "cap", Grade::Again, 2100).unwrap();
        r.restore("fr", "cap", graded, 2200).unwrap();
        assert_eq!(r.due_at("fr", "cap"), Some(2000 + 600));
    }

    use super::*;

    fn w(s: &str) -> (String, String) {
        ("fr".into(), s.into())
    }

    #[test]
    fn fsrs_a_new_word_learns_graduates_then_waits_longer_each_time() {
        let mut r = Review::default();
        // New, Good: one learning step (10 min).
        r.grade("fr", "lugubre", Grade::Good, 0).unwrap();
        assert_eq!(r.due_at("fr", "lugubre"), Some(600));
        // Good again: it graduates, a day or more off.
        r.grade("fr", "lugubre", Grade::Good, 600).unwrap();
        let first = r.due_at("fr", "lugubre").unwrap() - 600;
        assert!(first >= DAY, "{first}");
        // Good when due: put off longer than the time before.
        let at = 600 + first;
        r.grade("fr", "lugubre", Grade::Good, at).unwrap();
        let second = r.due_at("fr", "lugubre").unwrap() - at;
        assert!(second > first, "{second} <= {first}");
    }

    #[test]
    fn fsrs_again_comes_back_in_two_minutes_and_shortens_what_follows() {
        let mut steady = Review::default();
        let mut slipped = Review::default();
        for r in [&mut steady, &mut slipped] {
            r.grade("fr", "x", Grade::Good, 0).unwrap();
            r.grade("fr", "x", Grade::Good, 600).unwrap();
        }
        let due = steady.due_at("fr", "x").unwrap();
        slipped.grade("fr", "x", Grade::Again, due).unwrap();
        assert_eq!(slipped.due_at("fr", "x"), Some(due + 120));
        slipped.grade("fr", "x", Grade::Good, due + 120).unwrap();
        steady.grade("fr", "x", Grade::Good, due + 120).unwrap();
        let after_slip = slipped.due_at("fr", "x").unwrap();
        let after_good = steady.due_at("fr", "x").unwrap();
        assert!(after_slip < after_good, "a lapse shortens the next wait");
    }

    #[test]
    fn a_chosen_come_back_covers_again_only_and_keeps_first_good_at_ten_minutes() {
        // New word, Good: keeps Anki/FSRS's 10 min step (600 s), not come_back.
        let mut r = Review::default();
        r.grade_with_come_back("fr", "lugubre", Grade::Good, 1000, 180).unwrap();
        assert_eq!(r.due_at("fr", "lugubre"), Some(1600));
        // Good again at its time: it graduates, a day or more off (FSRS).
        r.grade_with_come_back("fr", "lugubre", Grade::Good, 1600, 180).unwrap();
        let graduated = r.due_at("fr", "lugubre").unwrap();
        assert!(graduated >= 1600 + DAY, "{graduated}");
        // Again on a word well into FSRS: back in the chosen 3 min...
        r.grade_with_come_back("fr", "lugubre", Grade::Again, graduated, 180).unwrap();
        assert_eq!(r.due_at("fr", "lugubre"), Some(graduated + 180));
        // ...and its later FSRS wait is still shorter than a steady word's.
        let mut slipped = Review::default();
        let mut steady = Review::default();
        for x in [&mut slipped, &mut steady] {
            x.grade_with_come_back("fr", "x", Grade::Good, 0, 60).unwrap();
            x.grade_with_come_back("fr", "x", Grade::Good, 600, 60).unwrap();
        }
        let due = steady.due_at("fr", "x").unwrap();
        slipped.grade_with_come_back("fr", "x", Grade::Again, due, 60).unwrap();
        assert_eq!(slipped.due_at("fr", "x"), Some(due + 60));
        slipped.grade_with_come_back("fr", "x", Grade::Good, due + 60, 60).unwrap();
        steady.grade_with_come_back("fr", "x", Grade::Good, due + 60, 60).unwrap();
        assert!(slipped.due_at("fr", "x") < steady.due_at("fr", "x"));
        // The ends of the menu's range on Again (new words), and Easy untouched.
        let mut r = Review::default();
        r.grade_with_come_back("fr", "a", Grade::Again, 0, 60).unwrap();
        r.grade_with_come_back("fr", "b", Grade::Again, 0, 300).unwrap();
        assert_eq!((r.due_at("fr", "a"), r.due_at("fr", "b")), (Some(60), Some(300)));
        r.grade_with_come_back("fr", "c", Grade::Easy, 0, 60).unwrap();
        assert!(r.due_at("fr", "c").unwrap() >= 7 * DAY);
    }

    #[test]
    fn fsrs_easy_on_a_new_word_skips_ahead_and_languages_take_turns() {
        let mut r = Review::default();
        r.grade("fr", "x", Grade::Easy, 0).unwrap();
        assert!(r.due_at("fr", "x").unwrap() >= 7 * DAY);
        let m = mixed(vec![w("a"), w("b"), ("de".into(), "c".into()), ("de".into(), "d".into())]);
        assert_eq!(m.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["a", "c", "b", "d"]);
    }

    #[test]
    fn a_card_round_trips_through_its_json() {
        let mut r = Review::default();
        r.grade("fr", "x", Grade::Good, 0).unwrap();
        r.grade("fr", "x", Grade::Good, 600).unwrap();
        let mut other = Review::default();
        other.merge(&r.export()).unwrap();
        assert_eq!(other.cards.get("fr\tx"), r.cards.get("fr\tx"));
    }

    #[test]
    fn next_skips_words_up_and_not_yet_due_overdue_first() {
        let mut r = Review::default();
        let words = vec![w("a"), w("b"), w("c"), w("d")];
        r.grade("fr", "b", Grade::Good, 0).unwrap(); // due at 600
        r.grade("fr", "c", Grade::Again, 0).unwrap(); // due at 120
        assert_eq!(r.next(&words, &[w("a")], 3, 300, 0), vec![w("c"), w("d")]);
        assert_eq!(r.next(&words, &[], 2, 700, 0), vec![w("c"), w("b")]);
    }

    #[test]
    fn a_grade_elsewhere_puts_the_word_off_here_too() {
        let mut mac = Review::default();
        mac.grade("fr", "lugubre", Grade::Good, 1000).unwrap();
        let mut phone = Review::default();
        assert!(phone.due("fr", "lugubre", 1100));
        assert_eq!(phone.merge(&format!("{{\"cards\": {}}}", mac.export())).unwrap(), 1);
        assert!(!phone.due("fr", "lugubre", 1100));
        // An older grade coming back down doesn't undo a newer one.
        phone.grade("fr", "lugubre", Grade::Again, 2000).unwrap();
        assert_eq!(phone.merge(&mac.export()).unwrap(), 0);
        assert!(phone.due("fr", "lugubre", 2200));
        // The old file shape (no "at") still reads.
        assert_eq!(phone.merge(r#"{"fr\tvieux": {"due": 5, "step": 2}}"#).unwrap(), 1);
    }
}
