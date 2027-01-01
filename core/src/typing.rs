//! What to suggest while a word is typed, when to correct it on space,
//! and what the owner's own typing teaches (new words, next words).
//! Nothing here is logged: typed text never leaves this module except as
//! suggestions back to the keyboard.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::words::{DOUBLED, Lexicon, Neighbours, SLIP, SWAP, fold, with_case};
pub(crate) use crate::words::spelling_key;

/// Times a word the lists lack must be typed (and kept) before it's trusted.
pub const ACCEPT: u32 = 2;
/// One whole edit costs as much as this many e-folds of frequency.
const EDIT_WEIGHT: f32 = 3.0;
const COMPLETION_PENALTY: f32 = 0.4;
/// Each edit past the first, on top of EDIT_WEIGHT.
const FAR_WEIGHT: f32 = 3.0;
const CLEAR: f32 = 0.5;
const REPAIR_BONUS: f32 = 1.0;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserWords {
    /// Words typed that the lists lack, with how often they were kept.
    pub words: HashMap<String, u32>,
    /// Previous spelling → next word → times.
    pub next: HashMap<String, HashMap<String, u32>>,
    /// Earlier files dropped accents from the previous word.
    #[serde(default)]
    pub(crate) exact_context: bool,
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
    english: bool,
    pub lex: Lexicon,
    pub user: UserWords,
    /// Previous spelling → the words likely next, commonest first (data/next).
    pub next: HashMap<String, Vec<String>>,
    /// Only unambiguous unmarked aliases. Never overwrite an actual row.
    next_aliases: HashMap<String, String>,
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

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Keep,    // leave the typed word in the middle
    Suggest, // center the alternative, keep the typed word on Space
    Correct, // also accept it on Space with autocorrect on
}

impl Lang {
    pub fn new(code: &str, lex: Lexicon, mut user: UserWords) -> Self {
        // Older keyboards allowed blocking even the dictionary's own words.
        user.removed.retain(|w| !lex.dictionary_word(w));
        if user.next.is_empty() {
            user.exact_context = true;
        }
        let mut lang = Lang { english: code == "en", lex, user, next: HashMap::new(), next_aliases: HashMap::new(), fixes: fixes(code), joins: Joins::default() };
        lang.index_personal();
        lang
    }

    pub(crate) fn set_next(&mut self, rows: HashMap<String, Vec<String>>) {
        let mut aliases = HashMap::new();
        let mut ambiguous = HashSet::new();
        for word in rows.keys() {
            let bare = fold(word);
            if bare == *word {
                continue;
            }
            if rows.contains_key(&bare) || aliases.insert(bare.clone(), word.clone()).is_some() {
                ambiguous.insert(bare);
            }
        }
        for key in &ambiguous {
            aliases.remove(key);
        }
        // Old pairs cannot tell "tu" from "tú". Keep those counts as
        // weak evidence once, leaving all unambiguous counts intact.
        if !self.user.exact_context {
            for (key, row) in &mut self.user.next {
                if ambiguous.contains(key) {
                    for count in row.values_mut() {
                        *count = (*count).min(1);
                    }
                }
            }
            // Move an old count back to its sole marked spelling only
            // when the unmarked key isn't a word in its own right.
            for (bare, marked) in &aliases {
                if self.user.next.contains_key(bare) && !self.user.next.contains_key(marked)
                    && !self.lex.knows(bare) && let Some(row) = self.user.next.remove(bare)
                {
                    self.user.next.insert(marked.clone(), row);
                }
            }
            self.user.exact_context = true;
        }
        self.next_aliases = aliases;
        self.next = rows;
    }

    fn following(&self, key: &str) -> Option<&Vec<String>> {
        self.next.get(key).or_else(|| {
            let alias = self.next_aliases.get(key)?;
            if self.lex.knows(key) { None } else { self.next.get(alias) }
        })
    }

    /// A sentence capital can be supplied by the keyboard. Preserve an
    /// exact dictionary match when multiple case variants really exist.
    fn learned_spelling(&self, word: &str) -> Option<&str> {
        let key = spelling_key(word);
        let mut same = self.lex.same_folded(word).filter(|e| spelling_key(&e.word) == key).peekable();
        let first = same.peek().copied();
        same.find(|e| &*e.word == word).or(first).map(|e| &*e.word)
    }

    fn index_personal(&mut self) {
        self.lex.clear_personal();
        for (word, &n) in self.user.words.iter().chain(&self.user.used) {
            if n >= ACCEPT && !word.contains(char::is_whitespace) && !self.literal_only(word) && !self.removed(word) {
                let spelling = if self.english && word.eq_ignore_ascii_case("id") { "ID" } else { word };
                self.lex.remember(spelling, n);
            }
        }
    }

    // Keep a literal spelling available for the current edit. Old dictionary
    // counts and saved predictions mustn't promote it again on English.
    fn literal_only(&self, word: &str) -> bool {
        self.english && self.fixes.get(&word.to_ascii_lowercase()).is_some_and(|fix|
            fix.contains('\'') && !word.contains('\'') && !self.lex.dictionary_word(word))
    }

    /// A regular plural can be absent even when we know the singular,
    /// especially for a word learned on this keyboard.
    fn regular_plural(&self, word: &str) -> bool {
        self.english && crate::plural::regular_stem(&word.to_ascii_lowercase()).is_some_and(|stem| self.knows(stem))
    }

    /// Only strong cues justify changing a real word on Space. A verb
    /// such as "know" can take a direct object as well as a clause.
    fn its_choice(&self, key: &str, history: &History) -> Choice {
        use Choice::*;
        if matches!(key, "\n" | "think" | "maybe" | "if" | "because") {
            return Correct;
        }
        let possessive = history.priority("its").0;
        let contraction = history.priority("it's").0;
        if possessive != contraction {
            return if possessive > contraction { Keep } else { Suggest };
        }
        // A five-word prediction row can suggest possession but cannot
        // rule it out, even when the contraction is listed.
        let next = self.following(key).map(Vec::as_slice).unwrap_or_default();
        if matches!(key, "at" | "by" | "for" | "from" | "in" | "into" | "of" | "on" | "to" | "with" | "without" |
            "before" | "after" | "over" | "under" | "through" | "around" | "during" | "against" | "between" |
            "has" | "had" | "have" | "use" | "uses" | "used" | "using" | "lost" | "needs" | "takes" | "makes" | "wagged")
            || next.iter().any(|w| matches!(w.as_str(), "its" | "my" | "your" | "his" | "our" | "their"))
        {
            Keep
        } else {
            Suggest
        }
    }

    /// The bar can favor a contraction without silently changing a real
    /// word on Space. In particular "your" and "you're" differ by a letter.
    fn contraction(&self, bare: &str, key: &str, history: &History) -> Option<(&'static str, Choice)> {
        use Choice::*;
        let word = match bare {
            "its" => return Some(("it's", self.its_choice(key, history))),
            "your" => "you're", "their" | "there" => "they're", "whose" => "who's",
            "hows" => "how's", "wheres" => "where's",
            "ill" => "I'll", "lets" => "let's", "were" => "we're", "well" => "we'll",
            "hell" => "he'll", "shell" => "she'll", "shed" => "she'd", "wed" => "we'd",
            _ => return None,
        };
        let start = key == "\n";
        let next = self.following(key).is_some_and(|row| row.iter().any(|w| w == word));
        let clause = matches!(key, "think" | "hope" | "guess" | "sure" | "glad" | "know" | "bet" | "maybe" |
            "assume" | "believe" | "suppose" | "realize" | "thought" | "said" | "says");
        let conjunction = matches!(key, "if" | "when" | "because" | "whether" | "that" | "unless" | "while" | "since");
        let literal = history.priority(bare).0;
        let learned = history.priority(word).0;
        let choice = match bare {
            _ if literal > learned => Keep,
            "there" => Keep, // "there is" can start exactly the same clauses as "they're"
            "your" | "their" if start || clause || conjunction => Suggest,
            "whose" if start || matches!(key, "guess" | "know" | "wonder" | "see" | "ask") => Suggest,
            "ill" | "lets" if start => Correct,
            "ill" if clause || matches!(key, "promise" | "tomorrow") => Suggest,
            "lets" if matches!(key, "ok" | "okay" | "now" | "then" | "please" | "so") => Suggest,
            "hows" | "wheres" if !matches!(key, "the" | "and" | "or") => Correct,
            "were" if key == "that" => Keep, // relative clause
            // Questions and relative clauses can still need the past tense.
            "were" if start || key == "when" || clause => Suggest,
            "were" if conjunction => Correct,
            "hell" | "shell" | "shed" if start => Suggest,
            "shed" | "wed" if key == "if" => Suggest,
            "well" | "hell" | "shell" | "shed" | "wed" if clause => Suggest,
            _ if learned > literal || next => Suggest,
            _ => Keep,
        };
        Some((word, choice))
    }

    // Repair stale counts for "its" only in strong contexts. Tentative
    // bar choices must never inherit a different spelling's learned rank.
    fn restore_apostrophe(&self, word: &mut String, key: &str, history: &History) {
        if matches!(word.as_str(), "its" | "Its") && self.its_choice(key, history) == Choice::Correct {
            word.insert(2, '\'');
        }
    }

    /// Keep related spellings together, even with autocorrect off. A
    /// complete shorter word such as "you" always keeps its own spot.
    fn english_choices(&self, ctx: &Context, key: &str, typed: &str, history: &History) -> (Vec<String>, Choice) {
        use Choice::*;
        if !self.english || !typed.is_ascii() {
            return (vec![], Keep);
        }
        if matches!(typed, "ID" | "Id" | "id") {
            let id = history.priority("id").0;
            let contraction = history.priority("i'd").0;
            let identifier = matches!(key, "my" | "your" | "his" | "her" | "its" | "our" | "their" | "an" | "the" |
                "photo" | "user" | "account" | "device" | "app" | "apple" | "caller" |
                "order" | "student" | "employee" | "client" | "tax" | "valid" | "fake");
            let words = if typed == "ID" || id > contraction || id == contraction && identifier {
                ["ID", "I'd"]
            } else {
                ["I'd", "ID"]
            };
            return (words.into_iter().map(String::from).collect(), Correct);
        }
        // Polish "itd." must survive Space even before its dictionary
        // loads. Unconditional fixes count as English for detection too.
        if typed.eq_ignore_ascii_case("itd") && !leave_alone(typed) {
            return (vec![with_case(typed, "it'd")], Keep);
        }
        if !ctx.has_context || all_capitals(typed) || leave_alone(typed) {
            return (vec![], Keep);
        }
        let lower = typed.to_ascii_lowercase();
        let bare = match lower.as_str() {
            "it" => "its", "you" => "your", "let" => "lets", "who" => "whose",
            "thei" => return (vec![with_case(typed, "their")], Keep),
            "they" => return (vec![with_case(typed, "they're")], Keep),
            w => w,
        };
        let Some((contraction, choice)) = self.contraction(bare, key, history) else {
            return (vec![], Keep);
        };
        let mut words = vec![with_case(typed, bare), with_case(typed, contraction)];
        if choice != Keep {
            words.swap(0, 1);
        }
        if lower != bare {
            // The shorter word takes the middle slot. Leave one side
            // for the best ordinary completion, including learned pairs.
            words.truncate(1);
            return (words, Keep);
        }
        match bare {
            "their" => words.push(with_case(typed, "there")),
            "there" => words.push(with_case(typed, "their")),
            _ => {}
        }
        (words, choice)
    }

    /// A word here, as written (case aside), unless taken out of the suggestions.
    pub fn knows(&self, word: &str) -> bool {
        self.lex.knows(word) && !self.removed(word)
    }

    pub(crate) fn removed(&self, word: &str) -> bool {
        !self.user.removed.is_empty() && self.user.removed.contains(&spelling_key(word))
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
        ("itll", "it'll"), ("thatll", "that'll"), ("youd", "you'd"), ("theyd", "they'd"), ("hed", "he'd"),
        ("thatd", "that'd"), ("whod", "who'd"), ("wholl", "who'll"), ("whove", "who've"),
        ("wouldve", "would've"), ("couldve", "could've"), ("shouldve", "should've"), ("mustve", "must've"),
        ("mightve", "might've"), ("alot", "a lot"),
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
    pub sentence_start: bool,
    /// The editor supplied the current word, even if punctuation precedes it.
    pub has_context: bool,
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
        let near = para.split(|c: char| !crate::text::is_word_char(c)).filter(|w| w.chars().count() >= 3).map(spelling_key).collect();
        // An absent editor snapshot (suggest without context) isn't a new sentence.
        let has_context = before.ends_with(typed);
        let sentence_start = has_context && crate::text::starts_sentence(head);
        Context { prev, near, sentence_start, has_context }
    }
}

/// Personal counts live in the existing per-language word file. A single
/// occurrence is weak evidence. Repeated pairs outrank overall usage.
impl UserWords {
    /// Existing histories can contain a token as a word, a continuation
    /// or a lowercased context. Remove all three before indexing or export.
    pub(crate) fn sanitize(&mut self) {
        let mut blocked = HashSet::new();
        let mut safe = |word: &String, _: &mut u32| {
            if crate::text::secret(word) {
                blocked.insert(fold(word));
                return false;
            }
            true
        };
        self.words.retain(&mut safe);
        self.used.retain(&mut safe);
        for row in self.next.values_mut() {
            row.retain(&mut safe);
        }
        self.next.retain(|key, row| !row.is_empty() && !crate::text::secret(key)
            && key.chars().count() <= 40 && (blocked.is_empty() || !blocked.contains(&fold(key))));
        self.removed = self.removed.iter().filter(|w| !crate::text::secret(w)).map(|w| spelling_key(w)).collect();
    }

    fn uses(&self, word: &str) -> u32 {
        self.words.get(word).or_else(|| self.used.get(word)).copied().unwrap_or(0)
    }
}

/// Keep the apostrophes already in the editor when supplying a capital
/// or correcting a different letter in the same word.
fn preserve_quotes(typed: &str, word: &mut String) {
    if typed.contains(['’', '‘', 'ʼ']) && word.contains('\'') {
        let mut marks = typed.chars().filter(|c| matches!(c, '\'' | '’' | '‘' | 'ʼ'));
        *word = word.chars().map(|c| if c == '\'' { marks.next().unwrap_or(c) } else { c }).collect();
    }
}

struct History<'a> {
    user: &'a UserWords,
    after: HashMap<String, u32>,
}

impl<'a> History<'a> {
    fn new(user: &'a UserWords, key: &str) -> Self {
        let mut after = HashMap::new();
        // Existing word files can have both sentence and ordinary capitals.
        if let Some(row) = user.next.get(key) {
            for (word, &n) in row {
                let total = after.entry(spelling_key(word)).or_insert(0u32);
                *total = total.saturating_add(n);
            }
        }
        Self { user, after }
    }

    fn priority(&self, word: &str) -> (u32, u32) {
        let repeated = |n| if n >= ACCEPT { n } else { 0 };
        (repeated(self.after.get(&spelling_key(word)).copied().unwrap_or(0)), repeated(self.user.uses(word)))
    }
}

#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct Suggestions {
    /// Best first, each in the typed word's capitals.
    pub words: Vec<String>,
    /// What space will turn the typed word into, if anything.
    pub correction: Option<String>,
    /// The typed word is a word as it stands (in any of the languages).
    pub typed_known: bool,
    /// Show the ranked choices as-is, with the first in the middle.
    /// With autocorrect off it still takes a tap to accept it.
    pub prefer_first: bool,
}

/// Words that look like addresses, numbers or names with inner capitals
/// (iPhone) are left as typed.
fn leave_alone(typed: &str) -> bool {
    typed.chars().any(|c| c.is_ascii_digit() || "@/._#:".contains(c))
        || typed.chars().skip(1).any(|c| c.is_uppercase()) && !typed.chars().all(|c| !c.is_lowercase())
}

/// Written all in capitals (LTL, NATO): most often an abbreviation.
fn all_capitals(typed: &str) -> bool {
    typed.chars().filter(|c| c.is_uppercase()).count() >= 2 && !typed.chars().any(|c| c.is_lowercase())
}

/// The same letters, apart from accents, hyphens and apostrophes.
fn same_letters(a: &str, b: &str) -> bool {
    let bare = |w: &str| fold(w).replace(['-', '\'', '’'], "");
    bare(a) == bare(b)
}

/// `others` are the other languages typed in: a word known in any of
/// them is never corrected.
pub fn suggest(lang: &Lang, others: &[&Lang], typed: &str, keys: &Neighbours, autocorrect: bool) -> Suggestions {
    suggest_in(lang, others, typed, &Context::default(), keys, autocorrect)
}

/// With no repeated choice, fall back to the sentence list, a single
/// previous occurrence and words in the paragraph.
const AFTER_MINE: f32 = 2.0;
const AFTER_USUAL: f32 = 1.2;
const IN_PARAGRAPH: f32 = 1.0;
const CONTEXT_MAX: f32 = 2.5;
/// The order shown, tuned on the benchmark's `shown` and `half`.
const SHOW_EDIT: f32 = 4.5;
const SHOW_FIRST: f32 = 2.5;
const SHOW_COMPLETION: f32 = 0.8;

fn context_bonus(lang: &Lang, ctx: &Context, history: &History, key: &str, word: &str) -> f32 {
    let lower = spelling_key(word);
    let mut b: f32 = 0.0;
    if history.after.contains_key(&lower) {
        b += AFTER_MINE;
    } else if lang.following(key).is_some_and(|n| n.iter().any(|w| spelling_key(w) == lower)) {
        b += AFTER_USUAL;
    }
    if ctx.near.contains(&lower) {
        b += IN_PARAGRAPH;
    }
    b.min(CONTEXT_MAX)
}

/// The words the context offers that go on from `typed` ("Kat" after
/// "schwarze": Kater, typed there before), as the lists spell them.
fn context_words<'a>(lang: &'a Lang, ctx: &Context, key: &str, typed: &str) -> Vec<&'a crate::words::Entry> {
    let t = fold(typed);
    let mut out: Vec<&crate::words::Entry> = Vec::new();
    let after = lang.user.next.get(key).into_iter().flat_map(|n| n.keys()).chain(lang.following(key).into_iter().flatten());
    for w in after.chain(ctx.near.iter()) {
        let f = fold(w);
        if f.len() <= t.len() || !f.starts_with(&t) {
            continue;
        }
        let lower = spelling_key(w);
        if let Some(e) = lang.lex.same_folded(w).find(|e| spelling_key(&e.word) == lower)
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
        0 => return Suggestions::default(),
        1..=2 => 1.0,
        3..=4 => 1.3,
        _ => 2.0,
    };
    let own = own_logf(lang, typed);
    let max = if editing && own.is_some() { 1.0 } else { max };
    // How common the word is, as typed, in the other languages typed in.
    let other = others.iter().filter_map(|o| own_logf(o, typed)).reduce(f32::max);
    let plural = own.is_none() && !lang.removed(typed) && lang.regular_plural(typed);
    let exact = own.is_none() && !lang.removed(typed) && lang.lex.exact_only(typed);
    let typed_known = own.is_some() || plural || exact || others.iter().any(|o| o.knows(typed));
    let key = if ctx.sentence_start { "\n".to_string() } else { spelling_key(&ctx.prev) };
    let history = History::new(&lang.user, &key);
    let mut scored: Vec<Scored> = lang
        .lex
        .search(typed, max, if editing { 0 } else { 4 }, keys)
        .into_iter()
        .map(|c| {
            let e = &lang.lex.entries[c.id as usize];
            // Each edit past the first counts far more: one slip from a rarer word beats
            // two from a very common one ("foood" → food, not for; "κάτιι" → κάτι, not και).
            let score = e.logf - EDIT_WEIGHT * c.cost - FAR_WEIGHT * (c.cost - 1.0).max(0.0) - if c.completion { COMPLETION_PENALTY } else { 0.0 };
            Scored { score, logf: e.logf, cost: c.cost, whole_cost: c.whole_cost, completion: c.completion, word: &e.word }
        })
        .filter(|c| !lang.removed(c.word))
        .collect();
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    // The order shown: slips count more than for corrections, and more
    // again in the first letter, so a word being typed meets its own
    // endings before a common word a slip or two away ("rete": retenir,
    // not tête).
    let first = fold(typed).chars().next();
    // Exact prefixes get a separate personal order. A frequent but unrelated
    // word a slip away cannot jump ahead just because it was used often.
    let priority = |word: &str, cost: f32| if !editing && cost == 0.0 { history.priority(word) } else { (0, 0) };
    let bonus = |word: &str| context_bonus(lang, ctx, &history, &key, word);
    let mut ranked: Vec<_> = scored
        .iter()
        .map(|c| {
            let folded = fold(c.word);
            let position = match &request {
                Request::Editing { left, right } => tap_bonus(left, right, &folded),
                Request::Typing { .. } if folded.chars().next() != first => -SHOW_FIRST,
                _ => 0.0,
            };
            let shown = c.logf - SHOW_EDIT * c.cost - FAR_WEIGHT * (c.cost - 1.0).max(0.0) - if c.completion { SHOW_COMPLETION } else { 0.0 } + position;
            (priority(c.word, c.cost), shown + bonus(c.word), c.word)
        })
        .collect();
    if !editing {
        for e in context_words(lang, ctx, &key, typed) {
            if !lang.removed(&e.word) && !ranked.iter().any(|(_, _, w)| *w == &*e.word) {
                ranked.push((history.priority(&e.word), e.logf - SHOW_COMPLETION + bonus(&e.word), &e.word));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)).then_with(|| a.2.cmp(b.2)));
    // A fix taken back (backspace after it) teaches the word as typed: trusted from then on.
    let literal_only = lang.literal_only(typed);
    // Learning a noun in its dictionary capitals must not teach its
    // lowercase spelling. A literal lowercase pick gets its own count.
    let taught = !literal_only && (lang.user.uses(typed) >= ACCEPT ||
        (!lang.user.used.is_empty() || !lang.user.words.is_empty()) &&
        lang.learned_spelling(typed).is_some_and(|w| lang.user.uses(w) >= ACCEPT &&
            (!w.starts_with(char::is_uppercase) || typed.starts_with(char::is_uppercase))));
    let (mut words, choice) = lang.english_choices(ctx, &key, typed, &history);
    let prefer_first = literal_only || choice != Choice::Keep;
    let keep_typed = !words.is_empty() && choice != Choice::Correct;
    let preferred = words.first().filter(|_| choice == Choice::Correct).cloned();
    let fix = preferred.or_else(|| {
        lang.fixes.get(&spelling_key(typed)).filter(|f| !taught && !lang.removed(f)).map(|f| with_case(typed, f))
    }).or_else(|| {
        // If the best match drops both final s's, keep the one that
        // makes a regular plural, even when only the stem is listed.
        if !lang.english || typed_known || taught || leave_alone(typed) {
            return None;
        }
        let plural = typed.strip_suffix(['s', 'S'])?;
        let stem = plural.strip_suffix(['s', 'S'])?;
        // A spelling-only stem cannot appear among the ranked matches.
        let matches = scored.first().is_some_and(|c| c.word.eq_ignore_ascii_case(stem)) || lang.lex.exact_only(stem);
        (matches && lang.regular_plural(plural) && !lang.removed(plural))
            .then(|| plural.to_string())
    });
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
    if words.is_empty() {
        words.extend(fix.iter().cloned());
    }
    for (_, _, word) in &ranked {
        if words.len() == 4 {
            break;
        }
        let mut w = with_case(typed, word);
        if lang.english && ctx.has_context && matches!(typed, "i" | "I") {
            lang.restore_apostrophe(&mut w, &key, &history);
        }
        let spelling = spelling_key(&w);
        if !words.iter().any(|x| spelling_key(x) == spelling) {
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
        // A dictionary capital can be the whole fix ("haus" → "Haus").
        // Still hide the original spelling, including apostrophe variants.
        let literal = spelling_key(typed);
        let lower = typed.starts_with(char::is_lowercase);
        let mut seen = HashSet::new();
        words.retain(|w| {
            let key = spelling_key(w);
            (key != literal || lower && w.starts_with(char::is_uppercase)) && seen.insert(key)
        });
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
    // Regular fixes respect learned spellings. A contextual choice only
    // applies here, regardless of how often another spelling was used elsewhere.
    let correction = if !autocorrect || keep_typed || leave_alone(typed) {
        None
    } else if let Some(f) = fix {
        Some(f).filter(|f| f != typed)
    } else if taught || plural || exact || lang.english && typed.ends_with(['\'', '’', '‘', 'ʼ']) {
        None
    } else if !lang.english && run_together && joined.is_some() {
        joined.as_ref().map(|j| j.word.clone())
    } else {
        // A word written with a hyphen or an apostrophe is put in for one typed
        // without only when the marks are all that differ ("donnezmoi", "jai"):
        // "épervier" stays, though "l'épervier" is one letter away.
        let marks = |w: &str| w.contains(['-', '\'', '’']);
        let bare = |w: &str| fold(w).replace(['-', '\''], "");
        let mut fixable: Vec<Scored> = if marks(typed) {
            scored.clone()
        } else {
            let t = fold(typed);
            scored.iter().filter(|c| !marks(c.word) || bare(c.word) == t).cloned().collect()
        };
        // A typo can match two forms of the same word equally closely.
        // In "faigué" the explicit é rules out "fatigue" as a rival of
        // "fatigué". Keep the ordinary confidence check against other words.
        if !typed_known && !typed.is_ascii() && let Some(top) = fixable.first()
            && !top.completion && !keeps_marks(typed, top.word, false)
        {
            let bare = fold(top.word);
            let cost = top.cost;
            let same = |c: &Scored| !c.completion && c.cost == cost && fold(c.word) == bare;
            if fixable.iter().any(|c| same(c) && keeps_marks(typed, c.word, false)) {
                fixable.retain(|c| !same(c) || keeps_marks(typed, c.word, false));
            }
        }
        let mid_word = scored.first().is_some_and(|c| c.completion && c.word.chars().count() >= n + 2);
        // A rare entry in a second dictionary shouldn't bypass the
        // active language's confidence check. Common ones stay protected.
        if own.is_none() && other.is_none_or(|f| f <= COMMON) && n >= 3 && !mid_word
            && !joined.as_ref().is_some_and(|j| j.sure)
        {
            rank_repairs(typed, n, keys, &mut fixable);
        }
        let usual = if ctx.has_context && !ctx.sentence_start {
            lang.following(&key).and_then(|row| row.first()).map(String::as_str)
        } else { None };
        let single = correct(typed, n, own, other, &fixable, &history, usual, lang.english);
        let result = match &joined {
            // The English list is spelling-checked. A tempting split
            // of a real word can stay in the bar.
            Some(_) if lang.english && own.is_some() => single,
            // A productive prefix or suffix can invent a compound. Prefer
            // a close single-word repair that already passed the confidence
            // check, unless the compound itself is listed or learned.
            Some(j) if lang.english && j.word.contains('-') && !lang.knows(&j.word)
                && single.as_deref().is_some_and(|word| close_spelling(word, &fixable)) => single,
            // A close call between single words isn't evidence for a split.
            // Keep a known pair with just a missing separator eligible.
            Some(j) if j.sure && !mid_word && (best.is_none_or(|b| j.score >= b + JOIN_MARGIN)
                || single.is_none() && (best.is_some_and(|b| j.score > b - JOIN_MARGIN)
                    || same_letters(typed, &j.word.replace(' ', "")))) => Some(j.word.clone()),
            // Two words far likelier, though not sure enough to put in: left as typed
            // ("quilfait" isn't "quittait"), the two words first in the bar.
            Some(j) if best.is_some_and(|b| j.score >= b + JOIN_MARGIN) => None,
            _ => single,
        };
        // A second language can recognize the input even when English
        // will correct it. In that case a side slot is still available.
        let english_repair = lang.english && own.is_none() && result.is_some();
        if (!typed_known || english_repair) && n >= 3 && (result.is_some() || n <= 4)
            && !words.iter().any(|w| w.contains(' '))
            && let Some(chosen) = result.as_ref().or_else(|| words.first())
            && !chosen.contains(' ')
        {
            let middle = spelling_key(chosen);
            if !mid_word {
                offer_alternative(typed, n, &middle, &fixable, &mut words, bonus);
            }
            if english_repair && n >= 5 {
                offer_missing_letter(typed, n, &middle, &mut words);
            }
        }
        result
    };
    // Check the actual replacement, including joined words and rare-word fixes.
    let mut correction = correction;
    if !typed.is_ascii() {
        for word in words.iter_mut().chain(correction.iter_mut()) {
            preserve_quotes(typed, word);
        }
    }
    let correction = correction.filter(|f| f != typed && (!all_capitals(typed) || same_letters(typed, f)) && keeps_marks(typed, f, typed_known));
    Suggestions { words, correction, typed_known, prefer_first }
}

/// Keep explicit marks in place in a known word. In a typo, repairing a
/// missed, swapped or doubled letter can move the marked letter with it.
fn keeps_marks(typed: &str, replacement: &str, known: bool) -> bool {
    if typed.is_ascii() {
        return true;
    }
    fn marks(word: &str) -> impl Iterator<Item = (usize, char, char)> + '_ {
        use unicode_normalization::char::is_combining_mark;
        let mut index = 0;
        let mut base = ' ';
        word.nfd().flat_map(char::to_lowercase).filter_map(move |c| {
            if is_combining_mark(c) {
                return Some((index, base, c));
            }
            if c.is_alphabetic() {
                index += 1;
                base = c;
            }
            None
        })
    }
    if known || same_letters(typed, replacement) {
        let mut proposed = marks(replacement);
        marks(typed).all(|mark| proposed.any(|other| other == mark))
    } else {
        marks(typed).all(|(_, base, mark)| marks(replacement).any(|(_, b, m)| b == base && m == mark))
    }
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
                && w.chars().count() >= 2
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
                let sure = follows(lang, x, y) && *la > very_common && *lb > very_common && typed.chars().count() >= 4;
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
            let sure = follows(lang, x, &y) && *la > very_common && lb > very_common && typed.chars().count() >= 5;
            keep(format!("{x} {y}"), la + lb - EDIT_WEIGHT * SPACE_SLIP, sure);
        }
    }
    best
}

fn follows(lang: &Lang, first: &str, second: &str) -> bool {
    let key = spelling_key(first);
    let lower = spelling_key(second);
    lang.following(&key).is_some_and(|n| n.iter().any(|w| spelling_key(w) == lower))
        || lang.user.next.get(&key).is_some_and(|n| n.keys().any(|w| spelling_key(w) == lower))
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
            let Some(next) = lang.following(&spelling_key(&first.word)) else { continue };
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
    let mut found: Vec<_> = lang
        .lex
        .search(typed, 0.0, 2000, keys)
        .into_iter()
        .map(|c| &lang.lex.entries[c.id as usize])
        .filter(|e| !lang.removed(&e.word))
        .filter(|e| {
            let f = crate::words::fold(&e.word);
            f.ends_with(&tail) && f.chars().count() >= min
        })
        .map(|e| (lang.user.uses(&e.word).max(1), e.logf, &*e.word))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
    let mut out: Vec<String> = Vec::new();
    if is_word(lang, &whole) {
        out.push(whole.clone());
    }
    for (_, _, w) in found {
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
    whole_cost: f32,
    completion: bool,
    word: &'a str,
}

fn close_spelling(word: &str, scored: &[Scored]) -> bool {
    let key = spelling_key(word);
    scored.iter().any(|c| !c.completion && c.whole_cost <= SWAP &&
        c.word.chars().all(char::is_alphabetic) && spelling_key(c.word) == key)
}

// The caller has checked that the candidate is one letter longer.
// Space rewards only interior or initial omissions. The bar can also
// offer the last letter of an unfinished word.
fn fills_gap(typed: &str, candidate: &str, allow_ending: bool) -> bool {
    if !candidate.chars().all(char::is_alphabetic) {
        return false;
    }
    let mut letters = candidate.chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|x| letters.any(|y| x == y))
        && (allow_ending || letters.next().is_none())
}

// Space can prefer a single repair that keeps the letters: restore a
// missing letter before the end, undo a swap or collapse a doubled tap.
// Never use the bonus to displace a match missing just its accents or mark.
fn rank_repairs(typed: &str, n: usize, keys: &Neighbours, scored: &mut [Scored]) {
    if scored.iter().any(|c| c.whole_cost <= JOIN_COST) {
        return;
    }
    // A swap and one extra key can give the same input. Don't turn a
    // close call between those readings into an automatic replacement.
    let extra = scored.iter().find(|c| c.whole_cost == 1.0 && c.word.chars().count() + 1 == n).map(|c| c.score);
    let mut changed = false;
    let mut simple = f32::NEG_INFINITY;
    for c in scored.iter_mut().filter(|c| c.whole_cost <= 1.0) {
        let len = c.word.chars().count();
        let inserted = len == n + 1 && fills_gap(typed, c.word, false);
        let swap = c.whole_cost == SWAP && extra.is_none_or(|score| (score - c.score).abs() >= CLEAR);
        let repeated = c.whole_cost == DOUBLED && len + 1 == n;
        if inserted || swap || repeated {
            c.score += REPAIR_BONUS;
            changed = true;
        }
        if inserted || c.whole_cost <= SWAP {
            simple = simple.max(c.score);
        }
    }
    // A cheap fuzzy prefix can hide a second edit ("msyo" matches the
    // start of "mayor"). Charge for the ending against a credible single
    // edit ("mayo"). Leave isolated two-error repairs available.
    for c in scored.iter_mut().filter(|c| c.completion && c.whole_cost > 1.0 && c.word.chars().count() == n + 1) {
        let outside = c.whole_cost > edit_limit(n);
        let overlap = if outside { REPAIR_BONUS + CLEAR } else { CLEAR };
        if simple.is_finite() && (outside && n <= 4 || c.score <= simple + overlap) {
            c.score = c.logf - EDIT_WEIGHT * c.whole_cost - FAR_WEIGHT * (c.whole_cost - 1.0);
            c.cost = c.whole_cost;
            c.completion = false;
            changed = true;
        }
    }
    // A stray tap next to either surrounding key is easier to explain
    // than one elsewhere. Require a competing single repair first.
    // For longer words, do not let this penalty alone turn an uncertain
    // deletion into an automatic substitution.
    if extra.is_some_and(|score| score > simple || n <= 4) && simple.is_finite() {
        for c in scored.iter_mut().filter(|c| c.whole_cost == 1.0 && c.word.chars().count() + 1 == n) {
            if c.score <= simple + REPAIR_BONUS && detached_tap(typed, c.word, keys) {
                c.score -= CLEAR;
                changed = true;
            }
        }
    }
    if changed {
        scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
}

fn detached_tap(typed: &str, word: &str, keys: &Neighbours) -> bool {
    let mut input = typed.chars().flat_map(char::to_lowercase).peekable();
    let mut target = word.chars().flat_map(char::to_lowercase).peekable();
    let mut prev = None;
    while let Some(c) = input.next() {
        if target.peek() != Some(&c) {
            return !prev.is_some_and(|p| keys.near(p, c)) && !input.peek().is_some_and(|p| keys.near(*p, c))
                && input.eq(target);
        }
        prev = target.next();
    }
    false
}

// Android reserves one cell for the literal and one for the middle choice.
// Give the remaining cell to a plausible full spelling, including a
// competing ending after a slip. This never changes the Space decision.
fn offer_alternative(
    typed: &str, n: usize, chosen: &str, scored: &[Scored], words: &mut Vec<String>,
    bonus: impl Fn(&str) -> f32,
) {
    // Keep an existing close ending in reach while the word is growing.
    if let Some(side) = words.iter().find(|w| spelling_key(w) != chosen) {
        let other = spelling_key(side);
        if other.strip_prefix(chosen).is_some_and(|s| s.chars().count() == 1)
            || other.chars().count() == n + 1 && (n >= 5 || chosen.chars().count() == n + 1)
        {
            return;
        }
    }
    // After collapsing a doubled key, a one-letter ending of that same
    // word is a useful alternative to the shorter automatic correction.
    if n >= 5 && chosen.chars().count() + 1 == n
        && scored.iter().any(|c| c.whole_cost == DOUBLED && spelling_key(c.word) == chosen)
        && let Some(index) = words.iter().position(|w|
            spelling_key(w).strip_prefix(chosen).is_some_and(|s| s.chars().count() == 1))
    {
        let at = usize::from(spelling_key(&words[0]) == chosen);
        words[at..=index].rotate_right(1);
        return;
    }
    let mut best = None;
    let mut highest = f32::NEG_INFINITY;
    for c in scored.iter().filter(|c| c.whole_cost <= edit_limit(n)) {
        // Even an ending with a waived edit cost cannot beat this.
        if c.score + CONTEXT_MAX <= highest {
            continue;
        }
        let spelling = spelling_key(c.word);
        if spelling == chosen {
            continue;
        }
        let ending = spelling.strip_prefix(chosen).is_some_and(|s| s.chars().count() == 1);
        let cost = if ending { c.cost } else { c.whole_cost };
        let score = c.score - SHOW_EDIT * (cost - c.cost) - (SHOW_EDIT - EDIT_WEIGHT) * cost;
        if score + CONTEXT_MAX <= highest {
            continue;
        }
        let score = score + bonus(c.word);
        if score > highest && keeps_marks(typed, c.word, false) {
            best = Some(c.word);
            highest = score;
        }
    }
    if let Some(other) = best {
        let other = with_case(typed, other);
        let at = usize::from(words.first().is_some_and(|w| spelling_key(w) == chosen));
        if words.get(at) != Some(&other) {
            words.retain(|w| w != &other);
            words.insert(at, other);
            words.truncate(4);
        }
    }
}

// Promote an existing candidate into the first free slot. Keep a
// shorter exact prefix or a spelling that needs only punctuation.
fn offer_missing_letter(typed: &str, n: usize, chosen: &str, words: &mut [String]) {
    let Some(at) = words.iter().position(|w| spelling_key(w) != chosen) else { return };
    let side = &words[at];
    if same_letters(typed, side) || spelling_key(typed).starts_with(&spelling_key(side)) {
        return;
    }
    if let Some(offset) = words[at..].iter().position(|w|
        w.chars().count() == n + 1 && spelling_key(w) != chosen && fills_gap(typed, w, true))
    {
        words[at..=at + offset].rotate_right(1);
    }
}

fn edit_limit(n: usize) -> f32 {
    match n {
        0..=2 => JOIN_COST,
        3..=4 => 1.0,
        5..=7 => 1.6,
        _ => 2.0,
    }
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

// Language detection sees the original keystrokes, even after a fix or
// an undo. Count a missing apostrophe in both the one- and two-word checks.
fn detection_logf(lang: &Lang, word: &str) -> Option<f32> {
    own_logf(lang, word).or_else(|| own_logf(lang, lang.fixes.get(&word.to_lowercase())?))
}

/// How likely these words are in this language, summed (a missing word
/// counts as rarer than any in the lists).
pub fn fit(lang: &Lang, words: &[String]) -> f32 {
    words.iter().map(|w| detection_logf(lang, w).unwrap_or(-12.0)).sum()
}

/// Among the language's 3000 commonest words, as written (case aside).
pub fn very_common(lang: &Lang, word: &str) -> bool {
    own_logf(lang, word).is_some_and(|f| f > -(3_000f32).ln())
}

/// Among the language's 30000 commonest words (case aside): a word of the
/// lists' core. Spelling-only entries carry no language evidence.
pub fn listed(lang: &Lang, word: &str) -> bool {
    detection_logf(lang, word).is_some_and(|f| f > -(30_000f32).ln())
}

/// Whether `w` is a word here, as written (case aside).
pub fn is_word(lang: &Lang, w: &str) -> bool {
    lang.knows(w)
}

/// How common the typed word is here as written (case aside), if it's a word.
fn own_logf(lang: &Lang, typed: &str) -> Option<f32> {
    if lang.removed(typed) {
        return None;
    }
    let lower = spelling_key(typed);
    lang.lex.same_folded(typed).filter(|e| spelling_key(&e.word) == lower).map(|e| e.logf).reduce(f32::max)
}

/// `other`: how common the word is, as typed, in another language typed
/// in. A word common there ("the" while on French) changes only to a
/// spelling about as common here or more ("deja" → déjà, though "deja"
/// is Spanish too).
fn correct(typed: &str, n: usize, own: Option<f32>, other: Option<f32>, scored: &[Scored], history: &History, usual: Option<&str>, english: bool) -> Option<String> {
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
            let lower = spelling_key(typed);
            let near = scored.iter().filter(|c| !c.completion && c.cost <= 0.3).max_by(|a, b| a.logf.partial_cmp(&b.logf).unwrap_or(std::cmp::Ordering::Equal))?;
            let only_capitals = spelling_key(near.word) == lower && near.word.chars().any(char::is_uppercase) && !scored.iter().any(|c| c.word == lower);
            if only_capitals {
                if english && blocked(near.logf) {
                    return None;
                }
                return pick(near.word);
            }
            if blocked(near.logf) {
                return None;
            }
            if near.logf >= own + MUCH_COMMONER {
                return pick(near.word);
            }
            // English excludes misspellings from its ranked list.
            if english { return None; }
            // Elsewhere the frequency list can include a common typo.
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
            let limit = edit_limit(n);
            // Use what the owner keeps (including accepted corrections) to
            // choose between equally close fixes. Never make a more distant
            // edit, interrupt a completion or change a known word for this.
            let mut preferred = best;
            let mut priority = (0, 0);
            let close = !elsewhere && !best.completion && best.cost <= limit.min(1.0);
            if close && (other.is_none() || usual.is_some()) {
                for c in scored.iter().filter(|c| !c.completion && c.cost == best.cost) {
                    let weight = history.priority(c.word);
                    // Only a repeated pair can cross the usual confidence
                    // margin. An unrelated word count can break a tie.
                    if weight > priority && (weight.0 > 0 || best.score - c.score < CLEAR) {
                        preferred = c;
                        priority = weight;
                    }
                }
            }
            // A strong previous-word match can settle a close tie without
            // personal history. Compare like edits, including substitutions
            // on either side of the boundary between neighbouring keys.
            let context = usual.filter(|_| close && priority == (0, 0) && best.cost > JOIN_COST).and_then(|word| {
                let expected = spelling_key(word);
                scored.iter().take_while(|c| best.score - c.score <= AFTER_USUAL).find(|c| {
                    let substitution = best.cost == SLIP && c.cost == 1.0 && c.word.chars().count() == n;
                    !c.completion && (c.cost == best.cost || substitution) && spelling_key(c.word) == expected
                })
            });
            if let Some(c) = context {
                preferred = c;
            }
            // A personal lead settles equal edits in either dictionary order.
            // Keep the original confidence margin against other edits.
            let margin = if best.cost > 1.6 { FAR_CLEAR } else { CLEAR };
            let lower = preferred.word.to_lowercase();
            for c in scored.iter().take_while(|c| preferred.score - c.score < margin) {
                if c.completion && (best.whole_cost <= JOIN_COST || c.word.chars().count() != n + 1 || c.whole_cost > limit)
                    || c.cost > limit || c.word.to_lowercase() == lower {
                    continue;
                }
                let rival = if c.cost == best.cost {
                    context.is_none() && (priority == (0, 0) || history.priority(c.word) >= priority)
                } else {
                    best.score - c.score < margin
                };
                if rival {
                    return None;
                }
            }
            if preferred.cost <= limit { pick(preferred.word) } else { None }
        }
    }
}

/// Drops `word` from the owner's words, and from what followed other words.
pub fn forget(user: &mut UserWords, word: &str) -> bool {
    let lower = spelling_key(word);
    forget_matching(user, word, |w| spelling_key(w) == lower)
}

fn forget_matching(user: &mut UserWords, word: &str, matches: impl Fn(&str) -> bool) -> bool {
    let before = user.words.len() + user.used.len();
    user.words.retain(|w, _| !matches(w));
    user.used.retain(|w, _| !matches(w));
    let mut changed = user.next.remove(&spelling_key(word)).is_some();
    if !user.exact_context {
        changed |= user.next.remove(&fold(word)).is_some();
    }
    for next in user.next.values_mut() {
        let n = next.len();
        next.retain(|w, _| !matches(w));
        changed |= next.len() != n;
    }
    user.next.retain(|_, n| !n.is_empty());
    changed || user.words.len() + user.used.len() != before
}

/// Forget a personal suggestion, including the lower-case spelling behind
/// a capitalised prediction at the start of a sentence.
pub fn remove(lang: &mut Lang, code: &str, word: &str) -> bool {
    if word.is_empty() || crate::text::secret(word) || lang.lex.dictionary_word(word) {
        return false;
    }
    let lower = spelling_key(word);
    let matches = |w: &str| if w.is_ascii() { w.eq_ignore_ascii_case(&lower) } else { spelling_key(w) == lower };
    // Some built-in predictions are absent from the ranked word list.
    let predictions = lang.fixes.values().chain(lang.next.values().flatten());
    if starters(code).split_whitespace().chain(predictions.map(String::as_str)).any(matches) {
        return false;
    }
    forget_matching(&mut lang.user, word, matches);
    lang.user.removed.insert(lower);
    lang.index_personal();
    true
}

/// A word the owner kept. `strong` when they undid a correction to keep
/// it, or picked it as typed: trusted at once (and back in the
/// suggestions if it was taken out).
pub fn learn(lang: &mut Lang, prev: &str, word: &str, strong: bool) {
    // Space and a tap can both accept a missing-space repair. Check
    // the entire replacement before learning any part of it.
    if word.chars().count() > 40 || crate::text::secret(word) {
        return;
    }
    let mut previous = prev;
    for part in word.split_whitespace() {
        learn_word(lang, previous, part, strong);
        previous = part;
    }
}

fn learn_word(lang: &mut Lang, prev: &str, word: &str, strong: bool) {
    if lang.literal_only(word) || !word.chars().any(|c| c.is_alphabetic()) {
        return;
    }
    let lower = spelling_key(word);
    if lang.user.removed.contains(&lower) {
        if !strong {
            return;
        }
        lang.user.removed.remove(&lower);
    }
    // Count a capital supplied by the start of a sentence under the same
    // spelling as the rest of the owner's uses, including learned words.
    let found = lang.learned_spelling(word);
    let is_new = found.is_none() && !lang.lex.exact_only(word);
    let deliberate_lower = strong && word.starts_with(char::is_lowercase) &&
        found.is_some_and(|w| w.starts_with(char::is_uppercase));
    let spelling = if deliberate_lower { word } else { found.unwrap_or(word) }.to_string();
    let is_new = is_new || lang.user.words.contains_key(&spelling);
    let counts = if is_new { &mut lang.user.words } else { &mut lang.user.used };
    let n = counts.entry(spelling.clone()).or_default();
    *n = n.saturating_add(1).max(if strong { ACCEPT } else { 1 });
    if *n >= ACCEPT {
        lang.lex.remember(&spelling, *n);
    }
    if lang.user.used.len() > USED_MAX {
        trim_counts(&mut lang.user.used, USED_KEEP);
        lang.index_personal();
    }
    if !prev.is_empty() && prev.chars().count() <= 40 && !crate::text::secret(prev) {
        let next = lang.user.next.entry(spelling_key(prev)).or_default();
        let n = next.entry(word.to_string()).or_default();
        *n = n.saturating_add(1);
        if next.len() > 64 {
            trim_counts(next, 48);
        }
    }
}

fn trim_counts(counts: &mut HashMap<String, u32>, keep: usize) {
    let mut pairs: Vec<_> = counts.drain().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts.extend(pairs.into_iter().take(keep));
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
    if crate::text::secret(prev) {
        return vec![];
    }
    let key = spelling_key(prev);
    let history = History::new(&lang.user, &key);
    // Preserve the sentence list order for ties with no personal evidence.
    let mut out: Vec<String> = if prev == "\n" {
        starters(code).split_whitespace().map(String::from).collect()
    } else {
        lang.following(&key).cloned().unwrap_or_default()
    };
    if let Some(row) = lang.user.next.get(&key) {
        let mut mine: Vec<_> = row.keys().cloned().collect();
        mine.sort_by(|a, b| row[b].cmp(&row[a]).then(a.cmp(b)));
        out.extend(mine);
    }
    out.sort_by_cached_key(|w| std::cmp::Reverse(history.priority(w)));
    let mut seen = std::collections::HashSet::new();
    if lang.english {
        for w in &mut out {
            if w.eq_ignore_ascii_case("id") {
                w.make_ascii_uppercase();
            } else {
                lang.restore_apostrophe(w, &key, &history);
            }
        }
    }
    // Older keyboards stored a split as a single learned word.
    out.retain(|w| !w.contains(char::is_whitespace) && !lang.literal_only(w) && !lang.removed(w) && seen.insert(spelling_key(w)));
    out.truncate(3);
    out
}

/// Reads data/next/<lang>.txt (`previous \t next next…`).
pub fn parse_next(text: &str) -> HashMap<String, Vec<String>> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(prev, next)| (spelling_key(prev), next.split_whitespace().map(String::from).collect()))
        .collect()
}
