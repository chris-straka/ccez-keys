//! keys-joined: builds data/joined/<lang>.txt, the words written with a
//! hyphen or an apostrophe inside ("donnez-moi", "peut-être", "c'è",
//! "что-то", "anak-anak"), which the word lists lack (wordfreq splits
//! them), from Tatoeba's sentences (CC BY 2.0 FR).
//!
//!     bzcat fra_sentences.tsv.bz2 | keys-joined fr data/words/fr.txt > data/joined/fr.txt
//!
//! Output: `word \t rank` lines (the rank its count has among all the
//! words of the sentences), and `~` lines: the pieces the language puts
//! before or after many words, so the keyboard can join any word to them
//! ("~-moi": a word, a hyphen, moi; "~l'": l', then a word; "~x-x": a word
//! said twice). Only words split by a hyphen or an apostrophe, written
//! the same way in at least [MIN] sentences.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};

/// Times a joined word must be seen.
const MIN: u32 = 3;
/// Different words a piece must join to count as one that joins any word.
const PARTNERS: usize = 12;
/// At most this many joined words per language.
const KEEP: usize = 6000;

fn word_char(c: char) -> bool {
    c.is_alphabetic() || c == '\'' || c == '’' || c == '-' || is_mark(c)
}

fn is_mark(c: char) -> bool {
    let u = c as u32;
    (0x0300..=0x036F).contains(&u) || (0x0591..=0x05C7).contains(&u) || (0x0610..=0x061A).contains(&u) || (0x064B..=0x065F).contains(&u) || (0x0900..=0x0903).contains(&u) || (0x093A..=0x094F).contains(&u)
}

/// Tatoeba's stock names (Tom, Mary and the sentence writers' own), as in keys-next.
fn stock_name(w: &str) -> bool {
    let lower = w.to_lowercase();
    const NAMES: &[&str] = &["tom", "mary", "marie", "maria", "rima", "layla", "ziri", "yanni", "sami", "mina", "skura", "tatoeba", "том", "мэри", "мери"];
    lower.split(['-', '\'']).any(|p| NAMES.contains(&p))
}

/// The words of a sentence (letters, with hyphens and apostrophes inside).
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        let w = cur.trim_matches(|c| c == '-' || c == '\'').to_string();
        // A word that ran into a number or other mark ("3-4", "x86") isn't one.
        if w.chars().any(char::is_alphabetic) && !w.contains("--") && !w.contains("''") {
            out.push(w);
        }
        cur.clear();
    };
    let mut broken = false;
    for c in s.chars() {
        if word_char(c) {
            cur.push(if c == '’' { '\'' } else { c });
        } else {
            if c.is_ascii_digit() || c == '_' || c == '@' || c == '/' {
                broken = true;
            }
            if !cur.is_empty() {
                if broken { cur.clear() } else { flush(&mut cur, &mut out) }
            }
            if c.is_whitespace() {
                broken = false;
            }
        }
    }
    if !cur.is_empty() && !broken {
        flush(&mut cur, &mut out);
    }
    out
}

fn main() {
    if matches!(std::env::args().nth(1).as_deref(), Some("-h" | "--help")) {
        println!("Extract hyphenated words and contractions.\nUsage: keys-joined <lang> <word-list> < sentences.tsv");
        return;
    }
    let mut args = std::env::args().skip(1);
    let (Some(lang), Some(list)) = (args.next(), args.next()) else {
        eprintln!("usage: keys-joined <lang> <data/words/<lang>.txt> < sentences.tsv");
        std::process::exit(2);
    };
    // The list's words (lower case) and their rank there.
    let mut list_rank: HashMap<String, usize> = HashMap::new();
    for w in std::fs::read_to_string(&list).expect("word list").lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').next().unwrap_or("").to_lowercase()) {
        if !w.is_empty() {
            let n = list_rank.len() + 1;
            list_rank.entry(w).or_insert(n);
        }
    }
    let listed: HashSet<String> = list_rank.keys().cloned().collect();
    // lower → count; lower → spelling → count.
    let mut count: HashMap<String, u32> = HashMap::new();
    let mut spelled: HashMap<String, HashMap<String, u32>> = HashMap::new();
    // Times each starts a sentence ("Donnez-moi …" mostly does).
    let mut first: HashMap<String, u32> = HashMap::new();
    let mut sentences = 0u32;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { continue };
        let Some(text) = line.splitn(3, '\t').nth(2) else { continue };
        sentences += 1;
        for (i, w) in words(text).into_iter().enumerate() {
            let lower = w.to_lowercase();
            *count.entry(lower.clone()).or_insert(0) += 1;
            // A capital that only starts the sentence isn't the word's spelling.
            if i > 0 || !w.chars().next().is_some_and(char::is_uppercase) {
                *spelled.entry(lower).or_default().entry(w).or_insert(0) += 1;
            } else {
                *first.entry(lower).or_insert(0) += 1;
            }
        }
    }
    // Its commonest spelling inside sentences; a word seen mostly at their start
    // (after a dash or a quote it still has its capital: "« Excusez-moi") in lower case.
    let spelling = |lower: &str| -> String {
        let inside = spelled.get(lower);
        let n_inside: u32 = inside.map(|m| m.values().sum()).unwrap_or(0);
        let best = inside.and_then(|m| m.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(w, _)| w.clone()));
        match best {
            // "Jean-Claude", "Grande-Bretagne": capitals past the first are the word's own.
            Some(w) if first.get(lower).copied().unwrap_or(0) < 2 * n_inside || w == lower || w.chars().skip(1).any(char::is_uppercase) => w,
            _ => lower.to_string(),
        }
    };
    let mut by_count: Vec<(&String, &u32)> = count.iter().collect();
    by_count.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    // A joined word's rank as the word lists would give it: the median list
    // rank of the listed words Tatoeba has about as often (its everyday
    // sentences make "donnez-moi" look commoner than text does).
    let mut listed_counts: Vec<(u32, usize)> = by_count.iter().filter_map(|(w, n)| list_rank.get(w.as_str()).map(|r| (**n, *r))).collect();
    listed_counts.sort_by_key(|x| std::cmp::Reverse(x.0));
    let rank = |n: u32| -> usize {
        let (lo, hi) = (n as f32 / 1.3, n as f32 * 1.3);
        let mut near: Vec<usize> = listed_counts.iter().filter(|(c, _)| (*c as f32) >= lo && (*c as f32) <= hi).map(|(_, r)| *r).collect();
        if near.len() < 5 {
            // Rarer than the listed words seen: past the list's end.
            return list_rank.len() + 1;
        }
        near.sort_unstable();
        near[near.len() / 2]
    };
    let joined: Vec<(&String, u32)> = by_count
        .iter()
        .filter(|(w, n)| **n >= MIN && (w.contains('-') || w.contains('\'')) && !listed.contains(w.as_str()) && !stock_name(w))
        // Each piece letters (no "x-" left over), none a lone apostrophe's leftovers.
        .filter(|(w, _)| w.split(['-', '\'']).all(|p| !p.is_empty()))
        .map(|(w, n)| (*w, **n))
        .collect();
    // The pieces that join many words: "-moi" after them, "l'" before, "x-x" twice.
    let mut after: HashMap<String, HashSet<&str>> = HashMap::new();
    let mut before: HashMap<String, HashSet<&str>> = HashMap::new();
    let mut twice = 0usize;
    for (w, _) in by_count.iter().filter(|(w, n)| **n >= 2 && !stock_name(w)) {
        let joins: Vec<(usize, char)> = w.char_indices().filter(|(_, c)| *c == '-' || *c == '\'').collect();
        let [(at, j)] = joins.as_slice() else { continue };
        let (a, b) = (&w[..*at], &w[at + j.len_utf8()..]);
        if a.is_empty() || b.is_empty() {
            continue;
        }
        if *j == '-' && a == b && listed.contains(a) {
            twice += 1;
            continue;
        }
        // Pieces of a few letters; the word on the other side one of the list's.
        // Turkish puts an apostrophe only between a name and its ending
        // ("Ankara'da"): never after a word the lists hold in lower case.
        if b.chars().count() <= 6 && listed.contains(a) && !(lang == "tr" && *j == '\'') {
            after.entry(format!("{j}{b}")).or_default().insert(a);
        }
        if a.chars().count() <= 6 && listed.contains(b) && !(lang == "tr" && *j == '\'') {
            before.entry(format!("{a}{j}")).or_default().insert(b);
        }
    }
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(out, "# ccez-keys {lang} joined words: built by keys-joined from {sentences} Tatoeba sentences (tatoeba.org, CC BY 2.0 FR).").unwrap();
    // A piece the language also writes straight onto words, unmarked, at
    // least as often (Russian "по": понаблюдать, по-русски) would split
    // real words: left out.
    let unmarked = |piece: &str| -> usize {
        let letters: String = piece.chars().filter(|c| *c != '-' && *c != '\'').collect();
        if piece.starts_with(['-', '\'']) {
            listed.iter().filter(|w| w.len() > letters.len() && w.ends_with(letters.as_str()) && listed.contains(&w[..w.len() - letters.len()])).count()
        } else {
            listed.iter().filter(|w| w.len() > letters.len() && w.starts_with(letters.as_str()) && listed.contains(&w[letters.len()..])).count()
        }
    };
    let mut pieces: Vec<String> = after
        .into_iter()
        .chain(before)
        .filter(|(_, v)| v.len() >= PARTNERS)
        .filter(|(p, v)| {
            let u = unmarked(p);
            if std::env::var_os("JOINED_DEBUG").is_some() {
                eprintln!("{p}\tmarked {}\tunmarked {u}", v.len());
            }
            u < v.len()
        })
        .map(|(p, _)| p)
        .collect();
    pieces.sort();
    for p in pieces {
        writeln!(out, "~{p}").unwrap();
    }
    if twice >= PARTNERS {
        writeln!(out, "~x-x").unwrap();
    }
    for (w, n) in joined.into_iter().take(KEEP) {
        writeln!(out, "{}\t{}", spelling(w), rank(n)).unwrap();
    }
}
