//! Borrowed Words dictionary packs and the transport for authorized selection requests.
//! Android verifies the caller and builds the request with the shared Words client.
use crate::Engine;
use std::{fs::File, time::Duration};

#[cfg(unix)]
fn duplicate(fd: i32) -> Option<File> {
    use std::os::fd::FromRawFd;

    // SAFETY: fcntl rejects invalid descriptors. A successful F_DUPFD_CLOEXEC
    // returns a fresh descriptor owned by this function.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    (copy >= 0).then(|| unsafe { File::from_raw_fd(copy) })
}

// This API borrows an Android file descriptor. A Windows HANDLE cannot
// be supplied through the same i32, so keep the local dictionary in use.
#[cfg(not(unix))]
fn duplicate(_fd: i32) -> Option<File> {
    None
}

#[uniffi::export]
impl Engine {
    /// Caller keeps and closes its original descriptor. A bad replacement
    /// cannot displace the current pack. No file is written to Keys storage.
    pub fn attach_dictionary(&self, lang: String, fd: i32) -> bool {
        if !(2..=8).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
            return false;
        }
        let Some(file) = duplicate(fd) else {
            return false;
        };
        self.learn.words.attach_pack(&lang, file).is_ok()
    }

    /// Build a missing typing index from an installed dictionary, without
    /// downloading its source again. A small custom import is not a substitute
    /// for a full typing dictionary. Leave the normal source build available.
    pub fn converter_from_pack(&self, lang: String, fd: i32, freq: String) -> bool {
        if !matches!(lang.as_str(), "ja" | "zh") {
            return false;
        }
        let Some(file) = duplicate(fd) else {
            return false;
        };
        let out = self.converter_path(&lang);
        if out.is_file() {
            return true;
        }
        let tmp = out.with_extension("pack.tmp");
        let built = crate::convert::packed::build(file, &lang, &freq, &tmp);
        if built.is_ok_and(|count| count >= 10_000) && std::fs::rename(&tmp, &out).is_ok() {
            return true;
        }
        let _ = std::fs::remove_file(tmp);
        false
    }

    /// Release a previous attachment when Words removes or replaces a pack.
    /// Existing local fallback dictionaries remain available.
    pub fn detach_dictionary(&self, lang: String) {
        self.learn.words.detach_pack(&lang);
    }

    /// Already authorized in the Android provider. Only the shared
    /// SelectionPrompt constructs this body, never a calling app.
    pub fn relay_selection(&self, request: String, key: String) -> Option<String> {
        if request.len() > 32 * 1024 || key.trim().is_empty() {
            return None;
        }
        self.learn.block_on(async {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(4))
                .build()
                .ok()?;
            let mut response = client
                .post("https://api.deepseek.com/chat/completions")
                .bearer_auth(key)
                .header("Content-Type", "application/json")
                .body(request)
                .send()
                .await
                .ok()?;
            if response.status() != reqwest::StatusCode::OK {
                return None;
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.ok()? {
                if bytes.len() + chunk.len() > 64 * 1024 {
                    return None;
                }
                bytes.extend_from_slice(&chunk);
            }
            assistant_content(&bytes)
        })
    }
}

fn assistant_content(bytes: &[u8]) -> Option<String> {
    let body: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let choice = &body["choices"][0];
    if choice["finish_reason"] != "stop" || choice["message"]["role"] != "assistant" {
        return None;
    }
    let content = choice["message"]["content"].as_str()?;
    (!content.trim().is_empty() && content.len() <= 8192).then(|| content.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn borrowed_pack_survives_caller_and_rejected_replacement() {
        use std::os::fd::AsRawFd;

        let dir = std::env::temp_dir().join(format!("keys-attach-{}", std::process::id()));
        let engine = Engine::new(dir.to_string_lossy().into());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.pack");
        ccez_lang_core::dict::pack(vec![("livre".into(), "nom".into())], &path).unwrap();
        let file = File::open(&path).unwrap();
        assert!(!engine.attach_dictionary("../".into(), file.as_raw_fd()));
        assert!(engine.attach_dictionary("fr".into(), file.as_raw_fd()));
        assert!(file.metadata().is_ok());
        drop(file);
        std::fs::remove_file(path).unwrap();
        assert!(!engine.attach_dictionary("fr".into(), -1));
        assert!(engine.dictionary_ready("fr".into()));
        assert!(!dir.join("dict/fr.pack").exists());
        engine.detach_dictionary("fr".into());
        assert!(!engine.dictionary_ready("fr".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn reply_requires_complete_assistant_message() {
        let parse = |role, finish, content| {
            let bytes=serde_json::to_vec(&serde_json::json!({"choices":[{"finish_reason":finish,"message":{"role":role,"content":content}}]})).unwrap();
            assistant_content(&bytes)
        };
        assert_eq!(parse("assistant", "stop", "livre"), Some("livre".into()));
        for (role, finish, content) in [
            ("assistant", "length", "livre"),
            ("assistant", "stop", " "),
            ("user", "stop", "livre"),
        ] {
            assert!(parse(role, finish, content).is_none());
        }
        assert!(assistant_content(b"{}").is_none());
    }
}
