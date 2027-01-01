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

#[uniffi::export]
impl Engine {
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
        if lang == "fr" && gerund(&tokens, i, |verb| self.learn.card(&lang, verb, "").is_some_and(|c| is_participle(&c))) {
            return vec!["gerund".into()];
        }
        // Asking for the headword would return its own entry, without the form.
        self.learn.card(&lang, &tokens[i].text, "").map(|c| labels(&lang, &tokens[i].text, &head, c)).unwrap_or_default()
    }
}

/// The participle half of a dictionary note, whichever way it is worded.
fn is_participle(card: &Card) -> bool {
    card.meanings.iter().filter_map(|m| dictionary_form(m)).any(|(form, _)| form.contains("present participle"))
}

/// Both halves of "en entrant" are the gerund, so either one shows it.
fn gerund(tokens: &[StripWord], i: usize, participle: impl Fn(&str) -> bool) -> bool {
    // After an elided pronoun it is the pronoun "en" ("s'en allant"), but
    // "qu'en entrant" still opens a gerund.
    let is_en = |i: usize| {
        let mut before = tokens[..i].iter().filter(|t| t.word).flat_map(|t| parts(&t.text)).collect::<Vec<_>>();
        let mut own = parts(&tokens[i].text);
        if own.pop().as_deref() != Some("en") { return false }
        before.append(&mut own);
        !before.last().is_some_and(|p| matches!(p.as_str(), "s" | "m" | "t" | "n" | "l" | "d" | "j" | "y"))
    };
    let between = |parts: &[String]| parts.iter().all(|p| BETWEEN.contains(&p.as_str()));
    let gap = |t: &StripWord| if t.word { between(&parts(&t.text)) } else { t.text.chars().all(|c| c.is_whitespace() || matches!(c, '\'' | '’')) };
    let verb = |t: &StripWord| {
        let mut parts = if t.word { parts(&t.text) } else { Vec::new() };
        parts.pop().is_some_and(|v| v.ends_with("ant") && between(&parts) && participle(&v))
    };
    if is_en(i) {
        return tokens[i + 1..].iter().find(|t| !gap(t)).is_some_and(verb);
    }
    verb(&tokens[i]) && (0..i).rev().find(|&j| is_en(j) || !gap(&tokens[j])).is_some_and(is_en)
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
