//! A language's words, and what to suggest for what was typed.
//!
//! Words are kept in a trie over their folded spelling (lower case, no
//! accents, œ → oe, ß → ss), so "deja" finds "déjà" at no cost. A typed
//! word is matched by walking the trie with one edit-distance row per
//! letter (Damerau, with costs: a neighbouring key is a cheap slip, a
//! left-out apostrophe cheaper still). The same walk finds completions:
//! words whose start matches what's typed so far.

use std::collections::{BinaryHeap, HashMap};
use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Accents matter for identity. Keyboard apostrophe styles do not.
pub(crate) fn spelling_key(word: &str) -> String {
    let lower = word.to_lowercase();
    if lower.is_ascii() { lower } else { lower.nfc().map(|c| match c { '’' | '‘' | 'ʼ' => '\'', _ => c }).collect() }
}

/// Lower case, accents off, ligatures and ß spelled out, curly apostrophes straight.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut base = ' ';
    for c in s.nfd() {
        // Accents off Latin, Greek and Cyrillic letters, short vowels off
        // Arabic; but Devanagari and Thai vowel signs are letters there.
        if is_combining_mark(c) && (accented_script(base) || ('\u{064B}'..='\u{065F}').contains(&c) || c == '\u{0670}') {
            continue;
        }
        if !is_combining_mark(c) {
            base = c;
        }
        for l in c.to_lowercase() {
            match l {
                'œ' => out.push_str("oe"),
                'æ' => out.push_str("ae"),
                'ß' => out.push_str("ss"),
                '’' | 'ʼ' | '‘' => out.push('\''),
                _ => out.push(l),
            }
        }
    }
    out
}

/// Scripts whose combining marks are accents (dropped when folding).
fn accented_script(c: char) -> bool {
    c.is_ascii() || ('\u{00C0}'..='\u{024F}').contains(&c) || ('\u{0370}'..='\u{03FF}').contains(&c) || ('\u{0400}'..='\u{04FF}').contains(&c) || ('\u{1E00}'..='\u{1EFF}').contains(&c)
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub word: Box<str>,
    /// Letters in the folded spelling (for telling completions apart).
    pub folded_len: u16,
    /// ln of the word's relative frequency (0 for the commonest word).
    pub logf: f32,
}

/// A trie node while building (and for words added later).
#[derive(Default)]
struct Node {
    kids: Vec<(char, u32)>,
    ends: Vec<u32>,
    /// Best score in this subtree (dictionary rank or personal use).
    best: f32,
}

/// The read-only part of a trie, as the search needs it.
trait Trie {
    fn kids(&self, n: usize) -> &[(char, u32)];
    fn ends(&self, n: usize) -> &[u32];
    fn best(&self, n: usize) -> f32;
    fn has_root(&self) -> bool;
    fn priority(&self, id: u32, entries: &[Entry]) -> f32 {
        entries[id as usize].logf
    }
}

/// Built nodes: a growable trie (words added after loading).
#[derive(Default)]
struct Loose {
    nodes: Vec<Node>,
    // Only used for the personal trie. Packed ranks stay immutable.
    counts: HashMap<u32, u32>,
}

impl Trie for Loose {
    fn priority(&self, id: u32, entries: &[Entry]) -> f32 {
        // The fraction breaks ties by dictionary rank without overtaking
        // a word used even once more.
        self.counts[&id] as f32 + (1.0 - entries[id as usize].logf).recip() * 0.5
    }
    fn kids(&self, n: usize) -> &[(char, u32)] {
        &self.nodes[n].kids
    }
    fn ends(&self, n: usize) -> &[u32] {
        &self.nodes[n].ends
    }
    fn best(&self, n: usize) -> f32 {
        self.nodes[n].best
    }
    fn has_root(&self) -> bool {
        !self.nodes.is_empty()
    }
}

impl Loose {
    fn add(&mut self, folded: &str, id: u32, logf: f32) {
        if self.nodes.is_empty() {
            self.nodes.push(Node { best: f32::MIN, ..Default::default() });
        }
        let mut n = 0usize;
        self.nodes[0].best = self.nodes[0].best.max(logf);
        for c in folded.chars() {
            let next = match self.nodes[n].kids.iter().find(|(k, _)| *k == c) {
                Some(&(_, i)) => i as usize,
                None => {
                    self.nodes.push(Node { best: f32::MIN, ..Default::default() });
                    let i = self.nodes.len() - 1;
                    self.nodes[n].kids.push((c, i as u32));
                    i
                }
            };
            n = next;
            self.nodes[n].best = self.nodes[n].best.max(logf);
        }
        // A word made commoner again (the owner typing it) is there once.
        if !self.nodes[n].ends.contains(&id) {
            self.nodes[n].ends.push(id);
        }
    }
}

/// The loaded word list, packed into flat arrays (a few bytes a node
/// instead of two small lists each): a keyboard keeps many languages.
#[derive(Default)]
struct Packed {
    nodes: Vec<PNode>,
    kids: Vec<(char, u32)>,
    ends: Vec<u32>,
}

#[derive(Clone, Copy)]
struct PNode {
    kid_start: u32,
    kid_len: u32,
    end_start: u32,
    end_len: u32,
    best: f32,
}

impl Trie for Packed {
    fn kids(&self, n: usize) -> &[(char, u32)] {
        let p = self.nodes[n];
        &self.kids[p.kid_start as usize..(p.kid_start + p.kid_len) as usize]
    }
    fn ends(&self, n: usize) -> &[u32] {
        let p = self.nodes[n];
        &self.ends[p.end_start as usize..(p.end_start + p.end_len) as usize]
    }
    fn best(&self, n: usize) -> f32 {
        self.nodes[n].best
    }
    fn has_root(&self) -> bool {
        !self.nodes.is_empty()
    }
}

impl Packed {
    fn from(l: Loose) -> Self {
        let mut p = Packed { nodes: Vec::with_capacity(l.nodes.len()), kids: Vec::new(), ends: Vec::new() };
        let total_kids: usize = l.nodes.iter().map(|n| n.kids.len()).sum();
        let total_ends: usize = l.nodes.iter().map(|n| n.ends.len()).sum();
        p.kids.reserve_exact(total_kids);
        p.ends.reserve_exact(total_ends);
        for n in &l.nodes {
            p.nodes.push(PNode {
                kid_start: p.kids.len() as u32,
                kid_len: n.kids.len() as u32,
                end_start: p.ends.len() as u32,
                end_len: n.ends.len() as u32,
                best: n.best,
            });
            p.kids.extend_from_slice(&n.kids);
            p.ends.extend_from_slice(&n.ends);
        }
        p
    }
}

fn walk_to<T: Trie>(t: &T, folded: &str) -> Option<usize> {
    if !t.has_root() {
        return None;
    }
    let mut n = 0usize;
    for c in folded.chars() {
        n = t.kids(n).iter().find(|(k, _)| *k == c)?.1 as usize;
    }
    Some(n)
}

/// Which keys sit next to which, from a layout's letter rows.
#[derive(Default, Clone)]
pub struct Neighbours {
    touching: HashMap<char, Vec<char>>,
    over_space: Vec<char>,
    separate: Vec<char>,
}

impl Neighbours {
    /// Match KeyboardView.placeKeys. Letter rows are centered. The last
    /// stretches across the keyboard with Shift and Backspace at its ends.
    pub fn from_rows(rows: &[Vec<String>]) -> Self {
        let last = rows.len().saturating_sub(1);
        let span = rows[..last].iter().map(Vec::len).max().unwrap_or(0).max(10) as f32;
        let mut at = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let width = if r == last { span / (row.len() + 3) as f32 } else { 1.0 };
            let start = (span - row.len() as f32 * width) / 2.0;
            for (i, k) in row.iter().enumerate() {
                if let Some(c) = k.chars().next() {
                    let left = start + i as f32 * width;
                    at.push((c, r, left, left + width));
                }
            }
        }
        let mut map: HashMap<char, Vec<char>> = HashMap::new();
        for &(a, ay, left, right) in &at {
            for &(b, by, x, end) in &at {
                // Touching corners count. Allow for rounding in scaled rows.
                if a != b && ay.abs_diff(by) <= 1 && x <= right + 0.00001 && left <= end + 0.00001 {
                    map.entry(a).or_default().push(b);
                }
            }
        }
        // The letters over the space bar: the bottom row's, less the two at
        // its left and the one at its right (c v b n on QWERTY).
        let over_space = rows
            .iter()
            .rev()
            .find(|r| r.len() >= 5)
            .map(|r| r[2..r.len() - 1].iter().filter_map(|k| k.chars().next()).filter(|c| c.is_alphabetic()).collect())
            .unwrap_or_default();
        let separate = map.keys().copied().filter(|c| {
            let key = c.to_string();
            fold(&key) != key
        }).collect();
        Neighbours { touching: map, over_space, separate }
    }

    /// A thumb going for space lands on this letter often enough ("thisbis").
    pub fn over_space(&self, c: char) -> bool {
        self.over_space.contains(&c)
    }

    pub(crate) fn near(&self, a: char, b: char) -> bool {
        self.adjacent(a).contains(&b)
    }

    pub fn adjacent(&self, key: char) -> &[char] {
        self.touching.get(&key).map_or(&[], Vec::as_slice)
    }

    // The trie folds й to и, but a slip from ф to й must use the
    // location of й. Only revisit actual one-key substitutions.
    fn substitution(&self, typed: &str, word: &str) -> Option<f32> {
        let mut input = typed.nfc().flat_map(char::to_lowercase);
        let mut cost = None;
        for target in word.nfc().flat_map(char::to_lowercase) {
            let tap = input.next()?;
            if target == tap { continue; }
            if cost.is_some() || !(self.separate.contains(&target) || self.separate.contains(&tap)) {
                return None;
            }
            cost = Some(if self.near(target, tap) { SLIP } else { 1.0 });
        }
        if input.next().is_none() { cost } else { None }
    }
}

/// Edit costs. One whole edit is 1.0.
pub(crate) const SLIP: f32 = 0.55; // a neighbouring key
pub(crate) const SWAP: f32 = 0.7; // two letters the wrong way round
pub(crate) const DOUBLED: f32 = 0.5; // a letter typed twice ("helllo")
const UNDOUBLED: f32 = 0.5; // a double letter typed once ("admited", "realy")
const MARK: f32 = 0.3; // a left-out apostrophe or hyphen ("jai" for "j'ai")

#[derive(Clone, Copy, Debug)]
pub struct Cand {
    pub id: u32,
    /// Cheapest match for the bar, possibly only the prefix.
    pub cost: f32,
    /// Cost of the entire word. Infinite outside the search radius.
    pub whole_cost: f32,
    /// True when this is a longer word that starts like what's typed.
    pub completion: bool,
}

#[derive(Default)]
pub struct Lexicon {
    pub entries: Vec<Entry>,
    packed: Packed,
    shipped: usize,
    extra: Loose,
    // Sorted spelling-only entries share one buffer. No allocation per word,
    // trie traversal, or completion candidates for the long tail.
    exact: String,
    starts: Vec<u32>,
}

impl Lexicon {
    /// Words, commonest first (one per line; `#` lines are comments).
    /// A line may carry its own rank after a tab, for words the list
    /// lacks (French contractions). Sorted `=word` lines are recognized
    /// on exact input only. They have no rank and never enter the trie.
    pub fn from_ranked(text: &str) -> Self {
        let mut lex = Lexicon::default();
        let mut build = Loose::default();
        let mut seen: HashMap<Box<str>, u32> = HashMap::new();
        let mut rank = 0u32;
        for line in text.lines() {
            let line = line.trim();
            // `~` lines say how words join (typing::Joins), not words.
            if line.is_empty() || line.starts_with('#') || line.starts_with('~') {
                continue;
            }
            if let Some(word) = line.strip_prefix('=') {
                lex.starts.push(lex.exact.len() as u32);
                lex.exact.push_str(word);
                lex.exact.push('\n');
                continue;
            }
            rank += 1;
            let (word, r) = match line.split_once('\t') {
                Some((w, r)) => (w, r.trim().parse().unwrap_or(rank)),
                None => (line, rank),
            };
            let logf = -(r.max(1) as f32).ln();
            if let Some(&id) = seen.get(word) {
                let e = &mut lex.entries[id as usize];
                e.logf = e.logf.max(logf);
                continue;
            }
            let folded = fold(word);
            if folded.is_empty() {
                continue;
            }
            let id = lex.entries.len() as u32;
            lex.entries.push(Entry { word: word.into(), folded_len: folded.chars().count() as u16, logf });
            seen.insert(word.into(), id);
            build.add(&folded, id, logf);
        }
        lex.exact.shrink_to_fit();
        lex.starts.shrink_to_fit();
        lex.entries.shrink_to_fit();
        lex.shipped = lex.entries.len();
        lex.packed = Packed::from(build);
        lex
    }

    pub fn len(&self) -> usize {
        self.entries.len() + self.starts.len()
    }

    pub(crate) fn exact_only(&self, word: &str) -> bool {
        if self.starts.is_empty() {
            return false;
        }
        let lower = spelling_key(word);
        self.starts.binary_search_by(|&at| {
            let candidate = self.exact[at as usize..].split_once('\n').unwrap().0;
            candidate.cmp(&lower)
        }).is_ok()
    }

    fn ids_folded(&self, folded: &str) -> Vec<u32> {
        let mut v: Vec<u32> = walk_to(&self.packed, folded).map(|n| self.packed.ends(n).to_vec()).unwrap_or_default();
        if let Some(n) = walk_to(&self.extra, folded) {
            v.extend_from_slice(self.extra.ends(n));
        }
        v
    }

    /// Search personal completions separately so the dictionary's top few
    /// cannot crowd them out. A listed word shares its id in both tries.
    pub fn remember(&mut self, word: &str, count: u32) {
        let folded = fold(word);
        if folded.is_empty() {
            return;
        }
        let id = self.ids_folded(&folded).into_iter()
            .find(|&id| &*self.entries[id as usize].word == word)
            .unwrap_or_else(|| {
                let id = self.entries.len() as u32;
                // A new spelling has no corpus rank. Use the old two-use
                // baseline for spelling checks and language detection.
                self.entries.push(Entry { word: word.into(), folded_len: folded.chars().count() as u16, logf: -1500f32.ln() });
                id
            });
        self.extra.counts.insert(id, count);
        self.extra.add(&folded, id, self.extra.priority(id, &self.entries));
    }

    pub(crate) fn personal_count(&self, id: u32) -> Option<u32> {
        self.extra.counts.get(&id).copied()
    }

    pub fn clear_personal(&mut self) {
        self.entries.truncate(self.shipped);
        self.extra = Loose::default();
    }

    /// Entries spelled like `word` once folded ("deja" → déjà).
    pub fn same_folded(&self, word: &str) -> impl Iterator<Item = &Entry> {
        let mut ids = self.ids_folded(&fold(word));
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().map(|id| &self.entries[id as usize])
    }

    /// Is this exactly a word here (case aside)?
    pub fn knows(&self, word: &str) -> bool {
        let lower = spelling_key(word);
        self.same_folded(word).any(|e| spelling_key(&e.word) == lower) || self.exact_only(word)
    }

    /// Only the shipped list. A learned spelling lives in the extra trie,
    /// even after it becomes frequent enough to count as a known word.
    pub fn dictionary_word(&self, word: &str) -> bool {
        if self.exact_only(word) {
            return true;
        }
        let Some(node) = walk_to(&self.packed, &fold(word)) else { return false };
        // Match capitals and apostrophes, but keep accents significant.
        let spelling = |s: &str| s.nfc().collect::<String>().replace(['’', 'ʼ', '‘'], "'").to_uppercase();
        let target = spelling(word);
        self.packed.ends(node).iter().any(|&id| spelling(&self.entries[id as usize].word) == target)
    }

    /// Words within `max` edits of `typed`, and completions of it (when
    /// `completions`), cheapest per word.
    pub fn search(&self, typed: &str, max: f32, completions: usize, keys: &Neighbours) -> Vec<Cand> {
        let t: Vec<char> = fold(typed).chars().collect();
        let n = t.len();
        if n == 0 {
            return Vec::new();
        }
        let comp_max = if n <= 3 { 0.0 } else { SLIP };
        let mut found: HashMap<u32, Cand> = HashMap::new();
        for trie in [&self.packed as &dyn Trie, &self.extra as &dyn Trie] {
            if !trie.has_root() {
                continue;
            }
            let first: Vec<f32> = (0..=n).map(|j| j as f32).collect();
            let mut rows: Vec<Vec<f32>> = vec![first];
            let mut path: Vec<char> = Vec::new();
            let mut walk = Walk { lex: self, trie, t: &t, max, comp_max, completions, keys, found: &mut found };
            walk.visit(0, &mut rows, &mut path, f32::INFINITY);
        }
        let mut out: Vec<Cand> = found.into_values().collect();
        if !keys.separate.is_empty() {
            for c in &mut out {
                if !c.completion && (c.cost == SLIP || c.cost == 1.0)
                    && let Some(cost) = keys.substitution(typed, &self.entries[c.id as usize].word)
                {
                    c.cost = cost;
                    c.whole_cost = cost;
                }
            }
        }
        out.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap_or(Ordering::Equal));
        out
    }

    /// The `k` commonest words under node `n` of `trie`.
    fn top_under(&self, trie: &dyn Trie, n: usize, k: usize) -> Vec<u32> {
        #[derive(PartialEq)]
        struct Item(f32, usize);
        impl Eq for Item {}
        impl PartialOrd for Item {
            fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for Item {
            fn cmp(&self, o: &Self) -> Ordering {
                self.0.partial_cmp(&o.0).unwrap_or(Ordering::Equal)
            }
        }
        let priority = |&id: &u32| trie.priority(id, &self.entries);
        let mut heap = BinaryHeap::new();
        heap.push(Item(trie.best(n), n));
        let mut ends: Vec<u32> = Vec::new();
        while let Some(Item(best, i)) = heap.pop() {
            if ends.len() >= k {
                let worst = ends.iter().map(priority).fold(f32::MAX, f32::min);
                if best <= worst {
                    break;
                }
            }
            for &id in trie.ends(i) {
                ends.push(id);
            }
            if ends.len() > k {
                ends.sort_by(|a, b| priority(b).total_cmp(&priority(a)));
                ends.truncate(k);
            }
            for &(_, kid) in trie.kids(i) {
                heap.push(Item(trie.best(kid as usize), kid as usize));
            }
        }
        ends
    }
}

struct Walk<'a> {
    lex: &'a Lexicon,
    trie: &'a dyn Trie,
    t: &'a [char],
    max: f32,
    comp_max: f32,
    completions: usize,
    keys: &'a Neighbours,
    found: &'a mut HashMap<u32, Cand>,
}

impl Walk<'_> {
    fn keep(&mut self, id: u32, cost: f32, completion: bool) {
        let e = self.found.entry(id).or_insert(Cand { id, cost, completion, whole_cost: f32::INFINITY });
        if !completion {
            e.whole_cost = cost;
        }
        if cost < e.cost || cost == e.cost && !completion {
            e.cost = cost;
            e.completion = completion;
        }
    }

    /// `rows[i]` is the edit row for the trie path so far (length i).
    fn visit(&mut self, node: usize, rows: &mut Vec<Vec<f32>>, path: &mut Vec<char>, best_prefix: f32) {
        let n = self.t.len();
        let row = rows.last().unwrap().clone();
        let whole = row[n];
        if whole <= self.max {
            for &id in self.trie.ends(node) {
                self.keep(id, whole, false);
            }
        }
        // Everything typed reads as the start of this path: offer the
        // commonest words under it, once, at the cheapest such point.
        let mut best_prefix = best_prefix;
        if self.completions > 0 && whole <= self.comp_max && whole < best_prefix && !path.is_empty() {
            best_prefix = whole;
            for id in self.lex.top_under(self.trie, node, self.completions) {
                if self.lex.entries[id as usize].folded_len as usize > n {
                    self.keep(id, whole, true);
                }
            }
        }
        if row.iter().cloned().fold(f32::INFINITY, f32::min) > self.max {
            return;
        }
        let trie = self.trie;
        for &(c, kid) in trie.kids(node) {
            let i = path.len() + 1;
            let mut next = vec![0f32; n + 1];
            next[0] = row[0] + self.insert_cost(c);
            for j in 1..=n {
                let tj = self.t[j - 1];
                let sub = row[j - 1] + self.sub_cost(c, tj);
                // A letter in the word the typist left out.
                let left_out = row[j] + if path.last() == Some(&c) { UNDOUBLED } else { self.insert_cost(c) };
                // A letter typed that the word doesn't have.
                let extra = next[j - 1] + self.extra_cost(j);
                let mut best = sub.min(left_out).min(extra);
                if i > 1 && j > 1 && c == self.t[j - 2] && path[i - 2] == tj {
                    best = best.min(rows[i - 2][j - 2] + SWAP);
                }
                next[j] = best;
            }
            rows.push(next);
            path.push(c);
            self.visit(kid as usize, rows, path, best_prefix);
            path.pop();
            rows.pop();
        }
    }

    fn sub_cost(&self, word: char, typed: char) -> f32 {
        if word == typed {
            0.0
        } else if self.keys.near(word, typed) {
            SLIP
        } else {
            1.0
        }
    }

    fn insert_cost(&self, c: char) -> f32 {
        if c == '\'' || c == '-' { MARK } else { 1.0 }
    }

    fn extra_cost(&self, j: usize) -> f32 {
        if j > 1 && self.t[j - 1] == self.t[j - 2] { DOUBLED } else { 1.0 }
    }
}

/// The typed word's capitals carried onto a suggestion: "Bonjour" stays
/// capitalised, "OK" stays upper case, and a word that is always
/// capitalised (Haus, I, Paris) keeps its own.
pub fn with_case(typed: &str, word: &str) -> String {
    let letters: Vec<char> = typed.chars().filter(|c| c.is_alphabetic()).collect();
    let all_upper = letters.len() > 1 && letters.iter().all(|c| c.is_uppercase());
    if all_upper {
        return word.to_uppercase();
    }
    if word.chars().any(|c| c.is_uppercase()) {
        return word.to_string();
    }
    if typed.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut cs = word.chars();
        return match cs.next() {
            Some(f) => f.to_uppercase().chain(cs).collect(),
            None => String::new(),
        };
    }
    word.to_string()
}
