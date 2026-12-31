//! The typing preview stays clear of the editor without taking focus.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor, NSEvent, NSEventMask, NSEventType, NSFont, NSPanel, NSScreen, NSTextField, NSTitlePosition,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSSize, NSString};

use crate::badges::{Badge, Features};
use crate::model::{Place, Rect};
pub use crate::model::{Row, Tok};
use ccez_keys_core::Ruby;

const MAX_W: f64 = 880.0;
const PAD_X: f64 = 12.0;
const PAD_Y: f64 = 7.0;

#[derive(Clone, Copy, Default)]
pub enum Editor {
    #[default]
    Standard,
    Chat,
    Attached(Rect),
}

impl Editor {
    fn beside_files(self, field: Rect) -> Option<(f64, f64)> {
        let Self::Attached(files) = self else { return None };
        let x = files.x + files.w + 8.0;
        Some((x, field.x + field.w - x))
    }
}

/// The system counts consecutive clicks using the user's speed and distance settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Left(isize),
    Right,
    Activate,
}

type PreviewClick = Box<dyn Fn(isize, Press)>;
/// The preview was dragged: its top-left now (points from the top-left of the
/// first screen), and whether the drag just ended (`true`) or is still moving.
type PreviewMoved = Box<dyn Fn(f64, f64, bool)>;

fn fire(tag: isize, press: Press) {
    CLICK.with(|c| if let Some(f) = c.borrow().as_ref() { f(tag, press) });
}

fn moved(x: f64, y: f64, done: bool) {
    MOVED.with(|m| if let Some(f) = m.borrow().as_ref() { f(x, y, done) });
}

thread_local! {
    /// What a click on a word or a card button does (set by the app).
    pub static CLICK: std::cell::RefCell<Option<PreviewClick>> = const { std::cell::RefCell::new(None) };
    /// The preview was dragged (set by the app): where its top-left sits.
    pub static MOVED: std::cell::RefCell<Option<PreviewMoved>> = const { std::cell::RefCell::new(None) };
}

/// How far the pointer moves before a press on the preview becomes a drag.
const DRAG_SLOP: f64 = 3.0;

/// The preview's own words and the gaps beside them can be dragged; card
/// actions and the toast's Undo stay ordinary buttons.
fn drags_preview(tag: isize) -> bool {
    tag >= 0 || tag <= row_tag(0)
}

objc2::define_class!(
    #[unsafe(super(objc2_foundation::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "CcezKeysClicker"]
    pub struct Clicker;

    impl Clicker {
        #[unsafe(method(clicked:))]
        fn clicked(&self, sender: &NSButton) {
            use objc2_app_kit::{NSApplication, NSEventType};
            // Keep NSButton's normal tracking (including dragging off to cancel).
            // Keyboard and accessibility activations aren't mouse clicks.
            let Some(window) = sender.window() else { return };
            let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
            let press = match event.as_deref().filter(|e| matches!(e.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseUp)
                && e.windowNumber() == window.windowNumber()) {
                Some(e) => Press::Left(e.clickCount()),
                None => Press::Activate,
            };
            fire(sender.tag(), press);
        }
    }
);

/// The toast's Undo button.
pub const UNDO_TAG: isize = -9;
pub const COPY_TAG: isize = -4;
pub const DICTIONARY_TAG: isize = -5;

/// A transient icon keeps its button's click target and an explicit spoken name.
#[derive(Clone, Copy)]
struct CardAction {
    tag: isize,
    icon: &'static str,
    name: &'static str,
}

impl CardAction {
    const LEARNING: Self = Self { tag: -2, icon: "🌱", name: "Learning" };
    const KNOWN: Self = Self { tag: -3, icon: "🧠", name: "Known" };
    const DICTIONARY: Self = Self { tag: DICTIONARY_TAG, icon: "📖", name: "Dictionary" };
    const BACK: Self = Self { icon: "↩️", name: "Back to meaning", ..Self::DICTIONARY };
    const COPY: Self = Self { tag: COPY_TAG, icon: "📋", name: "Copy word" };
    const COPIED: Self = Self { icon: "✅", name: "Copied", ..Self::COPY };
    const FAILED: Self = Self { icon: "⚠️", name: "Copy failed", ..Self::COPY };
    const ROW: [Self; 4] = [Self::LEARNING, Self::KNOWN, Self::DICTIONARY, Self::COPY];

    fn apply(self, button: &NSButton) {
        use objc2_app_kit::NSAccessibility;
        let name = NSString::from_str(self.name);
        button.setTitle(&NSString::from_str(self.icon));
        button.setToolTip(Some(&name));
        button.setAccessibilityLabel(Some(&name));
    }
}

/// A word's click tag: row * WORDS + its index in the row.
pub const WORDS: isize = 100_000;

objc2::define_class!(
    /// Preview and card buttons share hover and secondary click handling.
    #[unsafe(super(NSButton, objc2_app_kit::NSControl, objc2_app_kit::NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "CcezKeysButton"]
    pub struct LineButton;

    impl LineButton {
        // The foreground app can reset the cursor between moves over a floating panel.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &objc2_app_kit::NSEvent) {
            self.card_hover(true);
            objc2_app_kit::NSCursor::pointingHandCursor().set();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &objc2_app_kit::NSEvent) {
            objc2_app_kit::NSCursor::pointingHandCursor().set();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &objc2_app_kit::NSEvent) {
            self.card_hover(false);
            objc2_app_kit::NSCursor::arrowCursor().set();
        }

        // Treat Control-click as a secondary click, even if Control is
        // released before mouse-up. A preview word or gap is held still for a
        // click (and double-click) or dragged to move the panel; card buttons
        // and Undo keep NSButton's normal tracking.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &objc2_app_kit::NSEvent) {
            if event.modifierFlags().contains(objc2_app_kit::NSEventModifierFlags::Control) {
                fire(self.tag(), Press::Right);
            } else if drags_preview(self.tag()) {
                self.drag(event);
            } else {
                unsafe { let _: () = objc2::msg_send![super(self), mouseDown: event]; }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &objc2_app_kit::NSEvent) {
            fire(self.tag(), Press::Right);
        }
    }
);

impl LineButton {
    fn card_hover(&self, on: bool) {
        let tag = self.tag();
        if CardAction::ROW.iter().any(|a| a.tag == tag)
            && let Some(layer) = self.layer()
        {
            let tint = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.07);
            layer.setBackgroundColor(on.then(|| tint.CGColor()).as_deref());
        }
    }

    /// Watches the pointer after a press on a preview word or gap, until it is
    /// released. Still (under `DRAG_SLOP` points) it is a click, counted as
    /// the button counts clicks, so double-click replacement is unchanged.
    /// Pulled past that, the panel follows the pointer (owner, 2026-12-19),
    /// stays inside the screen it is on, and the release ends the drag without
    /// clicking the word.
    fn drag(&self, down: &NSEvent) {
        use objc2_app_kit::{NSCursor, NSApplication, NSEventTrackingRunLoopMode};
        let Some(window) = self.window() else { return };
        let app = NSApplication::sharedApplication(self.mtm());
        let start = window.convertPointToScreen(down.locationInWindow());
        let clicks = down.clickCount();
        let origin = window.frame().origin;
        let (w, h) = (window.frame().size.width, window.frame().size.height);
        let far = NSDate::distantFuture();
        let mask = NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        let mut dragging = false;
        let mut at: Option<(f64, f64)> = None;
        loop {
            let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(mask, Some(&far), unsafe { &NSEventTrackingRunLoopMode }, true) else { break };
            if event.r#type() == NSEventType::LeftMouseDragged {
                let p = window.convertPointToScreen(event.locationInWindow());
                let travel = (p.x - start.x, p.y - start.y);
                if !dragging {
                    if travel.0.hypot(travel.1) < DRAG_SLOP {
                        continue;
                    }
                    dragging = true;
                    NSCursor::closedHandCursor().set();
                }
                let frames: Vec<Rect> = NSScreen::screens(self.mtm())
                    .iter()
                    .map(|s| {
                        let f = s.visibleFrame();
                        Rect { x: f.origin.x, y: f.origin.y, w: f.size.width, h: f.size.height }
                    })
                    .collect();
                let (ox, oy) = dragged_origin((origin.x, origin.y), travel, (w, h), (p.x, p.y), &frames);
                if at != Some((ox, oy)) {
                    window.setFrameOrigin(NSPoint::new(ox, oy));
                    at = Some((ox, oy));
                    if ox != origin.x || oy != origin.y {
                        moved(ox, primary_h(self.mtm()) - (oy + h), false);
                    }
                }
            } else if event.r#type() == NSEventType::LeftMouseUp {
                if dragging {
                    NSCursor::arrowCursor().set();
                    if let Some((ox, oy)) = at {
                        moved(ox, primary_h(self.mtm()) - (oy + h), true);
                    }
                } else {
                    fire(self.tag(), Press::Left(clicks));
                }
                break;
            } else {
                break;
            }
        }
    }
}

/// The main screen's height, in points.
fn primary_h(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm).firstObject().map(|s| s.frame().size.height).unwrap_or(900.0)
}

/// Where a dragged panel goes (Cocoa coordinates, from the foot of the first
/// screen): its `origin` moved by the pointer's `travel`, slid inside the
/// visible frame under the pointer. Fall back to the screen the panel
/// overlaps, then the screen it started on or the primary screen.
fn dragged_origin(origin: (f64, f64), travel: (f64, f64), size: (f64, f64), pointer: (f64, f64), screens: &[Rect]) -> (f64, f64) {
    let (x, y) = (origin.0 + travel.0, origin.1 + travel.1);
    let inside = |s: &&Rect, x: f64, y: f64| x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h;
    let on = screens
        .iter()
        .find(|s| inside(s, pointer.0, pointer.1))
        .or_else(|| screens.iter().find(|s| x + size.0 > s.x && x < s.x + s.w && y + size.1 > s.y && y < s.y + s.h))
        .or_else(|| screens.iter().find(|s| inside(s, origin.0, origin.1)))
        .or_else(|| screens.first());
    on.map_or((x, y), |s| (x.clamp(s.x, (s.x + s.w - size.0).max(s.x)), y.clamp(s.y, (s.y + s.h - size.1).max(s.y))))
}

/// Where a dragged preview sits: its top-left as kept (`at`, from the top of
/// the first screen), slid inside the visible frame `vis` (Cocoa coordinates)
/// of the screen it is on.
fn pinned_spot((w, h): (f64, f64), at: (f64, f64), primary_h: f64, vis: Rect) -> (f64, f64) {
    let x = at.0.clamp(vis.x, (vis.x + vis.w - w).max(vis.x));
    let y = (primary_h - at.1 - h).clamp(vis.y, (vis.y + vis.h - h).max(vis.y));
    (x, y)
}

pub(crate) fn reduce_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Fades a panel in (from wherever it is) or out (then takes it off screen,
/// unless `on` says it was asked back meanwhile).
pub(crate) fn fade(panel: &NSPanel, visible: bool, on: std::rc::Rc<std::cell::Cell<bool>>) {
    fade_over(panel, visible, on, if visible { 0.18 } else { 0.3 });
}

/// [fade], taking `secs`.
pub(crate) fn fade_over(panel: &NSPanel, visible: bool, on: std::rc::Rc<std::cell::Cell<bool>>, secs: f64) {
    use objc2::Message;
    use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext};
    if reduce_motion() {
        if visible {
            panel.setAlphaValue(1.0);
            if !panel.isVisible() {
                panel.orderFrontRegardless();
            }
        } else if !on.get() {
            panel.orderOut(None);
        }
        return;
    }
    if visible && !panel.isVisible() {
        panel.setAlphaValue(0.0);
        panel.orderFrontRegardless();
    }
    let target = panel.retain();
    let change = block2::RcBlock::new(move |ctx: std::ptr::NonNull<NSAnimationContext>| {
        unsafe { ctx.as_ref() }.setDuration(secs);
        target.animator().setAlphaValue(if visible { 1.0 } else { 0.0 });
    });
    let gone = panel.retain();
    let done = block2::RcBlock::new(move || {
        if !visible && !on.get() {
            gone.orderOut(None);
        }
    });
    NSAnimationContext::runAnimationGroup_completionHandler(&change, Some(&done));
}

/// The pointing hand over each action, even though the preview never has focus.
fn pointer(b: &NSButton) {
    use objc2::AllocAnyThread;
    use objc2_app_kit::{NSTrackingArea, NSTrackingAreaOptions};
    let opts = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), b.bounds(), opts, Some(b), None) };
    b.addTrackingArea(&area);
}

/// A borderless button of the preview's kind (right-click aware).
fn line_button(mtm: MainThreadMarker, title: &str, clicker: &Clicker) -> Retained<NSButton> {
    let _ = mtm;
    let b: Retained<LineButton> =
        unsafe { objc2::msg_send![<LineButton as objc2::ClassType>::class(), buttonWithTitle: &*NSString::from_str(title), target: Some(clicker), action: Some(objc2::sel!(clicked:))] };
    Retained::into_super(b)
}

fn grammar_badge(mtm: MainThreadMarker, badge: &Badge, tooltip: &str) -> Option<Retained<objc2_app_kit::NSImageView>> {
    use objc2::AnyThread;
    use objc2_app_kit::{NSImage, NSImageView};
    let image = NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(badge.svg))?;
    let name = NSString::from_str(tooltip);
    image.setAccessibilityDescription(Some(&name));
    let icon = NSImageView::imageViewWithImage(&image, mtm);
    icon.setToolTip(Some(&name));
    Some(icon)
}

#[derive(Clone, Copy, Default)]
pub struct CardForm<'a> {
    pub sub: &'a str,
    pub verb: bool,
    pub hints: &'a str,
    pub lang: &'a str,
    pub readings: bool,
}

struct CardText<'a> {
    reading: &'a str,
    features: Features,
    hover: String,
    verb: Option<&'a str>,
    base: Option<&'a str>,
}

impl<'a> CardForm<'a> {
    // card_face encodes an optional reading, grammar tags and a lemma.
    // Separate them once so a reading can never be interpreted as a tag.
    fn parse(self, head: &str) -> CardText<'a> {
        let (reading, grammar, base) = match self.sub.rsplit_once(" · ") {
            Some((info, lemma)) => {
                let (reading, grammar) = info.rsplit_once("   ").unwrap_or(("", info));
                (reading, grammar, (!lemma.is_empty() && lemma != head).then_some(lemma))
            }
            None => (self.sub, "", None),
        };
        let reading = if !self.readings && matches!(self.lang.split('-').next(), Some("ja" | "zh")) { "" } else { reading };
        let features = Features::parse(grammar, self.hints);
        let hover = match grammar {
            "⏪ plain" => "Plain past (た-form)".into(),
            "⏪ polite" => "Polite past".into(),
            "⏪ plain negative" => "Plain past · Negative".into(),
            "⏪ polite negative" => "Polite past · Negative".into(),
            _ => features.summary(),
        };
        let (verb, base) = if self.verb { (base, None) } else { (None, base) };
        CardText { reading, features, hover, verb, base }
    }
}

// Split readings only when they line up. Compound kanji can have a shared
// reading. For an ambiguous split, center it over the whole word.
fn heading_runs(lang: &str, head: &str, reading: &str) -> Vec<Ruby> {
    if reading.is_empty() || reading == head || head.chars().count() > 24 || reading.chars().count() > 96 {
        return Vec::new();
    }
    let han = |c: char| matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x3005 | 0x20000..=0x323af);
    match lang.split('-').next() {
        Some("ja") if head.chars().any(han) => ccez_keys_core::ruby_split(head.into(), reading.into()),
        Some("zh") if head.chars().all(han) => {
            let syllables = reading.split_whitespace();
            if syllables.clone().count() == head.chars().count() {
                head.chars().zip(syllables).map(|(ch, rt)| Ruby { text: ch.into(), rt: rt.into() }).collect()
            } else {
                vec![Ruby { text: head.into(), rt: reading.into() }]
            }
        }
        _ => Vec::new(),
    }
}

/// A dictionary may append the number of the base form to an inherited
/// definition, even though the user clicked the opposite inflection.
pub fn card_gloss(sub: &str, gloss: &str) -> String {
    let Some((info, _)) = sub.rsplit_once(" · ") else { return gloss.to_owned() };
    let grammar = info.rsplit_once("   ").map_or(info, |(_, g)| g);
    let mut tags = grammar.split(|c: char| c.is_whitespace() || c == '/');
    let singular = tags.clone().any(|t| matches!(t, "singular" | "👤"));
    let plural = tags.any(|t| matches!(t, "plural" | "👨‍👨‍👧‍👦"));
    let suffix = match (singular, plural) {
        (false, true) => " (singular)",
        (true, false) => " (plural)",
        _ => return gloss.to_owned(),
    };
    gloss.split('\n').map(|line| line.split("; ").map(|sense| sense.strip_suffix(suffix).unwrap_or(sense)).collect::<Vec<_>>().join("; ")).collect::<Vec<_>>().join("\n")
}

pub struct View {
    panel: Retained<NSPanel>,
    bg: Retained<NSBox>,
    shown: std::rc::Rc<std::cell::Cell<bool>>,
    /// What's laid out now (rebuilt only when it changes).
    rows: std::cell::RefCell<Vec<Row>>,
    size: std::cell::Cell<(f64, f64)>,
    pub clicker: Retained<Clicker>,
    card: Retained<NSPanel>,
    card_bg: Retained<NSBox>,
    pub card_open: std::sync::Arc<std::sync::atomic::AtomicBool>,
    card_labels: std::cell::RefCell<Option<CardLabels>>,
    card_size: std::cell::Cell<(f64, f64)>,
    card_word: std::cell::Cell<isize>,
    copy_until: std::cell::Cell<Option<std::time::Instant>>,
    /// Shift-scroll starts each translation this many words in, capped at its last full view.
    offset: std::cell::Cell<usize>,
    layout: std::cell::Cell<(f64, usize)>,
    editor: std::cell::Cell<Editor>,
    place: std::cell::Cell<Place>,
    /// Where the owner dragged the preview to (top-left, from the top of the
    /// first screen, in points). While set, the preview stays there; `spot()`
    /// only places it until the first drag or after "Put preview back".
    pinned: std::cell::Cell<Option<(f64, f64)>>,
    toast: Retained<NSPanel>,
    toast_bg: Retained<NSBox>,
    toast_until: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    toast_timer: std::cell::Cell<Option<Retained<objc2_foundation::NSTimer>>>,
    toast_on: std::rc::Rc<std::cell::Cell<bool>>,
}

/// A row's click tag (-1000 - row): its punctuation and blank space read it aloud.
pub fn row_tag(row: usize) -> isize {
    -1000 - row as isize
}

fn click_row(tag: isize) -> usize {
    if tag >= 0 { (tag / WORDS) as usize } else { (row_tag(0) - tag) as usize }
}

// While Option is held, other languages can arrive between the first
// mouse-up and the double-click deadline. The clicked row must still match.
fn same_click_target(tag: isize, displayed: &[Row], next: &[Row]) -> bool {
    let i = click_row(tag);
    displayed.get(i).is_some_and(|r| !pending(r) && next.get(i) == Some(r))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Control(isize),
    Word { tag: isize, speak: bool },
    Read(usize),
    Replace(usize),
}

impl Click {
    pub fn single(tag: isize) -> Self {
        if tag >= 0 { Self::Word { tag, speak: true } } else { Self::Read((row_tag(0) - tag) as usize) }
    }
}

/// Only two primary clicks on the same live target can edit the field.
/// A native click count alone can span adjacent words or a rebuilt preview.
pub fn resolve_click(tag: isize, press: Press, pending: &mut Option<isize>) -> Option<Click> {
    let previous = pending.take();
    if tag < 0 && tag > row_tag(0) {
        return (press != Press::Right).then_some(Click::Control(tag));
    }
    match press {
        Press::Right => (tag >= 0).then_some(Click::Word { tag, speak: false }),
        Press::Activate => Some(Click::single(tag)),
        Press::Left(2) if previous == Some(tag) => Some(Click::Replace(click_row(tag))),
        Press::Left(2) if previous.is_none() => None,
        Press::Left(1 | 2) => {
            *pending = Some(tag);
            None
        }
        Press::Left(_) => None,
    }
}

const GAP: f64 = 4.0;
const TEXT: f64 = 14.0;
/// Japanese and Chinese a size up, their readings clear (owner: hard to read).
const CJK: f64 = 16.0;
const READING: f64 = 10.5;

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

pub(crate) fn rgb(r: f64, g: f64, b: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

pub(crate) fn label(mtm: MainThreadMarker, text: &str, size: f64, grey: bool) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize(size)));
    let c = if grey { 0.74 } else { 0.95 };
    l.setTextColor(Some(&rgb(c, c, c)));
    l.setUsesSingleLineMode(true);
    l.sizeToFit();
    l
}

fn pending(row: &Row) -> bool {
    row.toks.is_empty() || row.toks.iter().any(|t| t.key == crate::preview::PENDING)
}

/// Each range keeps the original token indices for word cards. Only the last
/// visible line can lose words, and only at its end.
#[derive(Debug, PartialEq)]
struct Line {
    tokens: std::ops::Range<usize>,
    more: bool,
}

fn wrap(toks: &[Tok], widths: &[f64], limit: f64, dots: f64, lines: usize, offset: usize) -> (Vec<Line>, usize) {
    let space = |i: usize| toks[i].text.trim().is_empty();
    let mut start = 0;
    let mut moved = 0;
    let mut out = Vec::with_capacity(lines);
    loop {
        out.clear();
        let mut i = start;
        while i < widths.len() {
            let first = i;
            let mut used = 0.0;
            while i < widths.len() && used + widths[i] <= limit {
                used += widths[i];
                i += 1;
            }
            // A single oversized token is tail-truncated by its native button.
            i = i.max(first + 1);
            let mut next = i;
            while next < widths.len() && space(next) {
                next += 1;
            }
            // Keep closing punctuation with its word on a wrapped line.
            if out.len() + 1 < lines && next < widths.len() && toks[next].text.starts_with(['.', ',', '?', '!', '。', '，', '？', '！']) {
                while i > first + 1 && space(i - 1) {
                    i -= 1;
                }
                if i > first + 1 {
                    i -= 1;
                    next = i;
                }
            }
            let more = out.len() + 1 == lines && next < widths.len();
            while i > first + 1 && (space(i - 1) || (more && used + dots > limit)) {
                i -= 1;
                used -= widths[i];
            }
            out.push(Line { tokens: first..i, more });
            if more {
                break;
            }
            i = next;
        }
        // Clamp each language independently. Shorter translations stay intact.
        if moved == offset || !out.last().is_some_and(|l| l.more) {
            break;
        }
        let Some(next) = (start + 1..widths.len()).find(|&i| toks[i].word) else { break };
        start = next;
        moved += 1;
    }
    (out, moved)
}

/// A word as a borderless button: a Learning word underlined in coral, as
/// on the phone's strip (owner, 2026-11-13: "the underline had its own
/// colour"), a known one dimmed. A click opens its card.
fn word_button(mtm: MainThreadMarker, clicker: &Clicker, t: &Tok, size: f64, tag: isize) -> Retained<NSButton> {
    use objc2_foundation::{NSAttributedString, NSDictionary};
    let b = line_button(mtm, &t.text, clicker);
    b.setBordered(false);
    b.setTag(tag);
    let learning_word = t.status == 1 && t.word && !t.key.is_empty();
    let coral = rgb(0.98, 0.55, 0.45);
    let color = match t.status {
        1 if !learning_word => coral.clone(),
        2 => rgb(0.55, 0.55, 0.58),
        _ => rgb(0.95, 0.95, 0.95),
    };
    let font = NSFont::systemFontOfSize(size);
    let one = objc2_foundation::NSNumber::new_isize(1);
    let attrs = unsafe {
        if learning_word {
            NSDictionary::<objc2_foundation::NSString, objc2::runtime::AnyObject>::from_slices(
                &[objc2_app_kit::NSFontAttributeName, objc2_app_kit::NSForegroundColorAttributeName, objc2_app_kit::NSUnderlineStyleAttributeName, objc2_app_kit::NSUnderlineColorAttributeName],
                &[&*font as &objc2::runtime::AnyObject, &*color as &objc2::runtime::AnyObject, &*one as &objc2::runtime::AnyObject, &*coral as &objc2::runtime::AnyObject],
            )
        } else {
            NSDictionary::<objc2_foundation::NSString, objc2::runtime::AnyObject>::from_slices(
                &[objc2_app_kit::NSFontAttributeName, objc2_app_kit::NSForegroundColorAttributeName],
                &[&*font as &objc2::runtime::AnyObject, &*color as &objc2::runtime::AnyObject],
            )
        }
    };
    let title = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(&t.text), &attrs) };
    b.setAttributedTitle(&title);
    // As wide as the word itself: a button's own padding spread the words apart.
    let w = objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*title).width.ceil() + 1.0;
    b.sizeToFit();
    let h = b.frame().size.height;
    b.setFrame(rect(0.0, 0.0, w, h));
    pointer(&b);
    b
}

/// For checks (`--preview-words`): `words` ("text:status", status 0 new,
/// 1 learning, 2 known) drawn as the preview draws them, into a PNG;
/// nothing comes on screen.
pub fn words_picture(mtm: MainThreadMarker, words: &[(String, u8)], out: &std::path::Path) -> bool {
    let clicker: Retained<Clicker> = unsafe { objc2::msg_send![Clicker::alloc(mtm), init] };
    let bg = NSBox::new(mtm);
    bg.setBoxType(NSBoxType::Custom);
    bg.setTitlePosition(NSTitlePosition::NoTitle);
    bg.setBorderWidth(0.0);
    bg.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(0.12, 0.12, 0.13, 0.97));
    bg.setContentViewMargins(NSSize::new(0.0, 0.0));
    let Some(content) = bg.contentView() else { return false };
    let mut x = 10.0;
    for (text, status) in words {
        let t = Tok { text: text.clone(), reading: String::new(), word: true, key: text.clone(), status: *status };
        let b = word_button(mtm, &clicker, &t, TEXT, 0);
        let f = b.frame().size;
        b.setFrame(rect(x, 10.0, f.width, f.height));
        content.addSubview(&b);
        x += f.width + TEXT * 0.28;
    }
    bg.setFrame(rect(0.0, 0.0, x + 10.0, 50.0));
    let bounds = bg.bounds();
    let Some(rep) = bg.bitmapImageRepForCachingDisplayInRect(bounds) else { return false };
    bg.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let png = unsafe { rep.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::PNG, &objc2_foundation::NSDictionary::new()) };
    png.is_some_and(|d| std::fs::write(out, d.to_vec()).is_ok())
}

pub(crate) fn new_panel(mtm: MainThreadMarker) -> (Retained<NSPanel>, Retained<NSBox>) {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), rect(0.0, 0.0, 200.0, 30.0), style, NSBackingStoreType::Buffered, false);
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setLevel(101);
    panel.setHidesOnDeactivate(false);
    // Clicks reach the words without taking focus from the app being typed in.
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Transient);
    let bg = NSBox::new(mtm);
    bg.setBoxType(NSBoxType::Custom);
    bg.setTitlePosition(NSTitlePosition::NoTitle);
    bg.setBorderWidth(0.0);
    bg.setCornerRadius(9.0);
    bg.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(0.12, 0.12, 0.13, 0.97));
    bg.setContentViewMargins(NSSize::new(0.0, 0.0));
    panel.setContentView(Some(&bg));
    (panel, bg)
}

/// Where the preview goes, in Cocoa's coordinates (from the foot of the main
/// screen): `place` is in Accessibility's (from the top of the primary
/// screen, `primary_h` tall), `vis` is the screen's visible area in Cocoa's.
///
/// Align the translation with the start of the editor, above it when possible.
/// A document too tall to step around uses the line being edited instead.
fn spot((w, h): (f64, f64), place: Place, primary_h: f64, vis: Rect, editor: Editor) -> (f64, f64) {
    const GAP: f64 = 6.0;
    let (floor, ceil) = (vis.y + 4.0, vis.y + vis.h - 4.0);
    let (left, right) = (vis.x + 4.0, vis.x + vis.w - 4.0);
    let frame = place.frame.filter(|f| f.w > 1.0 && f.h > 1.0);
    // Electron answers with zero boxes, or ones outside the field: no guide.
    let caret = place.caret.filter(|c| {
        (c.x != 0.0 || c.y != 0.0)
            && c.h > 0.0
            && frame.is_none_or(|f| c.x >= f.x - 2.0 && c.x <= f.x + f.w + 2.0 && c.y + c.h >= f.y - 2.0 && c.y <= f.y + f.h + 2.0)
    });
    let clamp = |x: f64| x.min(right - w).max(left);
    let fits = |y: f64| y >= floor && y + h <= ceil;
    let around = |r: Rect, inset: bool| {
        let below = primary_h - (r.y + r.h) - h - GAP;
        let above = primary_h - r.y + GAP;
        // Chat editors may report just the text, without the padding and toolbar.
        let padded = if inset { [above + 20.0, below - 60.0] } else { [above, below] };
        padded.into_iter().chain([above, below]).find(|&y| fits(y))
    };
    if let Some(f) = frame {
        if let Editor::Attached(files) = editor {
            // Sit just above the text beside the thumbnails. If they take up
            // the row, step outside the composer instead of covering an image.
            let y = primary_h - f.y + GAP;
            if let Some((x, room)) = editor.beside_files(f)
                && w <= room && x >= left && x + w <= right && fits(y)
            {
                return (x, y);
            }
            let composer = Rect { y: files.y, h: f.y + f.h - files.y + 60.0, ..f };
            if let Some(y) = around(composer, false) {
                return (clamp(f.x - PAD_X), y);
            }
        }
        if let Some(y) = around(f, matches!(editor, Editor::Chat)) {
            return (clamp(f.x - PAD_X), y);
        }
    }
    if let Some(c) = caret.or(frame) {
        let x = frame.map_or(c.x, |f| f.x);
        return (clamp(x - PAD_X), around(c, false).unwrap_or(floor));
    }
    (vis.x + (vis.w - w) / 2.0, vis.y + 24.0)
}

/// Keep the card over its word, on the side away from the editor.
fn card_spot(preview: Rect, word_x: f64, (w, h): (f64, f64), vis: Rect, prefer_above: bool) -> (f64, f64) {
    let left = vis.x + 4.0;
    let bottom = vis.y + 4.0;
    let right = (vis.x + vis.w - w - 4.0).max(left);
    let top = (vis.y + vis.h - h - 4.0).max(bottom);
    let above = preview.y + preview.h + 6.0;
    let below = preview.y - 6.0 - h;
    let (preferred, other) = if prefer_above { (above, below) } else { (below, above) };
    let x = (word_x - w / 2.0).clamp(left, right);
    if preferred >= bottom && preferred <= top {
        return (x, preferred);
    }
    // At the very edge, try beside the preview before covering the field.
    let mut sides = [preview.x + preview.w + 6.0, preview.x - 6.0 - w];
    if word_x < preview.x + preview.w / 2.0 {
        sides.reverse();
    }
    if let Some(side) = sides.into_iter().find(|&x| x >= left && x <= right) {
        return (side, preview.y.clamp(bottom, top));
    }
    (x, other.clamp(bottom, top))
}

const CARD_PAD: f64 = 14.0;
const CARD_MAX_WIDTH: f64 = 248.0;
const ACTION_W: f64 = 36.0;
const ACTION_H: f64 = 28.0;
const ACTION_Y: f64 = 6.0;
const BADGE_W: f64 = 21.0;
const BADGE_H: f64 = 18.0;

// One column for each aligned reading and its base. The same frames are
// reused when the definition finishes loading or Dictionary is toggled.
struct TitlePiece {
    text: Retained<NSTextField>,
    reading: Option<Retained<NSTextField>>,
    width: f64,
}

impl TitlePiece {
    fn new(mtm: MainThreadMarker, text: &str, rt: &str) -> Self {
        let text = label(mtm, text, 18.0, false);
        text.setFont(Some(&NSFont::systemFontOfSize_weight(18.0, unsafe { objc2_app_kit::NSFontWeightSemibold })));
        text.sizeToFit();
        let reading = (!rt.is_empty()).then(|| label(mtm, rt, 11.0, true));
        let width = text.frame().size.width.max(reading.as_ref().map_or(0.0, |l| l.frame().size.width)).ceil();
        Self { text, reading, width }
    }
}

// Wrap between annotated runs, never between a syllable and its character.
// Adjacent labels each have a two-point inset. Leave a single inset between.
const TITLE_INSET: f64 = 2.0;
fn title_lines(widths: impl Iterator<Item = f64>, limit: f64) -> Vec<std::ops::Range<usize>> {
    let mut lines = Vec::new();
    let mut line = 0..0;
    let mut x = 0.0;
    for width in widths {
        if !line.is_empty() && x + width > limit {
            let start = line.end;
            lines.push(line);
            line = start..start;
            x = 0.0;
        }
        line.end += 1;
        x += width - TITLE_INSET;
    }
    lines.push(line);
    lines
}

struct CardLabels {
    width: f64,
    actions: Retained<objc2_app_kit::NSView>,
    title: Vec<TitlePiece>,
    lines: Vec<std::ops::Range<usize>>,
    badges: Vec<Retained<objc2_app_kit::NSImageView>>,
    detail: Option<Retained<NSTextField>>,
    base: Option<Retained<NSTextField>>,
    meaning: Retained<NSTextField>,
}

impl CardLabels {
    fn new(mtm: MainThreadMarker, content: &objc2_app_kit::NSView, head: &str, form: CardForm<'_>) -> Self {
        let text = form.parse(head);
        let features = &text.features;
        let icons = features.visible(head).map(|b| grammar_badge(mtm, b, &features.tooltip(b))).collect::<Option<Vec<_>>>();
        // An unreadable image should leave the grammar available as text.
        let fallback = icons.is_none().then_some(text.hover.as_str());
        let badges = icons.unwrap_or_default();
        let padding = 2.0 * CARD_PAD + Self::badge_space(badges.len());
        let mut title: Vec<_> = heading_runs(form.lang, head, text.reading).into_iter().map(|r| TitlePiece::new(mtm, &r.text, &r.rt)).collect();
        let ruby = title.iter().any(|p| p.reading.is_some());
        if !ruby || title.iter().any(|p| p.width + padding > CARD_MAX_WIDTH) {
            // Keep a single wrapping field for ordinary text and indivisible
            // compounds. Preserve a shared reading above the latter.
            title = vec![TitlePiece::new(mtm, head, if ruby { text.reading } else { "" })];
        }
        let lines = title_lines(title.iter().map(|p| p.width), CARD_MAX_WIDTH - padding);
        let natural = title.iter().map(|p| p.width).sum::<f64>() - (title.len() - 1) as f64 * TITLE_INSET + padding;
        let width = natural.clamp(4.0 * ACTION_W + 16.0, CARD_MAX_WIDTH);
        for piece in &title {
            let word = &piece.text;
            if piece.width + padding > width {
                word.setUsesSingleLineMode(false);
                word.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByCharWrapping);
                word.setMaximumNumberOfLines(3);
                word.setAllowsExpansionToolTips(true);
                word.setToolTip(Some(&word.stringValue()));
            } else if !text.hover.is_empty() {
                word.setToolTip(Some(&NSString::from_str(&text.hover)));
            }
            content.addSubview(word);
            if let Some(rt) = &piece.reading {
                if rt.frame().size.width > width - padding {
                    rt.setUsesSingleLineMode(false);
                    rt.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
                    rt.setMaximumNumberOfLines(3);
                    rt.setToolTip(Some(&rt.stringValue()));
                    let w = width - padding;
                    rt.setFrame(rect(0.0, 0.0, w, rt.sizeThatFits(NSSize::new(w, 200.0)).height.ceil()));
                }
                content.addSubview(rt);
            }
        }
        for icon in &badges {
            content.addSubview(icon);
        }
        let reading = (!ruby && !text.reading.is_empty()).then_some(text.reading);
        let detail = [reading, fallback, text.verb].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let wrapped = |text: &str, size, grey, lines| {
            let l = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
            l.setFont(Some(&NSFont::systemFontOfSize(size)));
            let color = if grey { rgb(0.70, 0.70, 0.73) } else { rgb(0.91, 0.91, 0.93) };
            l.setTextColor(Some(&color));
            l.setMaximumNumberOfLines(lines);
            l.setAllowsExpansionToolTips(true);
            l.setPreferredMaxLayoutWidth(width - 2.0 * CARD_PAD);
            content.addSubview(&l);
            l
        };
        let detail = (!detail.is_empty()).then(|| wrapped(&detail, 12.0, true, 2));
        if let Some(line) = &detail
            && !text.hover.is_empty()
        {
            line.setToolTip(Some(&NSString::from_str(&text.hover)));
        }
        let base = text.base.map(|lemma| {
            let l = wrapped(&format!("Base form · {lemma}"), 12.0, true, 2);
            l.setHidden(true);
            l
        });
        let meaning = wrapped("", 14.0, false, 5);
        if let Some(cell) = meaning.cell() {
            cell.setTruncatesLastVisibleLine(true);
        }
        let actions = objc2_app_kit::NSView::new(mtm);
        content.addSubview(&actions);
        Self { width, actions, title, lines, badges, detail, base, meaning }
    }

    fn badge_space(count: usize) -> f64 {
        if count == 0 { 0.0 } else { 8.0 + count as f64 * BADGE_W + (count - 1) as f64 * 4.0 }
    }

    /// Grow up from the fixed action row. Updating the meaning or toggling
    /// Dictionary leaves the buttons, their tracking areas and feedback intact.
    fn layout(&self, meaning: &str) -> (f64, f64) {
        let measure = |l: &NSTextField, w| l.sizeThatFits(NSSize::new(w, 200.0)).height.ceil();
        let text = NSString::from_str(meaning);
        self.meaning.setStringValue(&text);
        let fit = |w: f64| {
            self.meaning.setPreferredMaxLayoutWidth(w);
            self.meaning.setMaximumNumberOfLines(0);
            let full = self.meaning.sizeThatFits(NSSize::new(w, f64::MAX)).height.ceil();
            self.meaning.setMaximumNumberOfLines(5);
            let height = measure(&self.meaning, w).max(18.0);
            (height, full > height)
        };
        // Try the compact size on each update. Give a clipped entry the
        // original card width before falling back to a tooltip.
        let compact = fit(self.width - 2.0 * CARD_PAD);
        let (w, (height, clipped)) = match compact {
            (_, true) if self.width < CARD_MAX_WIDTH => (CARD_MAX_WIDTH, fit(CARD_MAX_WIDTH - 2.0 * CARD_PAD)),
            _ => (self.width, compact),
        };
        let width = w - 2.0 * CARD_PAD;
        self.meaning.setToolTip(clipped.then_some(&text));
        self.actions.setFrame(rect(((w - self.width) / 2.0).round(), 0.0, self.width, ACTION_Y + ACTION_H));
        let mut y = ACTION_Y + ACTION_H + 6.0;
        self.meaning.setFrame(rect(CARD_PAD, y, width, height));
        y += height;
        let mut lines = [&self.base, &self.detail].into_iter().flatten().filter(|l| !l.isHidden()).peekable();
        if lines.peek().is_some() {
            y += 6.0;
        } else {
            y += 4.0;
        }
        for line in lines {
            let h = measure(line, width);
            line.setFrame(rect(CARD_PAD, y, width, h));
            y += h + 3.0;
        }
        let title_w = width - Self::badge_space(self.badges.len());
        let mut badge_y = y;
        for (row, range) in self.lines.iter().rev().enumerate() {
            if row > 0 {
                y += 3.0;
            }
            let pieces = &self.title[range.clone()];
            let title_h = pieces.iter().map(|p| measure(&p.text, title_w)).fold(23.0, f64::max);
            let mut x = CARD_PAD;
            let mut reading_h = 0.0_f64;
            for piece in pieces {
                let col = piece.width.min(title_w);
                let word_w = piece.text.frame().size.width.min(col);
                piece.text.setFrame(rect(x + (col - word_w) / 2.0, y, word_w, title_h));
                if let Some(rt) = &piece.reading {
                    let size = rt.frame().size;
                    rt.setFrame(rect(x + (col - size.width) / 2.0, y + title_h, size.width, size.height));
                    reading_h = reading_h.max(size.height);
                }
                x += col - TITLE_INSET;
            }
            badge_y = y + title_h - BADGE_H - 2.0;
            y += title_h + reading_h;
        }
        for (i, icon) in self.badges.iter().rev().enumerate() {
            icon.setFrame(rect(w - CARD_PAD - BADGE_W - i as f64 * (BADGE_W + 4.0), badge_y, BADGE_W, BADGE_H));
        }
        (w, y + 10.0)
    }
}

impl View {
    pub fn new(mtm: MainThreadMarker) -> View {
        let (panel, bg) = new_panel(mtm);
        let (card, card_bg) = new_panel(mtm);
        let (toast, toast_bg) = new_panel(mtm);
        // Nothing on the toast takes a click: they go to what's under it.
        toast.setIgnoresMouseEvents(true);
        let clicker: Retained<Clicker> = unsafe { objc2::msg_send![Clicker::alloc(mtm), init] };
        View {
            panel,
            bg,
            shown: Default::default(),
            rows: Default::default(),
            size: std::cell::Cell::new((0.0, 0.0)),
            clicker,
            card,
            card_bg,
            card_open: Default::default(),
            card_labels: Default::default(),
            card_size: std::cell::Cell::new((0.0, 0.0)),
            card_word: std::cell::Cell::new(-1),
            copy_until: Default::default(),
            offset: Default::default(),
            layout: Default::default(),
            editor: Default::default(),
            place: std::cell::Cell::new(Place::default()),
            pinned: Default::default(),
            toast,
            toast_bg,
            toast_until: std::rc::Rc::new(std::cell::Cell::new(None)),
            toast_timer: std::cell::Cell::new(None),
            toast_on: Default::default(),
        }
    }

    /// Lay out the translation and any readings.
    /// Each word's button tag is row * WORDS + its index.
    fn build(&self, mtm: MainThreadMarker, rows: &[Row]) -> (f64, f64) {
        let Some(content) = self.bg.contentView() else {
            return (0.0, 0.0);
        };
        for v in content.subviews().iter() {
            v.removeFromSuperview();
        }
        if rows.is_empty() {
            let message = label(mtm, "Translating", TEXT, false);
            let size = message.frame().size;
            message.setFrame(rect(PAD_X, PAD_Y, size.width, size.height));
            content.addSubview(&message);
            return (size.width + 2.0 * PAD_X, size.height + 2.0 * PAD_Y);
        }
        let (max_w, lines) = self.layout.get();
        let mut moved = 0;
        let mut built = Vec::new();
        let mut widest: f64 = 0.0;
        for (ri, r) in rows.iter().enumerate() {
            // When holding Option, wait for a translation instead of showing a row of dots.
            if pending(r) {
                continue;
            }
            let mut parts: Vec<(Retained<objc2_app_kit::NSView>, f64, f64)> = Vec::new();
            let cjk = r.toks.iter().any(|t| !t.reading.is_empty()) || matches!(r.lang.as_str(), "ja" | "zh");
            let size = if cjk { CJK } else { TEXT };
            let has_ruby = r.toks.iter().any(|t| !t.reading.is_empty());
            let reading_h = if has_ruby { label(mtm, "あ", READING, true).frame().size.height - 2.0 } else { 0.0 };
            let text_h = label(mtm, "Ag", size, false).frame().size.height;
            let limit = (max_w - 2.0 * PAD_X).max(1.0);
            let dots = label(mtm, "…", size, false);
            let dw = dots.frame().size.width;
            let mut items = Vec::new();
            let mut widths = Vec::new();
            let mut measured = 0.0;
            let mut words = 0;
            for (ti, t) in r.toks.iter().enumerate() {
                if t.text.trim().is_empty() {
                    widths.push(if cjk { 2.0 } else { size * 0.28 });
                    items.push(None);
                    continue;
                }
                let tag = if t.word { (ri * WORDS as usize + ti) as isize } else { row_tag(ri) };
                let b = word_button(mtm, &self.clicker, t, size, tag);
                if t.word {
                    words += 1;
                }
                let reading = (!t.reading.is_empty()).then(|| label(mtm, &t.reading, READING, true));
                let width = b.frame().size.width.max(reading.as_ref().map_or(0.0, |l| l.frame().size.width + 2.0));
                widths.push(width);
                items.push(Some((b, reading)));
                // One token past the available space suffices to know there is more.
                if words > self.offset.get() {
                    measured += width.min(limit);
                    if measured > limit * lines as f64 {
                        break;
                    }
                }
            }
            let (visible, skipped) = wrap(&r.toks, &widths, limit, dw, lines, self.offset.get());
            moved = moved.max(skipped);
            for line in visible {
                let mut x = 0.0;
                for ti in line.tokens {
                    let width = widths[ti].min(if line.more { (limit - dw).max(1.0) } else { limit });
                    if let Some((b, reading)) = items[ti].take() {
                        let f = b.frame().size;
                        let bw = f.width.min(width);
                        if bw < f.width {
                            b.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
                            b.setFrame(rect(0.0, 0.0, bw, f.height));
                        }
                        parts.push((Retained::into_super(Retained::into_super(b)), x + (width - bw) / 2.0, 0.0));
                        if let Some(rl) = reading {
                            let rw = rl.frame().size.width;
                            if rw <= width {
                                parts.push((Retained::into_super(Retained::into_super(rl)), x + (width - rw) / 2.0, text_h - 3.0));
                            }
                        }
                    }
                    x += width;
                }
                if line.more {
                    parts.push((Retained::into_super(Retained::into_super(dots.clone())), x, 0.0));
                    x += dw;
                }
                widest = widest.max(x);
                built.push((ri, std::mem::take(&mut parts), text_h + reading_h));
            }
        }
        self.offset.set(moved);
        let w = (widest + 2.0 * PAD_X).min(max_w);
        let n = built.len() as f64;
        let h: f64 = built.iter().map(|(_, _, rh)| rh).sum::<f64>() + (n - 1.0).max(0.0) * GAP + 2.0 * PAD_Y;
        let mut top = h - PAD_Y;
        for (ri, parts, rh) in built {
            let base = top - rh;
            // Under the words: the rest of the line, which reads it aloud too.
            let hit = line_button(mtm, "", &self.clicker);
            hit.setBordered(false);
            hit.setTransparent(true);
            hit.setTag(row_tag(ri));
            hit.setFrame(rect(0.0, base - GAP / 2.0, w, rh + GAP));
            content.addSubview(&hit);
            for (v, x, dy) in parts {
                let f = v.frame().size;
                v.setFrame(rect(PAD_X + x, base + dy, f.width, f.height));
                content.addSubview(&v);
            }
            top = base - GAP;
        }
        (w, h)
    }

    /// A short note at the top of the screen.
    pub fn toast(&self, mtm: MainThreadMarker, text: &str) {
        self.toast_for(mtm, text, None);
    }

    /// A screen word's answer as a toast with Undo: the answer in its
    /// colour, as Anki has them (Again red, Good green, Easy blue; Known
    /// violet), alone (owner, 2026-11-11: colours, no "back in", no word).
    pub fn toast_answer(&self, mtm: MainThreadMarker, answer: &str, secs: f64) {
        let (r, g, b) = match answer {
            "Again" => (0.96, 0.42, 0.40),
            "Good" => (0.42, 0.82, 0.48),
            "Easy" => (0.42, 0.66, 0.98),
            _ => (0.72, 0.58, 0.98),
        };
        let a = label(mtm, answer, 13.0, false);
        a.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        a.setTextColor(Some(&rgb(r, g, b)));
        a.sizeToFit();
        self.toast_with(mtm, vec![a], Some(secs));
    }

    fn toast_for(&self, mtm: MainThreadMarker, text: &str, undo: Option<f64>) {
        self.toast_with(mtm, vec![label(mtm, text, 13.0, false)], undo);
    }

    /// A toast of `parts` side by side (a word's gap between them).
    fn toast_with(&self, mtm: MainThreadMarker, parts: Vec<Retained<NSTextField>>, undo: Option<f64>) {
        let Some(content) = self.toast_bg.contentView() else {
            return;
        };
        for v in content.subviews().iter() {
            v.removeFromSuperview();
        }
        let lh = parts.iter().map(|p| p.frame().size.height).fold(0.0, f64::max);
        let mut x = 14.0;
        for p in &parts {
            let pw = p.frame().size.width;
            p.setFrame(rect(x, 7.0, pw, lh));
            content.addSubview(p);
            x += pw + 6.0;
        }
        let lw = x - 6.0 - 14.0;
        // Undo, tinted, after the words: the toast takes clicks only then.
        let button = undo.map(|_| {
            let t = Tok { text: "Undo".into(), reading: String::new(), word: true, key: String::new(), status: 1 };
            word_button(mtm, &self.clicker, &t, 13.0, UNDO_TAG)
        });
        let bw = button.as_ref().map(|b| b.frame().size.width + 14.0).unwrap_or(0.0);
        let (w, h) = (lw + 28.0 + bw, lh + 14.0);
        if let Some(b) = &button {
            let bh = b.frame().size.height;
            b.setFrame(rect(14.0 + lw + 14.0, (h - bh) / 2.0, b.frame().size.width, bh));
            content.addSubview(b);
        }
        self.toast.setIgnoresMouseEvents(button.is_none());
        let vis = NSScreen::mainScreen(mtm).map(|m| m.visibleFrame()).unwrap_or(rect(0.0, 0.0, 1200.0, 800.0));
        let (x, y) = (vis.origin.x + (vis.size.width - w) / 2.0, vis.origin.y + vis.size.height - h - 12.0);
        self.toast.setFrame_display(rect(x, y, w, h), true);
        self.toast_bg.setFrame(rect(0.0, 0.0, w, h));
        let secs = undo.unwrap_or(1.4);
        self.toast_until.set(Some(std::time::Instant::now() + std::time::Duration::from_secs_f64(secs)));
        if !self.toast_on.get() {
            self.toast_on.set(true);
            fade(&self.toast, true, self.toast_on.clone());
        }
        let target = self.toast.clone();
        let on = self.toast_on.clone();
        let until = self.toast_until.clone();
        let timer_cb = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            if until.get().is_some_and(|t| std::time::Instant::now() >= t) {
                until.set(None);
                on.set(false);
                fade(&target, false, on.clone());
            }
        });
        let timer = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &timer_cb) };
        if let Some(old) = self.toast_timer.replace(Some(timer)) {
            old.invalidate();
        }
    }

    /// Use the existing UI tick, so a second click extends the confirmation.
    pub fn tick_feedback(&self, now: std::time::Instant) {
        if self.copy_until.get().is_some_and(|t| now >= t) {
            self.copy_until.set(None);
            self.update_action(CardAction::COPY);
        }
        if self.toast_until.get().is_some_and(|t| now >= t) {
            self.toast_until.set(None);
            self.toast_on.set(false);
            fade(&self.toast, false, self.toast_on.clone());
        }
    }

    /// Shift-scroll down to read on, up to return to the first word.
    pub fn scroll(&self, mtm: MainThreadMarker, steps: isize) {
        let next = self.offset.get().saturating_add_signed(steps.saturating_neg());
        if next == self.offset.get() {
            return;
        }
        self.offset.set(next);
        let rows = self.rows.borrow().clone();
        self.size.set(self.build(mtm, &rows));
        self.show(mtm, &rows, self.place.get(), self.editor.get());
    }

    /// The same panel provides immediate, non-interactive feedback while
    /// the editor wakes and the translator prepares its first result.
    pub fn loading(&self, mtm: MainThreadMarker, place: Place, editor: Editor) {
        self.display(mtm, &[], place, editor);
    }

    pub fn interactive(&self) -> bool {
        !self.panel.ignoresMouseEvents()
    }

    pub fn show(&self, mtm: MainThreadMarker, rows: &[Row], place: Place, editor: Editor) {
        if rows.iter().all(pending) {
            return self.hide();
        }
        self.display(mtm, rows, place, editor);
    }

    fn display(&self, mtm: MainThreadMarker, rows: &[Row], place: Place, editor: Editor) {
        self.panel.setIgnoresMouseEvents(rows.is_empty());
        self.place.set(place);
        self.editor.set(editor);
        let screens = NSScreen::screens(mtm);
        let primary_h = screens.firstObject().map(|p| p.frame().size.height).unwrap_or(900.0);
        let anchor = place.frame.or(place.caret);
        let screen = anchor.and_then(|r| {
            let (x, y) = (r.x, primary_h - r.y);
            screens.iter().find(|s| {
                let f = s.frame();
                x >= f.origin.x && x < f.origin.x + f.size.width && y > f.origin.y && y <= f.origin.y + f.size.height
            })
        });
        let vis = screen.or_else(|| NSScreen::mainScreen(mtm)).map(|m| m.visibleFrame()).unwrap_or(rect(0.0, 0.0, 1200.0, 800.0));
        // Each language gets at most two lines. On short screens or with
        // many languages keep one line per language.
        let width = place.frame.map_or(560.0, |f| f.w.clamp(560.0, MAX_W)).min(vis.size.width - 8.0);
        // Wrap long translations into the free part of a wide attachment row.
        let room = place.frame.and_then(|f| editor.beside_files(f)).map(|(_, room)| room);
        let width = room.filter(|&room| room >= 400.0).map_or(width, |room| width.min(room));
        let lines = if rows.len() as f64 * 2.0 * 40.0 <= vis.size.height / 2.0 { 2 } else { 1 };
        let resized = self.layout.replace((width, lines)) != (width, lines);
        let reset = resized || (!self.shown.get() && self.offset.get() != 0) || *self.rows.borrow() != rows;
        if reset {
            self.offset.set(0);
            self.size.set(self.build(mtm, rows));
            *self.rows.borrow_mut() = rows.to_vec();
        }
        let (w, h) = self.size.get();
        let (x, y) = match self.pinned() {
            Some(at) => {
                // A dragged preview stays where it was put, kept on a screen
                // (its visible part's middle, else the main screen's).
                let mid = (at.0 + w / 2.0, primary_h - (at.1 + h / 2.0));
                let on = screens.iter().find(|s| {
                    let f = s.frame();
                    mid.0 >= f.origin.x && mid.0 < f.origin.x + f.size.width && mid.1 > f.origin.y && mid.1 <= f.origin.y + f.size.height
                });
                let vf = on.map(|m| m.visibleFrame()).unwrap_or(vis);
                pinned_spot((w, h), at, primary_h, Rect { x: vf.origin.x, y: vf.origin.y, w: vf.size.width, h: vf.size.height })
            }
            None => spot((w, h), place, primary_h, Rect { x: vis.origin.x, y: vis.origin.y, w: vis.size.width, h: vis.size.height }, editor),
        };
        self.panel.setFrame_display(rect(x, y, w, h), true);
        self.bg.setFrame(rect(0.0, 0.0, w, h));
        if self.card_open() {
            self.place_card(mtm);
        }
        if !self.shown.get() {
            self.shown.set(true);
            fade_over(&self.panel, true, self.shown.clone(), 0.08);
        }
    }

    /// The preview is up.
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// Remove a stale preview and both hit targets without a fade.
    pub fn dismiss(&self) {
        self.shown.set(false);
        self.close_card();
        if self.panel.isVisible() {
            self.panel.orderOut(None);
        }
    }

    /// Takes the preview down, and its card with it.
    pub fn hide(&self) {
        if self.card_open() {
            self.close_card();
        }
        if self.shown.get() {
            self.shown.set(false);
            fade(&self.panel, false, self.shown.clone());
        }
    }

    pub fn anchor_card(&self, tag: isize) {
        self.card_word.set(tag);
    }

    /// Where the preview is pinned after a drag (top-left, points from the top
    /// of the first screen); None lets it follow the typed text again.
    pub fn pin(&self, at: Option<(f64, f64)>) {
        self.pinned.set(at);
    }

    /// The preview's pinned spot, if it has been dragged.
    pub fn pinned(&self) -> Option<(f64, f64)> {
        self.pinned.get()
    }

    fn place_card(&self, mtm: MainThreadMarker) {
        let Some(screen) = self.panel.screen().or_else(|| NSScreen::mainScreen(mtm)) else { return };
        let bounds = |r: NSRect| Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height };
        let (w, h) = self.card_size.get();
        let preview = bounds(self.panel.frame());
        let local_x = self.bg.contentView().and_then(|content| {
            content.subviews().iter().find_map(|v| {
                let button = v.downcast_ref::<NSButton>()?;
                let f = button.frame();
                (button.tag() == self.card_word.get()).then_some(f.origin.x + f.size.width / 2.0)
            })
        });
        let word_x = preview.x + local_x.unwrap_or(preview.w / 2.0);
        let primary_h = NSScreen::screens(mtm).firstObject().map_or(900.0, |s| s.frame().size.height);
        let place = self.place.get();
        // Free of the text field when following it; once dragged, the side of
        // the preview with more room on its screen.
        let above = if self.pinned.get().is_some() {
            let vis = bounds(screen.visibleFrame());
            preview.y + preview.h - vis.y > vis.y + vis.h - preview.y
        } else {
            place.caret.or(place.frame).is_none_or(|f| preview.y >= primary_h - f.y - f.h)
        };
        let (x, y) = card_spot(preview, word_x, (w, h), bounds(screen.visibleFrame()), above);
        self.card.setFrame_display(rect(x, y, w, h), true);
    }

    /// The preview panel was moved (dragged): keep an open word card with it.
    pub fn preview_moved(&self, mtm: MainThreadMarker) {
        if self.card_open() {
            self.place_card(mtm);
        }
    }

    pub fn card_open(&self) -> bool {
        self.card_open.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn keeps_click(&self, tag: isize, next: &[Row]) -> bool {
        same_click_target(tag, &self.rows.borrow(), next)
    }

    pub fn is_preview_window(&self, window: isize) -> bool {
        self.panel.windowNumber() == window
    }

    pub fn clicked_outside_card(&self, window: isize) -> bool {
        self.card_open() && window != self.card.windowNumber()
    }

    pub fn open_card(&self, mtm: MainThreadMarker, head: &str, form: CardForm<'_>, meaning: &str, status: u8) {
        self.build_card(mtm, head, form, meaning, status);
        self.place_card(mtm);
        self.card.orderFrontRegardless();
        self.card_open.store(true, std::sync::atomic::Ordering::Release);
    }

    fn build_card(&self, mtm: MainThreadMarker, head: &str, form: CardForm<'_>, meaning: &str, status: u8) {
        self.copy_until.set(None);
        let Some(content) = self.card_bg.contentView() else { return };
        for v in content.subviews().iter() {
            v.removeFromSuperview();
        }
        let labels = CardLabels::new(mtm, &content, head, form);
        let (w, h) = labels.layout(meaning);
        self.card_size.set((w, h));
        self.card_bg.setFrame(rect(0.0, 0.0, w, h));

        for (i, action) in CardAction::ROW.into_iter().enumerate() {
            let x = 8.0 + i as f64 * ACTION_W;
            let b = line_button(mtm, "", &self.clicker);
            b.setBordered(false);
            b.setTag(action.tag);
            b.setFont(Some(&NSFont::systemFontOfSize(14.0)));
            b.setFrame(rect(x, ACTION_Y, ACTION_W, ACTION_H));
            b.setWantsLayer(true);
            if let Some(layer) = b.layer() {
                layer.setCornerRadius(6.0);
            }
            action.apply(&b);
            pointer(&b);
            labels.actions.addSubview(&b);
        }
        self.card_labels.replace(Some(labels));
        self.update_status(mtm, status);
    }

    pub fn update_status(&self, mtm: MainThreadMarker, status: u8) {
        use objc2_app_kit::NSAccessibility;
        let labels = self.card_labels.borrow();
        let Some(labels) = labels.as_ref() else { return };
        for view in labels.actions.subviews().iter() {
            if view.downcast_ref::<NSBox>().is_some() {
                view.removeFromSuperview();
            }
        }
        for (i, action) in [CardAction::LEARNING, CardAction::KNOWN].into_iter().enumerate() {
            let x = 8.0 + i as f64 * ACTION_W;
            let selected = i + 1 == usize::from(status);
            if let Some(view) = labels.actions.viewWithTag(action.tag)
                && let Some(button) = view.downcast_ref::<NSButton>()
            {
                button.setAccessibilitySelected(selected);
            }
            if selected {
                let mark = NSBox::new(mtm);
                mark.setBoxType(NSBoxType::Custom);
                mark.setTitlePosition(NSTitlePosition::NoTitle);
                mark.setBorderWidth(0.0);
                mark.setCornerRadius(1.0);
                mark.setFillColor(&rgb(0.98, 0.55, 0.45));
                mark.setFrame(rect(x + (ACTION_W - 14.0) / 2.0, ACTION_Y, 14.0, 2.0));
                labels.actions.addSubview(&mark);
            }
        }
    }

    fn update_action(&self, action: CardAction) {
        if let Some(view) = self.card_bg.viewWithTag(action.tag)
            && let Some(button) = view.downcast_ref::<NSButton>()
        {
            action.apply(button);
        }
    }

    pub fn copy_result(&self, copied: bool) {
        self.update_action(if copied { CardAction::COPIED } else { CardAction::FAILED });
        self.copy_until.set(Some(std::time::Instant::now() + std::time::Duration::from_millis(1200)));
    }

    pub fn show_dictionary(&self, mtm: MainThreadMarker, open: bool, text: &str) {
        if let Some(base) = self.card_labels.borrow().as_ref().and_then(|labels| labels.base.as_ref()) {
            base.setHidden(!open);
        }
        self.update_action(if open { CardAction::BACK } else { CardAction::DICTIONARY });
        self.update_meaning(mtm, text);
    }

    pub fn update_meaning(&self, mtm: MainThreadMarker, meaning: &str) {
        if !self.card_open() {
            return;
        }
        let labels = self.card_labels.borrow();
        let Some(labels) = labels.as_ref() else { return };
        let (w, h) = labels.layout(meaning);
        if self.card_size.replace((w, h)) != (w, h) {
            self.card_bg.setFrame(rect(0.0, 0.0, w, h));
            self.place_card(mtm);
        }
    }

    pub fn close_card(&self) {
        self.card_open.store(false, std::sync::atomic::Ordering::Release);
        if self.card.isVisible() {
            self.card.orderOut(None);
        }
        self.card_labels.take();
        self.copy_until.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1920×1080 screen, menu bar 30 pt, no dock.
    const H: f64 = 1080.0;
    const VIS: Rect = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1050.0 };
    const SIZE: (f64, f64) = (400.0, 150.0);

    #[test]
    fn single_click_speaks_and_secondary_click_only_opens_the_card() {
        let mut pending = None;
        let tag = WORDS + 7;
        assert_eq!(resolve_click(tag, Press::Left(1), &mut pending), None);
        assert_eq!(Click::single(pending.take().unwrap()), Click::Word { tag, speak: true });
        assert_eq!(resolve_click(tag, Press::Right, &mut pending), Some(Click::Word { tag, speak: false }));
        assert_eq!(resolve_click(row_tag(1), Press::Right, &mut pending), None);
        assert_eq!(pending, None);
        assert_eq!(resolve_click(row_tag(1), Press::Activate, &mut pending), Some(Click::Read(1)));
    }

    #[test]
    fn pending_click_survives_only_when_its_translated_row_is_unchanged() {
        let row = |lang: &str, text| Row { lang: lang.into(), flag: String::new(), toks: toks(text) };
        let shown = [row("ja", "駅"), row("fr", "la gare")];
        let mut more = shown.to_vec();
        more.push(row("de", "der Bahnhof"));
        for tag in [WORDS + 2, row_tag(1)] {
            assert!(same_click_target(tag, &shown, &shown));
            assert!(same_click_target(tag, &shown, &more));
            assert!(!same_click_target(tag, &shown, &shown[..1]));
            assert!(!same_click_target(tag, &shown, &[shown[0].clone(), row("fr", "une gare")]));
            assert!(!same_click_target(tag, &shown, &[shown[0].clone(), row("it", "la gare")]));
        }
    }

    #[test]
    fn double_click_replaces_the_row_without_a_late_word_or_sentence_action() {
        for (tag, row) in [(0, 0), (WORDS + 2, 1), (row_tag(0), 0), (row_tag(2), 2)] {
            let mut pending = None;
            assert_eq!(resolve_click(tag, Press::Left(1), &mut pending), None);
            assert_eq!(resolve_click(tag, Press::Left(2), &mut pending), Some(Click::Replace(row)));
            assert_eq!(pending, None);
            assert_eq!(resolve_click(tag, Press::Left(3), &mut pending), None);
            assert_eq!(pending, None);
        }
    }

    #[test]
    fn unrelated_clicks_cannot_edit_the_draft_or_delay_card_controls() {
        let mut pending = Some(0);
        assert_eq!(resolve_click(1, Press::Left(2), &mut pending), None);
        assert_eq!(pending, Some(1));
        assert_eq!(resolve_click(2, Press::Right, &mut pending), Some(Click::Word { tag: 2, speak: false }));
        assert_eq!(pending, None);
        assert_eq!(resolve_click(2, Press::Left(2), &mut pending), None);
        assert_eq!(pending, None);
        for tag in [UNDO_TAG, COPY_TAG, DICTIONARY_TAG, -2, -3] {
            assert_eq!(resolve_click(tag, Press::Left(1), &mut pending), Some(Click::Control(tag)));
            assert_eq!(resolve_click(tag, Press::Right, &mut pending), None);
            assert_eq!(pending, None);
        }
    }

    #[test]
    fn keep_the_verb_base_on_the_card_and_other_bases_in_dictionary() {
        let plural = CardForm { sub: "👨‍👨‍👧‍👦 · quelque", ..Default::default() }.parse("quelques");
        assert_eq!(plural.base, Some("quelque"));
        assert!(plural.verb.is_none());
        assert_eq!(plural.hover, "Plural");
        for (head, sub, verb, label) in [
            ("gegangen", "⏪ participle · gehen", "gehen", "Past participle"),
            ("ging", "1st/3rd 👤 preterite · gehen", "gehen", "Preterite"),
            ("parlent", "3rd 👨‍👨‍👧‍👦 ▶ indicative/subjunctive · parler", "parler", "Indicative or Subjunctive"),
            ("allées", "⏪ participle feminine 👨‍👨‍👧‍👦 · aller", "aller", "Feminine"),
            ("parle", "inflection · parler", "parler", "inflection"),
        ] {
            let f = CardForm { sub, verb: true, ..Default::default() }.parse(head);
            assert_eq!(f.verb, Some(verb));
            assert!(f.base.is_none() && f.reading.is_empty());
            assert!(f.hover.contains(label));
        }
    }

    #[test]
    fn align_only_the_kanji_and_keep_the_dictionary_form() {
        let form = CardForm { lang: "ja", sub: "たべた   ⏪ plain · 食べる", verb: true, readings: true, hints: "" };
        let text = form.parse("食べた");
        assert_eq!(text.hover, "Plain past (た-form)");
        assert_eq!(text.verb, Some("食べる"));
        assert_eq!(text.reading, "たべた");
        assert!(CardForm { readings: false, ..form }.parse("食べた").reading.is_empty());
        let split = |head, reading| heading_runs("ja", head, reading).into_iter().map(|r| (r.text, r.rt)).collect::<Vec<_>>();
        assert_eq!(split("食べた", text.reading), [("食".into(), "た".into()), ("べた".into(), "".into())]);
        assert_eq!(split("取り戻す", "とりもどす"), [("取".into(), "と".into()), ("り".into(), "".into()), ("戻".into(), "もど".into()), ("す".into(), "".into())]);
        assert_eq!(split("今日", "きょう"), [("今日".into(), "きょう".into())]);
        assert!(split("たべる", "たべる").is_empty());
    }

    #[test]
    fn wrap_at_reading_boundaries_in_long_headings() {
        assert_eq!(title_lines([24.0, 28.0, 30.0, 22.0].into_iter(), 50.0), [0..2, 2..4]);
        assert_eq!(title_lines([22.0, 28.0, 24.0].into_iter(), 40.0), [0..1, 1..2, 2..3]);
        let oversized = title_lines([180.0].into_iter(), 140.0);
        assert_eq!(oversized.len(), 1);
        assert_eq!(oversized[0], 0..1);
    }

    #[test]
    fn align_one_syllable_per_hanzi_or_keep_an_uncertain_reading_together() {
        for lang in ["zh", "zh-Hans", "zh-Hant"] {
            let p = heading_runs(lang, "火车", "huǒ chē");
            assert_eq!(p, [Ruby { text: "火".into(), rt: "huǒ".into() }, Ruby { text: "车".into(), rt: "chē".into() }]);
            assert_eq!(heading_runs(lang, "火車", "huǒchē"), [Ruby { text: "火車".into(), rt: "huǒchē".into() }]);
            assert!(heading_runs(lang, "火車", "").is_empty());
        }
    }

    #[test]
    fn readings_and_uninflected_headings_stay_intact() {
        for (head, sub) in [("駅", "えき"), ("火车", "huǒ chē"), ("le vol", "")] {
            let text = CardForm { sub, ..Default::default() }.parse(head);
            assert_eq!(text.reading, sub);
            assert!(text.base.is_none() && text.verb.is_none() && text.hover.is_empty());
        }
    }

    #[test]
    fn number_of_the_base_form_does_not_contradict_the_heading() {
        assert_eq!(card_gloss("plural · quelque", "some (singular)"), "some");
        assert_eq!(card_gloss("👨‍👨‍👧‍👦 · quelque", "some (singular)"), "some");
        assert_eq!(card_gloss("", "some (singular)"), "some (singular)");
        assert_eq!(card_gloss("👤 · aller", "va (familier)"), "va (familier)");
    }

    #[test]
    fn cards_follow_the_clicked_word_and_grow_away_from_the_translation() {
        let preview = Rect { x: 730., y: 166., w: 866., h: 54. };
        for h in [98., 172.] {
            assert_eq!(card_spot(preview, 955., (300., h), VIS, true), (805., 226.));
            assert_eq!(card_spot(preview, 1410., (300., h), VIS, true), (1260., 226.));
        }
        let high = Rect { y: 950., ..preview };
        assert_eq!(card_spot(high, 955., (300., 180.), VIS, false), (805., 764.));
    }

    #[test]
    fn card_uses_the_preview_displays_visible_edges() {
        let vis = Rect { x: -1440., y: -300., w: 1440., h: 850. };
        let preview = Rect { x: -350., y: 505., w: 300., h: 32. };
        assert_eq!(card_spot(preview, -70., (300., 180.), vis, false), (-304., 319.));
        let low = Rect { x: -1420., y: -299., ..preview };
        assert_eq!(card_spot(low, -1410., (300., 180.), vis, true), (-1436., -261.));
    }

    #[test]
    fn short_and_long_translations_start_at_the_same_place_across_apps() {
        let frame = Rect { x: 665., y: 940., w: 997., h: 57. };
        let place = Place { frame: Some(frame), caret: None };
        for editor in [Editor::Standard, Editor::Chat] {
            for size in [(250., 32.), (880., 54.)] {
                let (x, y) = spot(size, place, H, VIS, editor);
                assert_eq!(x + PAD_X, frame.x);
                assert!(H - y < frame.y);
            }
        }
    }

    /// The panel's top and bottom in Accessibility's coordinates.
    fn span(y: f64) -> (f64, f64) {
        (H - (y + SIZE.1), H - y)
    }

    fn toks(text: &str) -> Vec<Tok> {
        let mut out = Vec::new();
        for (i, w) in text.split(' ').enumerate() {
            if i > 0 {
                out.push(Tok { text: " ".into(), reading: String::new(), word: false, key: String::new(), status: 0 });
            }
            out.push(Tok { text: w.into(), reading: String::new(), word: true, key: w.into(), status: 0 });
        }
        out
    }

    #[test]
    fn the_first_words_stay_visible_and_only_the_end_is_shortened() {
        let t = toks("je vais à la plage");
        let widths = [2., 1., 4., 1., 1., 1., 2., 1., 5.];
        let layout = |w, n, offset| wrap(&t, &widths, w, 1., n, offset);
        let line = |tokens, more| Line { tokens, more };
        assert_eq!(layout(18., 1, 0).0, [line(0..9, false)]);
        assert_eq!(layout(7., 1, 0).0, [line(0..1, true)]);
        assert_eq!(layout(10., 2, 0).0, [line(0..5, false), line(6..9, false)]);
        assert_eq!(layout(7., 2, 0).0, [line(0..3, false), line(4..7, true)]);
        assert_eq!(layout(7., 2, 99), (vec![line(4..7, false), line(8..9, false)], 2));
        assert_eq!(layout(18., 1, 99).1, 0);
    }

    #[test]
    fn wrap_keeps_the_last_word_with_its_period() {
        let mut t = toks("à demain .");
        t.remove(3);
        t[3].word = false;
        let (visible, _) = wrap(&t, &[1., 1., 6., 1.], 8., 1., 2, 0);
        assert_eq!(visible, [Line { tokens: 0..1, more: false }, Line { tokens: 2..4, more: false }]);
        let t = toks("à demain ?");
        let (visible, _) = wrap(&t, &[1., 1., 6., 1., 1.], 9., 1., 2, 0);
        assert_eq!(visible, [Line { tokens: 0..1, more: false }, Line { tokens: 2..5, more: false }]);
    }

    #[test]
    fn an_oversized_first_word_does_not_displace_the_start() {
        let t = toks("Donaudampfschiff in Wien");
        let (visible, _) = wrap(&t, &[16., 1., 2., 1., 4.], 7., 1., 2, 0);
        assert_eq!(visible, [Line { tokens: 0..1, more: false }, Line { tokens: 2..5, more: false }]);
    }

    #[test]
    fn keep_the_preview_close_to_the_draft_and_clear_of_files() {
        let frame = Rect { x: 665., y: 940., w: 997., h: 57. };
        let place = Place { frame: Some(frame), caret: None };
        let files = Rect { x: 648., y: 738., w: 187., h: 202. };
        let editor = Editor::Attached(files);
        for size in [(38., 32.), (330., 32.), (819., 54.)] {
            let (x, y) = spot(size, place, H, VIS, editor);
            assert_eq!(x, 843.);
            assert_eq!(H - y, 934.);
            assert!(x + size.0 <= frame.x + frame.w);
        }
        for width in [818., 1031.] {
            let occupied = Editor::Attached(Rect { w: width, ..files });
            let (x, y) = spot((330., 32.), place, H, VIS, occupied);
            assert_eq!(x + PAD_X, frame.x);
            assert_eq!(H - y, files.y - 6.);
        }
    }

    #[test]
    fn a_short_chat_preview_is_above_the_whole_composer() {
        let frame = Rect { x: 665., y: 940., w: 997., h: 57. };
        let place = Place { frame: Some(frame), caret: None };
        for size in [(550., 32.), (880., 54.)] {
            let (x, y) = spot(size, place, H, VIS, Editor::Chat);
            assert_eq!(x + PAD_X, frame.x);
            assert_eq!(H - y, 914.);
        }
        let top = Rect { y: 40., ..frame };
        let (_, y) = spot(SIZE, Place { frame: Some(top), caret: None }, H, VIS, Editor::Chat);
        assert!(span(y).0 >= top.y + top.h + 60.);
    }

    #[test]
    fn a_message_box_at_the_foot_is_kept_clear() {
        // Claude's box, no cursor position given: over the box, not on it.
        let frame = Rect { x: 672.0, y: 979.0, w: 921.0, h: 53.0 };
        let (x, y) = spot(SIZE, Place { caret: None, frame: Some(frame) }, H, VIS, Editor::Standard);
        let (_, bottom) = span(y);
        assert!(bottom <= frame.y, "covers the box: {bottom} > {}", frame.y);
        // Aligned to the start, cursor or none.
        assert_eq!(x, frame.x - PAD_X);
        let caret = Rect { x: 900.0, y: 995.0, w: 1.0, h: 18.0 };
        let (x, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(span(y).1 <= frame.y);
        assert_eq!(x, frame.x - PAD_X);
        // A cursor guessed off the end of a wrapped line (Claude gives none): still left aligned.
        let guessed = Rect { x: 1580.0, y: 1000.0, w: 1.0, h: 18.0 };
        assert_eq!(spot(SIZE, Place { caret: Some(guessed), frame: Some(frame) }, H, VIS, Editor::Standard).0, frame.x - PAD_X);
    }

    /// The panel, in Accessibility's coordinates, overlaps `r`.
    fn covers((x, y): (f64, f64), r: Rect) -> bool {
        let (top, bottom) = span(y);
        x < r.x + r.w && x + SIZE.0 > r.x && top < r.y + r.h && bottom > r.y
    }

    #[test]
    fn a_tall_composer_keeps_its_last_lines_clear() {
        // The owner's screenshot (2026-11-12): Claude's composer, several
        // lines, the cursor at the end near its foot. It went on the last lines.
        let frame = Rect { x: 672.0, y: 700.0, w: 921.0, h: 330.0 };
        let caret = Rect { x: 900.0, y: 1000.0, w: 1.0, h: 18.0 };
        let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(!covers(at, frame), "covers the composer: {at:?}");
        assert_eq!(at.0, frame.x - PAD_X);
        // A guessed cursor a few lines short of the real one (line heights differ): still clear.
        let guess = Rect { x: 900.0, y: 900.0, w: 2.0, h: 20.0 };
        assert!(!covers(spot(SIZE, Place { caret: Some(guess), frame: Some(frame) }, H, VIS, Editor::Standard), frame));
        // Higher up the screen: under it.
        let frame = Rect { x: 672.0, y: 100.0, w: 921.0, h: 300.0 };
        let caret = Rect { x: 900.0, y: 370.0, w: 1.0, h: 18.0 };
        let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(span(at.1).0 >= frame.y + frame.h);
        assert!(span(at.1).0 - (frame.y + frame.h) < 10.0, "not just under the field");
    }

    #[test]
    fn a_bogus_cursor_falls_back_to_the_field() {
        let frame = Rect { x: 672.0, y: 700.0, w: 921.0, h: 200.0 };
        for caret in [None, Some(Rect::default()), Some(Rect { x: 0.0, y: 0.0, w: 0.0, h: 18.0 }), Some(Rect { x: 50.0, y: 40.0, w: 1.0, h: 18.0 })] {
            let at = spot(SIZE, Place { caret, frame: Some(frame) }, H, VIS, Editor::Standard);
            assert_eq!(at.0, frame.x - PAD_X, "{caret:?}");
            assert!(!covers(at, frame), "{caret:?}");
        }
    }

    #[test]
    fn no_field_that_can_be_stepped_around_is_covered() {
        for fy in (40..1040).step_by(60) {
            for fh in [24.0, 60.0, 180.0, 320.0, 600.0] {
                let frame = Rect { x: 300.0, y: fy as f64, w: 700.0, h: fh };
                let room = frame.y - 30.0 - 4.0 - 6.0 >= SIZE.1 || H - (frame.y + frame.h) - 4.0 - 6.0 >= SIZE.1;
                let caret = Rect { x: 640.0, y: frame.y + fh - 20.0, w: 1.0, h: 18.0 };
                let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
                let (top, bottom) = span(at.1);
                assert!(top >= 30.0 && bottom <= H, "off screen: {frame:?}");
                assert!(at.0 >= 0.0 && at.0 + SIZE.0 <= VIS.w);
                if room {
                    assert!(!covers(at, frame), "covers {frame:?}: {at:?}");
                }
            }
        }
    }

    #[test]
    fn a_search_box_at_the_top_has_it_under() {
        let frame = Rect { x: 100.0, y: 60.0, w: 300.0, h: 28.0 };
        let caret = Rect { x: 150.0, y: 65.0, w: 1.0, h: 18.0 };
        let (_, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(span(y).0 >= frame.y + frame.h);
    }

    #[test]
    fn a_document_keeps_the_cursor_line_clear() {
        // TextEdit's page is far too big to step around: above the line typed on.
        let frame = Rect { x: 200.0, y: 80.0, w: 900.0, h: 2400.0 };
        let caret = Rect { x: 500.0, y: 300.0, w: 1.0, h: 16.0 };
        let (x, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(span(y).1 <= caret.y);
        assert_eq!(x, frame.x - PAD_X);
        // Near the foot of the screen: over the line instead.
        let caret = Rect { x: 500.0, y: 1000.0, w: 1.0, h: 16.0 };
        let (_, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, Editor::Standard);
        assert!(span(y).1 <= caret.y);
    }

    #[test]
    fn nothing_to_go_by_is_the_foot_of_the_screen() {
        let (x, y) = spot(SIZE, Place::default(), H, VIS, Editor::Standard);
        assert_eq!((x, y), (760.0, 24.0));
    }

    #[test]
    fn never_off_the_right_edge() {
        let caret = Rect { x: 1900.0, y: 300.0, w: 1.0, h: 16.0 };
        let (x, _) = spot(SIZE, Place { caret: Some(caret), frame: None }, H, VIS, Editor::Standard);
        assert!(x + SIZE.0 <= VIS.w);
    }

    #[test]
    fn only_preview_words_gaps_and_cards_are_draggable_targets() {
        // Words (tags >= 0) and the gaps between them (row tags) drag the
        // preview; card actions, toast Undo and other negative tags do not.
        assert!(drags_preview(WORDS + 3));
        assert!(drags_preview(0));
        assert!(drags_preview(row_tag(0)));
        assert!(drags_preview(row_tag(2)));
        assert!(!drags_preview(UNDO_TAG));
        assert!(!drags_preview(COPY_TAG));
        assert!(!drags_preview(DICTIONARY_TAG));
        assert!(!drags_preview(CardAction::LEARNING.tag));
        assert!(!drags_preview(CardAction::KNOWN.tag));
    }

    /// One 1920×1080 screen with a 30 pt menu bar (Cocoa coordinates).
    const SCREENS: [Rect; 1] = [Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1050.0 }];

    #[test]
    fn a_dragged_panel_follows_the_pointer_and_stays_on_a_screen() {
        let origin = (700.0, 400.0);
        // Free movement.
        assert_eq!(dragged_origin(origin, (40.0, 15.0), SIZE, (1000.0, 500.0), &SCREENS), (740.0, 415.0));
        // Past the right/top edge: slid inside the visible frame.
        assert_eq!(dragged_origin(origin, (5000.0, 5000.0), SIZE, (5000.0, 5000.0), &SCREENS), (1920.0 - 400.0, 1050.0 - 150.0));
        // Past the left/bottom edge: slid to 0.
        assert_eq!(dragged_origin(origin, (-5000.0, -5000.0), SIZE, (-5000.0, -5000.0), &SCREENS), (0.0, 0.0));
        // Off every screen with the pointer: left where it fell.
        assert_eq!(dragged_origin(origin, (40.0, 15.0), SIZE, (-4000.0, 99.0), &SCREENS), (740.0, 415.0));
    }

    #[test]
    fn a_second_screen_pushes_the_panel_in_too() {
        // A screen left of the first: its top-left is at x -1440 (Cocoa).
        let screens = [Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1050.0 }, Rect { x: -1440.0, y: 0.0, w: 1440.0, h: 900.0 }];
        // Dragged across onto it, but past its far edge.
        assert_eq!(dragged_origin((100.0, 400.0), (-5000.0, 0.0), SIZE, (-1000.0, 500.0), &screens), (-1440.0, 400.0));
        // On it, inside.
        assert_eq!(dragged_origin((100.0, 400.0), (-600.0, 20.0), SIZE, (-500.0, 500.0), &screens), (-500.0, 420.0));
    }

    #[test]
    fn a_pinned_preview_keeps_its_world_position_on_its_screen() {
        // Kept from the top of the first screen; spot() works in Cocoa
        // coordinates from the foot of it.
        let at = (300.0, 120.0);
        // On the first screen (visible frame 0..1050): y = 1080 - 120 - 150.
        assert_eq!(pinned_spot(SIZE, at, H, VIS), (300.0, 810.0));
        // Off the right: slid in, not off the screen.
        assert_eq!(pinned_spot(SIZE, (1900.0, 120.0), H, VIS), (1920.0 - 400.0, 810.0));
        // Above the menu bar or below the dock: slid to the visible edge.
        assert_eq!(pinned_spot(SIZE, (300.0, -50.0), H, VIS), (300.0, 1050.0 - 150.0));
        assert_eq!(pinned_spot(SIZE, (300.0, 5000.0), H, VIS), (300.0, 0.0));
        // A screen smaller than the preview: its top-left edge.
        let tiny = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        assert_eq!(pinned_spot(SIZE, at, H, tiny), (0.0, 0.0));
    }
}
