//! Disposable histories, including an unwritable temporary file. Never
//! depend on permission bits (tests can run with elevated privileges).
use ccez_keys_core::Engine;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("keys-history-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn engine(&self) -> Arc<Engine> {
        let e = Engine::new(self.0.to_string_lossy().into_owned());
        e.load_words("fr".into(), "bonjour\nsalut\nmerci".into());
        e
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn failed_save_and_unload_keep_live_history_for_retry() {
    let dir = Fixture::new();
    let e = dir.engine();
    let temporary = dir.0.join("user-fr.tmp");
    fs::create_dir(&temporary).unwrap();
    e.learn("fr".into(), "salut".into(), "azurif".into(), true);
    assert!(!e.save());
    assert!(!e.unload("fr".into()));
    assert!(e.loaded("fr".into()));
    assert!(e.knows_word("fr".into(), "azurif".into()));
    fs::remove_dir(&temporary).unwrap();
    let target = dir.0.join("user-fr.json");
    fs::create_dir(&target).unwrap(); // writing succeeds but rename fails
    assert!(!e.save());
    assert!(!temporary.exists());
    fs::remove_dir(target).unwrap();
    assert!(e.unload("fr".into()));
    assert!(dir.engine().knows_word("fr".into(), "azurif".into()));
}

#[test]
fn failed_forget_reports_failure_for_loaded_and_unloaded_histories() {
    let dir = Fixture::new();
    let e = dir.engine();
    let temporary = dir.0.join("user-fr.tmp");
    e.learn("fr".into(), "salut".into(), "azurif".into(), true);
    assert!(e.save());
    fs::create_dir(&temporary).unwrap();
    assert!(e.forget_checked("fr".into(), "azurif".into()).is_err());
    assert!(e.knows_word("fr".into(), "azurif".into()));
    assert!(e.unload("fr".into())); // clean dictionary, no write required
    assert!(e.forget_checked("fr".into(), "azurif".into()).is_err());
    fs::remove_dir(temporary).unwrap();
    assert!(e.forget_checked("fr".into(), "azurif".into()).unwrap());
    assert!(!dir.engine().knows_word("fr".into(), "azurif".into()));
}

#[test]
fn invalid_file_is_never_replaced_by_a_blank_dictionary() {
    let dir = Fixture::new();
    let file = dir.0.join("user-fr.json");
    let broken = r#"{"words":{"azurif":4}}"#; // missing next
    fs::write(&file, broken).unwrap();
    let e = dir.engine();
    assert!(e.knows_word("fr".into(), "bonjour".into()));
    e.learn("fr".into(), "".into(), "plumif".into(), true);
    assert!(!e.save());
    assert!(!e.unload("fr".into()));
    assert!(e.backup_words().is_err());
    assert!(e.forget_checked("fr".into(), "azurif".into()).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), broken);
    for bad in [broken, r#"{"words":{},"next":{},"future":2}"#, r#"{"words":{},"next":{}}!"#] {
        assert!(e.checked_backup_file("user-fr.json".into(), bad.into()).is_err());
    }
    assert!(e.checked_backup_file("settings.json".into(), r#"{"typing.autocorrect":42}"#.into()).is_err());
    assert!(e.checked_backup_file("screen-words.json".into(), r#"{"fr\tsalut":{}}"#.into()).is_err());
}

#[test]
fn backup_includes_open_field_and_filters_old_files_even_when_unloaded() {
    let dir = Fixture::new();
    let old = r#"{"words":{"ExempleFictif12345":2,"azurif":2},"next":{"salut":{"ExempleFictif12345":2},"exemplefictif12345":{"merci":3}}}"#;
    fs::write(dir.0.join("user-fr.json"), old).unwrap();
    fs::write(dir.0.join("user-es.json"), old).unwrap();
    let e = dir.engine();
    assert!(!e.knows_word("fr".into(), "ExempleFictif12345".into()));
    assert!(e.predict("fr".into(), "salut".into()).is_empty());
    e.learn("fr".into(), "salut".into(), "plumif".into(), false);
    let files = e.backup_words().unwrap();
    assert!(files["user-fr.json"].contains("plumif"));
    assert!(!files["user-es.json"].contains("plumif"));
    let restored = e.checked_backup_file("user-fr.json".into(), old.into()).unwrap();
    for json in [&files["user-fr.json"], &files["user-es.json"], &restored] {
        assert!(!json.to_lowercase().contains("exemplefictif"));
        assert!(json.contains("azurif"));
    }
    assert!(e.save());
    assert!(!fs::read_to_string(dir.0.join("user-fr.json")).unwrap().to_lowercase().contains("exemplefictif"));
    e.learn("fr".into(), "salut".into(), "plumif".into(), false);
    e.begin_restore();
    assert!(!e.save());
    assert!(!dir.engine().knows_word("fr".into(), "plumif".into()));
}
