//! A tap previews the selected occurrence. A separate action saves it. Until Words replies
//! no provisional status can escape into ordinary sync or reset a review.
use crate::{Engine, StripWord, WordStatus};
use ccez_lang_core::{
    Status,
    words_client::{Error, Reading, Selection},
};
#[cfg(target_os = "macos")]
use reqwest::Url;
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OccurrenceReading {
    pub word: String,
    pub meaning: String,
    pub status: WordStatus,
}

/// Only transport failures may show an unconfirmed, display-only hint.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OccurrencePreview {
    pub reading: Option<OccurrenceReading>,
    pub unavailable: bool,
}

impl From<Reading> for OccurrenceReading {
    fn from(r: Reading) -> Self {
        Self {
            word: r.word,
            meaning: r.meaning,
            status: r.status.into(),
        }
    }
}

fn same(a: &Selection, b: &Selection) -> bool {
    a.lang == b.lang && a.term == b.term && a.sentence == b.sentence && a.start == b.start
}

fn stamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

// Both the Android text and the desktop token offsets count UTF-16 units.
// Keep just the enclosing sentence, including when an OCR block contains many.
fn span(lang: String, term: String, line: &str, start: u32) -> Option<Selection> {
    let lang = lang.split(['-', '_']).next()?.to_owned();
    if !lang.bytes().all(|b| b.is_ascii_lowercase())
        || !(2..=8).contains(&lang.len())
        || term.trim() != term
        || term.chars().count() > 64
        || !term.chars().any(char::is_alphabetic)
        || term.chars().any(char::is_control)
        || crate::text::looks_secret(line.into())
    {
        return None;
    }
    let mut n = 0;
    let (pos, _) = line.char_indices().find(|(_, c)| {
        let here = n;
        n += c.len_utf16() as u32;
        here == start
    })?;
    let after = line[pos..].strip_prefix(&term)?;
    let boundary = |c: char| ".?!。？！…\r\n؟।".contains(c);
    let left = line[..pos].rsplit(boundary).next()?.trim_start();
    let right = after
        .split_inclusive(boundary)
        .next()
        .unwrap_or("")
        .trim_end();
    // Keep the tap centered, giving spare space to the longer side. Clip by
    // Unicode characters, then count UTF-16 units in the retained prefix.
    let room = 360 - term.chars().count();
    let keep_left = (room / 2).max(room.saturating_sub(right.chars().count()));
    let skip = left.chars().count().saturating_sub(keep_left);
    let prefix: String = left.chars().skip(skip).collect();
    let left = prefix.trim_start();
    let suffix: String = right.chars().take(room - left.chars().count()).collect();
    let sentence = format!("{left}{term}{}", suffix.trim_end());
    if sentence.chars().any(char::is_control) {
        return None;
    }
    Selection::new(&lang, &term, &sentence, left.encode_utf16().count())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Queued {
    // These fields are private to the on-disk queue. Selection.body() remains
    // the only wire representation, including when restoring old edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending_proof: bool,
    #[serde(flatten)]
    edit: Selection,
}

impl std::ops::Deref for Queued {
    type Target = Selection;
    fn deref(&self) -> &Selection {
        &self.edit
    }
}

#[derive(Default)]
pub(crate) struct Queue {
    edits: Vec<Queued>,
    unreadable: bool,
    conflicts: Vec<String>,
    // In memory only. Never include a tap or an unconfirmed edit in ordinary sync.
    confirmed: VecDeque<Confirmed>,
}

struct Confirmed {
    origin: String,
    selection: Selection,
    word: String,
    // A card or save reply can arrive before the next vocabulary pull.
    until_sync: Option<WordStatus>,
}

impl Queue {
    fn remember(&mut self, origin: String, selection: Selection, reading: Reading) {
        self.confirmed
            .retain(|c| c.origin != origin || !same(&c.selection, &selection));
        self.confirmed.push_front(Confirmed {
            origin,
            selection,
            word: reading.word,
            until_sync: Some(reading.status.into()),
        });
        self.confirmed.truncate(64);
    }

    fn status(
        &self,
        origin: &str,
        span: &Selection,
        learn: &crate::learn::Learn,
    ) -> Option<WordStatus> {
        if let Some(e) = self
            .edits
            .iter()
            .find(|e| e.origin.as_deref().is_none_or(|host| host == origin) && same(e, span))
        {
            return e.status.as_deref().and_then(Status::parse).map(Into::into);
        }
        let c = self
            .confirmed
            .iter()
            .find(|c| c.origin == origin && same(&c.selection, span))?;
        Some(
            c.until_sync
                .unwrap_or_else(|| learn.statuses.status(&span.lang, &c.word).into()),
        )
    }

    pub fn load(dir: &Path) -> Self {
        let loaded = match fs::read(dir.join("selection-queue.json")) {
            Ok(bytes) => {
                serde_json::from_slice::<Vec<Queued>>(&bytes).map_err(std::io::Error::from)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        };
        // A failed read must never allow the next save to overwrite the only
        // copy of a disconnected user's edits. Retry loading on the next open.
        let unreadable = loaded.is_err();
        let mut edits = loaded.unwrap_or_default();
        // The original timestamp decides which edit wins on the server. A
        // disconnected device may be holding the only copy of this choice.
        edits.retain(|e| e.at.is_some() && e.valid());
        Self {
            edits,
            unreadable,
            ..Self::default()
        }
    }
    fn persist(&self, dir: &Path) -> std::io::Result<()> {
        if self.unreadable {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let file = dir.join("selection-queue.json");
        if self.edits.is_empty() {
            return match fs::remove_file(file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        let tmp = dir.join("selection-queue.tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = std::io::BufWriter::new(options.open(&tmp)?);
        serde_json::to_writer(&mut output, &self.edits)?;
        output.into_inner()?.sync_all()?;
        fs::rename(tmp, file)
    }
}

#[uniffi::export]
impl Engine {
    pub fn words_linked(&self) -> bool {
        !self.local_vocabulary()
    }

    pub fn preview_outcome(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
    ) -> OccurrencePreview {
        let refused = OccurrencePreview {
            reading: None,
            unavailable: false,
        };
        let server = self
            .lock()
            .settings
            .get("words.server")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        if server.is_empty() {
            return refused;
        }
        let Some(request) = span(lang, term, &line, start) else {
            return refused;
        };
        match self.learn.block_on(request.send(&server)) {
            Ok(result) => OccurrencePreview {
                reading: Some(self.display_reading(&request, result)),
                unavailable: false,
            },
            Err(e) => OccurrencePreview {
                reading: None,
                unavailable: e.retryable(),
            },
        }
    }

    // The paired keyboard uses the exact same request and response as direct HTTPS.
    pub fn preview_body(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
    ) -> Option<String> {
        if self.local_vocabulary() {
            return None;
        }
        span(lang, term, &line, start)?.body().ok()
    }

    pub fn preview_reply(&self, body: String, reply: String) -> Option<OccurrenceReading> {
        let request = serde_json::from_str::<Selection>(&body).ok()?;
        if !request.valid() || request.status.is_some() || self.local_vocabulary() {
            return None;
        }
        Some(self.display_reading(&request, request.reading(&reply).ok()?))
    }

    pub fn save_occurrence(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
        choice: WordStatus,
    ) -> bool {
        self.save_with_preview(lang, term, line, start, choice, None)
    }

    pub fn save_with_preview(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
        choice: WordStatus,
        preview: Option<OccurrenceReading>,
    ) -> bool {
        self.queue_preview(lang, term, line, start, choice, preview, false)
    }

    /// A direct reading is only a save guard. Try to reconcile its signed
    /// receipt before replay. The server decides whether the edit can apply.
    pub fn save_direct_preview(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
        choice: WordStatus,
        preview: OccurrenceReading,
    ) -> bool {
        self.queue_preview(lang, term, line, start, choice, Some(preview), true)
    }
}

impl Engine {
    #[allow(clippy::too_many_arguments)]
    fn queue_preview(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
        choice: WordStatus,
        preview: Option<OccurrenceReading>,
        pending_proof: bool,
    ) -> bool {
        let Some(span) = span(lang, term, &line, start) else {
            return false;
        };
        let origin = self.words_origin();
        if origin.is_empty() {
            if pending_proof {
                return false;
            }
            return self
                .learn
                .statuses
                .try_set(&span.lang, &span.term, choice.into())
                .is_ok();
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        let previous = q.edits.clone();
        let at = stamp().max(
            q.edits
                .last()
                .map_or(0, |e| e.at.unwrap_or(0).saturating_add(1)),
        );
        let expected = preview.map(|r| Reading {
            word: r.word,
            meaning: r.meaning,
            status: r.status.into(),
        });
        let edit = span.save(choice.into(), Some(at), expected.as_ref());
        if !edit.valid() {
            return false;
        }
        q.edits
            .retain(|e| !same(e, &edit) || e.origin.as_ref().is_some_and(|host| host != &origin));
        q.edits.push(Queued {
            origin: Some(origin),
            edit,
            pending_proof,
        });
        if q.persist(&self.dir).is_err() {
            q.edits = previous;
            return false;
        }
        true
    }
}

#[uniffi::export]
impl Engine {
    pub fn occurrence_status(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
    ) -> WordStatus {
        let Some(span) = span(lang, term, &line, start) else {
            return WordStatus::New;
        };
        let origin = self.words_origin();
        if origin.is_empty() {
            return self.learn.statuses.status(&span.lang, &span.term).into();
        }
        let q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        q.status(&origin, &span, &self.learn)
            .unwrap_or(WordStatus::New)
    }

    pub fn pending_selections(&self) -> Vec<String> {
        self.pending_at(&self.words_origin(), false)
    }

    pub fn pending_proofs(&self) -> Vec<String> {
        self.pending_at(&self.words_origin(), true)
    }

    pub fn reconcile_proof(&self, body: String, word: String, meaning: String) -> bool {
        let Ok(edit) = serde_json::from_str::<Selection>(&body) else {
            return false;
        };
        if edit.expected_word.as_deref() != Some(&word)
            || edit.expected_meaning.as_deref() != Some(&meaning)
        {
            return self.finish_edit(edit, None);
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = q
            .edits
            .iter()
            .position(|e| e.pending_proof && e.edit == edit)
        {
            q.edits[i].pending_proof = false;
            if q.persist(&self.dir).is_err() {
                q.edits[i].pending_proof = true;
                return false;
            }
        }
        true
    }

    pub fn take_selection_conflicts(&self) -> Vec<String> {
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut q.conflicts)
    }

    pub fn conflict_selection(&self, body: String) -> bool {
        if !self.reject_selection(body.clone()) {
            return false;
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if q.conflicts.len() < 256 {
            q.conflicts.push(body);
        }
        true
    }

    pub fn confirm_selection(&self, body: String, reply: String) -> bool {
        let Ok(edit) = serde_json::from_str::<Selection>(&body) else {
            return false;
        };
        match edit.reading(&reply) {
            Ok(r) => self.finish_edit(edit, Some(r)),
            Err(Error::Conflict) => self.conflict_selection(body),
            Err(_) => false,
        }
    }

    /// A declined selection must not be retried as an unguarded save.
    pub fn reject_selection(&self, body: String) -> bool {
        let Ok(edit) = serde_json::from_str::<Selection>(&body) else {
            return false;
        };
        self.finish_edit(edit, None)
    }
}
#[cfg(target_os = "macos")]
pub(crate) fn review_endpoint(server: &str, name: &str) -> Option<Url> {
    let url = Url::parse(&format!("{}/review/{name}", server.trim_end_matches('/'))).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if (url.scheme() != "https" && !(local && url.scheme() == "http"))
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

impl Engine {
    pub fn preview_occurrence(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
    ) -> Option<OccurrenceReading> {
        self.preview_outcome(lang, term, line, start).reading
    }

    pub(crate) fn local_vocabulary(&self) -> bool {
        self.words_origin().is_empty()
    }

    /// Use the selected reading on redraw, including a pending clear. Other
    /// occurrences of the same spelling keep the dictionary's normal status.
    pub(crate) fn apply_occurrence_statuses(
        &self,
        lang: &str,
        text: &str,
        words: &mut [StripWord],
    ) {
        let origin = self.words_origin();
        if origin.is_empty() {
            return;
        }
        let q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if q.edits.is_empty() && q.confirmed.is_empty() {
            return;
        }
        let mut start = 0;
        for token in words {
            let at = start;
            start += token.text.encode_utf16().count() as u32;
            if !token.word
                || !(q.edits.iter().any(|e| e.term == token.text)
                    || q.confirmed.iter().any(|c| c.selection.term == token.text))
            {
                continue;
            }
            if let Some(selection) = span(lang.into(), token.text.clone(), text, at)
                && let Some(status) = q.status(&origin, &selection, &self.learn)
            {
                token.status = status;
            }
        }
    }

    pub(crate) fn statuses_synced(&self) {
        let origin = self.words_origin();
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        for c in &mut q.confirmed {
            if c.origin == origin {
                c.until_sync = None;
            }
        }
    }

    fn words_origin(&self) -> String {
        self.lock()
            .settings
            .get("words.server")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    fn pending_at(&self, origin: &str, proof: bool) -> Vec<String> {
        if origin.is_empty() {
            return vec![];
        }
        let q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        q.edits
            .iter()
            .filter(|e| {
                e.pending_proof == proof && e.origin.as_deref().is_none_or(|host| host == origin)
            })
            .filter_map(|e| e.body().ok())
            .collect()
    }
    fn display_reading(&self, request: &Selection, result: Reading) -> OccurrenceReading {
        let origin = self.words_origin();
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        q.remember(origin.clone(), request.clone(), result.clone());
        let mut view = OccurrenceReading::from(result);
        if let Some(status) = q
            .edits
            .iter()
            .find(|e| {
                e.origin.as_deref().is_none_or(|host| host == origin)
                    && same(e, request)
                    && e.expected_word.as_deref() == Some(&view.word)
                    && e.expected_meaning.as_deref() == Some(&view.meaning)
            })
            .and_then(|e| e.status.as_deref())
            .and_then(Status::parse)
        {
            view.status = status.into();
        }
        view
    }

    fn finish_edit(&self, edit: Selection, reading: Option<Reading>) -> bool {
        let origin = self.words_origin();
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = q.edits.iter().position(|e| e.edit == edit) {
            let removed = q.edits.remove(i);
            if q.persist(&self.dir).is_err() {
                q.edits.insert(i, removed);
                return false;
            }
            let origin = removed.origin.unwrap_or(origin);
            if let Some(reading) = reading {
                q.remember(origin, edit, reading);
            } else {
                q.confirmed
                    .retain(|c| c.origin != origin || !same(&c.selection, &edit));
            }
        }
        true
    }

    pub(crate) fn send_selections(&self, server: &str) -> bool {
        let edits = self.pending_at(server.trim(), false);
        self.learn.block_on(async {
            for body in edits {
                let Ok(edit) = serde_json::from_str::<Selection>(&body) else {
                    return false;
                };
                let reading = match edit.send(server).await {
                    Ok(r) => Some(r),
                    Err(Error::Conflict) => {
                        if !self.conflict_selection(body) {
                            return false;
                        }
                        continue;
                    }
                    Err(e) if e.retryable() => return false,
                    Err(_) => None,
                };
                if !self.finish_edit(edit, reading) {
                    return false;
                }
            }
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_follows_its_occurrence_through_save_sync_and_clear() {
        let dir = std::env::temp_dir().join(format!("keys-strip-{}", std::process::id()));
        let open = || Engine::new(dir.to_string_lossy().into_owned());
        let engine = open();
        let server = |e: &Engine, host: &str| {
            e.set_setting("words.server".into(), format!(r#""https://{host}.test""#))
                .unwrap();
        };
        server(&engine, "example");
        let line = "🌿 Je sens le sens.";
        let statuses = |e: &Engine| {
            e.strip_words("fr".into(), line.into())
                .into_iter()
                .filter(|w| w.text == "sens")
                .map(|w| w.status)
                .collect::<Vec<_>>()
        };
        let body = engine
            .preview_body("fr".into(), "sens".into(), line.into(), 6)
            .unwrap();
        let known = r#"{"word":"sentir","meaning":"fühlen","status":"known"}"#;
        let preview = engine.preview_reply(body, known.into()).unwrap();
        assert!(engine.pending_selections().is_empty());
        assert_eq!(statuses(&engine), [WordStatus::Known, WordStatus::New]);
        let save = |e: &Engine, status| {
            assert!(e.save_with_preview(
                "fr".into(),
                "sens".into(),
                line.into(),
                6,
                status,
                Some(preview.clone())
            ));
        };
        save(&engine, WordStatus::Learning);
        assert_eq!(statuses(&engine), [WordStatus::Learning, WordStatus::New]);
        assert!(engine.learning_words().is_empty());
        drop(engine);
        let engine = open();
        assert_eq!(statuses(&engine), [WordStatus::Learning, WordStatus::New]);
        server(&engine, "other");
        assert_eq!(statuses(&engine), [WordStatus::New, WordStatus::New]);
        server(&engine, "example");
        save(&engine, WordStatus::Known);
        let pending = engine.pending_selections().pop().unwrap();
        assert_eq!(statuses(&engine), [WordStatus::Known, WordStatus::New]);
        assert!(engine.confirm_selection(pending, known.into()));
        assert_eq!(statuses(&engine), [WordStatus::Known, WordStatus::New]);
        assert!(engine.set_word_status("fr".into(), "sentir".into(), WordStatus::Learning));
        engine.statuses_synced();
        assert_eq!(statuses(&engine), [WordStatus::Learning, WordStatus::New]);
        save(&engine, WordStatus::New);
        assert_eq!(statuses(&engine), [WordStatus::New, WordStatus::New]);
        assert!(engine.conflict_selection(engine.pending_selections().pop().unwrap()));
        assert_eq!(statuses(&engine), [WordStatus::New, WordStatus::New]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn direct_reading_waits_for_the_same_pair_even_after_restart() {
        let dir = std::env::temp_dir().join(format!("keys-proof-{}", std::process::id()));
        let open = || Engine::new(dir.to_string_lossy().into());
        let engine = open();
        engine
            .set_setting("words.server".into(), r#""https://example.test""#.into())
            .unwrap();
        let reading = OccurrenceReading {
            word: "sens".into(),
            meaning: "meaning".into(),
            status: WordStatus::New,
        };
        let save = |e: &Engine| {
            e.save_direct_preview(
                "fr".into(),
                "sens".into(),
                "Le sens du mot.".into(),
                3,
                WordStatus::Learning,
                reading.clone(),
            )
        };
        assert!(save(&engine));
        let body = engine.pending_proofs().pop().unwrap();
        assert!(!body.contains("proof"));
        assert!(!body.contains("origin"));
        assert!(engine.pending_at("https://other.test", true).is_empty());
        assert!(engine.pending_selections().is_empty());
        drop(engine);
        let engine = open();
        assert_eq!(engine.pending_proofs(), vec![body.clone()]);
        assert!(engine.reconcile_proof(body.clone(), "sens".into(), "meaning".into()));
        assert_eq!(engine.pending_selections(), vec![body.clone()]);
        assert!(engine.conflict_selection(body.clone()));
        assert_eq!(engine.take_selection_conflicts(), vec![body]);
        assert!(save(&engine));
        let next = engine.pending_proofs().pop().unwrap();
        assert!(engine.reconcile_proof(next, "sentir".into(), "feel".into()));
        assert!(engine.pending_proofs().is_empty());
        assert!(engine.pending_selections().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn failed_manual_and_unlinked_edits_leave_the_learning_word_intact() {
        let dir = std::env::temp_dir().join(format!("keys-bad-status-{}", std::process::id()));
        let open = || Engine::new(dir.to_string_lossy().into());
        let engine = open();
        assert!(!engine.words_linked());
        let set = |status| engine.set_word_status("fr".into(), "été".into(), status);
        assert!(set(WordStatus::Learning));
        let blocked = dir.join("statuses/status-fr.part");
        fs::create_dir(&blocked).unwrap();
        assert!(!set(WordStatus::Known));
        assert!(!engine.save_occurrence(
            "fr".into(),
            "été".into(),
            "Quel été !".into(),
            5,
            WordStatus::New
        ));
        let status = |e: &Engine| e.word_status("fr".into(), "été".into());
        assert_eq!(status(&engine), WordStatus::Learning);
        assert_eq!(status(&open()), WordStatus::Learning);
        fs::remove_dir(blocked).unwrap();
        assert!(set(WordStatus::Known));
        assert_eq!(status(&open()), WordStatus::Known);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unreadable_selection_queue_survives_the_next_save() {
        let dir = std::env::temp_dir().join(format!("keys-bad-queue-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("selection-queue.json");
        let open = || Engine::new(dir.to_string_lossy().into());
        let save = |e: &Engine| {
            e.save_occurrence(
                "fr".into(),
                "été".into(),
                "Quel été !".into(),
                5,
                WordStatus::Known,
            )
        };
        let original = br#"[{"term":"livre""#;
        fs::write(&path, original).unwrap();
        let engine = open();
        engine
            .set_setting("words.server".into(), r#""https://example.test""#.into())
            .unwrap();
        assert!(!save(&engine));
        assert!(engine.pending_selections().is_empty());
        assert_eq!(fs::read(&path).unwrap(), original);
        drop(engine);
        fs::write(&path, "[]").unwrap();
        assert!(save(&open()));
        assert_eq!(open().pending_selections().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disconnected_selections_keep_their_time_and_guard_across_restarts() {
        let dir = std::env::temp_dir().join(format!("keys-disconnected-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let open = || Engine::new(dir.to_string_lossy().into());
        let host = "https://example.test";
        let old = stamp() - 31 * 86_400_000_i64;
        let mut queue = Queue::default();
        for i in 0..257 {
            let span = span("fr".into(), "jour".into(), &format!("Le jour {i}."), 3).unwrap();
            queue.edits.push(Queued {
                origin: Some(host.into()),
                pending_proof: i == 0,
                edit: span.save(
                    Status::Learning,
                    Some(old + i),
                    Some(&Reading {
                        word: "jour".into(),
                        meaning: "day".into(),
                        status: Status::New,
                    }),
                ),
            });
        }
        queue.persist(&dir).unwrap();
        let engine = open();
        engine
            .set_setting("words.server".into(), format!(r#""{host}""#))
            .unwrap();
        assert_eq!(engine.pending_selections().len(), 256);
        assert!(engine.save_occurrence(
            "fr".into(),
            "été".into(),
            "Quel été !".into(),
            5,
            WordStatus::Known
        ));
        drop(engine);
        let engine = open();
        let proof = engine.pending_proofs().pop().unwrap();
        let saved: Selection = serde_json::from_str(&proof).unwrap();
        assert_eq!(saved.at, Some(old));
        assert_eq!(saved.expected_word.as_deref(), Some("jour"));
        assert!(engine.reconcile_proof(proof, "jour".into(), "day".into()));
        assert_eq!(engine.pending_selections().len(), 258);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn regional_languages_use_the_shared_vocabulary_and_original_script() {
        let s = span("zh-Hant".into(), "火車".into(), "坐火車。", 1).unwrap();
        assert_eq!(s.lang, "zh");
        assert_eq!(s.term, "火車");
        assert_eq!(s.sentence, "坐火車。");
    }

    #[test]
    fn a_long_line_keeps_the_tapped_occurrence_and_borrows_space_at_the_edges() {
        let side = "🌿".repeat(4100);
        let text = format!("Avant. {side} Le sens que je sens {side}. Fin.");
        let pick = |text: &str| {
            let at = text[..text.rfind("sens").unwrap()].encode_utf16().count();
            span("fr".into(), "sens".into(), text, at as u32).unwrap()
        };
        let s = pick(&text);
        assert_eq!(s.sentence.chars().count(), 360);
        assert!(s.sentence.contains("Le sens que je sens"));
        let prefix = &s.sentence[..s.sentence.rfind("sens").unwrap()];
        assert_eq!(s.start as usize, prefix.encode_utf16().count());
        assert_eq!(
            pick(&format!("sens {side}")).sentence,
            format!("sens {}", "🌿".repeat(355))
        );
        assert_eq!(pick(&format!("{side} sens")).start, 711);
    }

    #[test]
    fn previews_are_private_until_tapped_and_saves_guard_the_exact_reading() {
        let root = std::env::temp_dir().join(format!("keys-preview-{}", std::process::id()));
        let path = root.to_string_lossy().to_string();
        let e = Engine::new(path.clone());
        let line = "Je sens le sens.";
        let preview = |text: &str| e.preview_body("fr".into(), "sens".into(), text.into(), 11);
        e.set_setting("words.server".into(), r#""""#.into())
            .unwrap();
        assert!(preview(line).is_none());
        e.set_setting("words.server".into(), r#""https://example.test""#.into())
            .unwrap();
        assert!(preview("Je sens le sens sk-mock-secret-token").is_none());
        let body = preview(line).unwrap();
        assert!(!body.contains("status"));
        let reply = r#"{"word":"sens","meaning":"meaning","status":"new"}"#;
        assert!(e.preview_reply(body.clone(), "{}".into()).is_none());
        let view = e.preview_reply(body.clone(), reply.into()).unwrap();
        assert!(e.pending_selections().is_empty());
        let save = |status| {
            e.save_with_preview(
                "fr".into(),
                "sens".into(),
                line.into(),
                11,
                status,
                Some(view.clone()),
            )
        };
        assert!(save(WordStatus::Learning));
        let first = e.pending_selections().pop().unwrap();
        assert!(save(WordStatus::Known));
        assert!(e.reject_selection(first));
        drop(e);
        let e = Engine::new(path);
        let guarded = e.pending_selections().pop().unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&guarded).unwrap();
        assert_eq!(v["expectedWord"], "sens");
        assert_eq!(v["expectedMeaning"], "meaning");
        for k in ["expectedWord", "expectedMeaning", "at", "status"] {
            v.as_object_mut().unwrap().remove(k);
        }
        assert_eq!(v, serde_json::from_str::<serde_json::Value>(&body).unwrap());
        assert_eq!(
            e.preview_reply(body, reply.into()).unwrap().status,
            WordStatus::Known
        );
        assert!(e.reject_selection(guarded));
        assert!(e.pending_selections().is_empty());
        assert!(e.learning_words().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn offline_retries_keep_the_preview_and_a_conflict_stops_them() {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let mock = std::thread::spawn(move || {
            let mut received = Vec::new();
            for code in [
                "200 OK",
                "503 Unavailable",
                "409 Conflict",
                "422 Rejected",
                "503 Unavailable",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with("POST /review/selection "));
                let mut size = 0;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = n.trim().parse().unwrap();
                    }
                }
                let mut bytes = vec![0; size];
                reader.read_exact(&mut bytes).unwrap();
                received.push(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap());
                let reply = r#"{"word":"sentir","meaning":"feel","status":"new"}"#;
                write!(
                    stream,
                    "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
            received
        });
        let root = std::env::temp_dir().join(format!("keys-direct-{}", std::process::id()));
        let e = Engine::new(root.to_string_lossy().into_owned());
        e.set_setting("words.server".into(), serde_json::json!(server).to_string())
            .unwrap();
        let line = "Je sens le sens.";
        let result = e
            .preview_occurrence("fr".into(), "sens".into(), line.into(), 3)
            .unwrap();
        assert!(e.pending_selections().is_empty());
        assert!(e.save_with_preview(
            "fr".into(),
            "sens".into(),
            line.into(),
            3,
            WordStatus::Known,
            Some(result)
        ));
        assert!(!e.send_selections(&server));
        assert_eq!(e.pending_selections().len(), 1);
        assert!(e.send_selections(&server));
        assert!(e.pending_selections().is_empty());
        let ask = || e.preview_outcome("fr".into(), "sens".into(), line.into(), 3);
        assert!(!ask().unavailable);
        assert!(ask().unavailable);
        assert!(e.pending_selections().is_empty());
        let got = mock.join().unwrap();
        assert!(got[0].get("status").is_none());
        assert_eq!(got[1]["expectedWord"], "sentir");
        assert_eq!(got[1]["expectedMeaning"], "feel");
        assert_eq!(got[1], got[2]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn queues_only_selected_sentence_and_latest_choice_without_a_dictionary() {
        let root = std::env::temp_dir().join(format!("keys-occurrence-{}", std::process::id()));
        let path = root.to_string_lossy().to_string();
        let e = Engine::new(path.clone());
        e.set_setting("words.server".into(), r#""https://example.test""#.into())
            .unwrap();
        let line = "Avant. 🌿 Je me sens bien, dans ce sens. Après.";
        let save =
            |i, choice| e.save_occurrence("fr".into(), "sens".into(), line.into(), i, choice);
        assert!(!save(8, WordStatus::Learning));
        assert!(!e.save_occurrence(
            "fr".into(),
            "sens".into(),
            "sens sk-mock-secret-token".into(),
            0,
            WordStatus::Learning
        ));
        assert!(save(16, WordStatus::Learning));
        let body = e.pending_selections().pop().unwrap();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["sentence"], "🌿 Je me sens bien, dans ce sens.");
        assert_eq!(v["start"], 9);
        assert!(v.get("word").is_none());
        assert!(e.learning_words().is_empty());
        assert!(save(16, WordStatus::Known));
        assert!(save(
            line[..line.rfind("sens").unwrap()].encode_utf16().count() as u32,
            WordStatus::Learning
        ));
        assert!(e.confirm_selection(
            body,
            r#"{"word":"se sentir","meaning":"feel","status":"learning"}"#.into()
        ));
        drop(e);
        let e = Engine::new(path);
        let edits = e.pending_selections();
        assert_eq!(edits.len(), 2);
        assert!(edits[0].contains("known"));
        assert!(!e.confirm_selection(edits[0].clone(), "{}".into()));
        for body in edits {
            assert!(e.confirm_selection(
                body,
                r#"{"word":"sens","meaning":"meaning","status":"known"}"#.into()
            ))
        }
        assert!(!root.join("selection-queue.json").exists());
        let _ = fs::remove_dir_all(root);
    }
}
