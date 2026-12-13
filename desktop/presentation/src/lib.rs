//! Rules shared across keyboard input and dictionary backends.
pub mod menu;

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

fn same_word(a: &str, b: &str) -> bool {
    a.nfc().flat_map(char::to_uppercase).eq(b.nfc().flat_map(char::to_uppercase))
}

/// Keep a single short definition. A model may echo the headword with
/// punctuation or return a full sentence instead of a glossary entry.
pub fn definition<'a>(response: &'a str, word: &str, same_language: bool) -> Option<&'a str> {
    let trim = |c: char| c.is_whitespace() || "\"“”«».。".contains(c);
    let separator = |c: char| "→:：=＝".contains(c);
    let mut text = response.trim_matches(trim);
    if let Some((head, rest)) = text.split_once(separator)
        && same_word(head.trim_matches(trim), word)
    {
        text = rest.trim_matches(trim);
    }
    if text.is_empty() || text.graphemes(true).nth(80).is_some() || text.contains(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']) || text.split_whitespace().nth(8).is_some() {
        return None;
    }
    let first = text.split(|c: char| c.is_whitespace() || separator(c)).next()?;
    if same_language && same_word(first, word) {
        return None;
    }
    Some(text)
}

/// The input source reports a language tag, not a country or the badge text.
pub fn keyboard_language(code: &str) -> String {
    let tag = code.trim().replace('_', "-");
    let base = tag.split('-').next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(base.len(), 2 | 3) || !base.bytes().all(|b| b.is_ascii_alphabetic()) || matches!(base.as_str(), "en" | "und" | "zxx" | "mul") {
        return "en".into();
    }
    if base == "zh" {
        for part in tag.split('-').skip(1) {
            match part.to_ascii_lowercase().as_str() {
                "hant" | "tw" | "hk" | "mo" => return "zh-Hant".into(),
                "hans" | "cn" | "sg" => return "zh-Hans".into(),
                _ => {}
            }
        }
        return "zh-Hans".into();
    }
    tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_tags_preserve_chinese_script_and_default_to_english() {
        for (tag, want) in [
            ("en-US", "en"),
            ("fr", "fr"),
            ("fr_CA", "fr-CA"),
            ("ja", "ja"),
            ("ko", "ko"),
            ("zh-Hans", "zh-Hans"),
            ("zh_Hant_TW", "zh-Hant"),
            ("zh-HK", "zh-Hant"),
            ("zh-Hans-TW", "zh-Hans"),
            ("und", "en"),
            ("", "en"),
            ("?", "en"),
        ] {
            assert_eq!(keyboard_language(tag), want, "{tag}");
        }
    }

    #[test]
    fn definitions_keep_the_gloss_and_drop_only_a_repeated_headword() {
        assert_eq!(definition(" « GARE » : lieu de départ. ", "gare", true), Some("lieu de départ"));
        assert_eq!(definition("E\u{301}té → saison chaude", "été", true), Some("saison chaude"));
        assert_eq!(definition("駅：電車の乗り場。", "駅", true), Some("電車の乗り場"));
        assert_eq!(definition("lieu : gare", "station", false), Some("lieu : gare"));
        assert_eq!(definition("gare routière", "gare", true), None);
        assert_eq!(definition("gare routière", "gare", false), Some("gare routière"));
    }

    #[test]
    fn definition_limits_count_complete_characters_and_words() {
        let s = "は\u{3099}".repeat(80);
        assert_eq!(definition(&s, "輪", true), Some(s.as_str()));
        for text in ["«»", "gare : 。", "une\u{2028}ligne", "un deux trois quatre cinq six sept huit neuf", &"字".repeat(81)] {
            assert!(definition(text, "gare", true).is_none());
        }
    }
}
