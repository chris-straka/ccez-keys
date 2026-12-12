//! When the preview shows, what it says and when it asks for a translation:
//! the same on every system, ticked a few times a second with what the system
//! reports (the field being typed in, the pointer, a held modifier) and the
//! translations that came back. No system calls here.
//!
//! Automatic previews wait for a pause. An explicit request starts at once
//! and belongs to a single draft, even while an answer is still on its way.

use std::time::{Duration, Instant};

use ccez_keys_core::text::{looks_secret, sentence_of};

use crate::model::{Field, Place, Row};
use crate::worker::{Ask, Shown};

/// The words of a line still being translated ("…" held in its place).
pub const PENDING: &str = "\u{1}pending";

/// Leave room for the next word mid-thought. At a sentence end, allow
/// a short pause for more punctuation or the start of the next sentence.
fn preview_pause(sentence: &str, selected: bool, shown: usize) -> Duration {
    if selected {
        // Keep the existing delay while the user adjusts a selection.
        Duration::from_millis(if shown == 1 { 650 } else { 200 })
    } else if sentence.trim_end().ends_with(['.', '!', '?', '。', '！', '？']) {
        Duration::from_millis(120)
    } else {
        Duration::from_millis(900)
    }
}

/// What the system reports this tick.
pub struct Inputs<'a> {
    pub now: Instant,
    /// Paused, or an app where it's off.
    pub off: bool,
    /// The field being typed in (None: not a text field).
    pub field: Option<Field>,
    /// The "show it again" modifier (⌥ on the Mac, Alt elsewhere) is held.
    pub held: bool,
    /// How many languages to show (0: all).
    pub shown: usize,
    /// The owner's languages, in order.
    pub langs: &'a [String],
}

/// What to do this tick.
#[derive(Debug, Default)]
pub struct Outputs {
    /// Put the preview (`line`, at `place`) up; else take it down (and its card).
    pub show: bool,
    pub show_flag: bool,
    /// Ask for this translation.
    pub ask: Option<Ask>,
    /// A new sentence: an open card goes.
    pub close_card: bool,
}

pub struct Preview {
    /// Opening a session skips the pause for text already in the field.
    opening: Option<Instant>,
    immediate: bool,
    /// Keep the last result while the editor is unfocused, without showing
    /// anything or keeping the UI timer running.
    blurred: bool,
    /// Manual override for this sentence, in learning order.
    manual: Option<usize>,
    // Start the hint once the requested language is actually readable.
    cycling: bool,
    flag_until: Option<Instant>,
    pub sentence: String,
    implied_subject: bool,
    pub place: Place,
    /// What's shown, the sentence it translates, and whether every language is in.
    pub line: Vec<Row>,
    pub line_for: String,
    pub complete: bool,
    /// A translation put in place of the sentence: not translated again while
    /// the sentence still starts with it.
    pub swapped: String,
    changed: Instant,
    seq: u64,
    asked: bool,
    asking: String,
    appeared: Instant,
}

impl Preview {
    pub fn new(now: Instant) -> Preview {
        Preview {
            opening: None,
            immediate: false,
            blurred: false,
            manual: None,
            cycling: false,
            flag_until: None,
            sentence: String::new(),
            implied_subject: false,
            place: Place::default(),
            line: Vec::new(),
            line_for: String::new(),
            complete: true,
            swapped: String::new(),
            changed: now,
            seq: 0,
            asked: true,
            asking: String::new(),
            appeared: now,
        }
    }

    pub fn reset(&mut self, now: Instant) {
        let next = self.seq + 1;
        *self = Self::new(now);
        self.seq = next;
    }

    #[cfg(any(target_os = "macos", test))]
    pub fn activate(&mut self, now: Instant) {
        self.reset(now);
        self.opening = Some(now);
    }

    #[cfg(any(target_os = "macos", test))]
    pub fn loading(&self) -> bool {
        self.opening.is_some() || (self.immediate && !self.complete)
    }

    /// The first cycle recovers the first language even if it was skipped.
    /// Advance from the actual result when an unavailable language was skipped.
    #[cfg(any(target_os = "macos", test))]
    pub fn next_language(&self, langs: &[String]) -> Option<usize> {
        if self.blurred || self.sentence.is_empty() || langs.is_empty() || !self.swapped.is_empty() {
            return None;
        }
        let visible = self.line.first().filter(|_| self.complete && self.asked).and_then(|r| langs.iter().position(|l| l == &r.lang));
        Some(match self.manual {
            None if visible != Some(0) => 0,
            Some(index) => (visible.unwrap_or(index) + 1) % langs.len(),
            None => 1 % langs.len(),
        })
    }

    #[cfg(any(target_os = "macos", test))]
    pub fn cycle(&mut self, langs: &[String]) {
        let Some(index) = self.next_language(langs) else { return };
        self.manual = Some(index);
        self.cycling = true;
        self.flag_until = None;
        self.redo();
    }

    /// Something was clicked on it: it stays a while from now.
    pub fn touch(&mut self, now: Instant) {
        self.appeared = now;
    }

    /// Whether a translation ask is still pending or lines are held for display.
    pub fn is_waiting(&self) -> bool {
        !self.blurred && (self.opening.is_some() || (!self.asked && !self.sentence.is_empty()) || !self.complete || !self.line.is_empty())
    }

    /// Asked again on the next tick (a word's status changed: its colour).
    pub fn redo(&mut self) {
        self.drop_answers();
        self.line.clear();
        self.asked = false;
        self.immediate = true;
    }

    /// A translation now stands in place of the sentence.
    pub fn swapped_in(&mut self, text: String) {
        self.swapped = text;
        self.line.clear();
    }

    fn drop_answers(&mut self) {
        self.seq += 1;
    }

    pub fn tick(&mut self, i: Inputs, answer: Option<Shown>, render: &dyn Fn(&Shown) -> Vec<Row>) -> Outputs {
        let mut out = Outputs::default();
        if i.off {
            // A pending answer may arrive while ⌘⌘ is off. Forget the old
            // request so turning it back on with the same draft asks again.
            if !self.sentence.is_empty() || self.is_waiting() || !self.swapped.is_empty() {
                self.reset(i.now);
                out.close_card = true;
            }
            return out;
        }
        // The field reader may take a moment to wake. Never carry the
        // immediate request forward to text typed into an empty field.
        if let Some(since) = self.opening {
            if i.field.is_none() && i.now.duration_since(since) < Duration::from_secs(3) {
                return out;
            }
            self.opening = None;
            self.immediate = i.field.is_some();
        }
        if cfg!(target_os = "macos") && i.field.is_none() && !self.sentence.is_empty() && self.swapped.is_empty() {
            if !self.blurred {
                self.blurred = true;
                self.flag_until = None;
                self.drop_answers();
                out.close_card = true;
                if !self.complete {
                    // Cancel unfinished work. Retry on refocus only if the
                    // same sentence passes the normal checks below.
                    self.line.clear();
                    self.asked = false;
                    self.complete = true;
                    self.immediate = true;
                }
            }
            return out;
        }
        self.blurred = false;
        let Some(field) = i.field.filter(|f| !f.secure) else {
            if self.immediate || !self.sentence.is_empty() || self.is_waiting() {
                self.reset(i.now);
                out.close_card = true;
            }
            return out;
        };
        // Text selected: that (owner, 2026-11-11). Else the sentence up to the
        // cursor, still shown after its full stop and a space; a new line or an
        // emptied field starts blank (sentence_of).
        let picked = field.selected.trim();
        let sentence = if picked.is_empty() { sentence_of(field.before.clone()) } else { picked.chars().take(400).collect() };
        // Invisible characters aren't text: Discord's empty box holds a
        // zero-width one, which trim() keeps, and its "sentence" showed as
        // flags with nothing beside them (owner, 2026-11-12).
        let sentence: String = sentence.chars().filter(|c| !invisible(*c)).collect();
        // Just swapped in for a translation (and typed on from there): nothing to show.
        if !self.swapped.is_empty() {
            if sentence.starts_with(self.swapped.as_str()) {
                return out;
            }
            self.swapped.clear();
        }
        // Nothing secret is ever shown or translated: the sentence, or what's near it.
        let tail: String = field.before.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
        if sentence.trim().is_empty() || looks_secret(tail) || looks_secret(sentence.clone()) || looks_secret(field.selected.clone()) {
            if self.immediate || !self.sentence.is_empty() || self.is_waiting() {
                self.reset(i.now);
                out.close_card = true;
            }
            return out;
        }
        // Only the translator sees the longer phrasing. Edits and replacement
        // ranges still refer to exactly what was typed. Selecting that same
        // text must invalidate an answer that inferred a speaker.
        #[cfg(target_os = "macos")]
        let statement = crate::apple::typed_statement(&sentence, !picked.is_empty());
        #[cfg(not(target_os = "macos"))]
        let statement: Option<String> = None;
        if self.sentence != sentence || self.implied_subject != statement.is_some() {
            self.implied_subject = statement.is_some();
            if !self.sentence.is_empty() {
                self.immediate = false;
            }
            self.manual = None;
            self.cycling = false;
            self.flag_until = None;
            self.line.clear();
            self.complete = true;
            out.close_card = true;
            self.sentence = sentence.clone();
            // Answers for what was there before don't belong to this one.
            self.drop_answers();
            self.place = Place { caret: field.caret, frame: field.frame };
            self.changed = i.now;
            self.asked = false;
        } else if field.caret.is_some() || field.frame.is_some() {
            self.place = Place { caret: field.caret, frame: field.frame };
        }
        // Translated once typing pauses a moment, not for every letter.
        if !self.asked && (self.immediate || i.now.duration_since(self.changed) >= preview_pause(&sentence, !picked.is_empty(), i.shown)) {
            self.asked = true;
            self.complete = false;
            self.drop_answers();
            let mut langs = i.langs.to_vec();
            let max = if let Some(index) = self.manual.filter(|&index| index < langs.len()) {
                langs.rotate_left(index);
                1
            } else if i.shown == 0 {
                usize::MAX
            } else {
                // In single-language mode, keep searching until a translation
                // has an unfamiliar word, even beyond the first three.
                if i.shown > 1 {
                    langs.truncate(i.shown + 2);
                }
                i.shown
            };
            self.asking = sentence.clone();
            out.ask = Some(Ask { explicit: self.manual.is_some(), seq: self.seq, text: statement.unwrap_or(sentence), from: "en".into(), langs, max });
        }
        if let Some(shown) = answer.filter(|s| s.seq == self.seq) {
            self.line = render(&shown);
            self.line_for = self.asking.clone();
            // It shows when the last language is in: counted from then.
            if shown.pending.is_empty() {
                self.appeared = i.now;
            }
            self.complete = shown.pending.is_empty();
            if self.complete && std::mem::take(&mut self.cycling) && !self.line.is_empty() {
                self.flag_until = Some(i.now + Duration::from_millis(1500));
            }
        }
        // Edits clear the previous lines. Only results for this request remain.
        out.show = (self.complete || i.held) && !self.line.is_empty();
        out.show_flag = out.show && self.flag_until.is_some_and(|end| i.now < end);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tok;
    use crate::worker::Line;

    fn field(before: &str) -> Option<Field> {
        Some(Field { secure: false, before: before.into(), ..Default::default() })
    }

    fn render(s: &Shown) -> Vec<Row> {
        s.lines.iter().map(|l| Row { lang: l.lang.clone(), flag: String::new(), toks: l.toks.clone() }).collect()
    }

    fn answer(seq: u64, text: &str, pending: &[&str]) -> Shown {
        let tok = Tok { text: text.into(), reading: String::new(), word: true, key: text.into(), status: 0 };
        Shown { seq, lines: vec![Line { lang: "fr".into(), toks: vec![tok] }], pending: pending.iter().map(|p| p.to_string()).collect() }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn implied_speaker_changes_only_the_translation_request() {
        let mut r = Run::new();
        r.p.activate(r.t0);
        let ask = r.tick(0, "Testing.", None).ask.unwrap();
        assert_eq!(ask.text, "I am testing.");
        assert!(r.tick(10, "Testing.", Some(answer(ask.seq, "Je teste.", &[]))).show);
        assert_eq!(r.p.sentence, "Testing.");
        assert_eq!(r.p.line_for, "Testing.");
        let select = |ms| Inputs {
            now: r.t0 + Duration::from_millis(ms), off: false, held: false, shown: 1, langs: &r.langs,
            field: Some(Field { selected: "Testing.".into(), ..Default::default() }),
        };
        assert!(!r.p.tick(select(20), None, &render).show);
        let literal = r.p.tick(select(700), None, &render).ask.unwrap();
        assert_eq!(literal.text, "Testing.");
        assert!(!r.tick(710, "Testing.", Some(answer(literal.seq, "Tests.", &[]))).show);
        assert_eq!(r.tick(830, "Testing.", None).ask.unwrap().text, ask.text);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keep_questions_nouns_and_longer_sentences_literal() {
        use crate::apple::typed_statement;
        assert_eq!(typed_statement("testing!", false).as_deref(), Some("I am testing!"));
        for text in ["Testing", "Testing?", "Testing...", "Testing the microphone.", "Meeting.", "Morning!", "En attendant.", "試験中。"] {
            assert_eq!(typed_statement(text, false), None);
        }
    }

    /// Ticks with `before` typed, `at` ms after the start.
    struct Run {
        p: Preview,
        t0: Instant,
        langs: Vec<String>,
    }

    impl Run {
        fn new() -> Run {
            let t0 = Instant::now();
            Run { p: Preview::new(t0), t0, langs: vec!["fr".into(), "de".into()] }
        }
        fn tick(&mut self, at: u64, before: &str, answer: Option<Shown>) -> Outputs {
            let i = Inputs { now: self.t0 + Duration::from_millis(at), off: false, field: field(before), held: false, shown: 6, langs: &self.langs };
            self.p.tick(i, answer, &render)
        }
        fn hover(&mut self, at: u64, before: &str) -> Outputs {
            let i = Inputs { now: self.t0 + Duration::from_millis(at), off: false, field: field(before), held: false, shown: 6, langs: &self.langs };
            self.p.tick(i, None, &render)
        }
    }

    #[cfg(target_os = "macos")]
    fn leave(r: &mut Run, at: u64, answer: Option<Shown>) -> Outputs {
        let i = Inputs { now: r.t0 + Duration::from_millis(at), off: false, field: None, held: false, shown: 1, langs: &r.langs };
        r.p.tick(i, answer, &render)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn refocus_restores_the_cycled_result_without_a_request_or_flag() {
        let mut r = Run::new();
        let text = "Wo ist der Bahnhof?";
        r.tick(0, text, None);
        r.p.cycle(&r.langs);
        let ask = r.tick(1, text, None).ask.unwrap();
        assert!(r.tick(25, text, Some(answer(ask.seq, "Où est la gare ?", &[]))).show_flag);
        let away = leave(&mut r, 26, None);
        assert!(away.close_card && !away.show && !r.p.loading() && !r.p.is_waiting());
        assert_eq!(r.p.next_language(&r.langs), None);
        assert!(!leave(&mut r, 3000, None).show);
        let back = r.tick(3001, text, None);
        assert!(back.show && !back.show_flag && back.ask.is_none());
        assert_eq!(r.p.line[0].lang, "fr");
        assert_eq!(r.p.next_language(&r.langs), Some(1));
        let edit = r.tick(3002, "Wo ist das Café?", None);
        assert!(!edit.show && edit.ask.is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blur_cancels_pending_answers_and_only_retries_the_same_sentence() {
        let mut r = Run::new();
        r.p.activate(r.t0);
        let first = r.tick(0, "Guten Tag", None).ask.unwrap();
        assert!(leave(&mut r, 1, None).close_card);
        assert!(!r.p.loading() && !r.p.is_waiting());
        assert!(!leave(&mut r, 2, Some(answer(first.seq, "Bonjour", &[]))).show);
        let back = r.tick(3, "Guten Tag", Some(answer(first.seq, "Bonjour", &[])));
        assert!(!back.show && back.ask.unwrap().seq != first.seq);
        leave(&mut r, 4, None);
        let changed = r.tick(5, "Guten Abend", None);
        assert!(!changed.show && changed.ask.is_none() && !r.p.loading());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blur_never_restores_through_a_secure_field_or_disabled_session() {
        for off in [false, true] {
            let mut r = Run::new();
            r.p.activate(r.t0);
            let ask = r.tick(0, "Hallo", None).ask.unwrap();
            assert!(r.tick(1, "Hallo", Some(answer(ask.seq, "Salut", &[]))).show);
            leave(&mut r, 2, None);
            let field = (!off).then(|| Field { secure: true, ..Default::default() });
            let i = Inputs { now: r.t0 + Duration::from_millis(3), off, field, held: false, shown: 1, langs: &r.langs };
            assert!(!r.p.tick(i, None, &render).show);
            assert!(r.p.sentence.is_empty() && r.p.line.is_empty());
            assert!(!r.tick(4, "Hallo", None).show);
        }
    }

    #[test]
    fn unfinished_text_waits_for_quiet_after_the_last_edit() {
        for shown in [1, 3, 0] {
            let mut r = Run::new();
            for (ms, text, ask) in [(0, "Où", false), (700, "Où", false), (750, "Où est", false), (1649, "Où est", false), (1650, "Où est", true)] {
                let i = Inputs { now: r.t0 + Duration::from_millis(ms), off: false, field: field(text), held: false, shown, langs: &r.langs };
                assert_eq!(r.p.tick(i, None, &render).ask.is_some(), ask);
            }
        }
    }

    #[test]
    fn a_sentence_end_shortens_the_wait_even_with_trailing_spaces() {
        for text in ["On y va.", "Attends !", "Ça va ?", "Vraiment ?!", "行きます。", "待って！", "真的吗？"] {
            let mut r = Run::new();
            let spaced = format!("{text} ");
            for (ms, before, ask) in [(0, text, false), (119, spaced.as_str(), false), (120, &spaced, true), (130, &spaced, false)] {
                let i = Inputs { now: r.t0 + Duration::from_millis(ms), off: false, field: field(before), held: false, shown: 1, langs: &r.langs };
                assert_eq!(r.p.tick(i, None, &render).ask.map(|a| a.text).as_deref(), ask.then_some(text));
            }
        }
    }

    #[test]
    fn punctuation_in_a_selection_keeps_the_selection_delay() {
        for (shown, delay) in [(1, 650), (3, 200)] {
            let mut r = Run::new();
            for (ms, ask) in [(0, false), (delay - 1, false), (delay, true)] {
                let field = Some(Field { selected: "Ça va ?".into(), ..Default::default() });
                let i = Inputs { now: r.t0 + Duration::from_millis(ms), off: false, field, held: false, shown, langs: &r.langs };
                assert_eq!(r.p.tick(i, None, &render).ask.is_some(), ask);
            }
        }
    }

    #[test]
    fn continuing_after_punctuation_cancels_the_short_wait_and_stale_reply() {
        let mut r = Run::new();
        assert!(r.tick(0, "Ça va", None).ask.is_none());
        assert!(r.tick(40, "Ça va ?", None).ask.is_none());
        assert!(r.tick(140, "Ça va ? Je", None).ask.is_none());
        assert!(r.tick(300, "Ça va ? Je", None).ask.is_none());
        assert!(r.tick(400, "Ça va ? Je pars.", None).ask.is_none());
        let first = r.tick(520, "Ça va ? Je pars.", None).ask.unwrap();
        assert_eq!(first.text, "Je pars.");
        let edit = r.tick(540, "Ça va ? Je pars", Some(answer(first.seq, "Ich gehe.", &[])));
        assert!(!edit.show && edit.ask.is_none());
        assert!(r.tick(1000, "Ça va ? Je pars", None).ask.is_none());
        assert_eq!(r.tick(1440, "Ça va ? Je pars", None).ask.unwrap().text, "Je pars");
    }

    #[test]
    fn activation_is_immediate_and_edits_keep_the_session_alive() {
        let mut r = Run::new();
        r.p.activate(r.t0);
        assert!(r.p.loading());
        let first = r.tick(0, "Hola", None).ask.unwrap();
        assert!(!first.explicit && r.p.loading());
        assert!(r.tick(20, "Hola", Some(answer(first.seq, "Salut", &[]))).show);
        assert!(!r.p.loading());
        assert!(!r.tick(30, "Hola a todos", None).show);
        assert!(!r.p.loading());
        let next = r.tick(930, "Hola a todos", None).ask.unwrap();
        assert!(!next.explicit);
        assert!(r.tick(960, "Hola a todos", Some(answer(next.seq, "Bonjour à tous", &[]))).show);
    }

    #[test]
    fn automatic_search_can_reach_later_languages_and_manual_can_recover_french() {
        let mut r = Run::new();
        r.langs.extend(["es".into(), "ja".into()]);
        r.p.activate(r.t0);
        let draft = "Wo ist der Bahnhof?";
        let i = Inputs { now: r.t0, off: false, field: field(draft), held: false, shown: 1, langs: &r.langs };
        let auto = r.p.tick(i, None, &render).ask.unwrap();
        assert_eq!(auto.max, 1);
        assert_eq!(auto.langs, r.langs);
        assert!(!auto.explicit);
        let mut later = answer(auto.seq, "駅はどこですか？", &[]);
        later.lines[0].lang = "ja".into();
        assert!(r.tick(50, draft, Some(later)).show);
        r.p.cycle(&r.langs);
        let french = r.tick(51, draft, None).ask.unwrap();
        assert!(french.explicit && french.max == 1 && french.langs[0] == "fr");
        assert!(r.tick(52, draft, Some(answer(french.seq, "Où est la gare ?", &[]))).show);
        for lang in ["de", "es", "ja", "fr"] {
            r.p.cycle(&r.langs);
            let next = r.tick(60, draft, None).ask.unwrap();
            assert!(next.explicit && next.max == 1 && next.langs[0] == lang);
        }
        assert!(!r.tick(65, "Wie spät ist es?", Some(answer(french.seq, "Où est la gare ?", &[]))).show);
        assert!(!r.tick(400, "Wie spät ist es?", None).ask.unwrap().explicit);
    }

    #[test]
    fn flag_is_brief_and_timed_from_the_cycle_result() {
        let mut r = Run::new();
        let draft = "Où est la gare ?";
        r.p.activate(r.t0);
        let first = r.tick(0, draft, None).ask.unwrap();
        assert!(!r.tick(20, draft, Some(answer(first.seq, "駅はどこですか？", &[]))).show_flag);
        r.p.cycle(&r.langs);
        let next = r.tick(30, draft, None).ask.unwrap();
        assert!(r.tick(2040, draft, Some(answer(next.seq, "Wo ist der Bahnhof?", &[]))).show_flag);
        assert!(r.tick(3539, draft, None).show_flag);
        let after = r.tick(3540, draft, None);
        assert!(after.show && !after.show_flag);
        r.p.cycle(&r.langs);
        let next = r.tick(3600, draft, None).ask.unwrap();
        assert!(r.tick(3700, draft, Some(answer(next.seq, "駅はどこですか？", &[]))).show_flag);
        assert!(!r.tick(3800, "Bonjour", None).show_flag);
    }

    #[test]
    fn can_cycle_without_a_visible_result_and_skip_the_already_visible_first_language() {
        let mut r = Run::new();
        r.p.activate(r.t0);
        let first = r.tick(0, "Hallo", None).ask.unwrap();
        let empty = Shown { seq: first.seq, lines: vec![], pending: vec![] };
        assert!(!r.tick(80, "Hallo", Some(empty)).show);
        assert!(!r.p.loading());
        r.p.cycle(&r.langs);
        let next = r.tick(90, "Hallo", None).ask.unwrap();
        assert!(next.explicit && next.langs[0] == "fr");
        r.tick(100, "Guten Tag", None);
        let auto = r.tick(1000, "Guten Tag", None).ask.unwrap();
        assert!(r.tick(1050, "Guten Tag", Some(answer(auto.seq, "Bonjour", &[]))).show);
        r.p.cycle(&r.langs);
        let second = r.tick(1060, "Guten Tag", None).ask.unwrap();
        assert!(second.explicit && second.langs[0] == "de");
    }

    #[test]
    fn secure_and_empty_fields_clear_the_override_and_activation() {
        let mut r = Run::new();
        r.p.activate(r.t0);
        assert!(r.tick(0, "", None).ask.is_none());
        assert!(!r.p.loading());
        assert!(r.tick(10, "Salut", None).ask.is_none());
        r.p.cycle(&r.langs);
        let i = Inputs { now: r.t0, off: false, field: Some(Field { secure: true, before: "Salut".into(), ..Default::default() }), held: false, shown: 1, langs: &r.langs };
        assert!(r.p.tick(i, None, &render).ask.is_none());
        r.p.cycle(&r.langs);
        assert!(!r.p.is_waiting() && r.p.manual.is_none());
    }

    #[test]
    fn resuming_with_the_same_draft_retries_an_interrupted_translation() {
        let mut r = Run::new();
        r.tick(0, "Où est la gare ?", None);
        let first = r.tick(250, "Où est la gare ?", None).ask.unwrap();
        let off = Inputs { now: r.t0 + Duration::from_millis(300), off: true, field: None, held: false, shown: 1, langs: &r.langs };
        assert!(!r.p.tick(off, None, &render).show);
        assert!(!r.p.is_waiting());
        assert!(!r.tick(400, "Où est la gare ?", Some(answer(first.seq, "¿Dónde está la estación?", &[]))).show);
        let second = r.tick(650, "Où est la gare ?", None).ask.unwrap();
        assert_ne!(first.seq, second.seq);
        assert!(r.tick(900, "Où est la gare ?", Some(answer(second.seq, "Wo ist der Bahnhof?", &[]))).show);
    }

    #[test]
    fn asks_once_typing_pauses_and_shows_only_when_all_are_in() {
        let mut r = Run::new();
        assert!(r.tick(0, "Je", None).ask.is_none());
        let o = r.tick(950, "Je", None);
        let ask = o.ask.expect("asked after a pause");
        assert_eq!(ask.text, "Je");
        // One language in, one to come: not yet.
        assert!(!r.tick(1100, "Je", Some(answer(ask.seq, "I", &["de"]))).show);
        // Every line in once typing has paused: it shows at once.
        assert!(r.tick(1150, "Je", Some(answer(ask.seq, "I", &[]))).show);
    }

    #[test]
    fn a_pending_translation_hides_the_previous_line() {
        let mut r = Run::new();
        r.tick(0, "Je", None);
        let ask = r.tick(950, "Je", None).ask.unwrap();
        // The line in hand was for "Je".
        r.tick(1000, "Je", Some(answer(ask.seq, "I", &[])));
        assert!(!r.tick(1050, "Je v", None).show);
        let pending = r.tick(2000, "Je v", None);
        assert!(pending.ask.is_some() && !pending.show);
    }

    #[test]
    fn hidden_while_typing_and_answers_for_old_words_dropped() {
        let mut r = Run::new();
        r.tick(0, "Hello", None);
        let ask = r.tick(950, "Hello", None).ask.unwrap();
        r.tick(1000, "Hello", Some(answer(ask.seq, "Bonjour", &[])));
        assert!(r.tick(1500, "Hello", None).show);
        // A key: hidden, and the late answer for "Hello" isn't taken for "Hello t".
        assert!(!r.tick(1600, "Hello t", None).show);
        r.tick(1650, "Hello t", Some(answer(ask.seq, "Bonjour", &[])));
        assert_eq!(r.p.line_for, "Hello");
    }

    #[test]
    fn stays_while_the_sentence_is_there() {
        let mut r = Run::new();
        r.tick(0, "Hi", None);
        let ask = r.tick(950, "Hi", None).ask.unwrap();
        r.tick(1300, "Hi", Some(answer(ask.seq, "Salut", &[])));
        assert!(r.tick(1300 + 7_900, "Hi", None).show);
        assert!(r.tick(1300 + 120_000, "Hi", None).show, "no time limit (owner, 2026-11-12)");
        assert!(r.hover(1300 + 120_500, "Hi").show);
        assert!(!r.tick(1300 + 121_000, "Hi t", None).show, "typing hides it");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn deletion_or_send_immediately_clears_results_and_rejects_late_answers() {
        for cleared in ["", "  ", "\u{200B}", "Guten Tag!\n"] {
            for pending in [false, true] {
                let mut r = Run::new();
                r.p.activate(r.t0);
                let ask = r.tick(0, "Guten Tag!", None).ask.unwrap();
                if pending {
                    assert!(r.p.loading());
                } else {
                    assert!(r.tick(1, "Guten Tag!", Some(answer(ask.seq, "Bonjour !", &[]))).show);
                }
                let out = r.tick(2, cleared, None);
                assert!(out.close_card && !out.show && out.ask.is_none());
                assert!(!r.p.loading() && !r.p.is_waiting() && r.p.line.is_empty());
                let next = r.tick(3, "Guten Tag!", Some(answer(ask.seq, "Bonjour !", &[])));
                assert!(!next.show && next.ask.is_none());
                assert_ne!(r.tick(123, "Guten Tag!", None).ask.unwrap().seq, ask.seq);
            }
        }
    }

    #[test]
    fn a_new_line_or_empty_field_starts_blank() {
        let mut r = Run::new();
        r.tick(0, "Hi", None);
        let ask = r.tick(950, "Hi", None).ask.unwrap();
        r.tick(1300, "Hi", Some(answer(ask.seq, "Salut", &[])));
        assert!(r.tick(1400, "Hi", None).show);
        assert!(!r.tick(1500, "Hi\n", None).show);
        assert!(r.p.line.is_empty());
        r.tick(1600, "Hi", None);
        assert!(!r.tick(1700, "", None).show);
        // Discord's empty box: a zero-width character, which is no text.
        let z = r.tick(1800, "\u{FEFF}", None);
        assert!(!z.show && z.ask.is_none());
        assert!(r.tick(2200, "\u{200B}", None).ask.is_none(), "nothing asked for it either");
    }

    #[test]
    fn nothing_secret_is_asked_or_shown() {
        let mut r = Run::new();
        r.tick(0, "my key sk-proj-abcdefghijklmnop1234", None);
        assert!(r.tick(1100, "my key sk-proj-abcdefghijklmnop1234", None).ask.is_none());
        let i = Inputs { now: r.t0, off: false, field: Some(Field { secure: true, before: "hunter2".into(), ..Default::default() }), held: false, shown: 6, langs: &r.langs };
        assert!(r.p.tick(i, None, &render).ask.is_none());
    }

    #[test]
    fn a_swapped_sentence_isnt_translated_back() {
        let mut r = Run::new();
        r.p.swapped_in("Je vais".into());
        r.tick(0, "Je vais", None);
        assert!(r.tick(1100, "Je vais à", None).ask.is_none());
        // Something else typed: back to normal.
        r.tick(1200, "Hello", None);
        assert!(r.tick(2150, "Hello", None).ask.is_some());
    }

    #[test]
    fn a_selection_is_previewed_and_a_cursor_mid_sentence_previews_up_to_it() {
        let mut r = Run::new();
        let sel = Field { before: "I said hello. ".into(), selected: "the weather is nice".into(), ..Default::default() };
        let i = Inputs { now: r.t0, off: false, field: Some(sel.clone()), held: false, shown: 6, langs: &r.langs };
        r.p.tick(i, None, &render);
        let i = Inputs { now: r.t0 + Duration::from_millis(250), off: false, field: Some(sel), held: false, shown: 6, langs: &r.langs };
        assert_eq!(r.p.tick(i, None, &render).ask.unwrap().text, "the weather is nice");
        // The cursor placed inside "We went to the beach": up to the cursor.
        r.tick(1000, "Hi. We went to", None);
        assert_eq!(r.tick(1900, "Hi. We went to", None).ask.unwrap().text, "We went to");
    }
}

/// Characters with no look of their own: zero-width spaces and joiners,
/// direction marks, the byte-order mark.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}
