//! Build the keyboard's English spelling dictionary. ESDB and chat spellings decide membership,
//! wordfreq orders the subset searched for completions and corrections.

use flate2::read::GzDecoder;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;

#[path = "../../core/src/plural.rs"]
mod plural;

const SEARCH_LIMIT: usize = 60_000;
const CREDIT: &str = "# ESDB, Copyright 2000-2026 by Kevin Atkinson. See words/ESDB-Copyright.txt.\n";

pub fn build(spellings: &Path, ranks: &Path, out: &Path) {
    let mut spellings = fs::read_to_string(spellings).expect("ESDB word list");
    spellings.push('\n');
    spellings.push_str(include_str!("../data/en-chat.txt"));
    let gz = GzDecoder::new(fs::File::open(ranks).expect("wordfreq large_en.msgpack.gz"));
    let bins: Vec<Value> = rmp_serde::from_read(std::io::BufReader::new(gz)).expect("wordfreq MessagePack");
    let (header, bins) = bins.split_first().expect("empty wordfreq");
    assert!(header["format"] == "cB" && header["version"] == 1, "unknown wordfreq format");
    // Same 1-based rank as wordfreqRanks in ccez-lang, before spelling checks.
    let ranks = bins
        .iter()
        .flat_map(|bin| bin.as_array().expect("wordfreq bin"))
        .map(|v| v.as_str().expect("wordfreq token"))
        .filter(|w| w.chars().any(char::is_alphabetic));
    let (common, extra) = dictionary(&spellings, ranks, SEARCH_LIMIT);
    assert_eq!(common.lines().count(), SEARCH_LIMIT, "incomplete English inputs");
    let head = "# ccez-keys English, ranked by wordfreq v3.2 (Robyn Speer, CC BY-SA 4.0). Built by keys-words.\n";
    fs::write(out.join("en.txt"), format!("{head}{CREDIT}{common}")).expect("en.txt");
    fs::write(
        out.join("en-extra.txt"),
        format!("# English exact spellings. Built by keys-words.\n{CREDIT}{extra}"),
    )
    .expect("en-extra.txt");
    println!("en: {SEARCH_LIMIT} ranked, {} exact", extra.lines().count());
}

fn dictionary<'a>(source: &str, ranks: impl Iterator<Item = &'a str>, limit: usize) -> (String, String) {
    // Prefer an ordinary word to a homonymous name or abbreviation (it/IT).
    // The pronoun and the keyboard's identifier choice keep their capitals.
    let mut words = BTreeMap::new();
    for word in source.lines().map(str::trim).filter(|w| !w.is_empty()) {
        let lower = word.to_lowercase();
        let preference = |w: &str| match w {
            "I" | "ID" => 0,
            _ if w == lower => 1,
            _ if w.chars().any(char::is_lowercase) => 2,
            _ => 3,
        };
        let entry = words.entry(lower.clone()).or_insert((word, false));
        if (preference(word), word) < (preference(entry.0), entry.0) {
            entry.0 = word;
        }
    }

    let mut common = String::new();
    let mut extra = String::new();
    let mut remaining = limit;
    for (i, key) in ranks.enumerate() {
        if remaining == 0 {
            break;
        }
        if let Some((word, ranked)) = words.get_mut(key)
            && !*ranked
        {
            writeln!(common, "{word}\t{}", i + 1).unwrap();
            *ranked = true;
            remaining -= 1;
        }
    }
    for (key, (_, ranked)) in &words {
        if !ranked && !plural::regular_stem(key).is_some_and(|s| words.contains_key(s)) {
            writeln!(extra, "={key}").unwrap();
        }
    }
    (common, extra)
}

#[test]
fn frequency_only_ranks_approved_spellings() {
    let spellings = "chêne\nchênes\nParis\nparis\ncheval\nchevaux\njardin\njardins\n";
    let ranks = ["chêne", "jardni", "paris", "cheval"];
    let (ranked, exact) = dictionary(spellings, ranks.into_iter(), 2);
    assert_eq!(ranked, "chêne\t1\nparis\t3\n");
    assert_eq!(exact, "=cheval\n=chevaux\n=chênes\n=jardin\n");
}
