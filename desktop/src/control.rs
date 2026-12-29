//! `keys mac status | add | log | update | restart`, for agents.
//!
//! A command is this binary run once with `--prefs`, beside the menu bar
//! app. What only the running app can do or know goes through its folder:
//! one request file at a time, which the app's settings timer takes, and a
//! reply named by the request. A word is in the folder for as long as that
//! takes, and never in the log.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const REQUEST: &str = "request.json";
const UPDATE: &str = "update.json";
/// A request nobody took for this long is dropped, not carried out late.
const STALE: u64 = 5;

pub const USAGE: &str = "usage: keys mac status | add <word> [--lang fr] [--dry-run] | log [-n N] | update | restart | schema | get [key] | set <key> <value>";

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(path: &Path, v: &Value) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, v.to_string())?;
    std::fs::rename(tmp, path)
}

/// What the last look for a release came to.
pub fn save_update(dir: &Path, result: &str) {
    let _ = write(&dir.join(UPDATE), &json!({ "at": now(), "result": result }));
}

// --- the app's side ---

/// The waiting request, taken so it's answered once.
pub fn take(dir: &Path) -> Option<Value> {
    let path = dir.join(REQUEST);
    let raw = std::fs::read(&path).ok()?;
    std::fs::remove_file(&path).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    (now().saturating_sub(v["at"].as_u64()?) <= STALE).then_some(v)
}

pub fn reply(dir: &Path, request: &Value, answer: &Value) {
    if let Some(id) = request["id"].as_u64() {
        let _ = write(&dir.join(format!("reply-{id}.json")), answer);
    }
}

// --- the command's side ---

/// Asks the running app, or None when it doesn't answer in time.
fn ask(dir: &Path, mut request: Value, wait: Duration) -> Option<Value> {
    let id = std::process::id();
    let (path, answer) = (dir.join(REQUEST), dir.join(format!("reply-{id}.json")));
    let draft = dir.join(format!("request-{id}.json"));
    let until = Instant::now() + wait;
    let _ = std::fs::remove_file(&answer);
    // A link appears whole and never replaces another command's request.
    let mut sent = false;
    while Instant::now() < until {
        if !sent {
            request["id"] = id.into();
            request["at"] = now().into();
            std::fs::write(&draft, request.to_string()).ok()?;
            sent = std::fs::hard_link(&draft, &path).is_ok();
            let _ = std::fs::remove_file(&draft);
        }
        if let Some(v) = read(&answer) {
            let _ = std::fs::remove_file(&answer);
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Taken back, unless it's another command's by now.
    if sent && read(&path).is_some_and(|v| v["id"] == id) {
        let _ = std::fs::remove_file(&path);
    }
    None
}

/// The menu bar app started from this same binary: it alone has no arguments.
fn running(bin: &Path) -> Option<u32> {
    let out = Command::new("pgrep").arg("-fx").arg(bin).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next()?.parse().ok()
}

fn bundle(bin: &Path) -> Option<PathBuf> {
    bin.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

fn local_time(at: u64) -> String {
    use objc2_foundation::{NSDate, NSDateFormatter, NSString};
    let f = NSDateFormatter::new();
    f.setDateFormat(Some(&NSString::from_str("yyyy-MM-dd HH:mm:ss")));
    f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(at as f64)).to_string()
}

/// The end of the log, each line's seconds as local time.
fn log_lines(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|l| match l.split_once(' ').and_then(|(t, rest)| Some((t.parse().ok()?, rest))) {
            Some((t, rest)) => format!("{} {rest}", local_time(t)),
            None => l.to_string(),
        })
        .collect()
}

fn status(dir: &Path, bin: &Path, login: bool) -> Value {
    let pid = running(bin);
    let live = pid.and_then(|_| ask(dir, json!({}), Duration::from_secs(3)));
    let log = std::fs::read_to_string(dir.join("mac.log")).unwrap_or_default();
    let synced = log.lines().rev().find(|l| l.contains(" info words synced")).and_then(|l| l.split(' ').next()?.parse().ok());
    let update = read(&dir.join(UPDATE)).unwrap_or_default();
    let live = live.unwrap_or_default();
    json!({
        "running": pid.is_some(),
        "answering": !live.is_null(),
        "pid": pid,
        "version": live["version"],
        "installed": crate::update::installed(),
        "accessibility": live["accessibility"],
        "translating": live["translating"],
        "login": login,
        "last_update_check": update["at"].as_u64().map(local_time),
        "last_update_result": update["result"],
        "words_synced": synced.map(local_time),
        "log": dir.join("mac.log"),
    })
}

fn restart(dir: &Path, bin: &Path) -> Result<Value, String> {
    let app = bundle(bin).ok_or("not running from an app")?;
    if let Some(pid) = running(bin) {
        let _ = Command::new("kill").arg(pid.to_string()).status();
        let until = Instant::now() + Duration::from_secs(5);
        while running(bin) == Some(pid) {
            if Instant::now() > until {
                return Err("Keys Translate didn't quit".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    // In the background: it must not take focus.
    if !Command::new("open").arg("-g").arg(&app).status().is_ok_and(|s| s.success()) {
        return Err("Keys Translate didn't open".into());
    }
    ask(dir, json!({}), Duration::from_secs(20)).ok_or("Keys Translate opened but doesn't answer".into())
}

#[derive(Debug, PartialEq)]
struct Add {
    word: String,
    lang: Option<String>,
    dry_run: bool,
}

fn parse_add(args: &[&str]) -> Option<Add> {
    let (mut words, mut lang, mut dry_run) = (vec![], None, false);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match *a {
            "--lang" => lang = Some(args.next()?.to_string()),
            "--dry-run" => dry_run = true,
            flag if flag.starts_with('-') => return None,
            word => words.push(word),
        }
    }
    (!words.is_empty()).then(|| Add { word: words.join(" "), lang, dry_run })
}

/// The menu's own steps: look the word up, take a single possible language,
/// have the app save it. `--dry-run` stops before the save.
fn add(dir: &Path, bin: &Path, add: Add) -> Result<Value, String> {
    let engine = ccez_keys_core::Engine::new(dir.to_string_lossy().into_owned());
    let found = engine.selected_phrase(&add.word).ok_or("Select a word or short phrase")?;
    let lang = add.lang.or_else(|| crate::app::only_language(&found).map(str::to_string));
    let was = lang.as_ref().map(|l| format!("{:?}", engine.word_status(l.clone(), found.word.clone())).to_lowercase());
    let mut out = json!({ "word": found.word, "matches": found.matches, "unchecked": found.unchecked, "lang": lang, "was": was, "saved": false });
    if add.dry_run {
        return Ok(out);
    }
    let Some(lang) = lang else {
        let langs: Vec<_> = found.matches.into_iter().chain(found.unchecked).collect();
        return Err(if langs.is_empty() { "No match. Pass --lang".into() } else { format!("Could be {}. Pass --lang", langs.join(", ")) });
    };
    if running(bin).is_none() {
        return Err("Keys Translate isn't running".into());
    }
    let answer = ask(dir, json!({ "lang": lang, "word": found.word }), Duration::from_secs(4)).ok_or("Keys Translate doesn't answer")?;
    if answer["saved"] != true {
        return Err(format!("Couldn't save. Is {lang} a learning language?"));
    }
    out["saved"] = true.into();
    Ok(out)
}

/// None when `args` isn't one of these commands.
pub fn command(args: &[&str], dir: &Path, login: impl Fn() -> bool, log: fn(&str, &str)) -> Option<i32> {
    let bin = std::env::current_exe().unwrap_or_default();
    let done = |r: Result<Value, String>| match r {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    };
    let bad = || {
        eprintln!("{USAGE}");
        2
    };
    Some(match args {
        ["status"] => done(Ok(status(dir, &bin, login()))),
        ["add", rest @ ..] => match parse_add(rest) {
            Some(a) => done(add(dir, &bin, a)),
            None => bad(),
        },
        ["log"] | ["log", "-n", _] => {
            let Ok(n) = args.get(2).unwrap_or(&"50").parse() else { return Some(bad()) };
            for line in log_lines(&std::fs::read_to_string(dir.join("mac.log")).unwrap_or_default(), n) {
                println!("{line}");
            }
            0
        }
        ["restart"] => done(restart(dir, &bin)),
        ["update"] => {
            let on = running(&bin).is_some();
            let before = on.then(|| ask(dir, json!({}), Duration::from_secs(3))).flatten().unwrap_or_default();
            let result = crate::update::check(&log, false);
            if let crate::update::Outcome::Failed(e) = &result {
                return Some(done(Err(e.clone())));
            }
            let installed = crate::update::installed();
            // Also when an earlier update went in without a restart.
            let old = on && before["version"].as_str() != installed.as_deref();
            let restarted = if old { Some(restart(dir, &bin)) } else { None };
            if let Some(Err(e)) = restarted {
                return Some(done(Err(e)));
            }
            done(Ok(json!({ "result": result.text(), "installed": installed, "restarted": old })))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("keys-control-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_request_is_answered_once_and_leaves_nothing_behind() {
        let dir = folder("ask");
        let app = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let until = Instant::now() + Duration::from_secs(5);
                while Instant::now() < until {
                    if let Some(r) = take(&dir) {
                        assert!(take(&dir).is_none());
                        reply(&dir, &r, &json!({ "saved": r["word"] == "envergure" }));
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                panic!("no request came");
            })
        };
        let answer = ask(&dir, json!({ "lang": "fr", "word": "envergure" }), Duration::from_secs(5));
        app.join().unwrap();
        assert_eq!(answer, Some(json!({ "saved": true })));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unanswered_or_old_request_is_never_carried_out() {
        let dir = folder("stale");
        assert_eq!(ask(&dir, json!({ "word": "Umfang" }), Duration::from_millis(120)), None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        write(&dir.join(REQUEST), &json!({ "id": 1, "at": now() - STALE - 1, "word": "Umfang" })).unwrap();
        // Another command's request isn't replaced or removed.
        assert_eq!(ask(&dir, json!({}), Duration::from_millis(120)), None);
        assert!(dir.join(REQUEST).exists());
        assert!(take(&dir).is_none());
        assert!(!dir.join(REQUEST).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn add_takes_a_word_a_language_and_a_dry_run() {
        let one = |word: &str, lang: Option<&str>, dry_run| Some(Add { word: word.into(), lang: lang.map(Into::into), dry_run });
        assert_eq!(parse_add(&["envergure"]), one("envergure", None, false));
        assert_eq!(parse_add(&["--dry-run", "gracias", "--lang", "es"]), one("gracias", Some("es"), true));
        for bad in [&[][..], &["--dry-run"], &["mot", "--lang"], &["mot", "--langue", "fr"]] {
            assert_eq!(parse_add(bad), None);
        }
    }

    #[test]
    fn the_log_shows_its_last_lines_with_a_local_time() {
        let lines = log_lines("1 info start\nodd line\n1798403815 info words synced (0 came)\n", 2);
        assert_eq!(lines[0], "odd line");
        assert!(lines[1].starts_with("2026-12-27 ") && lines[1].ends_with(" info words synced (0 came)"), "{lines:?}");
    }
}
