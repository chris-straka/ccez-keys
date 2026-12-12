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
/// The pause in typing that asks for a translation.
const PAUSE: Duration = Duration::from_millis(200);
/// Typing has stopped this long: the preview may show (never while typing).
const STILL: Duration = Duration::from_millis(500);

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
    /// Ask for this translation.
    pub ask: Option<Ask>,
    /// A new sentence: an open card goes.
    pub close_card: bool,
}

enum Request {
    Waiting(Instant),
    Draft { before: String, selected: String },
}

pub struct Preview {
    request: Option<Request>,
    pub sentence: String,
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
            request: None,
            sentence: String::new(),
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

    fn reset(&mut self, now: Instant) {
        let next = self.seq + 1;
        *self = Self::new(now);
        self.seq = next;
    }

    #[cfg(any(target_os = "macos", test))]
    pub fn request_once(&mut self, now: Instant) {
        self.reset(now);
        self.request = Some(Request::Waiting(now));
    }

    pub fn requested(&self) -> bool {
        self.request.is_some()
    }

    #[cfg(target_os = "macos")]
    pub fn cancel_request(&mut self, now: Instant) {
        if self.requested() {
            self.reset(now);
        }
    }

    /// Something was clicked on it: it stays a while from now.
    pub fn touch(&mut self, now: Instant) {
        self.appeared = now;
    }

    /// Whether a translation ask is still pending or lines are held for display.
    pub fn is_waiting(&self) -> bool {
        self.requested() || (!self.asked && !self.sentence.is_empty()) || !self.complete || !self.line.is_empty()
    }

    /// Asked again on the next tick (a word's status changed: its colour).
    pub fn redo(&mut self) {
        self.sentence.clear();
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
        // Accessibility may need a moment to expose the focused field. Once
        // captured, even a trailing space ends the request. Never translate
        // the next draft just because an old answer arrived late.
        if let Some(request) = &self.request {
            match (request, i.field.as_ref()) {
                (_, Some(f)) if f.secure => {}
                (Request::Waiting(since), _) if i.now.duration_since(*since) >= Duration::from_secs(3) => {}
                (Request::Waiting(_), None) => return out,
                (Request::Waiting(_), Some(f)) if f.before.is_empty() && f.selected.is_empty() => {
                    self.place = Place { frame: f.frame, caret: f.caret };
                    return out;
                }
                (Request::Waiting(_), Some(_)) => return self.capture(i, answer, render),
                (Request::Draft { before, selected }, Some(f)) if before == &f.before && selected == &f.selected && self.swapped.is_empty() => {
                    return self.capture(i, answer, render);
                }
                _ => {}
            }
            self.reset(i.now);
            out.close_card = true;
            return out;
        }
        self.capture(i, answer, render)
    }

    fn capture(&mut self, i: Inputs, answer: Option<Shown>, render: &dyn Fn(&Shown) -> Vec<Row>) -> Outputs {
        let mut out = Outputs::default();
        let Some(field) = i.field.filter(|f| !f.secure) else {
            self.sentence.clear();
            self.line.clear();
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
            if self.requested() {
                self.reset(i.now);
                return out;
            }
            if !self.sentence.is_empty() {
                // An answer still on its way for the old sentence is dropped.
                self.drop_answers();
            }
            self.sentence.clear();
            // A new or emptied field starts blank, not with the last translation.
            self.line.clear();
            return out;
        }
        if matches!(self.request, Some(Request::Waiting(_))) {
            self.request = Some(Request::Draft { before: field.before, selected: field.selected });
        }
        if self.sentence != sentence {
            // Another sentence (not this one typed on): the old translation goes at once.
            let n = self.sentence.chars().count().min(sentence.chars().count()).min(12);
            if n == 0 || self.sentence.chars().take(n).ne(sentence.chars().take(n)) {
                self.line.clear();
                out.close_card = true;
            } else {
                // Typed on: lines still waiting were for the old words.
                self.line.retain(|r| !r.toks.iter().any(|t| t.key == PENDING));
            }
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
        if !self.asked && (self.requested() || i.now.duration_since(self.changed) >= PAUSE) {
            self.asked = true;
            self.complete = false;
            self.drop_answers();
            let langs: Vec<String> = if i.shown == 0 { i.langs.to_vec() } else { i.langs.iter().take(i.shown + 2).cloned().collect() };
            self.asking = sentence.clone();
            out.ask = Some(Ask { explicit: self.requested(), seq: self.seq, text: sentence, from: "en".into(), langs, max: if i.shown == 0 { usize::MAX } else { i.shown } });
        }
        if let Some(shown) = answer.filter(|s| s.seq == self.seq) {
            self.line = render(&shown);
            self.line_for = self.asking.clone();
            // It shows when the last language is in: counted from then.
            if shown.pending.is_empty() {
                self.appeared = i.now;
            }
            self.complete = shown.pending.is_empty();
        }
        // Not while typing; once stopped, when every language is in, all
        // together; then for as long as the field has the sentence (owner,
        // 2026-11-12: it shouldn't go away over time). It goes with typing,
        // an emptied field, or leaving the field.
        // Every line already in for this very sentence (from the session's
        // cache, say): it may show once typing pauses, not after the full wait
        // (owner, 2026-11-11: show it sooner when it's ready).
        let ready = self.complete && self.line_for == self.sentence;
        let typing = i.now.duration_since(self.changed) < if ready { PAUSE } else { STILL };
        out.show = (self.requested() || (!typing && self.complete) || i.held) && !self.line.is_empty();
        if self.requested() && self.complete && self.line.is_empty() {
            self.reset(i.now);
        }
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

    #[test]
    fn one_request_is_immediate_and_ends_on_an_edit() {
        let mut r = Run::new();
        r.p.request_once(r.t0);
        let a = r.tick(0, "Bonjour. Où est la gare ?", None).ask.unwrap();
        assert!(a.explicit);
        assert_eq!(a.text, "Où est la gare ?");
        assert!(r.tick(1, "Bonjour. Où est la gare ?", Some(answer(a.seq, "Wo ist der Bahnhof?", &[]))).show);
        let edit = r.tick(2, "Bonjour. Où est la gare ? ", None);
        assert!(edit.close_card && !edit.show && edit.ask.is_none());
        assert!(!r.p.requested() && !r.p.is_waiting());
    }

    #[test]
    fn an_edited_request_cannot_reopen_when_an_answer_arrives() {
        let mut r = Run::new();
        r.p.request_once(r.t0);
        let a = r.tick(0, "Bonjour", None).ask.unwrap();
        assert!(r.tick(1, "Bonjour à tous", None).close_card);
        assert!(!r.p.requested());
        r.p.request_once(r.t0 + Duration::from_millis(2));
        let next = r.tick(2, "Bonjour", Some(answer(a.seq, "Guten Tag", &[])));
        assert!(!next.show && next.ask.unwrap().seq != a.seq);
    }

    #[test]
    fn explicit_requests_still_protect_sensitive_fields_and_time_out() {
        let mut r = Run::new();
        r.p.request_once(r.t0);
        assert!(r.tick(0, "sk-1234567890123456", None).ask.is_none());
        assert!(!r.p.requested());
        r.p.request_once(r.t0);
        assert!(r.tick(0, "", None).ask.is_none());
        assert!(r.p.is_waiting());
        assert!(r.tick(3000, "", None).ask.is_none());
        assert!(!r.p.requested());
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
        let o = r.tick(250, "Je", None);
        let ask = o.ask.expect("asked after a pause");
        assert_eq!(ask.text, "Je");
        // One language in, one to come: not yet.
        assert!(!r.tick(400, "Je", Some(answer(ask.seq, "I", &["de"]))).show);
        // Every line in once typing has paused: it shows at once.
        assert!(r.tick(450, "Je", Some(answer(ask.seq, "I", &[]))).show);
    }

    #[test]
    fn a_line_still_coming_waits_for_the_full_pause() {
        let mut r = Run::new();
        r.tick(0, "Je", None);
        let ask = r.tick(250, "Je", None).ask.unwrap();
        // Typed on: the line in hand was for "Je", so the full wait holds.
        r.tick(300, "Je", Some(answer(ask.seq, "I", &[])));
        assert!(!r.tick(350, "Je v", None).show);
        assert!(!r.tick(600, "Je v", None).show);
    }

    #[test]
    fn hidden_while_typing_and_answers_for_old_words_dropped() {
        let mut r = Run::new();
        r.tick(0, "Hello", None);
        let ask = r.tick(250, "Hello", None).ask.unwrap();
        r.tick(300, "Hello", Some(answer(ask.seq, "Bonjour", &[])));
        assert!(r.tick(800, "Hello", None).show);
        // A key: hidden, and the late answer for "Hello" isn't taken for "Hello t".
        assert!(!r.tick(900, "Hello t", None).show);
        r.tick(950, "Hello t", Some(answer(ask.seq, "Bonjour", &[])));
        assert_eq!(r.p.line_for, "Hello");
    }

    #[test]
    fn stays_while_the_sentence_is_there() {
        let mut r = Run::new();
        r.tick(0, "Hi", None);
        let ask = r.tick(250, "Hi", None).ask.unwrap();
        r.tick(600, "Hi", Some(answer(ask.seq, "Salut", &[])));
        assert!(r.tick(600 + 7_900, "Hi", None).show);
        assert!(r.tick(600 + 120_000, "Hi", None).show, "no time limit (owner, 2026-11-12)");
        assert!(r.hover(600 + 120_500, "Hi").show);
        assert!(!r.tick(600 + 121_000, "Hi t", None).show, "typing hides it");
    }

    #[test]
    fn a_new_line_or_empty_field_starts_blank() {
        let mut r = Run::new();
        r.tick(0, "Hi", None);
        let ask = r.tick(250, "Hi", None).ask.unwrap();
        r.tick(600, "Hi", Some(answer(ask.seq, "Salut", &[])));
        assert!(r.tick(700, "Hi", None).show);
        assert!(!r.tick(800, "Hi\n", None).show);
        assert!(r.p.line.is_empty());
        r.tick(900, "Hi", None);
        assert!(!r.tick(1000, "", None).show);
        // Discord's empty box: a zero-width character, which is no text.
        let z = r.tick(1100, "\u{FEFF}", None);
        assert!(!z.show && z.ask.is_none());
        assert!(r.tick(1500, "\u{200B}", None).ask.is_none(), "nothing asked for it either");
    }

    #[test]
    fn nothing_secret_is_asked_or_shown() {
        let mut r = Run::new();
        r.tick(0, "my key sk-proj-abcdefghijklmnop1234", None);
        assert!(r.tick(400, "my key sk-proj-abcdefghijklmnop1234", None).ask.is_none());
        let i = Inputs { now: r.t0, off: false, field: Some(Field { secure: true, before: "hunter2".into(), ..Default::default() }), held: false, shown: 6, langs: &r.langs };
        assert!(r.p.tick(i, None, &render).ask.is_none());
    }

    #[test]
    fn a_swapped_sentence_isnt_translated_back() {
        let mut r = Run::new();
        r.p.swapped_in("Je vais".into());
        r.tick(0, "Je vais", None);
        assert!(r.tick(400, "Je vais à", None).ask.is_none());
        // Something else typed: back to normal.
        r.tick(500, "Hello", None);
        assert!(r.tick(800, "Hello", None).ask.is_some());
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
        assert_eq!(r.tick(1300, "Hi. We went to", None).ask.unwrap().text, "We went to");
    }

}

/// Characters with no look of their own: zero-width spaces and joiners,
/// direction marks, the byte-order mark.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}
