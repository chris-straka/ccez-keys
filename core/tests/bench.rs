//! How well autocorrect does, per language, on typos made the way thumbs
//! make them: a neighbouring key, two letters swapped, a letter missed or
//! doubled, an extra tap or accents left off. Also how often a word typed right is changed.
//!
//!     cargo test --release --test bench -- --ignored --nocapture
//!
//! Prints a table; the numbers to watch are `fixed` (higher is better),
//! `wrong` (changed into another word) and `broke` (a right word changed).

use ccez_keys_core::{Engine, Suggestions, layout::{Layouts, Page}, words::Neighbours};
use std::collections::{BTreeMap, HashSet};

const LANGS: &[&str] = &["en", "fr", "de", "es", "pt", "it", "pl", "cs", "tr", "id", "no", "ro", "hu", "nl", "sv", "ru", "uk", "bg", "el"];
const SAMPLE: usize = 600;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    // Keep the original benchmark's Zipf sampling and random sequence.
    fn word<'a>(&mut self, words: &'a [String]) -> &'a String {
        let r = ((words.len() as f64).ln() * (self.below(1_000_000) as f64 / 1e6)).exp() as usize - 1;
        &words[r.min(words.len() - 1)]
    }
}

fn targets(lang: &str) -> Vec<String> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/words/");
    std::fs::read_to_string(format!("{root}{lang}.txt")).unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .take(20000)
        .map(|line| line.split_once('\t').map_or(line, |(word, _)| word).to_string())
        .filter(|w| w.chars().count() >= 2 && w.chars().all(char::is_alphabetic))
        .collect()
}

fn engine(langs: &[&str]) -> std::sync::Arc<Engine> {
    let dir = std::env::temp_dir().join(format!("ccez-keys-bench-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&dir);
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
        e.load_words(l.to_string(), text);
        if let Ok(next) = std::fs::read_to_string(format!("{root}../next/{l}.txt")) {
            e.load_next(l.to_string(), next);
        }
    }
    e
}

// Keep letters with their own key (й), even when Unicode decomposes them.
fn strip_accents(w: &str, near: &Neighbours) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut out = String::new();
    for c in w.nfc() {
        if near.adjacent(c.to_lowercase().next().unwrap()).is_empty() {
            out.extend(std::iter::once(c).nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)));
        } else {
            out.push(c);
        }
    }
    out
}

// The ordinary Android word row reserves a cell for the literal input
// and centers the correction. Emoji and other overlays are not simulated.
fn offered(s: &Suggestions, typed: &str, intended: &str) -> bool {
    let literal = typed.to_lowercase();
    let want = intended.to_lowercase();
    let middle = if s.prefer_first { s.words.first() } else { s.correction.as_ref() };
    let mut seen = HashSet::new();
    middle.into_iter().chain(s.words.iter())
        .map(|w| w.to_lowercase())
        .filter(|w| *w != literal)
        .filter(|w| seen.insert(w.clone()))
        .take(2)
        .any(|w| w == want)
}

/// A typo of `w`, and what kind it is.
fn typo(w: &str, near: &Neighbours, rng: &mut Rng) -> Option<(String, &'static str)> {
    let chars: Vec<char> = w.chars().collect();
    let n = chars.len();
    let plain = strip_accents(w, near);
    if plain != w && rng.below(3) == 0 {
        return Some((plain, "accents"));
    }
    for _ in 0..8 {
        let i = rng.below(n);
        let mut c = chars.clone();
        let kind = match rng.below(5) {
            op @ (0 | 4) => {
                let lower = c[i].to_lowercase().next()?;
                let opts = near.adjacent(lower);
                if opts.is_empty() { continue; }
                let tap = opts[rng.below(opts.len())];
                if !tap.is_alphabetic() { continue; }
                if op == 0 {
                    c[i] = tap;
                    "neighbour"
                } else {
                    let at = i + rng.below(2);
                    if c[..at].last() == Some(&tap) || c.get(at) == Some(&tap) { continue; }
                    c.insert(at, tap);
                    "extra"
                }
            }
            1 => {
                if i + 1 == n { continue; }
                c.swap(i, i + 1);
                "swapped"
            }
            2 => {
                c.remove(i);
                "missed"
            }
            _ => {
                c.insert(i, c[i]);
                "doubled"
            }
        };
        let t: String = c.into_iter().collect();
        if t != w {
            return Some((t, kind));
        }
    }
    None
}

#[test]
fn slips_follow_the_touch_cells_and_can_hit_the_first_key() {
    let layouts = Layouts::load();
    let fr = layouts.neighbours("fr");
    assert!(fr.adjacent('e').contains(&'s'));
    assert!(!fr.adjacent('e').contains(&'f'));
    let ru = layouts.neighbours("ru");
    assert!(ru.adjacent('й').contains(&'ф'));
    assert!(ru.adjacent('я').contains(&'ы'));
    assert!(!ru.adjacent('я').contains(&'а'));
    assert_eq!(strip_accents("своёй", &ru), "своей");
    let lex = ccez_keys_core::words::Lexicon::from_ranked("одной");
    assert_eq!(lex.search("одноф", 1.0, 0, &ru)[0].cost, 0.55);
    assert_eq!(lex.search("одноз", 1.0, 0, &ru)[0].cost, 1.0);
    let mut rng = Rng(42);
    let samples = (0..100).filter_map(|_| typo("sur", &fr, &mut rng)).collect::<Vec<_>>();
    assert!(samples.iter().any(|(t, k)| *k == "neighbour" && !t.starts_with('s')));
    assert!(samples.iter().any(|(_, k)| *k == "extra"));
}

#[test]
fn a_correction_takes_one_of_the_two_alternative_slots() {
    let s = Suggestions {
        correction: Some("sur".into()),
        words: vec!["lui".into(), "leur".into(), "sur".into()],
        ..Default::default()
    };
    assert!(offered(&s, "lur", "sur"));
    assert!(offered(&s, "lur", "lui"));
    assert!(!offered(&s, "lur", "leur"));
}

#[test]
#[ignore]
fn autocorrect_bench() {
    let only = std::env::var("BENCH_LANGS").ok();
    let langs: Vec<&str> = match &only { Some(l) => l.split(',').collect(), None => LANGS.to_vec() };
    let e = engine(&langs);
    println!("\nlang  fixed  left  wrong  broke  shown  half   (typos: {SAMPLE} per language; broke: of {SAMPLE} right words; shown: the meant word among the two the bar offers for a typo; half: for its first half typed)");
    let layouts = Layouts::load();
    let mut by_kind: BTreeMap<&str, (u32, u32, u32)> = BTreeMap::new();
    let mut fails: Vec<String> = Vec::new();
    for &lang in &langs {
        let mut kept = 0;
        let mut fails_here = |line: String| { if kept < 30 || line.contains(" broke ") { kept += 1; fails.push(line); } };
        let words = targets(lang);
        let near = layouts.neighbours(lang);
        let mut rng = Rng(0x9E3779B97F4A7C15 ^ lang.bytes().fold(0u64, |a, b| a * 31 + b as u64));
        let (mut fixed, mut left, mut wrong, mut broke, mut shown, mut half) = (0, 0, 0, 0, 0, 0);
        let mut seen = HashSet::new();
        let mut tried = 0;
        let mut attempts = 0;
        while tried < SAMPLE {
            attempts += 1;
            assert!(attempts <= SAMPLE * 100, "too few distinct typos for {lang}");
            let w = rng.word(&words);
            let Some((t, kind)) = typo(w, &near, &mut rng) else { continue };
            // A typo that is itself a word isn't autocorrect's to fix.
            if !seen.insert(t.to_lowercase()) { continue; }
            let result = e.suggest(lang.into(), t.clone());
            if result.typed_known { continue; }
            tried += 1;
            if offered(&result, &t, w) { shown += 1; }
            let k = by_kind.entry(kind).or_default();
            k.1 += 1;
            match result.correction {
                Some(g) if g.to_lowercase() == w.to_lowercase() => { fixed += 1; k.0 += 1; }
                None => { left += 1; fails_here(format!("{lang} left  {kind:9} {t} (meant {w})")); }
                Some(g) => { wrong += 1; k.2 += 1; fails_here(format!("{lang} wrong {kind:9} {t} → {g} (meant {w})")); }
            }
        }
        let mut halves = 0;
        while halves < SAMPLE {
            let w = rng.word(&words);
            let n = w.chars().count();
            if n < 6 { continue; }
            halves += 1;
            let t: String = w.chars().take(n.div_ceil(2)).collect();
            if offered(&e.suggest(lang.into(), t.clone()), &t, w) { half += 1; } else { fails_here(format!("{lang} half  {t} (meant {w})")); }
        }
        for _ in 0..SAMPLE {
            let w = &words[rng.below(words.len())];
            if let Some(g) = e.suggest(lang.into(), w.clone()).correction {
                broke += 1;
                fails_here(format!("{lang} broke {w} → {g}"));
            }
        }
        let p = |x: u32| 100.0 * x as f32 / SAMPLE as f32;
        println!("{lang:4} {:5.1}% {:5.1}% {:5.1}% {:5.1}% {:5.1}% {:5.1}%", p(fixed), p(left), p(wrong), p(broke), p(shown), p(half));
    }
    println!("\nby kind:");
    for (k, (ok, n, wrong)) in &by_kind {
        println!("  {k:9} {:5.1}% fixed of {n}, {wrong} wrong", 100.0 * *ok as f32 / *n as f32);
    }
    let out = std::env::temp_dir().join("ccez-keys-bench-fails.txt");
    std::fs::write(&out, fails.join("\n")).unwrap();
    println!("\nexamples: {}", out.display());
}

// Keep these controls separate from the historical single-error sample.
// Otherwise a rule rejecting every distant tap looks artificially good.
#[derive(Clone, Copy, Debug)]
enum Stress {
    Distant, Stray, TwoSlips, ExtraSlip, TwoExtras, ClippedSlip,
}

fn letter_keys(layouts: &Layouts, lang: &str) -> Vec<char> {
    layouts.layout(lang, Page::Letters).rows.into_iter().flat_map(|row| row.keys)
        .filter_map(|key| key.text.parse::<char>().ok())
        .filter(|c| c.is_alphabetic()).collect()
}

fn stress_typo(w: &str, kind: Stress, keys: &[char], near: &Neighbours, rng: &mut Rng) -> Option<String> {
    use Stress::*;
    let mut letters: Vec<_> = w.chars().collect();
    if letters.len() < 3 || keys.is_empty() { return None; }
    let lower = |c: char| c.to_lowercase().next().unwrap();
    match kind {
        Distant | Stray => {
            let tap = keys[rng.below(keys.len())];
            let far = |c| keys.contains(&lower(c)) && lower(c) != tap && !near.adjacent(lower(c)).contains(&tap);
            if matches!(kind, Distant) {
                let i = rng.below(letters.len());
                if !far(letters[i]) { return None; }
                letters[i] = tap;
            } else {
                let i = rng.below(letters.len() + 1);
                if i > 0 && !far(letters[i - 1]) || i < letters.len() && !far(letters[i]) { return None; }
                letters.insert(i, tap);
            }
        }
        _ => {
            if matches!(kind, ClippedSlip) { letters.pop(); }
            let i = rng.below(letters.len());
            let j = (i + 1 + rng.below(letters.len() - 1)) % letters.len();
            let mut slip = |c| {
                let options = near.adjacent(lower(c));
                if options.is_empty() { return None; }
                let tap = options[rng.below(options.len())];
                tap.is_alphabetic().then_some(tap)
            };
            // Edit distinct source positions. Do substitutions before
            // insertions so the second position doesn't drift.
            if matches!(kind, TwoSlips) { letters[j] = slip(letters[j])?; }
            if matches!(kind, TwoExtras) {
                letters.insert(i.max(j), letters[i.max(j)]);
                letters.insert(i.min(j), letters[i.min(j)]);
            } else {
                letters[i] = slip(letters[i])?;
                if matches!(kind, ExtraSlip) { letters.insert(j, letters[j]); }
            }
        }
    }
    Some(letters.into_iter().collect())
}

#[test]
fn stress_inputs_include_distant_keys_and_separate_errors() {
    use Stress::*;
    let layouts = Layouts::load();
    let keys = letter_keys(&layouts, "fr");
    let near = layouts.neighbours("fr");
    let mut rng = Rng(42);
    for kind in [Distant, Stray, TwoSlips, ExtraSlip, TwoExtras, ClippedSlip] {
        let t = (0..32).find_map(|_| stress_typo("salut", kind, &keys, &near, &mut rng)).unwrap();
        let changes: Vec<_> = "salut".chars().zip(t.chars()).filter(|(a, b)| a != b).collect();
        match kind {
            Distant => {
                assert_eq!(changes.len(), 1);
                assert!(!near.adjacent(changes[0].0).contains(&changes[0].1));
            }
            TwoSlips => assert_eq!(changes.len(), 2),
            ClippedSlip => assert_eq!((t.chars().count(), changes.len()), (4, 1)),
            Stray => {
                let mut original = t.chars().collect::<Vec<_>>();
                let at = "salut".chars().zip(&original).take_while(|(a, b)| *a == **b).count();
                let tap = original.remove(at);
                for &c in &original[at.saturating_sub(1)..(at + 1).min(original.len())] {
                    assert_ne!(tap, c);
                    assert!(!near.adjacent(c).contains(&tap));
                }
                assert_eq!(original.into_iter().collect::<String>(), "salut");
            }
            ExtraSlip | TwoExtras => {
                let mut original = t.chars().collect::<Vec<_>>();
                let double = matches!(kind, TwoExtras);
                assert_eq!(original.len(), if double { 7 } else { 6 });
                original.dedup();
                assert_eq!(original.len(), 5);
                let slips = "salut".chars().zip(original).filter(|(a, b)| a != b).count();
                assert_eq!(slips, if double { 0 } else { 1 });
            }
        }
    }
}

/// Run with BENCH_LANGS=en,fr,de,es for the startup dictionaries.
/// Supply the editor's sentence-start context and keep a separate
/// count of wrong corrections that can be fixed from the ordinary row.
#[test]
#[ignore]
fn stress_bench() {
    use Stress::*;
    let only = std::env::var("BENCH_LANGS").ok();
    let langs = only.as_deref().map(|s| s.split(',').collect()).unwrap_or_else(|| LANGS.to_vec());
    let e = engine(&langs);
    let layouts = Layouts::load();
    println!("lang  error          fixed kept wrong tappable_among_wrong");
    for lang in langs {
        let keys = letter_keys(&layouts, lang);
        let near = layouts.neighbours(lang);
        let words = targets(lang);
        let mut rng = Rng(0x87fb418c02);
        let mut seen = HashSet::new();
        for kind in [Distant, Stray, TwoSlips, ExtraSlip, TwoExtras, ClippedSlip] {
            let (mut fixed, mut left, mut wrong, mut tappable) = (0, 0, 0, 0);
            for _ in 0..SAMPLE * 100 {
                if fixed + left + wrong == SAMPLE { break; }
                let w = rng.word(&words);
                let Some(t) = stress_typo(w, kind, &keys, &near, &mut rng) else { continue };
                if !seen.insert(t.to_lowercase()) || e.knows_word(lang.into(), t.clone()) { continue; }
                let s = e.suggest_in(lang.into(), t.clone(), t.clone());
                match &s.correction {
                    Some(g) if g.to_lowercase() == w.to_lowercase() => fixed += 1,
                    None => left += 1,
                    _ => {
                        wrong += 1;
                        if offered(&s, &t, w) { tappable += 1; }
                    }
                }
            }
            assert_eq!(fixed + left + wrong, SAMPLE, "too few distinct {kind:?} inputs for {lang}");
            let name = format!("{kind:?}");
            println!("{lang:4}  {name:13} {fixed:5} {left:4} {wrong:5} {tappable:5}");
        }
    }
}

/// Two words typed as one, per language: a word the language writes with a
/// hyphen or an apostrophe typed without it ("donnezmoi", "dellacqua"),
/// from data/joined; and two words that go together typed with no space
/// ("jesuis"), from data/next. How many space puts right.
///
///     cargo test --release --test bench joined_bench -- --ignored --nocapture
#[test]
#[ignore]
fn joined_bench() {
    let only = std::env::var("BENCH_LANGS").ok();
    let langs: Vec<&str> = match &only { Some(l) => l.split(',').collect(), None => LANGS.to_vec() };
    let e = engine(&langs);
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/");
    println!("\nlang  marks  space   (fixed, of up to 300 each: a joined word typed without its marks; two words that follow each other typed with no space)");
    for &lang in &langs {
        let joined: Vec<String> = std::fs::read_to_string(format!("{root}joined/{lang}.txt"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.starts_with(['#', '~']))
            .filter_map(|l| l.split('\t').next())
            .filter(|w| w.chars().next().is_some_and(char::is_lowercase))
            .take(300)
            .map(str::to_string)
            .collect();
        let marks = joined
            .iter()
            .filter(|w| {
                let typed: String = w.chars().filter(|c| *c != '-' && *c != '\'').collect();
                e.suggest(lang.into(), typed).correction.is_some_and(|c| c == **w)
            })
            .count();
        let pairs: Vec<(String, String)> = std::fs::read_to_string(format!("{root}next/{lang}.txt"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.split(' ').next().unwrap_or("").to_string())))
            .filter(|(a, b)| a.chars().all(char::is_alphabetic) && b.chars().all(char::is_alphabetic) && !b.is_empty())
            .take(300)
            .collect();
        let space = pairs.iter().filter(|(a, b)| e.suggest(lang.into(), format!("{a}{b}")).correction.is_some_and(|c| c.to_lowercase() == format!("{a} {b}").to_lowercase())).count();
        let pct = |n: usize, of: usize| if of == 0 { "    -".to_string() } else { format!("{:5.1}%", 100.0 * n as f32 / of as f32) };
        println!("{lang:4} {} {}  ({} joined, {} pairs)", pct(marks, joined.len()), pct(space, pairs.len()), joined.len(), pairs.len());
    }
}
