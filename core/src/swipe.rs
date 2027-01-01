//! Swipe typing (a setting, off by default): the letters a finger passed
//! over, in order, read as the likeliest word that starts on the first,
//! ends on the last, and whose letters all lie along the way.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;

use crate::layout::Layout;
use crate::words::{Lexicon, fold};

/// Trace only the letters a finger can cross. A dedicated key (Russian
/// й) stays distinct, while a held variant (ё) uses its base key.
fn trace(word: &str, keys: &HashSet<char>, out: &mut Vec<char>) {
    out.clear();
    for c in word.nfc().flat_map(char::to_lowercase) {
        if matches!(c, '\'' | '’' | '‘' | 'ʼ' | '-') {
            continue;
        }
        if c.is_ascii() || keys.contains(&c) {
            out.push(c);
        } else {
            out.extend(fold(c.encode_utf8(&mut [0; 4])).chars());
        }
    }
}

/// Up to `n` words for a swipe that passed over `path` (letters, in order).
pub fn decode(lex: &Lexicon, path: &str, n: usize, layout: &Layout) -> Vec<String> {
    let keys: HashSet<_> = layout.rows.iter().flat_map(|r| &r.keys)
        .flat_map(|k| k.text.chars()).filter(|c| c.is_alphabetic()).collect();
    let mut p = Vec::new();
    trace(path, &keys, &mut p);
    if p.len() < 2 {
        return vec![];
    }
    let (first, last) = (p[0], p[p.len() - 1]);
    let mut scored: Vec<(f32, &str)> = Vec::new();
    let mut w = Vec::new();
    for (id, e) in lex.entries.iter().enumerate() {
        trace(&e.word, &keys, &mut w);
        if w.len() < 2 || w[0] != first || w[w.len() - 1] != last {
            continue;
        }
        // Each letter of the word, in order, somewhere along the path
        // (a doubled letter needs passing only once).
        let mut at = 0;
        let mut ok = true;
        for (i, c) in w.iter().enumerate() {
            if i > 0 && w[i - 1] == *c {
                continue;
            }
            match p[at..].iter().position(|x| x == c) {
                Some(k) => at += k,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        // A short word on a long path skipped a lot: likelier a longer one.
        let skipped = p.len().saturating_sub(w.len()) as f32;
        let frequency = lex.personal_count(id as u32).map_or(e.logf, |uses| (uses as f32).ln());
        scored.push((frequency - 0.35 * skipped, &e.word));
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(n).map(|(_, w)| w.to_string()).collect()
}
