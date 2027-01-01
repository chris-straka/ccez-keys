//! Autocorrect and suggestions on the real word lists (data/words), in
//! the languages the owner types: French, German, Spanish, and English.

use ccez_keys_core::Engine;

fn engine(langs: &[&str]) -> std::sync::Arc<Engine> {
    let dir = std::env::temp_dir().join(format!("ccez-keys-test-{}-{}", std::process::id(), rand_suffix()));
    let e = Engine::new(dir.to_string_lossy().into());
    for l in langs {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/words/");
        let mut text = std::fs::read_to_string(format!("{root}{l}.txt")).unwrap();
        if let Ok(extra) = std::fs::read_to_string(format!("{root}{l}-extra.txt")) {
            text += "\n";
            text += &extra;
        }
        // As the app loads them: the joined words after.
        if let Ok(joined) = std::fs::read_to_string(format!("{root}../joined/{l}.txt")) {
            text += "\n";
            text += &joined;
        }
        assert!(e.load_words(l.to_string(), text) > 20000);
    }
    e
}

/// As the app loads them: with the words likely next (data/next), which
/// say when a left-out space is put back.
fn engine_with_next(langs: &[&str]) -> std::sync::Arc<Engine> {
    let e = engine(langs);
    for l in langs {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/next/");
        if let Ok(next) = std::fs::read_to_string(format!("{root}{l}.txt")) {
            e.load_next(l.to_string(), next);
        }
    }
    e
}

fn rand_suffix() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}

fn fix(e: &Engine, lang: &str, typed: &str) -> Option<String> {
    e.suggest(lang.into(), typed.into()).correction
}

#[test]
fn french_accents_come_back() {
    let e = engine(&["fr"]);
    assert_eq!(fix(&e, "fr", "deja").as_deref(), Some("déjà"));
    assert_eq!(fix(&e, "fr", "déja").as_deref(), Some("déjà"));
    assert_eq!(fix(&e, "fr", "faigué").as_deref(), Some("fatigué"));
    assert_eq!(fix(&e, "fr", "fiidèle").as_deref(), Some("fidèle"));
    assert_eq!(fix(&e, "fr", "éécole").as_deref(), Some("école"));
    assert_eq!(fix(&e, "fr", "tres").as_deref(), Some("très"));
    assert_eq!(fix(&e, "fr", "francais").as_deref(), Some("français"));
}

#[test]
fn explicit_accents_stay_on_their_letters() {
    let e = engine(&["fr", "es"]);
    // Same mark count, different mark or letter. A slip can also remove a mark.
    for (lang, typed) in [("fr", "prés"), ("fr", "pre\u{301}s"), ("es", "rió"),
        ("es", "tituló"), ("es", "cuñado"), ("es", "comí")] {
        assert_eq!(fix(&e, lang, typed), None, "{typed}");
    }
    assert!(e.suggest("fr".into(), "prés".into()).words.iter().any(|w| w == "près"));
}

#[test]
fn french_slips_and_apostrophes() {
    let e = engine(&["fr"]);
    assert_eq!(fix(&e, "fr", "bonjoru").as_deref(), Some("bonjour"));
    assert_eq!(fix(&e, "fr", "Bonjoru").as_deref(), Some("Bonjour"));
    assert_eq!(fix(&e, "fr", "jai").as_deref(), Some("j'ai"));
    assert_eq!(fix(&e, "fr", "maisom").as_deref(), Some("maison"));
}

#[test]
fn real_words_are_left_alone() {
    let e = engine(&["fr", "en"]);
    for w in ["maison", "chat", "Bonjour", "a", "ou", "où", "à"] {
        assert_eq!(fix(&e, "fr", w), None, "{w}");
    }
    // An English word typed while on French isn't "fixed" into French.
    assert_eq!(fix(&e, "fr", "weekend"), None);
    assert_eq!(fix(&e, "fr", "the"), None);
}

#[test]
fn french_wins_when_its_spelling_is_commoner() {
    // "deja" is Spanish too, but déjà is far commoner in French.
    let e = engine(&["fr", "es", "en"]);
    assert_eq!(fix(&e, "fr", "deja").as_deref(), Some("déjà"));
    assert_eq!(fix(&e, "fr", "tres").as_deref(), Some("très"));
    assert_eq!(fix(&e, "fr", "the"), None);
    assert_eq!(fix(&e, "fr", "you"), None);
    assert_eq!(fix(&e, "es", "tres"), None);
}

#[test]
fn words_of_another_language_are_not_turned_into_this_ones() {
    // French typed before the keyboard noticed it isn't English.
    let e = engine(&["en", "fr"]);
    for w in ["nous", "allons", "manger", "avec", "amis", "soir"] {
        assert_eq!(fix(&e, "en", w), None, "{w}");
    }
    assert_eq!(fix(&e, "en", "teh").as_deref(), Some("the"));
    assert_eq!(fix(&e, "es", "deja"), None);
}

#[test]
fn german_capitals() {
    let e = engine(&["de"]);
    assert_eq!(fix(&e, "de", "haus").as_deref(), Some("Haus"));
    assert_eq!(fix(&e, "de", "strasse").as_deref(), Some("Straße"));
    assert_eq!(fix(&e, "de", "essen"), None);
    assert_eq!(fix(&e, "de", "Essen"), None);
}

#[test]
fn learning_a_capital_does_not_teach_an_override() {
    let e = engine(&["de"]);
    let reload = || {
        assert!(e.unload("de".into()));
        e.load_words("de".into(), include_str!("../../data/words/de.txt").into());
    };
    for _ in 0..2 {
        e.learn("de".into(), "das".into(), "Haus".into(), false);
    }
    assert_eq!(fix(&e, "de", "haus").as_deref(), Some("Haus"));
    reload();
    assert_eq!(fix(&e, "de", "haus").as_deref(), Some("Haus"));
    e.learn("de".into(), "".into(), "haus".into(), true);
    assert_eq!(fix(&e, "de", "haus"), None);
    reload();
    assert_eq!(fix(&e, "de", "haus"), None);
}

#[test]
fn apostrophe_variants_match_without_changing_the_typed_marks() {
    let e = engine(&[]);
    e.load_words("fr".into(), "j'ai\nl'eau\naujourd'hui".into());
    for w in ["j’ai", "l’eau", "aujourdʼhui"] {
        let s = e.suggest("fr".into(), w.into());
        assert!(s.typed_known && e.knows_word("fr".into(), w.into()));
        assert_eq!(s.correction, None);
        assert!(s.words.iter().any(|x| x == w));
    }
}

#[test]
fn learning_a_split_counts_the_two_words_in_sequence() {
    let e = engine(&["fr"]);
    for _ in 0..2 {
        e.learn("fr".into(), "alors".into(), "je suis".into(), false);
        e.learn("fr".into(), "ici".into(), "donnez-moi l'eau".into(), false);
    }
    for (prev, next) in [("alors", "je"), ("je", "suis"), ("ici", "donnez-moi"), ("donnez-moi", "l'eau")] {
        assert_eq!(e.predict("fr".into(), prev.into())[0], next);
    }
    assert!(!e.knows_word("fr".into(), "je suis".into()));
}

#[test]
fn a_generated_hyphen_competes_with_a_close_single_word() {
    let e = engine(&[]);
    // Exercise the English ranking policy with a small French vocabulary.
    let load = |words: &str| e.load_words("en".into(), format!("~re-\nvoir\n{words}"));
    load("");
    assert_eq!(fix(&e, "en", "revoir").as_deref(), Some("re-voir"));
    load("devoir\t200");
    assert_eq!(fix(&e, "en", "revoir").as_deref(), Some("devoir"));
    load("devoir\t200\nre-voir\t8");
    assert_eq!(fix(&e, "en", "revoir").as_deref(), Some("re-voir"));
}

#[test]
fn a_missing_letter_or_foreign_match_can_use_the_remaining_slot() {
    let e = engine(&["de"]);
    e.load_words("en".into(), include_str!("../../data/words/fr.txt").into());
    for (typed, known, center, side) in [
        ("drois", false, "crois", "droits"),
        ("jur", true, "sur", "jour"),
    ] {
        let s = e.suggest("en".into(), typed.into());
        assert_eq!(s.typed_known, known);
        assert_eq!(s.correction.as_deref(), Some(center));
        assert_eq!(s.words.iter().find(|w| *w != center).unwrap(), side);
    }
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    assert_eq!(fix(&e, "en", "drois"), None);
}

#[test]
fn a_competing_ending_stays_in_the_visible_alternative() {
    let e = engine_with_next(&["fr", "de"]);
    for (lang, typed, fix, other) in [
        ("fr", "aautonome", "autonome", "autonomes"),
        ("fr", "ddivisio", "divisions", "division"),
        ("de", "gegeen", "gegen", "gegeben"),
    ] {
        let s = e.suggest(lang.into(), typed.into());
        assert_eq!(s.correction.as_deref(), Some(fix), "{typed}");
        assert_eq!(s.words.iter().find(|w| *w != fix).unwrap(), other, "{typed}");
    }
    let s = e.suggest("fr".into(), "pats".into());
    assert_eq!(s.correction, None);
    assert!(s.words.iter().take(2).any(|w| w == "pays"));
    // Adding a dictionary that lists the input must not turn an
    // ambiguous French spelling into an automatic deletion.
    e.load_words("en".into(), include_str!("../../data/words/en.txt").into());
    let s = e.suggest_in("fr".into(), "Pats".into(), "Pats".into());
    assert!(s.typed_known);
    assert_eq!(s.correction, None);
    assert!(s.words.iter().take(2).any(|w| w == "Pays"));
}

#[test]
fn completions_while_typing() {
    let e = engine(&["fr"]);
    let s = e.suggest("fr".into(), "bonj".into());
    assert_eq!(s.words.first().map(String::as_str), Some("bonjour"), "{:?}", s.words);
    assert_eq!(s.correction, None);
    let s = e.suggest("fr".into(), "aujou".into());
    assert!(s.words.iter().any(|w| w == "aujourd'hui"), "{:?}", s.words);
}

#[test]
fn spanish_and_english() {
    let e = engine(&["es", "en"]);
    assert_eq!(fix(&e, "es", "manana").as_deref(), Some("mañana"));
    assert_eq!(fix(&e, "es", "tambien").as_deref(), Some("también"));
    assert_eq!(fix(&e, "en", "teh").as_deref(), Some("the"));
    assert_eq!(fix(&e, "en", "i").as_deref(), Some("I"));
    assert_eq!(fix(&e, "en", "im").as_deref(), Some("I'm"));
}

#[test]
fn own_words_stop_being_corrected() {
    let e = engine(&["fr"]);
    assert_eq!(fix(&e, "fr", "bonjoru").as_deref(), Some("bonjour"));
    e.learn("fr".into(), "".into(), "bonjoru".into(), false);
    assert_eq!(fix(&e, "fr", "bonjoru").as_deref(), Some("bonjour"));
    e.learn("fr".into(), "".into(), "bonjoru".into(), false);
    assert_eq!(fix(&e, "fr", "bonjoru"), None);
    // Undoing a correction trusts the word at once.
    assert_eq!(fix(&e, "fr", "maisom").as_deref(), Some("maison"));
    e.learn("fr".into(), "".into(), "maisom".into(), true);
    assert_eq!(fix(&e, "fr", "maisom"), None);
}

#[test]
fn sentence_starts_learn_separately_from_other_words() {
    let e = engine(&[]);
    let first = |l: &str| e.predict(l.into(), "\n".into());
    assert_eq!(first("fr"), ["je", "tu", "on"]);
    assert_eq!(first("zh"), ["我", "你", "这"]);
    e.load_words("fr".into(), include_str!("../../data/words/fr.txt").into());
    for _ in 0..2 {
        e.learn("fr".into(), "\n".into(), "Bonjour".into(), false);
        e.learn("fr".into(), "à".into(), "demain".into(), false);
    }
    assert_eq!(first("fr"), ["Bonjour", "je", "tu"]);
    assert!(e.predict("fr".into(), "".into()).is_empty());
    assert!(!e.remove_word("fr".into(), "Bonjour".into()));
    assert_eq!(first("fr"), ["Bonjour", "je", "tu"]);
}

#[test]
fn accent_sensitive_context_survives_reordering_and_reload() {
    let e = engine_with_next(&["fr", "es"]);
    let next = |l: &str, word: &str| e.predict(l.into(), word.into());
    for (lang, previous, want) in [
        ("fr", "a", "été"), ("fr", "À", "la"), ("fr", "a\u{300}", "la"),
        ("fr", "ou", "pas"), ("fr", "où", "est"),
        ("es", "tu", "padre"), ("es", "Tú", "eres"), ("es", "el", "mundo"), ("es", "él", "es"),
    ] {
        assert_eq!(next(lang, previous)[0], want);
    }
    let rows = "tú\teres no\ntu\tpadre madre\nél\tes\nel\tmundo";
    for table in [rows.to_string(), rows.lines().rev().collect::<Vec<_>>().join("\n")] {
        assert_eq!(e.load_next("es".into(), table), 4);
        assert_eq!(next("es", "tu")[0], "padre");
        assert_eq!(next("es", "tú")[0], "eres");
    }
    for (a, b) in [("él", "quiere"), ("el", "queso")] {
        for _ in 0..4 { e.learn("es".into(), a.into(), b.into(), false); }
    }
    assert!(e.unload("es".into()));
    e.load_words("es".into(), include_str!("../../data/words/es.txt").into());
    e.load_next("es".into(), rows.into());
    for (a, b) in [("él", "quiere"), ("el", "queso")] {
        assert_eq!(next("es", a)[0], b);
        assert_eq!(e.suggest_in("es".into(), "qu".into(), format!("{a} qu")).words[0], b);
    }
    e.load_words("vi".into(), "tôi\ntối\ntồi".into());
    e.load_next("vi".into(), include_str!("../../data/next/vi.txt").into());
    assert_eq!(next("vi", "tôi")[0], "không");
    assert_eq!(next("vi", "tối")[0], "nay");
    assert_eq!(next("vi", "tồi")[0], "tệ");
}

#[test]
fn an_unmarked_alias_needs_one_clear_meaning() {
    let e = engine(&[]);
    e.load_words("fr".into(), "déjà\ncôté\ncoté\nsur\nsûr".into());
    e.load_next("fr".into(), "déjà\tvu\ncôté\tgauche\ncoté\ten\nsûr\tque".into());
    let next = |word: &str| e.predict("fr".into(), word.into());
    assert_eq!(next("deja"), ["vu"]);
    assert!(next("cote").is_empty());
    assert!(next("sur").is_empty());
}

#[test]
fn old_folded_pairs_are_weak_only_when_ambiguous() {
    let dir = std::env::temp_dir().join(format!("keys-pairs-{}", rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("user-es.json"), r#"{"words":{},"next":{"tu":{"eres":7},"mi":{"libro":5}}}"#).unwrap();
    let e = Engine::new(dir.to_string_lossy().into());
    let load = || {
        e.load_words("es".into(), "tu\ntú\nmi\npadre\neres\nlibro".into());
        e.load_next("es".into(), "tu\tpadre\ntú\teres\nmi\tcasa".into());
    };
    load();
    assert_eq!(e.predict("es".into(), "tu".into())[0], "padre");
    assert_eq!(e.predict("es".into(), "mi".into())[0], "libro");
    for _ in 0..3 { e.learn("es".into(), "tu".into(), "hermano".into(), false); }
    assert!(e.unload("es".into()));
    load();
    assert_eq!(e.predict("es".into(), "tu".into())[0], "hermano");
    assert_eq!(e.predict("es".into(), "tú".into())[0], "eres");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn deliberate_undo_covers_sentence_capitals_after_reload() {
    let e = engine(&["de"]);
    let fix = |word: &str| e.suggest_in("de".into(), word.into(), word.into()).correction;
    assert_eq!(fix("Mochte").as_deref(), Some("Möchte"));
    e.learn("de".into(), "\n".into(), "Mochte".into(), true);
    assert_eq!(fix("Mochte"), None);
    assert!(e.unload("de".into()));
    e.load_words("de".into(), include_str!("../../data/words/de.txt").into());
    assert_eq!(fix("Mochte"), None);
    assert_eq!(fix("mochte"), None);
}

#[test]
fn deleting_a_prediction_covers_apostrophe_styles() {
    let e = engine(&["fr"]);
    let prev = "motfactice";
    for word in ["d'azurif", "d’azurif"] {
        e.learn("fr".into(), prev.into(), word.into(), true);
        e.learn("fr".into(), word.into(), "ici".into(), false);
    }
    assert_eq!(e.predict("fr".into(), prev.into()).len(), 1);
    assert!(e.remove_word("fr".into(), "D’azurif".into()));
    assert!(e.unload("fr".into()));
    e.load_words("fr".into(), include_str!("../../data/words/fr.txt").into());
    for _ in 0..3 { e.learn("fr".into(), prev.into(), "d'azurif".into(), false); }
    for p in [prev, "d'azurif", "d’azurif"] {
        assert!(e.predict("fr".into(), p.into()).is_empty());
    }
}

#[test]
fn sensitive_words_never_become_context_or_completions() {
    let e = engine_with_next(&["fr"]);
    for marker in ["MarqueFictivePourESSAI", "FictifToutSimple123"] {
        assert!(ccez_keys_core::text::looks_secret(marker.into()));
        for strong in [false, false, true] {
            e.learn("fr".into(), "salut".into(), marker.into(), strong);
            e.learn("fr".into(), marker.into(), "plumif".into(), strong);
        }
        assert!(!e.remove_word("fr".into(), marker.into()));
        assert!(!e.backup_words().unwrap()["user-fr.json"].to_lowercase().contains(&marker.to_lowercase()));
        assert!(e.unload("fr".into()));
        e.load_words("fr".into(), include_str!("../../data/words/fr.txt").into());
        assert!(e.knows_word("fr".into(), "plumif".into()));
        assert!(!e.predict("fr".into(), "salut".into()).iter().any(|w| w == marker));
        assert!(!e.suggest("fr".into(), marker[..4].into()).words.iter().any(|w| w == marker));
    }
}

#[test]
fn next_words_from_own_typing() {
    let e = engine(&["fr"]);
    e.learn("fr".into(), "à".into(), "demain".into(), false);
    e.learn("fr".into(), "à".into(), "demain".into(), false);
    e.learn("fr".into(), "à".into(), "plus".into(), false);
    assert_eq!(e.predict("fr".into(), "À".into()), vec!["demain".to_string(), "plus".to_string()]);
}

#[test]
fn addresses_and_numbers_left_alone() {
    let e = engine(&["fr"]);
    assert_eq!(fix(&e, "fr", "lea@gmail"), None);
    assert_eq!(fix(&e, "fr", "19h"), None);
}

#[test]
fn settings_round_trip_and_refuse_bad_values() {
    let e = engine(&["fr"]);
    assert_eq!(e.setting("typing.autocorrect".into()).unwrap(), "true");
    // A word tapped in the strip is copied unless turned off (owner, 2026-11-12).
    assert_eq!(e.setting("learning.copy_click".into()).unwrap(), "true");
    e.set_setting("learning.copy_click".into(), "false".into()).unwrap();
    assert_eq!(e.setting("learning.copy_click".into()).unwrap(), "false");
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    assert_eq!(fix(&e, "fr", "deja"), None);
    assert!(e.set_setting("typing.autocorrect".into(), "\"yes\"".into()).is_err());
    assert!(e.set_setting("keyboard.height".into(), "500".into()).is_err());
    assert!(e.set_setting("nope".into(), "1".into()).is_err());
    e.set_setting("languages.learning".into(), "[\"es\",\"fr\"]".into()).unwrap();
    assert_eq!(e.typing_languages(), vec!["en", "es", "fr"]);
}

#[test]
fn layouts_have_accents_and_digits() {
    let e = engine(&[]);
    let l = e.layout("fr".into(), ccez_keys_core::Page::Letters);
    let e_key = l.rows[0].keys.iter().find(|k| k.text == "e").unwrap();
    assert_eq!(e_key.popups, vec!["3", "é", "è", "ê", "ë"]);
    assert_eq!(l.rows.len(), 4);
}

#[test]
fn fast_enough_for_each_key() {
    let t = std::time::Instant::now();
    let e = engine(&["fr", "de", "es", "en"]);
    let load = t.elapsed();
    let words = ["b", "bo", "bon", "bonj", "bonjo", "bonjoru", "aujourdhui", "maisom", "strasse", "tambien", "dejaa", "qwertyuiop"];
    let t = std::time::Instant::now();
    for _ in 0..50 {
        for w in words {
            e.suggest("fr".into(), w.into());
        }
    }
    let each = t.elapsed() / (50 * words.len() as u32);
    eprintln!("load 4 languages: {load:?}; one suggestion: {each:?}");
    // The phone runs a release build; an unoptimised test build is about twice as slow.
    let limit = if cfg!(debug_assertions) { 12 } else { 4 };
    assert!(each < std::time::Duration::from_millis(limit), "{each:?}");
}

#[test]
fn notices_the_language_typed() {
    let e = engine(&["en", "fr", "de", "es"]);
    let d = |cur: &str, ws: &[&str]| e.detect_language(cur.into(), ws.iter().map(|w| w.to_string()).collect());
    assert_eq!(d("en", &["je", "suis"]).as_deref(), Some("fr"));
    assert_eq!(d("en", &["ich", "bin"]).as_deref(), Some("de"));
    assert_eq!(d("fr", &["estoy", "cansado"]).as_deref(), Some("es"));
    // English words while on English, names: stay. One clearly French word
    // switches (owner, 2026-11-08: "chez" should switch to French).
    assert_eq!(d("en", &["see", "you"]), None);
    assert_eq!(d("en", &["Tchoupi", "Doudou"]), None);
    assert_eq!(d("en", &["bonjour"]).as_deref(), Some("fr"));
}

#[test]
#[ignore]
fn memory_per_language() {
    fn rss() -> u64 {
        let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    }
    let before = rss();
    let e = engine(&["fr", "de", "es", "en"]);
    let after = rss();
    eprintln!("4 languages: {} MB", (after - before) / 1024);
    drop(e);
}

#[test]
fn swiping_french_words() {
    let e = engine(&["fr"]);
    // The letters a finger passes on QWERTY for each word.
    assert_eq!(e.swipe("fr".into(), "bvcxonjhgfdsoiuyr".into()).first().map(String::as_str), Some("bonjour"));
    assert_eq!(e.swipe("fr".into(), "mjhgfdsaqsdfghijuytrezaasdfghjklmnbvcxwqsdfghjklmo".into()).len() <= 4, true);
    assert_eq!(e.swipe("fr".into(), "mertcvbgfdsi".into()).first().map(String::as_str), Some("merci"));
    for (path, word) in [("jaime", "j'aime"), ("aujourdhui", "aujourd'hui"), ("peutetre", "peut-être")] {
        assert!(e.swipe("fr".into(), path.into()).iter().any(|w| w == word), "{path}");
    }
}

#[test]
fn swipes_follow_dedicated_keys() {
    let e = engine(&["ru"]);
    for (word, other) in [("чай", "чаи"), ("мой", "мои"), ("рай", "раи")] {
        assert!(e.swipe("ru".into(), word.into()).iter().any(|w| w == word), "{word}");
        assert!(!e.swipe("ru".into(), other.into()).iter().any(|w| w == word), "{other}");
    }
    assert!(e.swipe("ru".into(), "мои\u{306}".into()).iter().any(|w| w == "мой"));
    assert!(e.swipe("ru".into(), "еще".into()).iter().any(|w| w == "ещё"));
}

#[test]
fn japanese_in_romaji_is_noticed() {
    let e = engine(&["en", "fr", "ja"]);
    let r = |w: &str| e.romaji_word("en".into(), w.into());
    assert_eq!(r("konnichiha").as_deref(), Some("こんにちは"));
    assert_eq!(r("Arigatou").as_deref(), Some("ありがとう"));
    assert_eq!(r("sugoi").as_deref(), Some("すごい"));
    // English and French words, typos and short words stay.
    for w in ["anime", "karate", "tsunami", "manger", "hello", "teh", "thx", "nani", "taken", "mine", "same"] {
        assert_eq!(r(w), None, "{w}");
    }
    assert_eq!(e.romaji_word("ja".into(), "konnichiha".into()), None);
}

#[test]
fn next_words_from_the_language_then_the_owner() {
    let e = engine(&["fr", "en"]);
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/next/");
    for l in ["fr", "en"] {
        assert!(e.load_next(l.into(), std::fs::read_to_string(format!("{root}{l}.txt")).unwrap()) > 1000);
    }
    let p = |l: &str, w: &str| e.predict(l.into(), w.into());
    assert_eq!(p("fr", "je")[..2], ["ne", "suis"]);
    assert_eq!(p("en", "thank")[0], "you");
    assert!(p("fr", "Je").contains(&"suis".to_string()));
    // What the owner typed twice after a word comes first.
    for _ in 0..2 {
        e.learn("fr".into(), "je".into(), "pense".into(), false);
    }
    assert_eq!(p("fr", "je")[0], "pense");
    // No Tatoeba stock names.
    assert!(!p("en", "with").iter().any(|w| w == "Tom" || w == "Mary"));
}

#[test]
fn bench_findings_stay_fixed() {
    let e = engine(&["en", "de", "fr"]);
    // A missed last letter, and one missed inside.
    assert_eq!(fix(&e, "en", "guessin").as_deref(), Some("guessing"));
    assert_eq!(fix(&e, "en", "prioriy").as_deref(), Some("priority"));
    // German's "einer"/"Einer" are one word, not rivals.
    assert_eq!(fix(&e, "de", "einerr").as_deref(), Some("einer"));
    assert_eq!(fix(&e, "de", "diesw").as_deref(), Some("diese"));
    // Two edits from a very common word don't win ("foood" was "for"):
    // food and good are both one away, so it's left as typed.
    assert_ne!(fix(&e, "en", "foood").as_deref(), Some("for"));
    // An accent typed stays.
    assert_eq!(fix(&e, "fr", "mesuré"), None);
}

#[test]
fn one_foreign_word_switches() {
    let e = engine(&["en", "fr", "es", "de"]);
    let d = |w: &str| e.detect_language("en".into(), vec![w.into()]);
    assert_eq!(d("chez").as_deref(), Some("fr"));
    assert_eq!(d("merci").as_deref(), Some("fr"));
    assert_eq!(d("gracias").as_deref(), Some("es"));
    // English words, names and typos stay.
    for w in ["the", "chef", "cafe", "hello", "teh", "anime"] {
        assert_eq!(d(w), None, "{w}");
    }
}

#[test]
fn english_contractions_whatever_else_is_loaded() {
    // "im" is German too: on English it's still I'm.
    let e = engine(&["en", "de", "it"]);
    e.set_setting("languages.learning".into(), r#"["de","it"]"#.into()).unwrap();
    assert_eq!(fix(&e, "en", "im").as_deref(), Some("I'm"));
    assert_eq!(fix(&e, "en", "Im").as_deref(), Some("I'm"));
    assert_eq!(fix(&e, "en", "weve").as_deref(), Some("we've"));
    assert_eq!(fix(&e, "en", "i").as_deref(), Some("I"));
    assert_eq!(fix(&e, "en", "dont").as_deref(), Some("don't"));
    assert_eq!(e.suggest("en".into(), "im".into()).words.first().map(String::as_str), Some("I'm"));
    // Words in their own right stay.
    for w in ["ill", "were", "its", "lets", "well"] {
        assert_eq!(fix(&e, "en", w), None, "{w}");
    }
    // Typed in German, "im" is German.
    assert_eq!(fix(&e, "de", "im"), None);
}

#[test]
fn english_dont_does_not_come_back_from_old_counts_or_switch_to_french() {
    let dir = std::env::temp_dir().join(format!("ccez-keys-contractions-{}", rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    // Before the English list was cleaned, even an undo counted as dictionary use.
    std::fs::write(dir.join("user-en.json"), r#"{"words":{},"used":{"dont":8},"next":{"why":{"dont":8}}}"#).unwrap();
    let e = Engine::new(dir.to_string_lossy().into());
    e.set_setting("languages.learning".into(), r#"["fr"]"#.into()).unwrap();
    e.load_words("en".into(), include_str!("../../data/words/en.txt").into());
    e.load_next("en".into(), include_str!("../../data/next/en.txt").into());
    e.load_words("fr".into(), include_str!("../../data/words/fr.txt").into());
    assert!(!e.knows_word("en".into(), "dont".into()));
    assert!(e.knows_word("fr".into(), "dont".into()));
    assert_eq!(fix(&e, "fr", "dont"), None);
    assert_eq!(e.detect_language("en".into(), vec!["dont".into()]), None);
    // Committing again after Backspace runs the two-word detector as well.
    assert_eq!(e.detect_language("en".into(), vec!["dont".into(), "dont".into()]), None);
    assert_eq!(e.detect_language("en".into(), vec!["I".into(), "dont".into()]), None);
    e.learn("en".into(), "why".into(), "dont".into(), true);
    for (input, expected) in [("dont", "don't"), ("Dont", "Don't"), ("DONT", "DON'T")] {
        let s = e.suggest_in("en".into(), input.into(), format!("Why {input}"));
        assert!(s.prefer_first);
        assert_eq!(s.correction.as_deref(), Some(expected));
        assert_eq!(s.words[0], expected);
        assert!(!s.words.iter().any(|w| w.eq_ignore_ascii_case("dont")));
    }
    let next = e.predict("en".into(), "Why".into());
    assert_eq!(next[0], "don't");
    assert!(!next.iter().any(|w| w == "dont"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn words_in_capitals_keep_their_letters() {
    let e = engine_with_next(&["en", "fr"]);
    for (lang, typed) in [("en", "LTL"), ("en", "TEH"), ("fr", "SNCG"), ("fr", "BONJUOR")] {
        let s = e.suggest_in(lang.into(), typed.into(), typed.into());
        assert_eq!(s.correction, None, "{typed}");
    }
    // Still offered, for a tap.
    assert!(!e.suggest_in("fr".into(), "BONJUOR".into(), "BONJUOR".into()).words.is_empty());
    assert_eq!(fix(&e, "fr", "bonjuor").as_deref(), Some("bonjour"));
    assert_eq!(fix(&e, "fr", "FRANCAIS").as_deref(), Some("FRANÇAIS"));
}

#[test]
fn english_its_depends_on_the_sentence() {
    let e = engine_with_next(&["en", "fr"]);
    let suggest = |word: &str, before: &str| e.suggest_in("en".into(), word.into(), before.into());
    // Older keyboards learned the missing apostrophe, even at sentence starts.
    for _ in 0..3 {
        e.learn("en".into(), "on".into(), "its".into(), false);
        e.learn("en".into(), "\n".into(), "Its".into(), false);
        e.learn("en".into(), "think".into(), "its".into(), false);
    }
    let predict = |prev: &str| e.predict("en".into(), prev.into());
    assert_eq!(predict("\n")[0], "It's");
    assert_eq!(predict("think")[0], "it's");
    assert_eq!(predict("on")[0], "its");
    for before in ["I", "I think I"] {
        let initial = suggest("I", before);
        assert!(initial.words.iter().any(|w| w == "It's"));
        assert!(!initial.words.iter().any(|w| w == "Its"));
    }
    for (typed, before, expected) in [("Its", "Its", "It's"), ("its", "its", "it's"), ("Its", "Oui. Its", "It's"),
        ("Its", "Paris\nIts", "It's"), ("its", "I think its", "it's"), ("its", "Maybe its", "it's"),
        ("its", "if its", "it's"), ("its", "because its", "it's")] {
        let s = suggest(typed, before);
        assert_eq!(s.correction.as_deref(), Some(expected), "{before}");
        assert!(s.prefer_first);
        assert_eq!(&s.words[..2], [expected, typed]);
    }
    for before in ["on its", "in its", "lost its", "Paris and its", "with its", "at its", "has its", "wagging its"] {
        let s = suggest("its", before);
        assert_eq!(&s.words[..2], ["its", "it's"], "{before}");
        assert!(!s.prefer_first);
        assert_eq!(s.correction, None, "{before}");
    }
    assert_eq!(suggest("it's", "on it's").correction, None);
    assert_eq!(suggest("it", "on it").correction, None);
    assert_eq!(suggest("it", "on it").words[0], "its");
    assert_eq!(suggest("ITS", "ITS").correction, None);
    assert_eq!(suggest("It", "It").correction, None);
    assert_eq!(suggest("It", "It").words[0], "It's");
    assert!(!suggest("It", "It").prefer_first);
    assert!(suggest("Its", "Its").typed_known);
    // Outside a clear clause opening, a repeated pair can change the default.
    for _ in 0..2 {
        let s = suggest("its", "Imagine its");
        assert_eq!(s.words[0], "it's");
        assert_eq!(s.correction, None);
        e.learn("en".into(), "Imagine".into(), "its".into(), true);
    }
    assert_eq!(suggest("its", "Imagine its").words[0], "its");
    assert_eq!(predict("Imagine")[0], "its");
    assert_eq!(suggest("Its", "Paris. Its").correction.as_deref(), Some("It's"));
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    for (word, before, expected) in [("Its", "Its", "It's"), ("dont", "Why dont", "don't")] {
        let s = suggest(word, before);
        assert_eq!(s.correction, None);
        assert!(s.prefer_first);
        assert_eq!(s.words[0], expected);
    }
}

#[test]
fn english_homophones_share_the_bar_without_replacing_valid_words() {
    let e = engine_with_next(&["en", "fr"]);
    let suggest = |word: &str, prev: &str| e.suggest_in("en".into(), word.into(), format!("{prev}{word}"));
    for (prev, typed, first, second) in [
        ("", "Your", "You're", "Your"), ("Paris. ", "Your", "You're", "Your"),
        ("think ", "your", "you're", "your"), ("if ", "your", "you're", "your"),
        ("check ", "your", "your", "you're"), ("with ", "your", "your", "you're"),
        ("guess ", "their", "they're", "their"), ("lost ", "their", "their", "they're"),
        ("over ", "there", "there", "they're"), ("", "Whose", "Who's", "Whose"),
        ("in ", "whose", "whose", "who's"),
    ] {
        let s = suggest(typed, prev);
        assert_eq!(&s.words[..2], [first, second]);
        assert_eq!(s.prefer_first, first != typed);
        assert_eq!(s.correction, None);
    }
    assert_eq!(&suggest("their", "guess ").words[..3], ["they're", "their", "there"]);
    assert_eq!(suggest("there", "over ").words[2], "their");
    for (prev, typed, first) in [("", "You", "You're"), ("with ", "you", "your"), ("", "They", "They're"),
        ("", "Who", "Who's"), ("", "Let", "Let's")] {
        let s = suggest(typed, prev);
        assert_eq!(s.words[0], first);
        assert!(!s.prefer_first);
        assert_eq!(s.correction, None);
    }
    for word in ["YOUR", "THEIR", "YourName", "you're", "they're", "who's", "yours", "theirs"] {
        assert_eq!(suggest(word, "").correction, None);
    }
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    assert!(suggest("Your", "").prefer_first);
    assert_eq!(suggest("Your", "").correction, None);
    for _ in 0..3 {
        for (prev, word) in [("\n", "Your"), ("think", "your"), ("with", "your"), ("guess", "their")] {
            e.learn("en".into(), prev.into(), word.into(), false);
        }
    }
    // Learning the literal through Space must not boost a different spelling.
    for (prev, word) in [("\n", "Your"), ("think", "your"), ("with", "your"), ("guess", "their")] {
        assert_eq!(e.predict("en".into(), prev.into())[0], word);
    }
    assert_eq!(suggest("Yo", "").words[0], "Your");
}

#[test]
fn english_apostrophes_depend_on_the_previous_word() {
    let e = engine_with_next(&["en", "de"]);
    let suggest = |word: &str, prev: &str| e.suggest_in("en".into(), word.into(), format!("{prev}{word}"));
    for (typed, prev, first) in [("Ill", "", "I'll"), ("Lets", "", "Let's"),
        ("Hows", "", "How's"), ("wheres", "then ", "where's"), ("were", "if ", "we're")] {
        let s = suggest(typed, prev);
        assert_eq!(s.correction.as_deref(), Some(first));
        assert!(s.prefer_first);
        assert_eq!(&s.words[..2], [first, typed]);
    }
    for (typed, prev, other) in [("ill", "feel ", "I'll"), ("lets", "she ", "let's"), ("were", "we ", "we're"),
        ("were", "that ", "we're"), ("hows", "the ", "how's"), ("well", "as ", "we'll"), ("hell", "the ", "he'll"), ("shell", "a ", "she'll"),
        ("shed", "the ", "she'd"), ("wed", "to ", "we'd")] {
        let s = suggest(typed, prev);
        assert_eq!(&s.words[..2], [typed, other]);
        assert_eq!(s.correction, None);
    }
    assert_eq!(suggest("Were", "").words[0], "We're");
    assert_eq!(suggest("well", "know ").correction, None);
    for word in ["Were", "Well", "WED", "ILL", "SHELL"] {
        assert_eq!(suggest(word, "").correction, None);
    }
    for word in ["ill", "were", "well", "lets"] {
        assert_eq!(fix(&e, "en", word), None);
    }
    for (typed, expected) in [("youre", "you're"), ("Theyre", "They're"), ("whos", "who's"),
        ("Youd", "You'd"), ("theyd", "they'd"), ("couldve", "could've"), ("shouldve", "should've")] {
        e.learn("en".into(), "\n".into(), typed.into(), true);
        let s = suggest(typed, "");
        assert_eq!(s.words[0], expected);
        assert_eq!(s.correction.as_deref(), Some(expected));
    }
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    let s = suggest("Lets", "");
    assert!(s.prefer_first);
    assert_eq!(s.words[0], "Let's");
    assert_eq!(s.correction, None);
}

#[test]
fn english_suggestions_do_not_rewrite_uncertain_words() {
    let e = engine_with_next(&["en", "fr"]);
    let suggest = |prev: &str, word: &str| e.suggest_in("en".into(), word.into(), format!("{prev} {word}"));
    for auto in ["true", "false"] {
        e.set_setting("typing.autocorrect".into(), auto.into()).unwrap();
        for (prev, typed, other) in [("now", "lets", "let's"), ("then", "lets", "let's"),
            ("if", "Wed", "We'd"), ("think", "ill", "I'll"), ("think", "well", "we'll"),
            ("hope", "well", "we'll"), ("think", "hell", "he'll"), ("guess", "shell", "she'll"),
            ("sure", "shed", "she'd"), ("thought", "wed", "we'd"), ("Oui,", "its", "it's")] {
            let s = suggest(prev, typed);
            assert_eq!(s.correction, None, "{prev}");
            assert!(s.prefer_first);
            assert_eq!(&s.words[..2], [other, typed]);
        }
        for prev in ["wagged", "before", "over", "wagging"] {
            let s = suggest(prev, "its");
            assert_eq!(s.correction, None, "{prev}");
            assert_eq!(&s.words[..2], ["its", "it's"]);
        }
    }
}

#[test]
fn english_learned_choices_survive_prediction_and_completion() {
    let e = engine_with_next(&["en", "fr"]);
    let suggest = |prev: &str, word: &str| e.suggest_in("en".into(), word.into(), format!("{prev}{word}"));
    let predict = |prev: &str| e.predict("en".into(), prev.into());
    for _ in 0..7 {
        for (prev, word) in [("\n", "Were"), ("then", "lets"), ("hope", "you'll"), ("think", "their"),
            ("know", "whoever"), ("glad", "your"), ("glad", "you’re")] {
            e.learn("en".into(), prev.into(), word.into(), true);
        }
    }
    assert_eq!(predict("\n")[0], "Were");
    assert_eq!(predict("then")[0], "lets");
    assert_eq!(predict("hope")[0], "you'll");
    assert_eq!(predict("think")[0], "their");
    let glad = predict("glad");
    assert!(glad.iter().any(|s| s == "your"));
    assert_eq!(glad.iter().filter(|s| s.replace('’', "'") == "you're").count(), 1);
    for auto in ["true", "false"] {
        e.set_setting("typing.autocorrect".into(), auto.into()).unwrap();
        for (prev, typed, kept) in [("", "Were", "Were"), ("then ", "lets", "lets"),
            ("think ", "thei", "their"), ("", "Thei", "Their")] {
            let s = suggest(prev, typed);
            assert_eq!(s.words[0], kept);
            assert_eq!(s.correction, None);
        }
        for (prev, word, learned) in [("hope ", "you", "you'll"), ("know ", "who", "whoever")] {
            let s = suggest(prev, word);
            assert!(!s.prefer_first && s.typed_known);
            assert_eq!(s.correction, None);
            assert!(s.words.iter().filter(|w| *w != word).take(2).any(|w| w == learned));
        }
        let s = suggest("glad ", "you");
        assert_eq!(s.words.iter().filter(|w| w.replace('’', "'") == "you're").count(), 1);
    }
}

#[test]
fn polish_abbreviation_is_recognized_before_english_autocorrection() {
    let e = engine_with_next(&["en", "pl"]);
    e.set_setting("languages.learning".into(), r#"["pl"]"#.into()).unwrap();
    for word in ["itd", "ITD"] {
        let s = e.suggest_in("en".into(), word.into(), format!("kot, pies {word}"));
        assert!(s.typed_known && !s.prefer_first);
        assert_eq!(s.correction, None);
        assert!(s.words.iter().any(|w| w.eq_ignore_ascii_case("it'd")));
        assert_eq!(e.detect_language("en".into(), vec![word.into()]).as_deref(), Some("pl"));
        assert_eq!(fix(&e, "pl", word), None);
    }
    e.unload("pl".into());
    let cold = e.suggest_in("en".into(), "itd".into(), "kot, pies itd".into());
    assert_eq!(cold.correction, None);
    assert_eq!(cold.words[0], "it'd");
}

#[test]
fn english_id_keeps_both_spellings_in_reach() {
    let e = engine_with_next(&["en", "fr"]);
    let suggest = |before: &str| e.suggest_in("en".into(), before.split_whitespace().last().unwrap().into(), before.into());
    for _ in 0..3 {
        e.learn("en".into(), "my".into(), "id".into(), false);
    }
    for before in ["Id", "I like all that. Id", "id", "Maybe id", "my\nId"] {
        let s = suggest(before);
        assert!(s.prefer_first);
        assert_eq!(&s.words[..2], ["I'd", "ID"], "{before}");
        assert_eq!(s.correction.as_deref(), Some("I'd"), "{before}");
    }
    for before in ["my id", "Photo Id", "user id", "an id"] {
        let s = suggest(before);
        assert_eq!(&s.words[..2], ["ID", "I'd"], "{before}");
        assert_eq!(s.correction.as_deref(), Some("ID"), "{before}");
    }
    assert_eq!(e.predict("en".into(), "my".into())[0], "ID");
    assert_eq!(suggest("ID").correction, None);
    assert_eq!(&suggest("ID").words[..2], ["ID", "I'd"]);
    assert_eq!(suggest("I'd").correction, None);
    assert_eq!(suggest("idk").correction, None);
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    assert_eq!(suggest("Id").correction, None);
    assert_eq!(&suggest("Id").words[..2], ["I'd", "ID"]);
}

#[test]
fn spelling_index_is_sorted_and_separate_from_ranked_suggestions() {
    let main = include_str!("../../data/words/en.txt");
    let extra = include_str!("../../data/words/en-extra.txt");
    let mut ranked = std::collections::HashSet::new();
    let mut previous_rank = 0;
    for line in main.lines().filter(|l| !l.starts_with('#')) {
        let (word, rank) = line.split_once('\t').unwrap();
        let rank = rank.parse::<u32>().unwrap();
        assert!(rank > previous_rank && ranked.insert(word.to_lowercase()), "{word}");
        previous_rank = rank;
    }
    let mut previous = "";
    for line in extra.lines().filter(|l| !l.starts_with('#')) {
        let word = line.strip_prefix('=').unwrap();
        assert!(word > previous && !ranked.contains(word), "{word}");
        previous = word;
    }
}

#[test]
fn english_spelling_is_independent_of_frequency() {
    let e = engine_with_next(&["en"]);
    // Common mistakes in the frequency data, including one inside the old cutoff.
    for (typed, expected) in [("teh", "the"), ("freind", "friend"), ("tommorow", "tomorrow")] {
        let s = e.suggest("en".into(), typed.into());
        assert!(!s.typed_known, "{typed}");
        assert_eq!(s.correction.as_deref(), Some(expected), "{typed}");
    }

    // Both ranked and spelling-only words count as built in. Only frequent
    // words take part in fuzzy searches until a spelling is learned.
    // The full frequency file has no entry for cybercafé.
    for word in ["colour", "color", "châteaux", "Éclair", "cybercafé"] {
        assert!(e.knows_word("en".into(), word.into()), "{word}");
        assert_eq!(fix(&e, "en", word), None, "{word}");
        assert!(!e.remove_word("en".into(), word.into()), "{word}");
    }
    let offered = || e.suggest("en".into(), "châtea".into()).words.iter().any(|w| w == "châteaux");
    assert!(!offered());
    for _ in 0..2 {
        e.learn("en".into(), "les".into(), "châteaux".into(), false);
    }
    assert!(offered());
}

#[test]
fn english_keeps_regular_plurals_of_listed_and_learned_words() {
    let e = engine_with_next(&["en", "fr"]);
    // ESDB supplies the stem. An unranked regular plural needs no entry of its own.
    assert!(e.knows_word("en".into(), "subagent".into()));
    assert!(!e.knows_word("en".into(), "subagents".into()));
    e.learn("en".into(), "".into(), "microagent".into(), true);
    for w in ["subagent", "subagents", "Subagents", "decoders", "microagents", "MICROAGENTS"] {
        let s = e.suggest_in("en".into(), w.into(), format!("with {w}"));
        assert!(s.typed_known && !s.prefer_first, "{w}");
        assert_eq!(s.correction, None, "{w}");
    }
    // Don't mistake an extra s or a misspelled irregular ending for a plural.
    for (typed, plural) in [("subagentss", "subagents"), ("Microagentss", "Microagents")] {
        assert_eq!(fix(&e, "en", typed).as_deref(), Some(plural));
    }
    assert_eq!(fix(&e, "en", "business"), None);
    for w in ["sandboxs", "countrys", "brushs"] {
        assert!(!e.suggest("en".into(), w.into()).typed_known, "{w}");
    }
}

#[test]
fn a_word_taken_out_of_the_suggestions() {
    let e = engine(&["fr"]);
    let offered = |t: &str| e.suggest("fr".into(), t.into()).words;
    e.learn("fr".into(), "".into(), "ccezkeys".into(), false);
    e.learn("fr".into(), "".into(), "ccezkeys".into(), false);
    assert!(offered("ccezk").contains(&"ccezkeys".to_string()));
    assert!(e.remove_word("fr".into(), "Ccezkeys".into()));
    assert!(!offered("ccezk").contains(&"ccezkeys".to_string()));
    assert!(!e.knows_word("fr".into(), "ccezkeys".into()));
    // Typing it again doesn't bring it back; picking it as typed does.
    e.learn("fr".into(), "".into(), "ccezkeys".into(), false);
    assert!(!offered("ccezk").contains(&"ccezkeys".to_string()));
    e.learn("fr".into(), "".into(), "ccezkeys".into(), true);
    assert!(offered("ccezk").contains(&"ccezkeys".to_string()));
    // A dictionary word stays available for both completion and correction.
    assert!(offered("bonj").contains(&"bonjour".to_string()));
    assert!(!e.remove_word("fr".into(), "bonjour".into()));
    assert!(offered("bonj").contains(&"bonjour".to_string()));
    assert_eq!(fix(&e, "fr", "bonjoru").as_deref(), Some("bonjour"));
    // The space between two words can be supplied outside the lexicon.
    assert!(offered("jesuis").contains(&"je suis".to_string()));
    assert!(e.remove_word("fr".into(), "Je suis".into()));
    assert!(!offered("jesuis").contains(&"je suis".to_string()));
    assert_ne!(fix(&e, "fr", "jesuis").as_deref(), Some("je suis"));
}

#[test]
fn protecting_built_in_spellings_does_not_protect_learned_typos() {
    let e = engine(&[]);
    let remove = |word: &str| e.remove_word("fr".into(), word.into());
    assert!(!remove("bonjour")); // still loading
    let list = "déjà\nj'ai\nbonjour\ndonnez-moi";
    e.load_words("fr".into(), list.into());
    e.load_words("de".into(), "Straße".into());
    e.load_next("fr".into(), "à\tdemain".into());
    for w in ["DÉJÀ", "de\u{301}jà", "J’ai", "Donnez-moi", "Je", "Demain", "STRASSE"] {
        assert!(!remove(w), "{w}");
    }
    for w in ["bonjour", "bonjouur"] {
        e.learn("fr".into(), "\n".into(), w.into(), true);
    }
    assert!(!remove("Bonjour"));
    assert!(remove("Bonjouur"));
    e.unload("fr".into());
    e.load_words("fr".into(), list.into());
    assert!(e.knows_word("fr".into(), "Bonjour".into()));
    assert!(!e.knows_word("fr".into(), "bonjouur".into()));
    e.learn("fr".into(), "".into(), "bonjouur".into(), true);
    assert!(!e.predict("fr".into(), "\n".into()).contains(&"bonjouur".to_string()));
}

#[test]
fn a_new_word_list_restores_only_previously_blocked_built_ins() {
    let e = engine(&[]);
    e.load_words("fr".into(), "ici".into());
    for word in ["bonjour", "demain", "bonjouur"] {
        assert!(e.remove_word("fr".into(), word.into()));
    }
    e.unload("fr".into());
    e.load_words("fr".into(), "ici\nbonjour".into());
    e.load_next("fr".into(), "à\tdemain".into());
    assert!(e.knows_word("fr".into(), "bonjour".into()));
    assert_eq!(e.predict("fr".into(), "à".into()), ["demain"]);
    for _ in 0..2 {
        e.learn("fr".into(), "".into(), "bonjouur".into(), false);
    }
    assert!(!e.knows_word("fr".into(), "bonjouur".into()));
}

#[test]
fn words_typed_often_come_sooner() {
    let e = engine(&["fr"]);
    let offered = |t: &str| e.suggest("fr".into(), t.into()).words;
    // A word of the list, rare there.
    assert!(e.knows_word("fr".into(), "prennes".into()));
    assert!(!offered("pren").contains(&"prennes".to_string()), "{:?}", offered("pren"));
    for _ in 0..6 {
        e.learn("fr".into(), "tu".into(), "prennes".into(), false);
    }
    assert!(offered("pren").contains(&"prennes".to_string()), "{:?}", offered("pren"));
    // Saved with the rest of the owner's words.
    e.save();
}

#[test]
fn personal_ranking_reads_existing_words_and_pairs_by_language() {
    let dir = std::env::temp_dir().join(format!("ccez-keys-history-{}", rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("user-fr.json"), r#"{"used":{"chat":5,"chant":11},"words":{},"next":{"le":{"chat":1,"Chat":1}}}"#).unwrap();
    let e = Engine::new(dir.to_string_lossy().into());
    let list = "chat\nchant\t20000";
    e.load_words("fr".into(), list.into());
    e.load_words("de".into(), "Chantal\nChanson".into());
    assert_eq!(e.suggest("fr".into(), "cha".into()).words[0], "chant");
    assert_eq!(e.suggest("de".into(), "Cha".into()).words[0], "Chantal");
    assert_eq!(e.suggest_in("fr".into(), "cha".into(), "le cha".into()).words[0], "chat");
    assert_eq!(e.swipe("fr".into(), "chant".into())[0], "chant");
    assert_eq!(e.suggest_around("fr".into(), "ch".into(), "t".into(), 3)[0], "chant");
    e.unload("fr".into());
    assert!(e.forget("fr".into(), "Chat".into()));
    assert!(e.forget("fr".into(), "chant".into()));
    e.load_words("fr".into(), list.into());
    assert!(e.predict("fr".into(), "le".into()).is_empty());
    assert_eq!(e.suggest("fr".into(), "cha".into()).words[0], "chat");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn personal_completions_use_saved_counts_before_dictionary_rank() {
    let e = engine(&[]);
    let list = "chanson\nchance\nchangement\nchanger\nchaud\nchaîne\nchapiteau\t90000";
    let load = || e.load_words("fr".into(), list.into());
    load();
    let first = || e.suggest("fr".into(), "cha".into()).words[0].clone();
    assert_eq!(first(), "chanson");
    e.learn("fr".into(), "".into(), "chapiteau".into(), false);
    assert_eq!(first(), "chanson");
    e.learn("fr".into(), "".into(), "chapiteau".into(), false);
    assert_eq!(first(), "chapiteau");
    // Both counts exceed the old ceiling. Equal counts still break by rank.
    for _ in 0..80 {
        e.learn("fr".into(), "".into(), "chanson".into(), false);
        e.learn("fr".into(), "".into(), "chapiteau".into(), false);
    }
    assert_eq!(first(), "chapiteau");
    for _ in 0..2 {
        e.learn("fr".into(), "".into(), "chanson".into(), false);
    }
    assert_eq!(first(), "chanson");
    e.learn("fr".into(), "".into(), "chapiteau".into(), false);
    e.unload("fr".into());
    load();
    assert_eq!(first(), "chapiteau");
    assert!(e.forget("fr".into(), "chapiteau".into()));
    load();
    assert_eq!(first(), "chanson");
    assert!(e.knows_word("fr".into(), "chapiteau".into()));
}

#[test]
fn repeated_pairs_beat_global_habits_even_outside_the_prefix_shortlist() {
    let e = engine(&[]);
    let list = "Karte\nKartoffel\nKarten\nKarriere\nKarotte\nKarton\nKarussell";
    e.load_words("de".into(), list.into());
    e.load_next("de".into(), "das\tKarton Karte".into());
    let first = |before: &str| e.suggest_in("de".into(), "Kar".into(), before.into()).words[0].clone();
    let next = || e.predict("de".into(), "das".into())[0].clone();
    assert_eq!(next(), "Karton");
    for w in ["Karte", "Kartoffel", "Karten", "Karriere", "Karotte"] {
        for _ in 0..7 {
            e.learn("de".into(), "eine".into(), w.into(), false);
        }
    }
    for _ in 0..3 {
        e.learn("de".into(), "das".into(), "Karussell".into(), false);
    }
    for _ in 0..2 {
        e.learn("de".into(), "das".into(), "Karton".into(), false);
        e.learn("de".into(), "der".into(), "Karton".into(), false);
    }
    assert_eq!(first("Kar"), "Karte");
    assert_eq!(first("Das Kar"), "Karussell");
    assert_eq!(first("Der Kar"), "Karton");
    assert_eq!(next(), "Karussell");
    assert_eq!(first("Ja. Kar"), "Karte");
    for _ in 0..2 {
        e.learn("de".into(), "\n".into(), "Karotte".into(), false);
    }
    assert_eq!(first("Ja. Kar"), "Karotte");
    assert_eq!(e.predict("de".into(), "\n".into())[0], "Karotte");
}

#[test]
fn a_close_correction_needs_a_clear_winner_in_either_dictionary_order() {
    for list in ["chat\t200\nchut\t201", "chut\t200\nchat\t201"] {
        let e = engine(&[]);
        e.load_words("fr".into(), list.into());
        assert_eq!(fix(&e, "fr", "chot"), None);
        for _ in 0..2 {
            e.learn("fr".into(), "".into(), "chat".into(), false);
        }
        assert_eq!(fix(&e, "fr", "chot").as_deref(), Some("chat"));
        for _ in 0..2 {
            e.learn("fr".into(), "".into(), "chut".into(), false);
        }
        assert_eq!(fix(&e, "fr", "chot"), None);
    }
}

#[test]
fn a_repeated_pair_can_outweigh_a_clear_winner_but_unrelated_uses_cannot() {
    let e = engine(&[]);
    let list = "chat\nchut\t15000";
    e.load_words("fr".into(), list.into());
    assert_eq!(fix(&e, "fr", "chot").as_deref(), Some("chat"));
    for _ in 0..5 {
        e.learn("fr".into(), "".into(), "chut".into(), false);
    }
    assert_eq!(fix(&e, "fr", "chot").as_deref(), Some("chat"));
    for _ in 0..2 {
        e.learn("fr".into(), "alors".into(), "chut".into(), false);
    }
    assert_eq!(e.suggest_in("fr".into(), "chot".into(), "alors chot".into()).correction.as_deref(), Some("chut"));
    assert_eq!(fix(&e, "fr", "chat"), None);
    for _ in 0..2 {
        e.learn("fr".into(), "le".into(), "chat".into(), false);
    }
    assert_eq!(e.suggest_in("fr".into(), "chot".into(), "le chot".into()).correction.as_deref(), Some("chat"));
    e.learn("fr".into(), "".into(), "chot".into(), true);
    e.unload("fr".into());
    e.load_words("fr".into(), list.into());
    assert_eq!(fix(&e, "fr", "chot"), None);
}

#[test]
fn space_compares_whole_words_even_when_the_bar_completes_a_prefix() {
    let e = engine_with_next(&["fr", "de", "es", "pl", "pt", "ru"]);
    for (lang, typed, intended) in [
        ("fr", "blessurs", "blessures"), ("es", "hacr", "hacer"),
        ("de", "bauue", "baue"), ("pl", "plna", "plan"),
    ] {
        assert_eq!(fix(&e, lang, typed).as_deref(), Some(intended), "{typed}");
    }
    let s = e.suggest("es".into(), "msyo".into());
    assert!(s.words.iter().any(|w| w == "mayor"));
    assert_eq!(s.correction.as_deref(), Some("mayo"));
    // A plausible plural, an extra key and two close endings need a tap.
    for (lang, typed) in [("fr", "femms"), ("fr", "coupre"), ("pl", "wiel")] {
        assert_eq!(fix(&e, lang, typed), None, "{typed}");
    }
    // Repeated use of an explicit spelling still wins over a repair.
    e.learn("es".into(), "".into(), "hacr".into(), true);
    assert_eq!(fix(&e, "es", "hacr"), None);
}

#[test]
fn close_edits_use_the_previous_word_before_personal_history_is_available() {
    let e = engine_with_next(&["de", "ru"]);
    let after = |lang: &str, prev: &str, typed: &str| {
        e.suggest_in(lang.into(), typed.into(), format!("{prev} {typed}")).correction
    };
    for (lang, prev, typed, expected) in [
        ("de", "ich", "hae", "habe"), ("de", "sie", "hae", "hat"),
        ("ru", "прошлом", "годв", "году"), ("ru", "три", "годв", "года"),
        ("ru", "хочу", "быто", "быть"), ("ru", "нужно", "быто", "было"),
    ] {
        assert_eq!(after(lang, prev, typed).as_deref(), Some(expected), "{prev}");
    }
    assert_eq!(fix(&e, "de", "hae"), None);
    assert_eq!(after("de", "ich.", "hae"), fix(&e, "de", "hae"));
    assert_eq!(after("de", "ich", "hat"), None);
    // The other startup dictionaries include a rare spelling of this
    // German typo. It must not disable the German context.
    for lang in ["en", "fr", "es"] {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/words/");
        e.load_words(lang.into(), std::fs::read_to_string(format!("{root}{lang}.txt")).unwrap());
    }
    assert_eq!(after("de", "ich", "hae").as_deref(), Some("habe"));
    for _ in 0..2 {
        e.learn("de".into(), "sie".into(), "habe".into(), false);
    }
    assert_eq!(after("de", "sie", "hae").as_deref(), Some("habe"));
    e.set_setting("typing.autocorrect".into(), "false".into()).unwrap();
    assert_eq!(after("ru", "хочу", "быто"), None);
}

#[test]
fn a_close_single_word_does_not_force_an_unrelated_join() {
    let e = engine_with_next(&["fr", "pt"]);
    for (lang, typed, expected, unwanted) in [
        ("fr", "commenca", "commença", "comme ça"), ("pt", "mnos", "menos", "m-nos"),
    ] {
        let s = e.suggest(lang.into(), typed.into());
        assert!(s.words.iter().any(|w| w == expected));
        assert_ne!(s.correction.as_deref(), Some(unwanted));
    }
    assert_eq!(fix(&e, "fr", "lombre").as_deref(), Some("l'ombre"));
    assert_eq!(fix(&e, "pt", "chamase").as_deref(), Some("chama-se"));
}

#[test]
fn the_text_before_orders_suggestions() {
    let e = engine(&["de"]);
    let first = |before: &str, typed: &str| e.suggest_in("de".into(), typed.into(), format!("{before}{typed}")).words.first().cloned();
    let alone = e.suggest("de".into(), "Kat".into()).words;
    assert_ne!(alone.first().map(String::as_str), Some("Katzen"), "{alone:?}");
    // A word already in the paragraph.
    assert_eq!(first("Die Katzen schlafen. Meine ", "Kat").as_deref(), Some("Katzen"));
    // What the owner typed after the word before.
    e.learn("de".into(), "schwarze".into(), "Kater".into(), false);
    assert_eq!(first("Eine schwarze ", "Kat").as_deref(), Some("Kater"));
}

#[test]
fn nothing_to_translate_without_a_real_word() {
    let e = engine(&["en", "fr"]);
    // Romaji typed on English, a stray letter: no strip (owner, 2026-11-12).
    assert!(!e.has_words("Surunara m".into()));
    assert!(!e.has_words("asdfgh qwer".into()));
    // A word in any typed language: there is.
    assert!(e.has_words("Surunara maison".into()));
    assert!(e.has_words("je pense".into()));
    assert!(e.has_words("déjà".into()));
    // Kana, hanzi: always.
    assert!(e.has_words("すき".into()));
}

#[test]
fn a_fix_taken_back_sticks() {
    let e = engine(&["en", "fr"]);
    // "im" is a word in German. An undo can still teach it to English.
    assert_eq!(fix(&e, "en", "im").as_deref(), Some("I'm"));
    e.learn("en".into(), "".into(), "im".into(), true);
    assert_eq!(fix(&e, "en", "im"), None);
    // Other fixes go on.
    assert_eq!(fix(&e, "en", "dont").as_deref(), Some("don't"));
}

#[test]
fn rarer_real_words_are_left_alone() {
    // Owner, 2026-11-15: "dictation" typed in full was offered as "citation".
    let e = engine(&["en"]);
    assert_eq!(fix(&e, "en", "dictation"), None);
    assert!(e.suggest("en".into(), "dictation".into()).typed_known);
}

#[test]
fn offers_a_likely_pair_with_a_missed_space_and_nearby_keys() {
    let e = engine_with_next(&["fr"]);
    // The thumb hit b for space and slipped one key on both j and s.
    for (typed, expected) in [("hebduis", "je suis"), ("Hebduis", "Je suis"), ("hebdui", "je suis")] {
        let s = e.suggest("fr".into(), typed.into());
        assert!(s.words.iter().take(2).any(|w| w == expected), "{typed}: {:?}", s.words);
        let edits = e.corrections_at("fr".into(), typed.into(), typed.into(), String::new());
        assert!(edits.contains(&expected.to_string()), "{typed}: {edits:?}");
        assert_ne!(s.correction.as_deref(), Some(expected));
    }
    // A spelling that was kept before can still be corrected by hand.
    e.learn("fr".into(), "".into(), "hebduis".into(), true);
    let edits = e.corrections_at("fr".into(), "hebduis".into(), "hebduis".into(), String::new());
    assert!(edits.iter().any(|w| w == "je suis"));
    for typed in ["heqduis", "hebpuiz", "hebduis1"] {
        assert!(!e.suggest("fr".into(), typed.into()).words.iter().any(|w| w == "je suis"));
    }
}

#[test]
fn cursor_offers_whole_word_fixes_even_for_valid_spellings() {
    let e = engine(&["fr", "de"]);
    let german = |left: &str| e.corrections_at("de".into(), format!("das {left}"), left.into(), "us".into());
    assert!(german("ha").iter().any(|w| w == "Haus"));
    assert!(!german("Ha").iter().any(|w| w == "Haus"));
    let edits = |left: &str, right: &str| e.corrections_at("fr".into(), left.into(), left.into(), right.into());
    for (left, right, expected) in [
        ("bon", "our", "bonjour"),
        ("bo", "nnjour", "bonjour"),
        ("maio", "sn", "maison"),
        ("mais", "pn", "maison"),
        ("c", "est", "c'est"),
        ("déj", "a", "déjà"),
    ] {
        let fixes = edits(left, right);
        assert!(fixes.iter().any(|w| w == expected), "{left}|{right}: {fixes:?}");
        assert!(!fixes.contains(&format!("{left}{right}")));
    }
    assert_eq!(fix(&e, "fr", "poison"), None);
    assert!(edits("pois", "on").iter().any(|w| w == "poisson"));
    assert!(!e.remove_word("fr".into(), "poisson".into()));
    assert!(edits("pois", "on").iter().any(|w| w == "poisson"));
}

#[test]
fn letters_typed_in_front_of_a_word() {
    // "dictatio|n" and "dict|n": the n after the cursor counts.
    let e = engine(&["en", "fr"]);
    let w = e.suggest_around("en".into(), "dictatio".into(), "n".into(), 3);
    assert_eq!(w.first().map(String::as_str), Some("dictation"));
    let w = e.suggest_around("en".into(), "dict".into(), "n".into(), 3);
    assert!(w.iter().any(|x| x == "dictation"), "{w:?}");
    assert!(w.iter().all(|x| x.starts_with("dict") && x.ends_with('n')), "{w:?}");
    let w = e.suggest_around("fr".into(), "mais".into(), "on".into(), 3);
    assert_eq!(w.first().map(String::as_str), Some("maison"));
}

#[test]
fn french_words_typed_as_one() {
    // Owner, 2026-12-10: "Donnezmoi" got nothing on Français.
    let e = engine_with_next(&["en", "fr", "de", "es"]);
    assert_eq!(fix(&e, "fr", "Donnezmoi").as_deref(), Some("Donnez-moi"));
    assert_eq!(fix(&e, "fr", "dismoi").as_deref(), Some("dis-moi"));
    assert_eq!(fix(&e, "fr", "envoyezmoi").as_deref(), Some("envoyez-moi"));
    assert_eq!(fix(&e, "fr", "peutetre").as_deref(), Some("peut-être"));
    assert_eq!(fix(&e, "fr", "apresmidi").as_deref(), Some("après-midi"));
    assert_eq!(fix(&e, "fr", "lhomme").as_deref(), Some("l'homme"));
    assert_eq!(fix(&e, "fr", "estce").as_deref(), Some("est-ce"));
    assert_eq!(fix(&e, "fr", "jesuis").as_deref(), Some("je suis"));
    assert_eq!(fix(&e, "fr", "beaucoupde").as_deref(), Some("beaucoup de"));
    // Offered, not put in: not known to go together.
    let s = e.suggest("fr".into(), "quilfait".into());
    assert_eq!(s.correction, None);
    assert_eq!(s.words.first().map(String::as_str), Some("qu'il fait"));
}

#[test]
fn words_typed_as_one_in_other_languages() {
    let e = engine_with_next(&["en", "it", "pt", "ru", "id", "ro"]);
    assert_eq!(fix(&e, "it", "dellacqua").as_deref(), Some("dell'acqua"));
    assert_eq!(fix(&e, "it", "unaltra").as_deref(), Some("un'altra"));
    assert_eq!(fix(&e, "pt", "chamase").as_deref(), Some("chama-se"));
    assert_eq!(fix(&e, "pt", "disselhe").as_deref(), Some("disse-lhe"));
    assert_eq!(fix(&e, "ru", "чтото").as_deref(), Some("что-то"));
    assert_eq!(fix(&e, "ru", "ктонибудь").as_deref(), Some("кто-нибудь"));
    assert_eq!(fix(&e, "id", "anakanak").as_deref(), Some("anak-anak"));
    assert_eq!(fix(&e, "ro", "spunemi").as_deref(), Some("spune-mi"));
}

#[test]
fn real_words_are_not_split() {
    let e = engine_with_next(&["en", "fr", "it", "ru", "de"]);
    // Forms the lists lack, real words all the same.
    for (l, w) in [("fr", "levais"), ("fr", "mâchez"), ("fr", "coupai"), ("fr", "épervier"), ("fr", "assombrit"), ("ru", "понаблюдать"), ("ru", "повернуться")] {
        let got = fix(&e, l, w);
        assert!(got.as_deref().is_none_or(|g| !g.contains([' ', '-', '\''])), "{w} → {got:?}");
    }
    // An apostrophe only drops a vowel: "dallle" is dalle typed badly.
    assert_ne!(fix(&e, "it", "dallle").as_deref(), Some("dall'le"));
    // German writes words together: no space put back.
    assert_eq!(fix(&e, "de", "Haustür"), None);
}

#[test]
fn a_double_letter_typed_once() {
    // The commonest misspelling there is: one letter where the word has two.
    let e = engine(&["fr", "de", "en"]);
    assert_eq!(fix(&e, "fr", "dificile").as_deref(), Some("difficile"));
    assert_eq!(fix(&e, "fr", "atendre").as_deref(), Some("attendre"));
    assert_eq!(fix(&e, "fr", "comencer").as_deref(), Some("commencer"));
    assert_eq!(fix(&e, "de", "komen").as_deref(), Some("kommen"));
    assert_eq!(fix(&e, "en", "admited").as_deref(), Some("admitted"));
    assert_eq!(fix(&e, "en", "partialy").as_deref(), Some("partially"));
}

#[test]
fn long_words_two_slips_away() {
    // Only when nothing else comes near.
    let e = engine(&["fr", "en"]);
    assert_eq!(fix(&e, "en", "enviorment").as_deref(), Some("environment"));
    assert_eq!(fix(&e, "en", "accomadation").as_deref(), Some("accommodation"));
    assert_eq!(fix(&e, "fr", "gouvernment").as_deref(), Some("gouvernement"));
    assert_eq!(fix(&e, "fr", "developement").as_deref(), Some("développement"));
}

#[test]
fn a_letter_typed_for_the_space() {
    // A thumb going for space lands on the letter over it (c v b n).
    let e = engine_with_next(&["fr", "en"]);
    assert_eq!(fix(&e, "fr", "jebsuis").as_deref(), Some("je suis"));
    assert_eq!(fix(&e, "fr", "nousbavons").as_deref(), Some("nous avons"));
    assert_eq!(fix(&e, "fr", "vousnavez").as_deref(), Some("vous avez"));
    assert_eq!(fix(&e, "fr", "cestbun").as_deref(), Some("c'est un"));
    // Not known to go together: offered first, not put in.
    assert_eq!(e.suggest("fr".into(), "jebpense".into()).words.first().map(String::as_str), Some("je pense"));
    assert_eq!(fix(&e, "en", "thisbis").as_deref(), Some("this is"));
    assert_eq!(fix(&e, "en", "ivwas").as_deref(), Some("I was"));
    assert_eq!(fix(&e, "en", "thankbyou").as_deref(), Some("thank you"));
    // Words with those letters in them stay.
    for (lang, w) in [("fr", "tunisie"), ("fr", "souvenir"), ("fr", "convenir"), ("en", "canvas"), ("en", "number"), ("en", "invite"), ("en", "turbine")] {
        assert_eq!(fix(&e, lang, w), None, "{w}");
    }
}

#[test]
fn rare_list_words_that_are_two_run_together() {
    // A missing space needs a split even when the spelling list excludes the joined form.
    let e = engine_with_next(&["en"]);
    assert_eq!(fix(&e, "en", "inthe").as_deref(), Some("in the"));
    assert_eq!(fix(&e, "en", "tothe").as_deref(), Some("to the"));
    for w in ["wherein", "thereby", "hereby", "whoever", "nowhere", "into", "onto", "today", "anyone", "become", "together"] {
        assert_eq!(fix(&e, "en", w), None, "{w}");
    }
}
