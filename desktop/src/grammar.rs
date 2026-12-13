//! Word-card context only. Never run a second analysis while typing or
//! generating a preview. Leave the displayed tokens and their readings intact.
use crate::model::Tok;
use ccez_keys_core::Engine;

pub struct Clicked {
    pub word: String,
    pub key: String,
    pub head: String,
    pub sub: String,
    pub dictionary: String,
    pub verb: bool,
    pub noun: bool,
    pub hints: String,
}

struct Verb {
    word: String,
    lemma: String,
    reading: String,
    grammar: &'static str,
}

pub fn click(engine: &Engine, lang: &str, toks: &[Tok], i: usize) -> Option<Clicked> {
    let original = toks.get(i)?;
    let form = match lang.split('-').next()? {
        "fr" => french(toks, i),
        "ja" => japanese(engine, toks, i),
        _ => None,
    };
    if let Some(form) = form
        && let Some(base) = engine.word_card(lang.into(), form.lemma.clone(), String::new())
        && base.pos.first().is_some_and(|pos| is_verb(pos))
    {
        // Keep Copy and pronunciation on the inflected word. Dictionary and
        // Learning/Known use the verb, even when the surface also names a noun.
        let mut sub = String::new();
        if !form.reading.is_empty() && form.reading != form.word {
            sub.push_str(&form.reading);
            sub.push_str("   ");
        }
        sub.push_str(&format!("{} · {}", form.grammar, form.lemma));
        let dictionary = base.meanings.into_iter().filter(|s| ccez_keys_core::text::form_tag(s.clone()).is_empty()).take(3).collect::<Vec<_>>().join("; ");
        return Some(Clicked { head: form.word.clone(), word: form.word, key: form.lemma, sub, dictionary, noun: false, verb: true, hints: String::new() });
    }
    let mut tok = original.clone();
    // A single kanji or hanzi clicked stands for its whole word.
    if (lang.starts_with("ja") || lang.starts_with("zh")) && tok.key != tok.text && !tok.key.is_empty() {
        let (a, b) = run(toks, i);
        let pieces = &toks[a..=b];
        let chinese = lang.starts_with("zh");
        // Adjacent repeats share a lookup key. Use a single occurrence.
        let n = if chinese && pieces.iter().all(|t| t.text.chars().count() == 1) { tok.key.chars().count().min(pieces.len()) } else { pieces.len() };
        let start = (i - a) / n * n;
        let pieces = &pieces[start..(start + n).min(pieces.len())];
        tok.reading = reading(pieces, if chinese { " " } else { "" });
        tok.text = pieces.iter().map(|t| t.text.as_str()).collect();
    }
    let card = engine.word_card(lang.into(), tok.text.clone(), if tok.key != tok.text { tok.key.clone() } else { String::new() });
    let (head, sub, dictionary) = crate::cards::card_face(engine, lang, &tok, card.as_ref());
    // The Chinese dictionary indexes both scripts under the simplified
    // lemma. Keep the clicked script for the heading and its pinyin.
    let head = if lang.starts_with("zh") { tok.text.clone() } else { head };
    let key = card.as_ref().map(|c| if c.lemma.is_empty() { tok.text.clone() } else { c.lemma.clone() }).unwrap_or(tok.key);
    let verb = card.as_ref().and_then(|c| c.pos.first()).is_some_and(|pos| pos == "verb");
    let noun = card.as_ref().is_some_and(|c| !c.article.is_empty() || c.pos == ["noun"]);
    let mut hints = card.as_ref().filter(|_| noun).map(|c| c.gender.clone()).unwrap_or_default();
    // The unaccented Russian entry gives the case, even when a small
    // numeral licenses the counting form. Do not generalize from spelling.
    if lang.split('-').next() == Some("ru")
        && noun
        && sub.starts_with("genitive singular · ")
        && let Some(aux) = preceding_word(toks, i)
        && matches!(aux.as_str(), "два" | "две" | "три" | "четыре" | "2" | "3" | "4")
    {
        hints.push_str(" paucal");
    }
    Some(Clicked { word: tok.text, key, head, sub, dictionary, verb, noun, hints })
}

// JMdict includes the conjugation class and transitivity in this field.
fn is_verb(pos: &str) -> bool {
    let class = pos.split_once(',').map_or(pos, |(class, _)| class);
    matches!(class, "verb" | "godan verb" | "ichidan verb" | "suru verb" | "kuru verb")
}

fn run(toks: &[Tok], i: usize) -> (usize, usize) {
    let (mut a, mut b) = (i, i);
    while a > 0 && toks[a - 1].key == toks[i].key {
        a -= 1;
    }
    while b + 1 < toks.len() && toks[b + 1].key == toks[i].key {
        b += 1;
    }
    (a, b)
}

fn reading(toks: &[Tok], sep: &str) -> String {
    if toks.iter().all(|t| t.reading.is_empty()) || (sep == " " && toks.iter().any(|t| t.reading.is_empty())) {
        return String::new();
    }
    toks.iter().map(|t| if t.reading.is_empty() { t.text.as_str() } else { t.reading.as_str() }).collect::<Vec<_>>().join(sep)
}

fn preceding_word(toks: &[Tok], i: usize) -> Option<String> {
    let [word, gap] = toks.get(i.checked_sub(2)?..i)? else { return None };
    if gap.text.is_empty() || !gap.text.chars().all(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}')) {
        return None;
    }
    Some(word.text.to_lowercase())
}

fn french(toks: &[Tok], i: usize) -> Option<Verb> {
    // The dictionary can select a noun (les allées) or stop one step
    // short (arrivées → arrivé). Require adjacent être and agreement.
    let aux = preceding_word(toks, i)?;
    let word = &toks[i].text;
    let plural = word.ends_with('s');
    let bare = word.strip_suffix('s').unwrap_or(word);
    let feminine = bare.ends_with('e');
    match aux.as_str() {
        "suis" | "es" | "est" | "étais" | "était" | "serai" | "seras" | "sera" if !plural => {}
        "sommes" | "sont" | "étions" | "étaient" | "serons" | "seront" if plural => {}
        "êtes" | "étiez" | "serez" => {}
        _ => return None,
    }
    let lemma = match bare.strip_suffix('e').unwrap_or(bare) {
        "allé" => "aller",
        "arrivé" => "arriver",
        "resté" => "rester",
        "parti" => "partir",
        "sorti" => "sortir",
        "tombé" => "tomber",
        "entré" => "entrer",
        "rentré" => "rentrer",
        "venu" => "venir",
        "revenu" => "revenir",
        "né" => "naître",
        _ => return None,
    };
    let grammar = match (feminine, plural) {
        (true, true) => "⏪ participle feminine 👨‍👨‍👧‍👦",
        (true, false) => "⏪ participle feminine 👤",
        (false, true) => "⏪ participle masculine 👨‍👨‍👧‍👦",
        (false, false) => "⏪ participle masculine 👤",
    };
    Some(Verb { word: word.clone(), lemma: lemma.into(), reading: String::new(), grammar })
}

fn japanese(engine: &Engine, toks: &[Tok], i: usize) -> Option<Verb> {
    // macOS splits 食べました into 食 / べ / まし / た. A click on
    // any piece should resolve to the same form. Match whole tokens only.
    let (_, end) = run(toks, i);
    let last = (end..toks.len().min(end + 5)).find(|&n| matches!(toks[n].text.as_str(), "た" | "だ" | "て" | "で"))?;
    let is = |offset: usize, text: &str| last.checked_sub(offset).is_some_and(|n| toks[n].text == text);
    let (length, grammar) = if is(0, "て") || is(0, "で") {
        (1, "te-form")
    } else if is(0, "た") && is(1, "でし") && is(2, "ん") && is(3, "ませ") {
        (4, "⏪ polite negative")
    } else if is(0, "た") && is(1, "まし") {
        (2, "⏪ polite")
    } else if is(0, "た") && is(1, "なかっ") {
        (2, "⏪ plain negative")
    } else {
        (1, "⏪ plain")
    };
    let stem = last.checked_sub(length)?;
    let (first, tail) = run(toks, stem);
    if i < first || tail != stem || last - first > 12 || !toks[first..=last].iter().all(|t| t.word) {
        return None;
    }
    if toks[first..=last].iter().map(|t| t.text.len()).sum::<usize>() > 96 {
        return None;
    }
    // Verify the boundary and dictionary form with the installed analyser.
    // An isolated ending, copula or particle is insufficient.
    let word: String = toks[first..=last].iter().map(|t| t.text.as_str()).collect();
    let parts = engine.strip_words("ja".into(), word.clone());
    let base = parts.first()?;
    let surface: String = toks[first..=stem].iter().map(|t| t.text.as_str()).collect();
    if base.text != surface || base.lemma.is_empty() || parts.len() != length + 1 || !parts[1..].iter().zip(&toks[stem + 1..=last]).all(|(p, t)| p.text == t.text) {
        return None;
    }
    Some(Verb { word, lemma: base.lemma.clone(), reading: reading(&toks[first..=last], ""), grammar })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(text: &str) -> Tok {
        Tok { text: text.into(), key: text.into(), word: text.chars().any(char::is_alphanumeric), reading: String::new(), status: 0 }
    }

    #[test]
    fn require_an_auxiliary_and_number_agreement() {
        let check = |a, gap, b| french(&[token(a), token(gap), token(b)], 2).map(|f| f.lemma);
        assert_eq!(check("sont", " ", "allées").as_deref(), Some("aller"));
        assert_eq!(check("est", " ", "arrivée").as_deref(), Some("arriver"));
        for (a, gap, b) in [("les", " ", "allées"), ("sont", ". ", "allées"), ("est", " ", "allées"), ("sont", " ", "allée"), ("sont", " ", "belles")] {
            assert!(check(a, gap, b).is_none());
        }
    }

    fn meal() -> Vec<Tok> {
        vec![Tok { key: "食べ".into(), reading: "た".into(), ..token("食") }, Tok { key: "食べ".into(), ..token("べ") }]
    }

    #[test]
    fn context_on_any_click_uses_local_dictionary_and_preserves_surface() {
        let dict = crate::paths::data().join("dict");
        if !dict.is_dir() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("keys-grammar-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&tmp).unwrap();
        std::os::unix::fs::symlink(&dict, tmp.join("dict")).unwrap();
        let e = Engine::new(tmp.to_string_lossy().into_owned());
        if e.dictionary_ready("fr".into()) {
            let sentence = ["Elles", " ", "sont", " ", "allées", " ", "dans", " ", "les", " ", "allées"].map(token);
            let verb = click(&e, "fr", &sentence, 4).unwrap();
            assert_eq!(verb.key, "aller");
            assert!(verb.verb && !verb.noun && verb.sub.contains("participle feminine"));
            assert_eq!(verb.word, "allées");
            let noun = click(&e, "fr", &sentence, 10).unwrap();
            assert!(noun.noun && !noun.verb);
            assert_eq!(noun.key, "allée");
        }
        if e.dictionary_ready("zh".into()) {
            let train = [("火", "huǒ"), ("車", "chē"), ("火", "huǒ"), ("車", "chē")].map(|(text, rt)| Tok { key: "火車".into(), reading: rt.into(), ..token(text) });
            for i in 0..train.len() {
                let c = click(&e, "zh-Hant", &train, i).unwrap();
                assert_eq!((&*c.head, &*c.word, &*c.sub), ("火車", "火車", "huǒ chē"));
            }
        }
        if e.dictionary_ready("ru".into()) {
            for (before, paucal) in [("два", true), ("нет", false), ("12", false)] {
                let c = click(&e, "ru", &[before, " ", "часа"].map(token), 2).unwrap();
                assert_eq!(c.hints.contains("paucal"), paucal, "{before}: {}", c.sub);
            }
        }
        if e.dictionary_ready("hu".into()) {
            let c = click(&e, "hu", &[token("házban")], 0).unwrap();
            assert_eq!(c.sub, "inessive singular · ház");
        }
        if e.dictionary_ready("ja".into()) && dict.join("ipadic").is_dir() {
            for (ending, label) in [("た", "plain"), ("まし た", "polite"), ("なかっ た", "plain negative"), ("ませ ん でし た", "polite negative")] {
                let mut tokens = meal();
                tokens.extend(ending.split_whitespace().map(token));
                let word = format!("食べ{}", ending.replace(' ', ""));
                for i in 0..tokens.len() {
                    let v = click(&e, "ja", &tokens, i).unwrap();
                    assert!(v.verb && !v.noun && !v.dictionary.is_empty());
                    assert_eq!(v.word, word);
                    assert_eq!(v.head, word);
                    assert_eq!(v.key, "食べる");
                    assert_eq!(v.sub, format!("たべ{}   ⏪ {label} · 食べる", ending.replace(' ', "")));
                }
            }
            for (stem, suffix, lemma) in [("食べ", "て", "食べる"), ("読ん", "で", "読む")] {
                let words = [token(stem), token(suffix)];
                for i in 0..words.len() {
                    let form = click(&e, "ja", &words, i).unwrap();
                    assert_eq!(form.key, lemma);
                    assert_eq!(form.sub, format!("te-form · {lemma}"));
                }
            }
            for text in ["読ん", "行っ", "話し"] {
                let words = [token(text), token(if text == "読ん" { "だ" } else { "た" })];
                assert!(click(&e, "ja", &words, 0).unwrap().sub.contains("⏪"));
            }
            for text in ["学校 で", "本 で", "静か で", "て", "で"] {
                let tokens: Vec<_> = text.split_whitespace().map(token).collect();
                assert!(!click(&e, "ja", &tokens, tokens.len() - 1).unwrap().sub.contains("te-form"), "{text}");
            }
            for text in ["子供 だっ た", "本 だ", "た", "食べ たい", "食べ 。 た", "寒かっ た"] {
                let tokens: Vec<_> = text.split_whitespace().map(token).collect();
                assert!(!click(&e, "ja", &tokens, tokens.len() - 1).unwrap().sub.contains("⏪"), "{text}");
            }
        }
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
