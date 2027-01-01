//! The on-disk copy may lag live typing. Hold history_io across snapshot and
//! write, but release the keyboard state lock before serializing or writing.
use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::MutexGuard;

use crate::typing::{self, UserWords};
use crate::{Engine, KeysError, settings, write_safely};

fn unreadable() -> KeysError {
    KeysError::Bad("Couldn’t read learned words".into())
}

fn invalid() -> KeysError {
    KeysError::Bad("Invalid backup file".into())
}

fn parse(bytes: &[u8]) -> io::Result<(UserWords, bool)> {
    let mut user: UserWords = serde_json::from_slice(bytes)?;
    let old = user.clone();
    user.sanitize();
    let changed = user != old;
    Ok((user, changed))
}

pub(super) fn read(path: &Path) -> io::Result<(UserWords, bool)> {
    match fs::read(path) {
        Ok(bytes) => parse(&bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((UserWords::default(), false)),
        Err(e) => Err(e),
    }
}

fn write(path: &Path, user: &UserWords) -> io::Result<()> {
    write_safely(path, serde_json::to_vec(user)?)
}

fn language(name: &str) -> Option<&str> {
    let code = name.strip_prefix("user-")?.strip_suffix(".json")?;
    let (base, region) = code.split_once('-').map_or((code, None), |(b, r)| (b, Some(r)));
    let valid = (2..=3).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_lowercase())
        && region.is_none_or(|r| (2..=8).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphabetic()));
    valid.then_some(code)
}

/// Android's JSON reader accepts trailing text and coerces numbers. Use the
/// same strict decoding and value checks as a fresh engine after restart.
pub(super) fn checked_file(name: &str, text: String) -> Result<String, KeysError> {
    if language(name).is_some() {
        let (user, _) = parse(text.as_bytes()).map_err(|_| invalid())?;
        return serde_json::to_string(&user).map_err(|_| invalid());
    }
    if name == "current-language" {
        let mut settings = settings::Settings::from_json("{}");
        settings.set("languages.default", text.trim().into()).map_err(|_| invalid())?;
        return Ok(text);
    }
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).map_err(|_| invalid())?;
    match name {
        "settings.json" => {
            // Earlier versions may have had settings we no longer use.
            let mut settings = settings::Settings::from_json("{}");
            for (key, value) in object {
                if settings::def(&key).is_some() {
                    settings.set(&key, value).map_err(|_| invalid())?;
                }
            }
        }
        // The legacy review ladder has due dates but no answer timestamps.
        "screen-words.json" if object.iter().all(|(key, card)| {
            key.contains('\t') && card["due"].is_u64() && card.get("at").is_none_or(|at| at.is_u64())
        }) => {}
        _ => return Err(invalid()),
    }
    Ok(text)
}

impl Engine {
    pub(super) fn history_lock(&self) -> MutexGuard<'_, ()> {
        self.history_io.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The caller holds history_io. Remove the dirty bit at snapshot time.
    /// A concurrent edit then leaves it set, even if this write succeeds.
    pub(super) fn flush_history(&self, only: Option<&str>) -> bool {
        let mut pending = Vec::new();
        let mut ok = true;
        {
            let mut state = self.lock();
            if state.restoring { return false; }
            let names: Vec<_> = state.dirty.iter().filter(|l| only.is_none_or(|code| code == l.as_str())).cloned().collect();
            for lang in names {
                if state.unreadable.contains(&lang) {
                    ok = false;
                    continue;
                }
                state.dirty.remove(&lang);
                pending.push((lang.clone(), state.langs[&lang].user.clone()));
            }
        }
        for (lang, user) in pending {
            if write(&self.user_path(&lang), &user).is_err() {
                self.lock().dirty.insert(lang);
                ok = false;
            }
        }
        ok
    }

    /// A CLI deletion must either commit and unload, or leave both copies
    /// unchanged. Hold state here so no concurrent learning is discarded.
    pub(super) fn forget_history(&self, lang: &str, word: &str) -> Result<bool, KeysError> {
        let _io = self.history_lock();
        let mut state = self.lock();
        if state.restoring || state.unreadable.contains(lang) { return Err(unreadable()); }
        let path = self.user_path(lang);
        let (mut user, changed) = match state.langs.get(lang) {
            Some(l) => (l.user.clone(), false),
            None => read(&path).map_err(|_| unreadable())?,
        };
        let found = typing::forget(&mut user, word);
        if found || changed {
            write(&path, &user).map_err(|_| KeysError::Bad("Couldn’t save learned words".into()))?;
            state.langs.remove(lang);
            state.keys.remove(lang);
            state.dirty.remove(lang);
        }
        Ok(found)
    }

    /// Include languages with no disk copy yet. Take one snapshot of all
    /// loaded histories and read only the remaining languages from disk.
    pub(super) fn history_snapshot(&self) -> Result<HashMap<String, String>, KeysError> {
        let _io = self.history_lock();
        let live: Vec<_> = {
            let state = self.lock();
            if state.restoring || !state.unreadable.is_empty() { return Err(unreadable()); }
            state.langs.iter().map(|(lang, l)| (format!("user-{lang}.json"), l.user.clone())).collect()
        };
        let mut files = HashMap::new();
        for (name, user) in live {
            if language(&name).is_some() {
                files.insert(name, serde_json::to_string(&user).map_err(|_| unreadable())?);
            }
        }
        for entry in fs::read_dir(&self.dir).map_err(|_| unreadable())? {
            let entry = entry.map_err(|_| unreadable())?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            if language(&name).is_some() && !files.contains_key(&name) {
                let text = fs::read_to_string(entry.path()).map_err(|_| unreadable())?;
                let cleaned = checked_file(&name, text)?;
                files.insert(name, cleaned);
            }
        }
        Ok(files)
    }
}
