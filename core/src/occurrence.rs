//! A deliberate tap saves the exact displayed occurrence. Until Words replies
//! no provisional status can escape into ordinary sync or reset a review.
use crate::{Engine, WordStatus};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Span {
    lang: String,
    term: String,
    sentence: String,
    start: u32,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Edit {
    #[serde(flatten)]
    span: Span,
    status: String,
    at: i64,
}

fn stamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

// Both the Android text and the desktop token offsets count UTF-16 units.
// Keep just the enclosing sentence, including when an OCR block contains many.
fn span(lang: String, term: String, line: &str, start: u32) -> Option<Span> {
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
    Some(Span {
        lang,
        term,
        sentence,
        start: left.encode_utf16().count() as u32,
    })
}

#[derive(Default)]
pub(crate) struct Queue {
    edits: Vec<Edit>,
    // In memory only, so subsequent taps can undo a confirmed change.
    confirmed: VecDeque<(Span, String)>,
}

impl Queue {
    pub fn load(dir: &Path) -> Self {
        let edits: Vec<Edit> = fs::read(dir.join("selection-queue.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut q = Self {
            edits,
            ..Self::default()
        };
        q.expire(dir);
        q
    }
    fn expire(&mut self, dir: &Path) {
        let before = self.edits.len();
        let cutoff = stamp() - 86_400_000;
        self.edits.retain(|e| e.at > cutoff);
        if before != self.edits.len() {
            let _ = self.persist(dir);
        }
    }
    fn persist(&self, dir: &Path) -> std::io::Result<()> {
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
        serde_json::to_writer(options.open(&tmp)?, &self.edits)?;
        fs::rename(tmp, file)
    }
}

fn status(s: &str) -> Option<WordStatus> {
    match s {
        "new" => Some(WordStatus::New),
        "known" => Some(WordStatus::Known),
        "learning" => Some(WordStatus::Learning),
        _ => None,
    }
}

#[uniffi::export]
impl Engine {
    pub fn save_occurrence(
        &self,
        lang: String,
        term: String,
        line: String,
        start: u32,
        choice: WordStatus,
    ) -> bool {
        let Some(span) = span(lang, term, &line, start) else {
            return false;
        };
        if self.local_vocabulary() {
            self.learn
                .statuses
                .set(&span.lang, &span.term, choice.into());
            return true;
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        q.expire(&self.dir);
        let previous = q.edits.clone();
        let at = stamp().max(q.edits.last().map_or(0, |e| e.at + 1));
        q.edits.retain(|e| e.span != span);
        if q.edits.len() >= 256 {
            return false;
        }
        let status = match choice {
            WordStatus::New => "new",
            WordStatus::Known => "known",
            WordStatus::Learning => "learning",
        };
        q.edits.push(Edit {
            span,
            status: status.into(),
            at,
        });
        if q.persist(&self.dir).is_err() {
            q.edits = previous;
            return false;
        }
        true
    }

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
        if self.local_vocabulary() {
            return self.learn.statuses.status(&span.lang, &span.term).into();
        }
        let q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = q.edits.iter().find(|e| e.span == span) {
            return status(&e.status).unwrap_or(WordStatus::New);
        }
        let word = q.confirmed.iter().find(|(s, _)| *s == span).map(|(_, w)| w);
        word.map_or(WordStatus::New, |w| {
            self.learn.statuses.status(&span.lang, w).into()
        })
    }

    pub fn pending_selections(&self) -> Vec<String> {
        if self.local_vocabulary() {
            return vec![];
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        q.expire(&self.dir);
        q.edits
            .iter()
            .filter_map(|e| serde_json::to_string(e).ok())
            .collect()
    }

    pub fn confirm_selection(&self, body: String, reply: String) -> bool {
        let Ok(edit) = serde_json::from_str::<Edit>(&body) else {
            return false;
        };
        #[derive(Deserialize)]
        struct Reply {
            word: String,
            status: String,
        }
        let Ok(Reply { word, status: s }) = serde_json::from_str(&reply) else {
            return false;
        };
        if word.trim().is_empty() || word.chars().count() > 64 || status(&s).is_none() {
            return false;
        }
        let mut q = self.occurrences.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = q.edits.iter().position(|e| e == &edit) {
            q.edits.remove(i);
            q.confirmed.retain(|(s, _)| *s != edit.span);
            q.confirmed.push_front((edit.span, word));
            q.confirmed.truncate(64);
            return q.persist(&self.dir).is_ok();
        }
        true
    }
}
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
    pub(crate) fn local_vocabulary(&self) -> bool {
        self.lock()
            .settings
            .get("words.server")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .is_empty()
    }
    pub(crate) fn send_selections(&self, server: &str) -> bool {
        let edits = self.pending_selections();
        if edits.is_empty() {
            return true;
        }
        let Some(url) = review_endpoint(server, "selection") else {
            return false;
        };
        self.learn.block_on(async {
            let Ok(client) = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(12))
                .build()
            else {
                return false;
            };
            let mut done = true;
            for body in edits {
                let Ok(r) = client
                    .post(url.clone())
                    .header("content-type", "application/json")
                    .body(body.clone())
                    .send()
                    .await
                else {
                    return false;
                };
                if !r.status().is_success() {
                    done = false;
                    continue;
                }
                let Ok(reply) = r.text().await else {
                    return false;
                };
                done &= self.confirm_selection(body, reply);
            }
            done
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(e.confirm_selection(body, r#"{"word":"se sentir","status":"learning"}"#.into()));
        drop(e);
        let e = Engine::new(path);
        let edits = e.pending_selections();
        assert_eq!(edits.len(), 2);
        assert!(edits[0].contains("known"));
        assert!(!e.confirm_selection(edits[0].clone(), "{}".into()));
        for body in edits {
            assert!(e.confirm_selection(body, r#"{"word":"sens","status":"known"}"#.into()))
        }
        assert!(!root.join("selection-queue.json").exists());
        let _ = fs::remove_dir_all(root);
    }
}
