//! Grammar symbols for a word tapped inside a sentence. Unlike a review
//! heading, the neighbours and the resolved headword are known here.
use crate::{Card, Engine, ScreenWord, home::home_grammar, learn::StripWord, text::dictionary_form};

/// Pronouns and "ne" that can stand between "en" and its participle
/// ("en se levant", "en n'y pensant pas").
const BETWEEN: [&str; 18] = [
    "ne", "n", "me", "m", "te", "t", "se", "s", "le", "la", "l", "les", "lui", "leur", "nous", "vous", "y", "en",
];

/// A token's parts: an elision can stay attached ("s’en", "l’ouvrant").
fn parts(text: &str) -> Vec<String> {
    text.to_lowercase().split(['\'', '’']).filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

/// "en entrant" as one unit, with UTF-16 offsets in the line.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct GerundPhrase {
    pub text: String,
    pub start: u32,
    pub en: String,
    pub en_start: u32,
    pub verb: String,
    pub verb_start: u32,
}

/// The phrase's English, from what each half means in this sentence. Empty
/// when they don't join ("en courant" is just "running").
#[uniffi::export]
pub fn gerund_gloss(en: String, verb: String) -> String {
    let en = en.trim().to_lowercase();
    let verb = verb.trim();
    let doing = verb.split_whitespace().next().is_some_and(|w| w.len() > 4 && w.ends_with("ing"));
    if doing && matches!(en.as_str(), "while" | "by" | "when" | "upon" | "on" | "through" | "without") {
        format!("{en} {verb}")
    } else {
        String::new()
    }
}

/// Where a form stands as a word of its own: "en" in "Il entend en entrant"
/// is not the start of "entend". Falls back to any match, for writing
/// without spaces. UTF-16, or -1.
#[uniffi::export]
pub fn form_start(line: String, form: String) -> i32 {
    if form.is_empty() {
        return -1;
    }
    let chars: Vec<char> = line.chars().collect();
    let want: Vec<char> = form.chars().collect();
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase())
        || matches!((a, b), ('\'', '’') | ('’', '\''));
    let found = || (0..(chars.len() + 1).saturating_sub(want.len()))
        .filter(|&i| want.iter().zip(&chars[i..]).all(|(a, b)| same(*a, *b)));
    let letter = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let alone = |&i: &usize| !(i > 0 && letter(chars.get(i - 1))) && !letter(chars.get(i + want.len()));
    found().find(alone).or_else(|| found().next())
        .map_or(-1, |i| chars[..i].iter().map(|c| c.len_utf16() as i32).sum())
}

#[uniffi::export]
impl Engine {
    /// Every gerund in the line, so a tap on either half can show the whole.
    pub fn sentence_gerunds(&self, lang: String, line: String) -> Vec<GerundPhrase> {
        if lang != "fr" {
            return Vec::new();
        }
        let tokens = self.learn.tokens(&lang, &line);
        let mut starts = Vec::with_capacity(tokens.len());
        let mut at = 0;
        for t in &tokens {
            starts.push(at);
            at += t.text.encode_utf16().count() as u32;
        }
        (0..tokens.len()).filter_map(|i| {
            let verb = gerund_verb(&tokens, i, |v| self.participle(v))?;
            Some(GerundPhrase {
                text: tokens[i..=verb].iter().map(|t| t.text.as_str()).collect(),
                start: starts[i],
                en: tokens[i].text.clone(),
                en_start: starts[i],
                verb: tokens[verb].text.clone(),
                verb_start: starts[verb],
            })
        }).collect()
    }

    /// Grammar for a card that shows its sentence. The form in the line
    /// decides ("retire" is the present, not the infinitive). What belongs to
    /// the word itself, such as gender or transitivity, comes from the heading.
    pub fn prompt_grammar(&self, lang: String, line: String, form: String, word: String, heading: Vec<String>) -> Vec<String> {
        let Ok(start) = u32::try_from(form_start(line.clone(), form.clone())) else { return heading };
        let same = form.to_lowercase() == word.to_lowercase();
        let mut labels = self.sentence_grammar(lang, line, start, word);
        if labels.is_empty() && same {
            return heading;
        }
        const GENDER: [&str; 3] = ["masculine", "feminine", "neuter"];
        let gendered = labels.iter().any(|l| GENDER.contains(&l.as_str()));
        for label in heading {
            let own = matches!(label.as_str(), "transitive" | "intransitive" | "reflexive" | "noun")
                || GENDER.contains(&label.as_str()) && !gendered;
            if own && !labels.contains(&label) {
                labels.push(label);
            }
        }
        labels
    }

    /// `start` is the word's UTF-16 offset in the line. `head` is the
    /// dictionary word the sentence lookup settled on, or "" while unknown.
    /// Empty when the sentence can't decide between two readings.
    pub fn sentence_grammar(&self, lang: String, line: String, start: u32, head: String) -> Vec<String> {
        let tokens = self.learn.tokens(&lang, &line);
        let mut at = 0;
        let Some(i) = tokens.iter().position(|t| {
            let here = at;
            at += t.text.encode_utf16().count() as u32;
            here == start && t.word
        }) else { return Vec::new() };
        if lang == "fr" && gerund(&tokens, i, |v| self.participle(v)) {
            return vec!["gerund".into()];
        }
        // Asking for the headword would return its own entry, without the form.
        self.learn.card(&lang, &tokens[i].text, "").map(|c| labels(&lang, &tokens[i].text, &head, c)).unwrap_or_default()
    }
}

impl Engine {
    fn participle(&self, verb: &str) -> bool {
        self.learn.card("fr", verb, "").is_some_and(|card| {
            card.meanings.iter().filter_map(|m| dictionary_form(m)).any(|(form, _)| form.contains("present participle"))
        })
    }
}

/// Both halves of "en entrant" are the gerund, so either one shows it.
fn gerund(tokens: &[StripWord], i: usize, participle: impl Fn(&str) -> bool) -> bool {
    if gerund_verb(tokens, i, &participle).is_some() {
        return true;
    }
    // Nearest "en" first. Anything but a pronoun between ends the search.
    (0..i).rev().take_while(|&j| between(&tokens[j]) || opens(tokens, j)).any(|j| gerund_verb(tokens, j, &participle) == Some(i))
}

/// The participle that the "en" at `i` opens, if it opens one.
fn gerund_verb(tokens: &[StripWord], i: usize, participle: impl Fn(&str) -> bool) -> Option<usize> {
    if !opens(tokens, i) {
        return None;
    }
    let j = (i + 1..tokens.len()).find(|&j| !between(&tokens[j]))?;
    let mut verb = if tokens[j].word { parts(&tokens[j].text) } else { return None };
    let last = verb.pop()?;
    (last.ends_with("ant") && verb.iter().all(|p| BETWEEN.contains(&p.as_str())) && participle(&last)).then_some(j)
}

/// A gap or pronoun that may stand inside the phrase.
fn between(t: &StripWord) -> bool {
    if t.word { parts(&t.text).iter().all(|p| BETWEEN.contains(&p.as_str())) }
    else { t.text.chars().all(|c| c.is_whitespace() || matches!(c, '\'' | '’')) }
}

/// "en" the preposition. After an elided pronoun it is the pronoun ("s'en
/// allant"), but "qu'en entrant" still opens a gerund.
fn opens(tokens: &[StripWord], i: usize) -> bool {
    let mut own = if tokens[i].word { parts(&tokens[i].text) } else { return false };
    if own.pop().as_deref() != Some("en") {
        return false;
    }
    let before = own.pop().or_else(|| tokens[..i].iter().rev().find(|t| t.word).and_then(|t| parts(&t.text).pop()));
    !before.is_some_and(|p| matches!(p.as_str(), "s" | "m" | "t" | "n" | "l" | "d" | "j" | "y"))
}

fn labels(lang: &str, text: &str, head: &str, mut card: Card) -> Vec<String> {
    let text = text.to_lowercase();
    let head = head.to_lowercase();
    let notes: Vec<_> = card.meanings.iter().filter_map(|m| note(m)).collect();
    if !head.is_empty() && head != text {
        return shared(notes.into_iter().filter(|(lemma, _)| *lemma == head).map(|(_, l)| l));
    }
    let plain = card.pos.len() == 1;
    let form = card.meanings.first().is_some_and(|m| note(m).is_some());
    if head.is_empty() && !notes.is_empty() {
        // "porte" is a door or a form of "porter" until the lookup answers.
        let one = notes.iter().all(|(lemma, _)| *lemma == notes[0].0);
        return if card.pos.len() <= 1 && form && one { shared(notes.into_iter().map(|(_, l)| l)) } else { Vec::new() };
    }
    // "son" is a sound or "his". One part of speech leaves nothing to choose.
    if !plain {
        return Vec::new();
    }
    card.lemma.clear();
    let word = ScreenWord { lang: lang.into(), word: card.word.clone(), shown: text, meaning: String::new(), tags: Vec::new() };
    home_grammar(word, Some(card))
}

/// A form note as its lemma and labels. An inflection that serves several
/// persons or moods ("present indicative/subjunctive") keeps what is certain.
fn note(meaning: &str) -> Option<(String, Vec<String>)> {
    let (form, lemma) = dictionary_form(meaning)?;
    let detail = meaning.split_once(&format!("of {lemma}: ")).map(|(_, rest)| rest.split(" (").next().unwrap_or(rest));
    let form = detail.map_or(form, str::to_lowercase)
        .replace("past participle", "past-participle").replace("present participle", "present-participle");
    let clauses = form.split([';', ',']).map(|clause| {
        clause.split_whitespace().filter(|l| !l.contains('/') && !l.ends_with("-person") && *l != "indicative" && *l != "inflection")
            .map(|l| l.replace('-', " ")).collect::<Vec<_>>()
    });
    Some((lemma.to_lowercase(), shared(clauses)))
}

/// Labels every reading agrees on.
fn shared(mut readings: impl Iterator<Item = Vec<String>>) -> Vec<String> {
    let mut first = readings.next().unwrap_or_default();
    for other in readings {
        first.retain(|l| other.contains(l));
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn engine(name: &str, lang: &str, entries: &str) -> std::sync::Arc<Engine> {
        let dir = std::env::temp_dir().join(format!("ccez-sentence-grammar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("source.tsv.gz");
        let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&file).unwrap(), flate2::Compression::default());
        gz.write_all(entries.as_bytes()).unwrap();
        gz.finish().unwrap();
        let e = Engine::new(dir.to_string_lossy().into());
        e.learn.words.install(lang, &file).unwrap();
        e
    }

    /// Entries as the French dictionary words them.
    const FRENCH: &str = r#"en	["",[["preposition","",["in"]],["pronoun","",["of it, of them"]]],[]]
entrant	["",[["adjective","",["incoming"]],["noun","m",["entrant, new player"]]],[["entrer","present participle of entrer"]]]
levant	["",[["adjective","",["rising"]],["noun","m",["the east"]]],[["lever","present participle of lever"]]]
allant	["",[["adjective","",["active"]]],[["aller","present participle of aller"]]]
mangeant	["",[],[["manger","present participle of manger"]]]
avant	["",[["adverb","",["beforehand"]],["noun","m",["front"]]],[]]
enfant	["",[["noun","mf",["child"]]],[]]
retire	["",[],[["retirer","inflection of retirer: first/third-person singular present indicative/subjunctive"]]]
porte	["",[["noun","f",["door"]]],[["porter","inflection of porter: first/third-person singular present indicative/subjunctive"]]]
parlait	["",[],[["parler","third-person singular imperfect indicative of parler"]]]
maisons	["",[],[["maison","plural of maison"]]]
son	["",[["noun","m",["sound"]],["determiner","",["his, her"]]],[]]
manteau	["",[["noun","m",["coat"]]],[]]
"#;

    /// Grammar of the nth time a word stands in the line.
    fn tap(e: &Engine, lang: &str, line: &str, word: &str, nth: usize, head: &str) -> Vec<String> {
        let mut at = 0;
        let start = e.strip_words(lang.into(), line.into()).iter().filter_map(|t| {
            let here = at;
            at += t.text.encode_utf16().count() as u32;
            (t.text == word).then_some(here)
        }).nth(nth).unwrap_or_else(|| panic!("{word} in {line}"));
        e.sentence_grammar(lang.into(), line.into(), start, head.into())
    }

    #[test]
    fn either_half_of_a_french_gerund_shows_it() {
        let e = engine("gerund", "fr", FRENCH);
        let g = |line: &str, word: &str, nth: usize| tap(&e, "fr", line, word, nth, "");
        let line = "Il retire son manteau en entrant.";
        assert_eq!(g(line, "en", 0), ["gerund"]);
        assert_eq!(g(line, "entrant", 0), ["gerund"]);
        assert_eq!(tap(&e, "fr", line, "en", 0, "en"), ["gerund"]);
        assert_eq!(tap(&e, "fr", line, "entrant", 0, "entrer"), ["gerund"]);
        assert_eq!(g("En se levant, il chante.", "En", 0), ["gerund"]);
        assert_eq!(g("En se levant, il chante.", "levant", 0), ["gerund"]);
        // An emoji takes two UTF-16 units, as Android counts.
        assert_eq!(g("🙂 Il lit en mangeant.", "mangeant", 0), ["gerund"]);
        for (line, word) in [("Il va en avant.", "en"), ("Il parle en enfant.", "en"), ("Il en parlait, mangeant.", "en"),
            ("Il en parlait.", "en"), ("Il habite en France.", "en")] {
            assert!(g(line, word, 0).is_empty(), "{line}");
        }
        assert_eq!(g("Il en parlait, mangeant.", "mangeant", 0), ["present participle"]);
    }

    #[test]
    fn a_gerund_is_one_phrase_with_one_meaning() {
        let e = engine("phrase", "fr", FRENCH);
        let phrases = |line: &str| e.sentence_gerunds("fr".into(), line.into()).into_iter()
            .map(|p| (p.text, p.start, p.verb, p.verb_start)).collect::<Vec<_>>();
        assert_eq!(phrases("Il retire son manteau en entrant."), [("en entrant".into(), 22, "entrant".into(), 25)]);
        assert_eq!(phrases("🙂 En se levant, il lit en mangeant."),
            [("En se levant".into(), 3, "levant".into(), 9), ("en mangeant".into(), 24, "mangeant".into(), 27)]);
        assert!(phrases("Il en parlait, mangeant.").is_empty());
        let gloss = |en: &str, verb: &str| gerund_gloss(en.into(), verb.into());
        assert_eq!(gloss("while", "coming in"), "while coming in");
        assert_eq!(gloss("By", "working"), "by working");
        assert_eq!(gloss("at a run", "running"), "");
        assert_eq!(gloss("while", "enter"), "");
        assert_eq!(gloss("while", "sing"), "");
    }

    #[test]
    fn a_form_is_found_as_a_whole_word() {
        let at = |line: &str, form: &str| form_start(line.into(), form.into());
        assert_eq!(at("Il entend son ami en entrant.", "en"), 18);
        assert_eq!(at("🙂 En entrant.", "en"), 3);
        assert_eq!(at("저는 한국에 가요.", "한국"), 3);
        assert_eq!(at("私は猫が好き。", "猫"), 2);
        assert_eq!(at("Il l’ouvre.", "l'ouvre"), 3);
        assert_eq!(at("Il part.", "venir"), -1);
        assert_eq!(at("Il part.", ""), -1);
    }

    #[test]
    fn a_sentence_card_describes_the_form_in_its_line() {
        let e = engine("prompt", "fr", FRENCH);
        let g = |line: &str, form: &str, word: &str, heading: &[&str]| e.prompt_grammar("fr".into(), line.into(), form.into(), word.into(),
            heading.iter().map(|s| s.to_string()).collect());
        let line = "Il retire son manteau en entrant.";
        assert_eq!(g(line, "retire", "retirer", &["infinitive", "transitive"]), ["singular", "present", "transitive"]);
        assert_eq!(g(line, "en", "en", &["preposition", "pronoun"]), ["gerund"]);
        assert_eq!(g(line, "manteau", "manteau", &["masculine", "noun"]), ["masculine", "noun"]);
        assert_eq!(g("Les maisons.", "maisons", "maison", &["feminine", "noun"]), ["plural", "feminine", "noun"]);
        assert_eq!(g(line, "son", "son", &["masculine"]), ["masculine"]);
        // An unlisted form never claims to be the infinitive.
        assert!(g("Il chantonne.", "chantonne", "chantonner", &["infinitive"]).is_empty());
        assert_eq!(g("", "", "manger", &["infinitive"]), ["infinitive"]);
    }

    #[test]
    fn a_pronoun_en_is_not_the_gerund() {
        let e = engine("pronoun", "fr", FRENCH);
        assert_eq!(tap(&e, "fr", "Il chante en s’en allant.", "allant", 0, ""), ["gerund"]);
        assert_eq!(tap(&e, "fr", "Ce n’est qu’en entrant qu’il parle.", "entrant", 0, ""), ["gerund"]);
        assert!(!tap(&e, "fr", "Il chante, s’en allant seul.", "allant", 0, "aller").contains(&"gerund".to_string()));
    }

    #[test]
    fn the_resolved_headword_picks_the_reading() {
        let e = engine("head", "fr", FRENCH);
        let g = |line: &str, word: &str, head: &str| tap(&e, "fr", line, word, 0, head);
        assert_eq!(g("Il retire son manteau.", "retire", "retirer"), ["singular", "present"]);
        assert_eq!(g("Il retire son manteau.", "retire", ""), ["singular", "present"]);
        assert_eq!(g("Il retire son manteau.", "manteau", "manteau"), ["masculine", "noun"]);
        assert_eq!(g("Il parlait.", "parlait", "parler"), ["singular", "imperfect"]);
        assert_eq!(g("Les maisons.", "maisons", "maison"), ["plural"]);
        assert_eq!(g("Il porte un manteau.", "porte", "porter"), ["singular", "present"]);
        assert_eq!(g("La porte.", "porte", "porte"), ["feminine", "noun"]);
        assert!(g("La porte.", "porte", "").is_empty());
        assert!(g("Il retire son manteau.", "son", "son").is_empty());
        assert!(e.sentence_grammar("fr".into(), "La porte.".into(), 1, String::new()).is_empty());
    }

    /// CCEZ_FR_DICT=<fr.tsv.gz> checks sentences against the shipped dictionary.
    #[test]
    #[ignore]
    fn real_dictionary() {
        use std::io::Read;
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(std::env::var("CCEZ_FR_DICT").unwrap()).unwrap()).read_to_string(&mut text).unwrap();
        let e = engine("real", "fr", &text);
        for line in ["Il retire son manteau en entrant.", "Elle sourit en l’ouvrant.", "En s’habillant, il chante.", "On apprend en travaillant.",
            "Il est parti en courant.", "Il part en avant.", "Il est resté en pendant la veste.", "Elle a vendu les maisons.", "Ils venaient en France.", "C’est qu’en lisant on rêve."] {
            let mut at = 0;
            for t in e.strip_words("fr".into(), line.into()) {
                if t.word { println!("{line} | {} -> {:?}", t.text, e.sentence_grammar("fr".into(), line.into(), at, String::new())); }
                at += t.text.encode_utf16().count() as u32;
            }
        }
        for (word, head) in [("retire", "retirer"), ("maisons", "maison"), ("est", "être"), ("vendu", "vendre"), ("venaient", "venir"),
            ("apprend", "apprendre"), ("porte", "porter"), ("ira", "aller"), ("puisse", "pouvoir"), ("manger", "manger"), ("belle", "beau")] {
            println!("{word} ({head}) -> {:?} from {:?}", e.sentence_grammar("fr".into(), word.into(), 0, head.into()),
                e.word_card("fr".into(), word.into(), String::new()).map(|c| (c.lemma, c.pos, c.meanings)));
        }
    }

    #[test]
    fn a_german_neuter_noun_shows_its_gender() {
        let e = engine("german", "de", "Haus\t[\"\",[[\"noun\",\"n\",[\"house\"]]],[]]\n");
        assert_eq!(tap(&e, "de", "Das Haus.", "Haus", 0, "Haus"), ["neuter", "noun"]);
    }
}
