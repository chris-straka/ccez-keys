//! What to suggest while a word is typed, when to correct it on space,
//! and what the owner's own typing teaches (new words, next words).
//! Nothing here is logged: typed text never leaves this module except as
//! suggestions back to the keyboard.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::words::{Lexicon, Neighbours, SLIP, fold, with_case};

/// Times a word the lists lack must be typed (and kept) before it's trusted.
pub const ACCEPT: u32 = 2;
/// One whole edit costs as much as this many e-folds of frequency.
const EDIT_WEIGHT: f32 = 3.0;
const COMPLETION_PENALTY: f32 = 0.4;
/// Each edit past the first, on top of EDIT_WEIGHT.
const FAR_WEIGHT: f32 = 3.0;

#[derive(Default, Serialize, Deserialize)]
pub struct UserWords {
    /// Words typed that the lists lack, with how often they were kept.
    pub words: HashMap<String, u32>,
    /// Folded previous word → next word → times.
    pub next: HashMap<String, HashMap<String, u32>>,
    /// Words of the lists the owner typed (as the lists spell them), with
    /// how often: the ones used most are offered sooner.
    #[serde(default)]
    pub used: HashMap<String, u32>,
    /// Removed spellings (lower case), until explicitly picked as typed.
    #[serde(default)]
    pub removed: BTreeSet<String>,
}

/// Words kept in `used`; past `USED_MAX`, the least used go down to this.
const USED_KEEP: usize = 3000;
const USED_MAX: usize = 4000;

pub struct Lang {
    pub lex: Lexicon,
    pub user: UserWords,
    /// Folded previous word → the words likely next, commonest first (data/next).
    pub next: HashMap<String, Vec<String>>,
    /// Words always put right, whatever the other languages say (lower case →
    /// right): "im" → I'm in English, though "im" is German.
    pub fixes: HashMap<String, String>,
    /// How two words typed as one are written ("donnezmoi" → donnez-moi).
    pub joins: Joins,
}

/// How the language writes two words that go together, for two typed as
/// one: the pieces it joins to any word with a hyphen or an apostrophe
/// (data/joined/<lang>.txt's `~` lines, counted from Tatoeba: French "-moi"
/// and "l'", Italian "dell'", Russian "-то"), a word said twice
/// (Indonesian "anak-anak"), and a space left out ("jesuis" → je suis).
#[derive(Default)]
pub struct Joins {
    /// Folded ("-moi", "-la") → as written ("-moi", "-là"; the first listed wins).
    pub after: HashMap<String, String>,
    /// Folded ("l'", "dell'") → as written.
    pub before: HashMap<String, String>,
    pub twice: bool,
    /// A left-out space is put back. Not where words are written together
    /// (German, Dutch, the Nordic languages, Hungarian, Turkish), nor in
    /// scripts without spaces.
    pub space: bool,
}

impl Joins {
    /// `~` lines of a word list; `lang` for whether a space may be put back.
    pub fn parse(lang: &str, text: &str) -> Self {
        let mut j = Joins { space: !matches!(lang, "de" | "nl" | "sv" | "no" | "da" | "fi" | "hu" | "tr" | "ja" | "zh" | "th" | "ko" | "ar" | "fa" | "he" | "hy" | "hi"), ..Default::default() };
        for l in text.lines().filter_map(|l| l.trim().strip_prefix('~')) {
            if l == "x-x" {
                j.twice = true;
            } else if l.starts_with(['-', '\'']) {
                j.after.entry(fold(l)).or_insert_with(|| l.to_string());
            } else if l.ends_with(['-', '\'']) {
                j.before.entry(fold(l)).or_insert_with(|| l.to_string());
            }
        }
        j
    }
}

impl Lang {
    pub fn new(lex: Lexicon, mut user: UserWords) -> Self {
        // Older keyboards allowed blocking even the dictionary's own words.
        user.removed.retain(|w| !lex.dictionary_word(w));
        let mut lang = Lang { lex, user, next: HashMap::new(), fixes: HashMap::new(), joins: Joins::default() };
        let trusted: Vec<(String, u32)> = lang.user.words.iter().chain(&lang.user.used).filter(|(_, n)| **n >= ACCEPT).map(|(w, n)| (w.clone(), *n)).collect();
        for (w, n) in trusted {
            lang.lex.insert(&w, user_logf(n));
        }
        lang
    }

    /// A word here, as written (case aside), unless taken out of the suggestions.
    pub fn knows(&self, word: &str) -> bool {
        self.lex.knows(word) && !self.removed(word)
    }

    pub(crate) fn removed(&self, word: &str) -> bool {
        !self.user.removed.is_empty() && self.user.removed.contains(&word.to_lowercase())
    }
}

/// The fixes every keyboard makes in English: the apostrophe of a
/// contraction, and I in capitals. Only words that are nothing else
/// ("ill", "were", "its" and "lets" are words).
pub fn fixes(lang: &str) -> HashMap<String, String> {
    const EN: &[(&str, &str)] = &[
        ("i", "I"), ("im", "I'm"), ("i'm", "I'm"), ("ive", "I've"), ("i've", "I've"), ("i'd", "I'd"), ("i'll", "I'll"),
        ("dont", "don't"), ("doesnt", "doesn't"), ("didnt", "didn't"), ("cant", "can't"), ("wont", "won't"), ("isnt", "isn't"),
        ("arent", "aren't"), ("wasnt", "wasn't"), ("werent", "weren't"), ("hasnt", "hasn't"), ("havent", "haven't"),
        ("hadnt", "hadn't"), ("couldnt", "couldn't"), ("shouldnt", "shouldn't"), ("wouldnt", "wouldn't"), ("mustnt", "mustn't"),
        ("neednt", "needn't"), ("aint", "ain't"), ("youre", "you're"), ("youve", "you've"), ("youll", "you'll"),
        ("theyre", "they're"), ("theyve", "they've"), ("theyll", "they'll"), ("weve", "we've"), ("thats", "that's"),
        ("whats", "what's"), ("theres", "there's"), ("heres", "here's"), ("whos", "who's"), ("shes", "she's"), ("hes", "he's"),
        ("itll", "it'll"), ("thatll", "that'll"), ("alot", "a lot"),
    ];
    match lang {
        "en" => EN.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        _ => HashMap::new(),
    }
}

/// What the text before the word says about it: the word just before,
/// and the words of the paragraph so far.
#[derive(Default)]
pub struct Context {
    pub prev: String,
    /// Lower case.
    pub near: HashSet<String>,
}

impl Context {
    /// `before`: the text before the cursor, the word being typed
    /// (`typed`) at its end.
    pub fn of(before: &str, typed: &str) -> Self {
        let chars: Vec<char> = before.chars().collect();
        let keep = chars.len().saturating_sub(typed.chars().count());
        let head: String = chars[..keep].iter().collect();
        let prev = crate::text::word_before(head.clone(), 0);
        let para = head.rsplit(['\n', '\r', '\u{2029}']).next().unwrap_or("");
        let near = para.split(|c: char| !crate::text::is_word_char(c)).filter(|w| w.chars().count() >= 3).map(str::to_lowercase).collect();
        Context { prev, near }
    }
}

fn user_logf(n: u32) -> f32 {
    // Typed twice ≈ the 1500th commonest word; more often, commoner.
    -((3000.0 / n as f32).max(50.0)).ln()
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Suggestions {
    /// Best first, each in the typed word's capitals.
    pub words: Vec<String>,
    /// What space will turn the typed word into, if anything.
    pub correction: Option<String>,
    /// The typed word is a word as it stands (in any of the languages).
    pub typed_known: bool,
}

/// Words that look like addresses, numbers or names with inner capitals
/// (iPhone) are left as typed.
fn leave_alone(typed: &str) -> bool {
    typed.chars().any(|c| c.is_ascii_digit() || "@/._#:".contains(c))
        || typed.chars().skip(1).any(|c| c.is_uppercase()) && !typed.chars().all(|c| !c.is_lowercase())
}

/// `others` are the other languages typed in: a word known in any of
/// them is never corrected.
pub fn suggest(lang: &Lang, others: &[&Lang], typed: &str, keys: &Neighbours, autocorrect: bool) -> Suggestions {
    suggest_in(lang, others, typed, &Context::default(), keys, autocorrect)
}

/// A word the context makes likelier counts as this much commoner (e^x):
/// typed after the word before by the owner, usual after it, or already
/// in the paragraph. Only the order changes: corrections stay on the
/// spelling alone.
const AFTER_MINE: f32 = 2.0;
const AFTER_USUAL: f32 = 1.2;
const IN_PARAGRAPH: f32 = 1.0;
const CONTEXT_MAX: f32 = 2.5;
/// The order shown, tuned on the benchmark's `shown` and `half`.
const SHOW_EDIT: f32 = 4.5;
const SHOW_FIRST: f32 = 2.5;
const SHOW_COMPLETION: f32 = 0.8;

fn context_bonus(lang: &Lang, ctx: &Context, word: &str) -> f32 {
    let lower = word.to_lowercase();
    let mut b: f32 = 0.0;
    if !ctx.prev.is_empty() {
        let key = fold(&ctx.prev);
        if lang.user.next.get(&key).is_some_and(|n| n.keys().any(|w| w.to_lowercase() == lower)) {
            b += AFTER_MINE;
        } else if lang.next.get(&key).is_some_and(|n| n.iter().any(|w| w.to_lowercase() == lower)) {
            b += AFTER_USUAL;
        }
    }
    if ctx.near.contains(&lower) {
        b += IN_PARAGRAPH;
    }
    b.min(CONTEXT_MAX)
}

/// The words the context offers that go on from `typed` ("Kat" after
/// "schwarze": Kater, typed there before), as the lists spell them.
fn context_words<'a>(lang: &'a Lang, ctx: &Context, typed: &str) -> Vec<&'a crate::words::Entry> {
    let t = fold(typed);
    let mut out: Vec<&crate::words::Entry> = Vec::new();
    let key = fold(&ctx.prev);
    let after = lang.user.next.get(&key).into_iter().flat_map(|n| n.keys()).chain(lang.next.get(&key).into_iter().flatten());
    for w in after.chain(ctx.near.iter()) {
        let f = fold(w);
        if f.len() <= t.len() || !f.starts_with(&t) {
            continue;
        }
        let lower = w.to_lowercase();
        if let Some(e) = lang.lex.same_folded(w).find(|e| e.word.to_lowercase() == lower)
            && !out.iter().any(|x| x.word == e.word)
        {
            out.push(e);
        }
    }
    out
}

/// Suggestions for `typed`, ordered with what came before it in mind.
pub fn suggest_in(lang: &Lang, others: &[&Lang], typed: &str, ctx: &Context, keys: &Neighbours, autocorrect: bool) -> Suggestions {
    rank(lang, others, typed, ctx, keys, Request::Typing { autocorrect })
}

/// Picking a correction is explicit, even if the original is a valid word.
/// Keep the cursor in letters of the folded word, independent of UTF-16 offsets.
pub fn corrections_at(lang: &Lang, left: &str, right: &str, ctx: &Context, keys: &Neighbours) -> Vec<String> {
    let typed = format!("{left}{right}");
    if leave_alone(&typed) || typed.chars().count() < 2 {
        return vec![];
    }
    let request = Request::Editing { left: fold(left), right: fold(right) };
    rank(lang, &[], &typed, ctx, keys, request).words
}

enum Request {
    Typing { autocorrect: bool },
    Editing { left: String, right: String },
}

// A missing letter at the tap, then a change to either adjacent letter.
// The rest of the word still matters if the tap was imprecise.
fn tap_bonus(left: &str, right: &str, word: &str) -> f32 {
    let same_left = word.starts_with(left);
    let same_right = word.ends_with(right);
    if same_left && same_right {
        return SHOW_EDIT;
    }
    let mut l = left.chars();
    let mut r = right.chars();
    l.next_back();
    r.next();
    if word.starts_with(l.as_str()) && word.ends_with(r.as_str()) { SHOW_FIRST } else { 0.0 }
}

fn rank(lang: &Lang, others: &[&Lang], typed: &str, ctx: &Context, keys: &Neighbours, request: Request) -> Suggestions {
    let editing = matches!(request, Request::Editing { .. });
    let autocorrect = matches!(request, Request::Typing { autocorrect: true });
    let n = typed.chars().count();
    let max = match n {
        0 => return Suggestions { words: vec![], correction: None, typed_known: false },
        1..=2 => 1.0,
        3..=4 => 1.3,
        _ => 2.0,
    };
    let own = own_logf(lang, typed);
    let max = if editing && own.is_some() { 1.0 } else { max };
    // How common the word is, as typed, in the other languages typed in.
    let other = others.iter().filter_map(|o| own_logf(o, typed)).reduce(f32::max);
    let typed_known = own.is_some() || others.iter().any(|o| o.knows(typed));
    let mut scored: Vec<Scored> = lang
        .lex
        .search(typed, max, if editing { 0 } else { 4 }, keys)
        .into_iter()
        .map(|c| {
            let e = &lang.lex.entries[c.id as usize];
            // Each edit past the first counts far more: one slip from a rarer word beats
            // two from a very common one ("foood" → food, not for; "κάτιι" → κάτι, not και).
            let score = e.logf - EDIT_WEIGHT * c.cost - FAR_WEIGHT * (c.cost - 1.0).max(0.0) - if c.completion { COMPLETION_PENALTY } else { 0.0 };
            Scored { score, logf: e.logf, cost: c.cost, completion: c.completion, word: &e.word }
        })
        .filter(|c| !lang.removed(c.word))
        .collect();
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    // The order shown: slips count more than for corrections, and more
    // again in the first letter, so a word being typed meets its own
    // endings before a common word a slip or two away ("rete": retenir,
    // not tête).
    let first = fold(typed).chars().next();
    let mut ranked: Vec<(f32, &str)> = scored
        .iter()
        .map(|c| {
            let folded = fold(c.word);
            let position = match &request {
                Request::Editing { left, right } => tap_bonus(left, right, &folded),
                Request::Typing { .. } if folded.chars().next() != first => -SHOW_FIRST,
                _ => 0.0,
            };
            let shown = c.logf - SHOW_EDIT * c.cost - FAR_WEIGHT * (c.cost - 1.0).max(0.0) - if c.completion { SHOW_COMPLETION } else { 0.0 } + position;
            (shown + context_bonus(lang, ctx, c.word), c.word)
        })
        .collect();
    if !editing {
        for e in context_words(lang, ctx, typed) {
            if !lang.removed(&e.word) && !ranked.iter().any(|(_, w)| *w == &*e.word) {
                ranked.push((e.logf - SHOW_COMPLETION + context_bonus(lang, ctx, &e.word), &e.word));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    // A fix taken back (backspace after it) teaches the word as typed: trusted from then on.
    let taught = lang.user.words.get(typed).or_else(|| lang.user.used.get(typed)).is_some_and(|n| *n >= ACCEPT);
    let fix = lang.fixes.get(&typed.to_lowercase()).filter(|f| !taught && !lang.removed(f)).map(|f| with_case(typed, f));
    // Two words typed as one ("Donnezmoi", "jesuis"), when it's no word anywhere.
    // A rare "word" of the lists that is two very common words run together
    // ("inthe", "ofthe": the web writes them) counts as no word for this.
    let run_together = own.is_some_and(|o| o < RARE) && other.is_none();
    let joined = if (own.is_none() && !typed_known || run_together) && n >= 3 {
        join(lang, typed, keys)
            .filter(|j| !lang.removed(&j.word))
            .filter(|j| !run_together || j.sure && j.word.contains(' ') && own.is_some_and(|o| j.score >= o + RUN_TOGETHER))
    } else {
        None
    };
    let best = scored.first().map(|c| c.score);
    let mut words: Vec<String> = fix.iter().cloned().collect();
    for (_, word) in &ranked {
        if words.len() == 4 {
            break;
        }
        let w = with_case(typed, word);
        if !words.iter().any(|x| x.to_lowercase() == w.to_lowercase()) {
            words.push(w);
        }
    }
    // Offered when about as likely as the best single word, or there's none.
    if let Some(j) = &joined
        && best.is_none_or(|b| j.score > b - JOIN_MARGIN)
        && !words.iter().any(|x| x.to_lowercase() == j.word.to_lowercase())
    {
        // First when likelier than the best single word, else after it.
        let at = usize::from(fix.is_some()) + usize::from(best.is_some_and(|b| j.score <= b));
        words.insert(at.min(words.len()), j.word.clone());
        words.truncate(4);
    }
    if editing {
        let spelling = |s: &str| s.to_lowercase().replace('’', "'");
        let mut seen = HashSet::from([spelling(typed)]);
        words.retain(|w| seen.insert(spelling(w)));
        words.truncate(3);
    }
    // Keep the first single-word match. A less certain pair is a tap
    // choice only and never changes what pressing space does.
    if words.len() < 3 && !words.iter().any(|w| w.contains(' '))
        && lang.joins.space && !lang.next.is_empty() && (5..=24).contains(&n) && !leave_alone(typed)
        && (!typed_known || lang.user.words.contains_key(typed))
        && let Some(pair) = slipped_pair(lang, typed, keys)
    {
        words.insert(1.min(words.len()), pair);
    }
    // A word taught by taking a fix back is left as typed, by the fix table and autocorrect alike.
    let correction = if !autocorrect || leave_alone(typed) || taught {
        None
    } else if let Some(f) = fix {
        Some(f).filter(|f| f != typed)
    } else if run_together && joined.is_some() {
        joined.as_ref().map(|j| j.word.clone())
    } else {
        // A word written with a hyphen or an apostrophe is put in for one typed
        // without only when the marks are all that differ ("donnezmoi", "jai"):
        // "épervier" stays, though "l'épervier" is one letter away.
        let marks = |w: &str| w.contains(['-', '\'', '’']);
        let bare = |w: &str| fold(w).replace(['-', '\''], "");
        let fixable: Vec<Scored> = if marks(typed) {
            scored.clone()
        } else {
            let t = fold(typed);
            scored.iter().filter(|c| !marks(c.word) || bare(c.word) == t).cloned().collect()
        };
        let single = correct(typed, n, own, other, &fixable);
        let mid_word = scored.first().is_some_and(|c| c.completion && c.word.chars().count() >= n + 2);
        match &joined {
            // Over a fix to one word only when far likelier ("jesuis": je suis, not Jésus).
            Some(j) if j.sure && !mid_word && (single.is_none() || best.is_some_and(|b| j.score >= b + JOIN_MARGIN)) => Some(j.word.clone()),
            // Two words far likelier, though not sure enough to put in: left as typed
            // ("quilfait" isn't "quittait"), the two words first in the bar.
            Some(j) if best.is_some_and(|b| j.score >= b + JOIN_MARGIN) => None,
            _ => single,
        }
    };
    Suggestions { words, correction, typed_known }
}

/// Two words typed as one, as the language writes them.
struct Joined {
    /// In the typed word's capitals.
    word: String,
    /// As `Scored::score`: how common both are, less the join's cost.
    score: f32,
    /// Common enough to put in on space, not only to offer.
    sure: bool,
}

/// A space left out costs this much (an edit is 1.0); a hyphen or an
/// apostrophe [MARK]'s 0.3, plus [PIECE] for the piece itself.
const SPACE_COST: f32 = 0.5;
/// A letter over the space bar typed for the space ("thisbis"): a slip, and a letter to drop.
const SPACE_SLIP: f32 = 0.8;
const JOIN_COST: f32 = 0.3;
const PIECE: f32 = 1.5;
/// How much likelier two words must be than the one-word fix to replace it.
const JOIN_MARGIN: f32 = 1.0;

/// A piece of the typed word as the lists write it (accents, capitals, a
/// left-out apostrophe: "quil" is qu'il), with how common: the commonest
/// spelling of it, less what a left-out mark costs.
fn spelled(lang: &Lang, piece: &str, keys: &Neighbours) -> Option<(String, f32)> {
    let by = |a: &(String, f32), b: &(String, f32)| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal);
    let exact = lang.lex.same_folded(piece).filter(|e| !lang.removed(&e.word)).map(|e| (e.word.to_string(), e.logf)).max_by(by);
    if piece.chars().count() < 3 {
        return exact;
    }
    // A rare word as typed loses to a common one with its mark ("quil": qu'il).
    let marked = lang.lex
        .search(piece, JOIN_COST, 0, keys)
        .into_iter()
        .filter(|c| c.cost > 0.0)
        .map(|c| (&lang.lex.entries[c.id as usize], c.cost))
        .filter(|(e, _)| !lang.removed(&e.word))
        .map(|(e, cost)| (e.word.to_string(), e.logf - EDIT_WEIGHT * cost))
        .max_by(by);
    exact.into_iter().chain(marked).max_by(by)
}

/// The likeliest way to read `typed` (letters only) as two words: a word
/// and a piece the language joins to any word ("donnez" + "-moi", "l'" +
/// "ami"), a word twice ("anak-anak"), or two words with a space between
/// ("je suis").
fn join(lang: &Lang, typed: &str, keys: &Neighbours) -> Option<Joined> {
    let j = &lang.joins;
    if !typed.chars().all(char::is_alphabetic) || (j.after.is_empty() && j.before.is_empty() && !j.twice && !j.space) {
        return None;
    }
    let common = -(10_000f32).ln();
    let listed = -(30_000f32).ln();
    let very_common = -(3_000f32).ln();
    // A one-letter word on its own only when it's among the commonest ("à", "a", "y").
    let short_ok = |piece: &str, logf: f32| piece.chars().count() >= 2 || logf > -(100f32).ln();
    let mut best: Option<Joined> = None;
    let mut keep = |word: String, score: f32, sure: bool| {
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Joined { word: with_case(typed, &word), score, sure });
        }
    };
    for (i, _) in typed.char_indices().skip(1) {
        let (a, b) = typed.split_at(i);
        let (fa, fb) = (fold(a), fold(b));
        let wa = spelled(lang, a, keys);
        let wb = spelled(lang, b, keys);
        for mark in ['-', '\''] {
            if let Some((w, la)) = &wa
                && *la > listed
                && let Some(piece) = j.after.get(&format!("{mark}{fb}"))
            {
                keep(format!("{w}{piece}"), la - EDIT_WEIGHT * JOIN_COST - PIECE, *la > common);
            }
            // An apostrophe drops a vowel before one ("dell'acqua", "l'homme"): never
            // before a consonant ("dallle" is dalle typed badly, not dall'le).
            let elides = mark == '-' || fb.starts_with(['a', 'e', 'i', 'o', 'u', 'y', 'h']) || !fb.starts_with(|c: char| c.is_ascii_alphabetic());
            if elides
                && let Some((w, lb)) = &wb
                && *lb > listed
                && let Some(piece) = j.before.get(&format!("{fa}{mark}"))
            {
                keep(format!("{piece}{w}"), lb - EDIT_WEIGHT * JOIN_COST - PIECE, *lb > common);
            }
        }
        if let (Some((x, la)), Some((y, lb))) = (&wa, &wb) {
            if j.twice && fa == fb && *la > listed {
                keep(format!("{x}-{x}"), la - EDIT_WEIGHT * JOIN_COST - PIECE, *la > common);
            }
            if j.space && *la > listed && *lb > listed && short_ok(a, *la) && short_ok(b, *lb) {
                // Put in on space only when the second is known to follow the first
                // (Tatoeba's or the owner's): "le vais" from "levais" is not.
                let follows = {
                    let key = fold(x);
                    let lower = y.to_lowercase();
                    lang.next.get(&key).is_some_and(|n| n.iter().any(|w| w.to_lowercase() == lower))
                        || lang.user.next.get(&key).is_some_and(|n| n.keys().any(|w| w.to_lowercase() == lower))
                };
                let sure = follows && *la > very_common && *lb > very_common && typed.chars().count() >= 4;
                keep(format!("{x} {y}"), la + lb - EDIT_WEIGHT * SPACE_COST, sure);
            }
        }
        // The space's place taken by a letter over the space bar ("thisbis",
        // "ivwas"): the two words either side of it, the second known to follow.
        let mut rest = b.chars();
        if j.space
            && rest.next().is_some_and(|c| keys.over_space(c.to_lowercase().next().unwrap_or(c)))
            && !rest.as_str().is_empty()
            && let Some((x, la)) = &wa
            && let Some((y, lb)) = spelled(lang, rest.as_str(), keys)
            && *la > listed
            && lb > listed
            && short_ok(a, *la)
            && short_ok(rest.as_str(), lb)
        {
            let key = fold(x);
            let lower = y.to_lowercase();
            let follows = lang.next.get(&key).is_some_and(|n| n.iter().any(|w| w.to_lowercase() == lower))
                || lang.user.next.get(&key).is_some_and(|n| n.keys().any(|w| w.to_lowercase() == lower));
            let sure = follows && *la > very_common && lb > very_common && typed.chars().count() >= 5;
            keep(format!("{x} {y}"), la + lb - EDIT_WEIGHT * SPACE_SLIP, sure);
        }
    }
    best
}

/// A key above Space and a nearby key in either or both words. Only try
/// pairs in the next-word list, e.g. "hebduis" for "je suis".
fn slipped_pair(lang: &Lang, typed: &str, keys: &Neighbours) -> Option<String> {
    if !typed.chars().all(char::is_alphabetic) {
        return None;
    }
    let mut best: Option<(f32, String)> = None;
    for (i, c) in typed.char_indices().skip(2) {
        if !keys.over_space(c.to_lowercase().next().unwrap_or(c)) {
            continue;
        }
        let right = fold(&typed[i + c.len_utf8()..]);
        let len = right.chars().count();
        if len < 2 {
            continue;
        }
        for cand in lang.lex.search(&typed[..i], SLIP, 0, keys) {
            let first = &lang.lex.entries[cand.id as usize];
            if first.logf < RARE || lang.removed(&first.word) {
                continue;
            }
            let Some(next) = lang.next.get(&fold(&first.word)) else { continue };
            for (rank, second) in next.iter().enumerate() {
                let end = fold(second);
                // Backspace may have taken the final letter too.
                let end_len = end.chars().count();
                let missing = end_len == len + 1 && len >= 3;
                if (!missing && end_len != len) || lang.removed(second) {
                    continue;
                }
                let mut diff = end.chars().zip(right.chars()).filter(|(a, b)| a != b);
                let mut cost = cand.cost + if missing { 1.0 } else { 0.0 };
                if let Some((a, b)) = diff.next() {
                    if !keys.near(a, b) || diff.next().is_some() {
                        continue;
                    }
                    cost += SLIP;
                }
                let score = first.logf - (rank as f32 + 1.0).ln() - SHOW_EDIT * cost;
                if best.as_ref().is_none_or(|(s, _)| score > *s) {
                    let pair = with_case(typed, &format!("{} {second}", first.word));
                    if !lang.removed(&pair) {
                        best = Some((score, pair));
                    }
                }
            }
        }
    }
    best.map(|(_, pair)| pair)
}

/// Words that start like `typed` and end in `after` (the letters after
/// the cursor), commonest first: the whole when it's a word, then
/// completions of `typed` that keep `after` as their end.
pub fn around(lang: &Lang, typed: &str, after: &str, keys: &Neighbours, n: usize) -> Vec<String> {
    if typed.is_empty() || after.is_empty() {
        return vec![];
    }
    let whole = format!("{typed}{after}");
    let tail = crate::words::fold(after);
    let min = crate::words::fold(&whole).chars().count();
    let mut found: Vec<(f32, &str)> = lang
        .lex
        .search(typed, 0.0, 2000, keys)
        .into_iter()
        .map(|c| &lang.lex.entries[c.id as usize])
        .filter(|e| !lang.removed(&e.word))
        .filter(|e| {
            let f = crate::words::fold(&e.word);
            f.ends_with(&tail) && f.chars().count() >= min
        })
        .map(|e| (e.logf, &*e.word))
        .collect();
    found.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<String> = Vec::new();
    if is_word(lang, &whole) {
        out.push(whole.clone());
    }
    for (_, w) in found {
        let w = with_case(typed, w);
        if out.len() >= n {
            break;
        }
        if !out.iter().any(|x| x.to_lowercase() == w.to_lowercase()) {
            out.push(w);
        }
    }
    out
}

#[derive(Clone)]
struct Scored<'a> {
    score: f32,
    logf: f32,
    cost: f32,
    completion: bool,
    word: &'a str,
}

/// About the 5000th commonest word.
const COMMON: f32 = -8.5;
/// A spelling this much commoner (e^2.5 ≈ 12×) wins over a rare one.
const MUCH_COMMONER: f32 = 2.5;
const FAR_CLEAR: f32 = 2.5;
/// Rarer than about the 20,000th word.
const RARE: f32 = -9.9;
/// Two very common words must be this much likelier than the rare word they spell run together.
const RUN_TOGETHER: f32 = 3.0;

/// Among the language's 10000 commonest words (case aside).
pub fn common(lang: &Lang, word: &str) -> bool {
    own_logf(lang, word).is_some_and(|f| f > -(10_000f32).ln())
}

/// How likely these words are in this language, summed (a missing word
/// counts as rarer than any in the lists).
pub fn fit(lang: &Lang, words: &[String]) -> f32 {
    words.iter().map(|w| own_logf(lang, w).unwrap_or(-12.0)).sum()
}

/// Among the language's 3000 commonest words, as written (case aside).
pub fn very_common(lang: &Lang, word: &str) -> bool {
    own_logf(lang, word).is_some_and(|f| f > -(3_000f32).ln())
}

/// Among the language's 30000 commonest words (case aside): a word of the
/// lists' core, not one of the rarer ones kept only so they're never
/// corrected (English goes to 60000, and "bonjour" and "merci" are in it).
pub fn listed(lang: &Lang, word: &str) -> bool {
    own_logf(lang, word).is_some_and(|f| f > -(30_000f32).ln())
}

/// Whether `w` is a word here, as written (case aside).
pub fn is_word(lang: &Lang, w: &str) -> bool {
    own_logf(lang, w).is_some()
}

/// How common the typed word is here as written (case aside), if it's a word.
fn own_logf(lang: &Lang, typed: &str) -> Option<f32> {
    if lang.removed(typed) {
        return None;
    }
    let lower = typed.to_lowercase();
    lang.lex.same_folded(typed).filter(|e| e.word.to_lowercase() == lower).map(|e| e.logf).reduce(f32::max)
}

/// `other`: how common the word is, as typed, in another language typed
/// in. A word common there ("the" while on French) changes only to a
/// spelling about as common here or more ("deja" → déjà, though "deja"
/// is Spanish too).
fn correct(typed: &str, n: usize, own: Option<f32>, other: Option<f32>, scored: &[Scored]) -> Option<String> {
    let pick = |w: &str| Some(with_case(typed, w)).filter(|w| w != typed);
    // Blocked only when the other language's word is clearly the commoner
    // ("the" over "thé"); near-equal ones go to the language being typed
    // ("tres" → très on French, though "tres" is Spanish).
    let blocked = |logf: f32| other.is_some_and(|o| o > COMMON && logf + 1.0 < o);
    // A real word elsewhere ("allons", "manger" while still on English)
    // never becomes a different word here; only its accents may change.
    let elsewhere = other.is_some_and(|o| o > COMMON);
    // Mid-word: the best is a longer word the typed letters start ("bonj").
    // One letter longer is a missed letter, a fix like any other ("guessin"
    // → guessing, "prioriy" → priority).
    let mid_word = scored.first().is_some_and(|c| c.completion && c.word.chars().count() >= n + 2);
    match own {
        // A word as typed: only its capitals, accents or apostrophe can
        // change, and only to a spelling far commoner ("deja" → déjà,
        // "jai" → j'ai, "i" → I, "haus" → Haus).
        Some(own) => {
            let lower = typed.to_lowercase();
            let near = scored.iter().filter(|c| !c.completion && c.cost <= 0.3).max_by(|a, b| a.logf.partial_cmp(&b.logf).unwrap_or(std::cmp::Ordering::Equal))?;
            let only_capitals = near.word.to_lowercase() == lower && near.word.chars().any(char::is_uppercase) && !scored.iter().any(|c| c.word == lower);
            if only_capitals {
                return pick(near.word);
            }
            if blocked(near.logf) {
                return None;
            }
            // An accent typed is meant (a long press): never taken away
            // ("mesuré" stays, though "mesure" is commoner).
            let marks = |w: &str| {
                use unicode_normalization::UnicodeNormalization;
                w.nfd().filter(|c| ('\u{300}'..='\u{36f}').contains(c)).count()
            };
            if marks(near.word) < marks(typed) {
                return None;
            }
            if near.logf >= own + MUCH_COMMONER {
                return pick(near.word);
            }
            // A rare word one slip or swap from a far commoner one ("teh").
            let slip = scored.iter().find(|c| !c.completion && c.cost > 0.0 && c.cost <= 0.7)?;
            if own < COMMON && slip.logf >= own + 5.5 && !elsewhere { pick(slip.word) } else { None }
        }
        None => {
            // Mid-word ("bonj"): a longer word is likelier than a fix.
            if mid_word {
                return None;
            }
            let best = scored.first()?;
            if blocked(best.logf) || (elsewhere && best.cost > 0.3) {
                return None;
            }
            let limit = match n {
                1..=2 => 0.3,
                3..=4 => 1.0,
                5..=7 => 1.6,
                // A long word has room for two whole slips ("enviorment", "accomadation").
                _ => 2.0,
            };
            // Ahead of the next other word ("Einer" is "einer" again, not a rival).
            // Rivals too far off to be picked themselves don't count ("diesw": not "die").
            let clear = scored
                .iter()
                .filter(|c| c.word.to_lowercase() != best.word.to_lowercase() && c.cost <= limit)
                .find(|c| !c.completion)
                // Two whole slips away, only when nothing else comes near.
                .is_none_or(|c2| best.score - c2.score >= if best.cost > 1.6 { FAR_CLEAR } else { 0.5 });
            if best.cost <= limit && clear { pick(best.word) } else { None }
        }
    }
}

/// Drops `word` from the owner's words, and from what followed other words.
pub fn forget(user: &mut UserWords, word: &str) -> bool {
    forget_matching(user, word, |w| w == word)
}

fn forget_matching(user: &mut UserWords, word: &str, matches: impl Fn(&str) -> bool) -> bool {
    let before = user.words.len();
    user.words.retain(|w, _| !matches(w));
    user.next.remove(&fold(word));
    for next in user.next.values_mut() {
        next.retain(|w, _| !matches(w));
    }
    user.next.retain(|_, n| !n.is_empty());
    user.words.len() != before
}

/// Forget a personal suggestion, including the lower-case spelling behind
/// a capitalised prediction at the start of a sentence.
pub fn remove(lang: &mut Lang, code: &str, word: &str) -> bool {
    if word.is_empty() || lang.lex.dictionary_word(word) {
        return false;
    }
    let lower = word.to_lowercase();
    let matches = |w: &str| if w.is_ascii() { w.eq_ignore_ascii_case(&lower) } else { w.to_lowercase() == lower };
    // Some built-in predictions are absent from the ranked word list.
    let predictions = lang.fixes.values().chain(lang.next.values().flatten());
    if starters(code).split_whitespace().chain(predictions.map(String::as_str)).any(matches) {
        return false;
    }
    forget_matching(&mut lang.user, word, matches);
    lang.user.used.retain(|w, _| !matches(w));
    lang.user.removed.insert(lower);
    true
}

/// A word the owner kept. `strong` when they undid a correction to keep
/// it, or picked it as typed: trusted at once (and back in the
/// suggestions if it was taken out).
pub fn learn(lang: &mut Lang, prev: &str, word: &str, strong: bool) {
    if !word.chars().any(|c| c.is_alphabetic()) || word.chars().count() > 40 {
        return;
    }
    let lower = word.to_lowercase();
    if lang.user.removed.contains(&lower) {
        if !strong {
            return;
        }
        lang.user.removed.remove(&lower);
    }
    if !lang.lex.knows(word) || lang.user.words.contains_key(word) {
        let n = lang.user.words.entry(word.to_string()).or_insert(0);
        *n = if strong { (*n).max(ACCEPT) } else { *n + 1 };
        let n = *n;
        if n >= ACCEPT {
            lang.lex.insert(word, user_logf(n));
        }
    } else {
        // A word of the lists, in their spelling ("bonjour" for "Bonjour"
        // at a sentence's start): used often, it's offered sooner.
        let spelled = {
            let mut same = lang.lex.same_folded(word).filter(|e| e.word.to_lowercase() == lower).map(|e| e.word.to_string()).peekable();
            let first = same.peek().cloned();
            same.find(|w| w == word).or(first).unwrap_or_else(|| word.to_string())
        };
        let n = lang.user.used.entry(spelled.clone()).or_insert(0);
        // Strong (a fix taken back): trusted at once, as a new word is.
        *n = if strong { (*n + 1).max(ACCEPT) } else { *n + 1 };
        let n = *n;
        if n >= ACCEPT {
            lang.lex.insert(&spelled, user_logf(n));
        }
        if lang.user.used.len() > USED_MAX {
            let mut v: Vec<(String, u32)> = lang.user.used.drain().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.truncate(USED_KEEP);
            lang.user.used.extend(v);
        }
    }
    let prev = fold(prev);
    if !prev.is_empty() {
        let next = lang.user.next.entry(prev).or_default();
        *next.entry(word.to_string()).or_insert(0) += 1;
        if next.len() > 64 {
            // Keep the 48 most used.
            let mut v: Vec<(String, u32)> = next.drain().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.truncate(48);
            next.extend(v);
        }
    }
}

/// Initial predictions while there is no previous word. The same ranking
/// and removal rules as other next words apply once the dictionary loads.
pub fn starters(code: &str) -> &'static str {
    match code {
        "ar" => "أنا هل ما هذا في",
        "bg" => "аз това как не да",
        "cs" => "já to jak co je",
        "de" => "ich das wir wie du",
        "el" => "θα δεν το πώς τι",
        "en" => "I the it you what",
        "es" => "no me yo qué la",
        "fa" => "من این شما آیا تو",
        "fr" => "je tu on il ça",
        "he" => "אני זה מה איך את",
        "hi" => "मैं क्या यह आप हम",
        "hu" => "a nem ez az én",
        "hy" => "ես դա դու ինչ մենք",
        "id" => "saya aku ini apa kamu",
        "it" => "non mi io come la",
        "ja" => "私 今日 これ そう それ",
        "ko" => "저는 오늘 이 그 나는",
        "nl" => "ik het dat we wat",
        "no" => "jeg det vi hva du",
        "pl" => "nie to jak co ja",
        "pt" => "eu não o a você",
        "ro" => "nu eu ce este cum",
        "ru" => "я это как ты мы",
        "sv" => "jag det vi vad du",
        "th" => "ฉัน คุณ วันนี้ ผม เรา",
        "tr" => "ben bu bir sen nasıl",
        "uk" => "я це як ти ми",
        "vi" => "tôi bạn mình có không",
        "zh" => "我 你 这 今天 他",
        _ => "",
    }
}

/// The words likely after `prev`: the owner's own first (what followed it
/// before), then the language's usual ones. A newline represents the start
/// of a sentence; an empty string still means unknown context.
pub fn predict(lang: &Lang, code: &str, prev: &str) -> Vec<String> {
    let key = fold(prev);
    let mut mine: Vec<(&String, &u32)> = lang.user.next.get(&key).map(|n| n.iter().collect()).unwrap_or_default();
    mine.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    // Typed twice or more before the usual ones; once, after them.
    let (often, once): (Vec<_>, Vec<_>) = mine.into_iter().partition(|(_, n)| **n >= 2);
    let mut out: Vec<String> = often.into_iter().map(|(w, _)| w.clone()).collect();
    if prev == "\n" {
        out.extend(starters(code).split_whitespace().map(String::from));
    } else if let Some(base) = lang.next.get(&key) {
        out.extend(base.iter().cloned());
    }
    out.extend(once.into_iter().map(|(w, _)| w.clone()));
    let mut seen = std::collections::HashSet::new();
    out.retain(|w| !lang.removed(w) && seen.insert(w.to_lowercase()));
    out.truncate(3);
    out
}

/// Reads data/next/<lang>.txt (`previous \t next next…`).
pub fn parse_next(text: &str) -> HashMap<String, Vec<String>> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(prev, next)| (fold(prev), next.split(' ').filter(|w| !w.is_empty()).map(String::from).collect()))
        .collect()
}
