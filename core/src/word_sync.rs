//! Paired transport. The keyboard keeps the pairing keys and manages the
//! network. Rust owns the same files and merge rules as direct sync.

use crate::{Engine, KeysError};
use ccez_lang_core::LangError;
use std::future::ready;

#[uniffi::export(callback_interface)]
pub trait WordTransport: Send + Sync {
    fn pull_words(&self, since: i64) -> Option<String>;
    fn push_words(&self, body: String) -> bool;
    fn pull_review(&self) -> Option<String>;
    fn push_review(&self, body: String) -> bool;
}

#[derive(uniffi::Record)]
pub struct WordSyncResult {
    pub words: u32,
    pub cards: u32,
}

#[uniffi::export]
impl Engine {
    /// Runs on a worker thread. Keep downloaded changes on a failed push
    /// and signal a retry for either half of the round.
    pub fn sync_words_via(
        &self,
        from: String,
        transport: Box<dyn WordTransport>,
    ) -> Result<WordSyncResult, KeysError> {
        let round = self
            .learn
            .block_on(self.learn.statuses.sync_with(
                &from,
                |since| ready(transport.pull_words(since).ok_or(LangError::Network)),
                |body| ready(transport.push_words(body)),
            ))
            .map_err(|e| KeysError::Bad(e.to_string()))?;
        let down = transport
            .pull_review()
            .ok_or_else(|| KeysError::Bad("review unavailable".into()))?;
        // Never hold the scheduler lock over a network call. A local grade
        // after this snapshot will be newer and sent on the next round.
        let (cards, batches) = self
            .review
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .merge_for_sync(&down)
            .map_err(KeysError::Bad)?;
        for body in batches {
            if !transport.push_review(body) {
                return Err(KeysError::Bad("review upload pending".into()));
            }
        }
        if round.upload_pending {
            return Err(KeysError::Bad("word upload pending".into()));
        }
        Ok(WordSyncResult {
            words: round.changes.len() as u32,
            cards: cards as u32,
        })
    }
}

#[cfg(test)]
mod tests {

    use crate::review::{Grade, Review};
    use serde_json::{Value, json};

    #[test]
    fn later_reviews_win_and_a_lost_ack_does_not_grade_again() {
        let mut local = Review::default();
        local.grade("fr", "maison", Grade::Again, 80).unwrap();
        local.grade("fr", "soleil", Grade::Easy, 200).unwrap();
        let remote = json!({"cards": {
            "fr\tmaison": {"at":100, "due":300, "step":2},
            "fr\tsoleil": {"at":100, "due":400, "step":2}
        }});
        let (took, up) = local.merge_for_sync(&remote.to_string()).unwrap();
        assert_eq!(took, 1);
        assert_eq!(local.due_at("fr", "maison"), Some(300));
        assert_eq!(up.len(), 1);
        let sent: Value = serde_json::from_str(&up[0]).unwrap();
        assert_eq!(sent["cards"].as_object().unwrap().len(), 1);
        assert_eq!(sent["cards"]["fr\tsoleil"]["at"], 200);
        let snapshot = local.export();
        let echo = format!(r#"{{"cards":{snapshot}}}"#);
        let (took, retry) = local.merge_for_sync(&echo).unwrap();
        assert_eq!(took, 0);
        assert!(retry.is_empty());
        assert_eq!(local.export(), snapshot);
    }

    #[test]
    fn a_bad_response_is_not_an_empty_schedule() {
        let mut local = Review::default();
        local.grade("ja", "山", Grade::Good, 50).unwrap();
        let before = local.export();
        for input in [
            "",
            "{}",
            r#"{"cards":{"ja\t山":{"at":123}}}"#,
            r#"{"cards":[]}"#,
        ] {
            assert!(local.merge_for_sync(input).is_err());
            assert_eq!(local.export(), before);
        }
    }

    #[test]
    fn failed_save_does_not_hide_a_review_from_the_next_round() {
        let dir = std::env::temp_dir().join(format!("keys-review-retry-{}", std::process::id()));
        let blocked = dir.join("screen-words.tmp");
        std::fs::create_dir_all(&blocked).unwrap();
        let mut local = Review::load(&dir);
        let reply = json!({"cards":{"fr\tsoleil":{"at":100,"due":300}}}).to_string();
        assert!(local.merge_for_sync(&reply).is_err());
        assert_eq!(local.due_at("fr", "soleil"), None);
        std::fs::remove_dir(blocked).unwrap();
        assert_eq!(local.merge_for_sync(&reply).unwrap().0, 1);
        assert_eq!(Review::load(&dir).due_at("fr", "soleil"), Some(300));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_large_schedule_uploads_in_bounded_batches() {
        let mut local = Review::default();
        for n in 0..513 {
            local.grade("fr", &format!("mot{n}"), Grade::Good, 50).unwrap();
        }
        let (_, up) = local.merge_for_sync(r#"{"cards":{}}"#).unwrap();
        let sizes: Vec<_> = up
            .iter()
            .map(|s| {
                let v: Value = serde_json::from_str(s).unwrap();
                v["cards"].as_object().unwrap().len()
            })
            .collect();
        assert_eq!(sizes, [256, 256, 1]);
    }
}
