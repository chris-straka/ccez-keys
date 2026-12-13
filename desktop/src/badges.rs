//! Local form notes → compact word-card badges. Only called on a click.
//! Keep the evidence, including alternatives, even when only two marks fit.
mod catalog;
use catalog::lookup;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Number,
    Person,
    Gender,
    Tense,
    Aspect,
    Form,
    Mood,
    Voice,
    Polarity,
    Case,
    Spatial,
    Possession,
    Degree,
    Inflection,
    Register,
    Pronoun,
    Clause,
}

#[derive(Debug)]
pub struct Badge {
    pub id: &'static str,
    pub name: &'static str,
    help: &'static str,
    family: Family,
    pub svg: &'static [u8],
}

impl Badge {
    fn priority(&self) -> u8 {
        match self.id {
            "past-participle" | "present-participle" | "ta-form" | "te-form" => 0,
            "negative" | "imperative" | "subjunctive" | "conditional" => 1,
            "indicative" | "active" | "affirmative" => 10,
            _ => match self.family {
                Family::Form | Family::Tense => 2,
                Family::Case | Family::Spatial => 3,
                Family::Mood | Family::Aspect | Family::Register => 4,
                Family::Gender => 6,
                Family::Person => 7,
                Family::Number => 8,
                _ => 5,
            },
        }
    }
}

// Dictionary spelling, plus the shared short tags used on other platforms.
fn canonical(s: &str) -> &str {
    match s {
        "singular/plural" | "plural/singular" | "👤/👨‍👨‍👧‍👦" | "👨‍👨‍👧‍👦/👤" => "either",
        "/subjunctive" => "indicative/subjunctive",
        "👤" => "singular",
        "👨‍👨‍👧‍👦" => "plural",
        "1st" => "first-person",
        "2nd" => "second-person",
        "3rd" => "third-person",
        "⏪" => "past",
        "▶" => "present",
        "⏩" => "future",
        "🔁" | "continuous" => "progressive",
        "count-form" => "counting-form",
        "common" => "common-gender",
        "virile" => "masculine-personal",
        "nonvirile" => "non-masculine-personal",
        "non-past" => "nonpast",
        "noun-from-verb" => "verbal-noun",
        "construct" => "construct-state",
        "possessed-single" => "one-possessed-item",
        "possessed-many" => "multiple-possessed-items",
        "includes-article" => "article-attached",
        "positive" => "positive-degree",
        "short" => "short-form",
        "long" => "long-form",
        "with-tú" => "tuteo",
        "with-vos" => "voseo",
        "subordinate-clause" => "subordinate",
        other => other,
    }
}

/// The shared parser only accepts a subset of morphology. Accept additional
/// tags on Mac exclusively in form notes pointing to the selected lemma.
/// A definition containing "of" is not enough. Require a known tag vocabulary
/// and a complete headword match, including optional inherited glosses.
pub fn form_note<'a>(meaning: &'a str, lemma: &str) -> Option<&'a str> {
    if lemma.is_empty() {
        return None;
    }
    let (tags, target) = meaning.split_once(" of ")?;
    let rest = target.strip_prefix(lemma)?;
    if !rest.is_empty() && !rest.starts_with(" (") {
        return None;
    }
    let mut seen = false;
    for word in tags.split_whitespace() {
        if matches!(word, "simple" | "compound" | "tense" | "degree" | "form" | "historic" | "and" | "or") {
            continue;
        }
        if matches!(word, "broken-form" | "sound-form") && tags.split_whitespace().any(|t| t == "plural") {
            continue;
        }
        for part in word.split('/') {
            if !matches!(part, "first" | "second" | "third") {
                lookup(canonical(part))?;
                seen = true;
            }
        }
    }
    seen.then_some(tags)
}

#[derive(Default)]
pub struct Features {
    icons: Vec<&'static Badge>,
    alternatives: Vec<String>,
}

impl Features {
    pub fn parse(grammar: &str, hints: &str) -> Self {
        let mut out = Self::default();
        let words = format!("{grammar} {hints}").replace(" or ", "/").replace(" / ", "/");
        let tags: Vec<_> = words.split_whitespace().map(canonical).collect();
        let has = |tag| tags.contains(&tag);
        let either = has("either") || (has("singular") && has("plural"));
        let japanese = matches!(grammar, "⏪ plain" | "⏪ plain negative");
        let participle = has("participle") && (has("past") || has("present"));
        let mut unresolved = Vec::new();
        for &tag in &tags {
            let id = match tag {
                "past" if japanese => "ta-form",
                "plain" if japanese => continue,
                "participle" if participle => continue,
                "past" if participle => "past-participle",
                "present" if participle => "present-participle",
                "past" if has("simple") || has("historic") => "preterite",
                "simple" | "historic" if has("past") => continue,
                "plural" | "singular" if either => "either",
                "plural" if has("paucal") || has("plural-only") => continue,
                "singular" if has("singular-only") => continue,
                "elative" if has("degree") => {
                    out.alternatives.push("Elative degree".into());
                    continue;
                }
                "broken-form" | "sound-form" if has("broken-form") && has("sound-form") => continue,
                "broken-form" if has("plural") => "broken-plural",
                "sound-form" if has("plural") => "sound-plural",
                "and" if either => continue,
                "tense" | "form" | "degree" => continue,
                s if s.contains('/') => {
                    // A slash represents alternatives, not simultaneous facts.
                    let alternatives = s
                        .split('/')
                        .map(|part| match part {
                            "first" => "First person",
                            "second" => "Second person",
                            "third" => "Third person",
                            _ => lookup(canonical(part)).map_or(part, |b| b.name),
                        })
                        .collect::<Vec<_>>()
                        .join(" or ");
                    out.alternatives.push(alternatives);
                    continue;
                }
                other => other,
            };
            if let Some(badge) = lookup(id) {
                if !out.icons.iter().any(|b| b.id == badge.id) {
                    out.icons.push(badge);
                }
            } else {
                unresolved.push(tag);
            }
        }
        if !unresolved.is_empty() {
            out.alternatives.push(unresolved.join(" "));
        }
        out.icons.sort_by_key(|b| b.priority());
        // Keep number at the trailing edge. More specific number markers
        // (such as paucal) take precedence over the generic plural/singular.
        if let Some(i) = out.icons.iter().position(|b| b.family == Family::Number && !matches!(b.id, "singular" | "plural")).or_else(|| out.icons.iter().position(|b| b.family == Family::Number)) {
            let number = out.icons.remove(i);
            out.icons.insert(out.icons.len().min(1), number);
        }
        out
    }

    // Keep the analysis on hover. A kana badge would repeat the visible
    // ending on 食べた or 食べて, but can help relate 読んだ and 読んで to them.
    pub fn visible(&self, head: &str) -> impl Iterator<Item = &'static Badge> + '_ {
        let last = head.chars().next_back();
        self.icons.iter().copied().filter(move |b| !matches!((b.id, last), ("ta-form", Some('た')) | ("te-form", Some('て')))).take(2)
    }

    pub fn summary(&self) -> String {
        self.list_except("")
    }

    fn list_except(&self, id: &str) -> String {
        self.icons.iter().filter(|b| b.id != id).map(|b| b.name).chain(self.alternatives.iter().map(String::as_str)).collect::<Vec<_>>().join(" · ")
    }

    pub fn tooltip(&self, badge: &Badge) -> String {
        let mut lines = vec![badge.name, badge.help];
        let rest = self.list_except(badge.id);
        if !rest.is_empty() {
            lines.push(&rest);
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mark_has_unique_embedded_art_and_hover_text() {
        let mut art = std::collections::HashSet::new();
        assert_eq!(catalog::ALL.len(), 154); // 153 indicators and the shared-number mark
        for &id in catalog::ALL {
            let b = lookup(id).unwrap();
            assert_eq!(b.id, id);
            assert!(b.svg.starts_with(b"<svg") && art.insert(b.svg), "{id}");
            assert!(!b.name.is_empty() && !b.help.is_empty());
            assert_eq!(Features::parse(id, "").visible("").next().unwrap().id, id);
        }
    }

    #[test]
    fn accept_only_recognized_form_notes_for_the_lemma() {
        assert_eq!(form_note("inessive singular of ház (house)", "ház"), Some("inessive singular"));
        assert_eq!(form_note("first/third-person singular preterite of gehen", "gehen"), Some("first/third-person singular preterite"));
        for s in ["a kind of Haus", "form of Haus", "genitive of Hausaufgabe", "plural of Haus und Hof", "third of Haus"] {
            assert_eq!(form_note(s, "Haus"), None, "{s}");
        }
    }

    #[test]
    fn show_two_marks_and_explain_the_rest_without_picking_an_alternative() {
        let check = |tags, hints, expected: &[&str], extra: &str| {
            let f = Features::parse(tags, hints);
            let visible: Vec<_> = f.visible("").collect();
            assert_eq!(visible.iter().map(|b| b.id).collect::<Vec<_>>(), expected);
            assert!(f.tooltip(visible[0]).contains(extra), "{}", f.summary());
        };
        check("first/third-person singular preterite", "", &["preterite", "singular"], "First person or Third person");
        check("masculine or feminine plural", "", &["plural"], "Masculine or Feminine");
        check("1st/3rd 👤 preterite", "", &["preterite", "singular"], "First person or Third person");
        check("⏪ participle feminine 👨‍👨‍👧‍👦", "", &["past-participle", "plural"], "Feminine");
        check("genitive 👤", "paucal", &["genitive", "paucal"], "Singular");
        check("3rd 👨‍👨‍👧‍👦 ▶ indicative/subjunctive", "", &["present", "plural"], "Indicative or Subjunctive");
        check("nominative/accusative/genitive 👨‍👨‍👧‍👦", "neuter plural", &["neuter", "plural"], "Nominative or Accusative or Genitive");
        check("👤/👨‍👨‍👧‍👦", "", &["either"], "Singular or plural");
        check("👨‍👨‍👧‍👦 or 👤", "", &["either"], "Singular or plural");
    }

    #[test]
    fn japanese_ending_mark_only_when_it_adds_information() {
        for (grammar, obvious, voiced, id) in [("⏪ plain", "食べた", "読んだ", "ta-form"), ("te-form", "食べて", "読んで", "te-form")] {
            let f = Features::parse(grammar, "");
            assert_eq!(f.visible(obvious).count(), 0);
            assert_eq!(f.visible(voiced).next().unwrap().id, id);
        }
        let f = Features::parse("⏪ plain negative", "");
        assert_eq!(f.visible("食べなかった").map(|b| b.id).collect::<Vec<_>>(), ["negative"]);
    }
}
