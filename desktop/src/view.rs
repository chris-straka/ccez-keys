//! The typing preview stays clear of the editor without taking focus.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor, NSFont, NSPanel, NSScreen, NSTextField, NSTitlePosition, NSWindowCollectionBehavior, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::model::{Place, Rect};
pub use crate::model::{Row, Tok};

const MAX_W: f64 = 880.0;
const PAD_X: f64 = 12.0;
const PAD_Y: f64 = 7.0;

thread_local! {
    /// What a click on a word or a card button does (set by the app).
    pub static CLICK: std::cell::RefCell<Option<Box<dyn Fn(isize)>>> = const { std::cell::RefCell::new(None) };
}

objc2::define_class!(
    #[unsafe(super(objc2_foundation::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "CcezKeysClicker"]
    pub struct Clicker;

    impl Clicker {
        #[unsafe(method(clicked:))]
        fn clicked(&self, sender: &NSButton) {
            let tag = sender.tag();
            CLICK.with(|c| if let Some(f) = c.borrow().as_ref() { f(tag) });
        }
    }
);

/// The toast's Undo button.
pub const UNDO_TAG: isize = -9;

/// A word's click tag: row * WORDS + its index in the row.
pub const WORDS: isize = 100_000;

/// A row's right-click tag (-1_000_000 - row): its line replaces the sentence typed.
pub fn swap_tag(row: usize) -> isize {
    -1_000_000 - row as isize
}

objc2::define_class!(
    /// The preview's buttons: a click does what its tag says; a right-click
    /// on any of a line's buttons asks for that line in place of the sentence.
    #[unsafe(super(NSButton, objc2_app_kit::NSControl, objc2_app_kit::NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "CcezKeysButton"]
    pub struct LineButton;

    impl LineButton {
        // A pointing hand over words (they open cards).
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &objc2_app_kit::NSEvent) {
            objc2_app_kit::NSCursor::pointingHandCursor().set();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &objc2_app_kit::NSEvent) {
            objc2_app_kit::NSCursor::arrowCursor().set();
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &objc2_app_kit::NSEvent) {
            let tag = self.tag();
            let row = if tag >= 0 { tag / WORDS } else if tag <= -1000 && tag > -1_000_000 { -1000 - tag } else { return };
            CLICK.with(|c| if let Some(f) = c.borrow().as_ref() { f(swap_tag(row as usize)) });
        }
    }
);

/// Fades a panel in (from wherever it is) or out (then takes it off screen,
/// unless `on` says it was asked back meanwhile).
pub(crate) fn fade(panel: &NSPanel, visible: bool, on: std::rc::Rc<std::cell::Cell<bool>>) {
    fade_over(panel, visible, on, if visible { 0.18 } else { 0.3 });
}

/// [fade], taking `secs`.
pub(crate) fn fade_over(panel: &NSPanel, visible: bool, on: std::rc::Rc<std::cell::Cell<bool>>, secs: f64) {
    use objc2::Message;
    use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext};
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

/// The pointing hand over `b` (a word), even though the preview never has focus.
pub(crate) fn pointer(b: &NSButton) {
    use objc2::AllocAnyThread;
    use objc2_app_kit::{NSTrackingArea, NSTrackingAreaOptions};
    let opts = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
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
    pub card_open: std::rc::Rc<std::cell::Cell<bool>>,
    card_size: std::cell::Cell<(f64, f64)>,
    /// Shift-scroll starts each translation this many words in, capped at its last full view.
    offset: std::cell::Cell<usize>,
    layout: std::cell::Cell<(f64, usize)>,
    chat: std::cell::Cell<bool>,
    place: std::cell::Cell<Place>,
    toast: Retained<NSPanel>,
    toast_bg: Retained<NSBox>,
    toast_until: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    toast_timer: std::cell::Cell<Option<Retained<objc2_foundation::NSTimer>>>,
    toast_on: std::rc::Rc<std::cell::Cell<bool>>,
}

/// A row's click tag (-1000 - row): its flag and blank space read it aloud.
pub fn row_tag(row: usize) -> isize {
    -1000 - row as isize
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
/// colour"), a known one dimmed; a click opens its card. Buttons that aren't
/// words (Undo, the card's Learning) keep the coral text when on.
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
/// Chat previews sit above the composer. Elsewhere prefer just under the
/// field when there's room. Both are centred on the field (owner,
/// 2026-11-13: it hugged the screen's right edge, led there by a cursor
/// Claude doesn't give and was guessed off the end of a wrapped line). Only
/// a field too tall to step around (a document) has it by the cursor's
/// line instead, centred on the cursor.
fn spot((w, h): (f64, f64), place: Place, primary_h: f64, vis: Rect, chat: bool) -> (f64, f64) {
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
    // Centred on the field; on the cursor (a document's line), else the screen.
    let on_field = frame.map(|f| clamp(f.x + (f.w - w) / 2.0));
    let on_caret = caret.map(|c| clamp(c.x - w / 2.0)).or(on_field);
    let fits = |y: f64| y >= floor && y + h <= ceil;
    // Chat editors can report only the editable text. Allow for the top
    // inset and, if we have to move below, the toolbar and bottom padding.
    if chat && let Some(f) = frame {
        let above = primary_h - f.y + 20.0 + GAP;
        let below = primary_h - f.y - f.h - 60.0 - GAP - h;
        if let Some(y) = [above, below].into_iter().find(|&y| fits(y)) {
            return (on_field.unwrap_or(left), y);
        }
    }
    // Just under or just over `r` (in Cocoa's y), where the screen has room.
    let around = |r: Rect| {
        let below = primary_h - (r.y + r.h) - h - GAP;
        let above = primary_h - r.y + GAP;
        if fits(below) {
            Some(below)
        } else if fits(above) {
            Some(above)
        } else {
            None
        }
    };
    if let Some(y) = frame.and_then(around) {
        return (on_field.unwrap_or(left), y);
    }
    match caret.or(frame) {
        // A field filling the screen top to foot: by the cursor's line, or else inside it at its foot.
        Some(a) => (on_caret.unwrap_or(left), around(a).unwrap_or(floor)),
        None => (vis.x + (vis.w - w) / 2.0, vis.y + 24.0),
    }
}

/// All three rectangles use Cocoa coordinates on the preview's display.
/// Let the card grow away from the nearest screen edge as meanings arrive.
fn card_spot(preview: Rect, (w, h): (f64, f64), vis: Rect) -> (f64, f64) {
    const GAP: f64 = 6.0;
    let left = vis.x + 4.0;
    let bottom = vis.y + 4.0;
    let right = (vis.x + vis.w - w - 4.0).max(left);
    let top = (vis.y + vis.h - h - 4.0).max(bottom);
    let beside = [preview.x + preview.w + GAP, preview.x - GAP - w];
    if let Some(x) = beside.into_iter().find(|&x| x >= left && x <= right) {
        let low = preview.y + preview.h / 2.0 < vis.y + vis.h / 2.0;
        let y = if low { preview.y } else { preview.y + preview.h - h };
        return (x, y.clamp(bottom, top));
    }
    // No side fits. Prefer above the preview to keep the composer clear.
    let x = preview.x + (preview.w - w) / 2.0;
    let above = preview.y + preview.h + GAP;
    let below = preview.y - GAP - h;
    let y = if above <= top || below < bottom { above } else { below };
    (x.clamp(left, right), y.clamp(bottom, top))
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
            card_size: std::cell::Cell::new((0.0, 0.0)),
            offset: Default::default(),
            layout: Default::default(),
            chat: Default::default(),
            place: std::cell::Cell::new(Place::default()),
            toast,
            toast_bg,
            toast_until: std::rc::Rc::new(std::cell::Cell::new(None)),
            toast_timer: std::cell::Cell::new(None),
            toast_on: Default::default(),
        }
    }

    /// Lays the rows out afresh: flag, then the words (readings over them).
    /// Each word's button tag is row * WORDS + its index.
    fn build(&self, mtm: MainThreadMarker, rows: &[Row]) -> (f64, f64) {
        let Some(content) = self.bg.contentView() else {
            return (0.0, 0.0);
        };
        for v in content.subviews().iter() {
            v.removeFromSuperview();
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
            // The flag reads the line aloud when clicked.
            let flag = word_button(mtm, &self.clicker, &Tok { text: r.flag.clone(), reading: String::new(), word: true, key: String::new(), status: 0 }, TEXT - 2.0, row_tag(ri));
            let fw = flag.frame().size.width;
            let has_ruby = r.toks.iter().any(|t| !t.reading.is_empty());
            let reading_h = if has_ruby { label(mtm, "あ", READING, true).frame().size.height - 2.0 } else { 0.0 };
            let text_h = label(mtm, "Ag", size, false).frame().size.height;
            parts.push((objc2::rc::Retained::into_super(objc2::rc::Retained::into_super(flag)), 0.0, 0.0));
            let x0 = fw + 6.0;
            let limit = (max_w - 2.0 * PAD_X - x0).max(1.0);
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
                    pointer(&b);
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
                let mut x = x0;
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

    /// A short note at the top of the screen (a word copied), gone after a
    /// moment ([`View::tick_toast`] takes it down).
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
            let b = word_button(mtm, &self.clicker, &t, 13.0, UNDO_TAG);
            pointer(&b);
            b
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

    /// Takes a toast down once its moment is over (called every tick).
    pub fn tick_toast(&self) {
        if self.toast_until.get().is_some_and(|t| std::time::Instant::now() >= t) {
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
        self.show(mtm, &rows, self.place.get(), self.chat.get());
    }

    /// Each language gets at most two lines. On a short screen or with
    /// many languages, keep a single line per language.
    pub fn show(&self, mtm: MainThreadMarker, rows: &[Row], place: Place, chat: bool) {
        if rows.iter().all(pending) {
            return self.hide();
        }
        self.place.set(place);
        self.chat.set(chat);
        let screens = NSScreen::screens(mtm);
        let primary_h = screens.firstObject().map(|p| p.frame().size.height).unwrap_or(900.0);
        let vis = NSScreen::mainScreen(mtm).map(|m| m.visibleFrame()).unwrap_or(rect(0.0, 0.0, 1200.0, 800.0));
        let width = place.frame.map_or(560.0, |f| f.w.clamp(560.0, MAX_W)).min(vis.size.width - 8.0);
        let lines = if rows.len() as f64 * 2.0 * 40.0 <= vis.size.height / 2.0 { 2 } else { 1 };
        let resized = self.layout.replace((width, lines)) != (width, lines);
        if resized || (!self.shown.get() && self.offset.get() != 0) || *self.rows.borrow() != rows {
            self.offset.set(0);
            self.size.set(self.build(mtm, rows));
            *self.rows.borrow_mut() = rows.to_vec();
        }
        let (w, h) = self.size.get();
        let (x, y) = spot((w, h), place, primary_h, Rect { x: vis.origin.x, y: vis.origin.y, w: vis.size.width, h: vis.size.height }, chat);
        self.panel.setFrame_display(rect(x, y, w, h), true);
        self.bg.setFrame(rect(0.0, 0.0, w, h));
        if self.card_open.get() {
            self.place_card(mtm);
        }
        if !self.shown.get() {
            self.shown.set(true);
            fade(&self.panel, true, self.shown.clone());
        }
    }

    /// The preview is up.
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// Takes the preview down, and its card with it.
    pub fn hide(&self) {
        if self.card_open.get() {
            self.close_card();
        }
        if self.shown.get() {
            self.shown.set(false);
            fade(&self.panel, false, self.shown.clone());
        }
    }

    fn place_card(&self, mtm: MainThreadMarker) {
        let Some(screen) = self.panel.screen().or_else(|| NSScreen::mainScreen(mtm)) else { return };
        let bounds = |r: NSRect| Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height };
        let (w, h) = self.card_size.get();
        let (x, y) = card_spot(bounds(self.panel.frame()), (w, h), bounds(screen.visibleFrame()));
        self.card.setFrame_display(rect(x, y, w, h), true);
    }

    /// A word's card beside the preview: the word, what it means, Learning and
    /// Known (lit when it is), Copy, and a way to close it. Button tags: -1
    /// close, -2 learning, -3 known, -4 copy.
    pub fn open_card(&self, mtm: MainThreadMarker, head: &str, sub: &str, meaning: &str, status: u8) {
        let Some(content) = self.card_bg.contentView() else {
            return;
        };
        for v in content.subviews().iter() {
            v.removeFromSuperview();
        }
        let w = 300.0;
        let word = label(mtm, head, 20.0, false);
        word.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
        word.sizeToFit();
        let mean = NSTextField::wrappingLabelWithString(&NSString::from_str(meaning), mtm);
        mean.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        mean.setTextColor(Some(&rgb(0.85, 0.85, 0.87)));
        mean.setPreferredMaxLayoutWidth(w - 24.0);
        let mh = mean.sizeThatFits(NSSize::new(w - 24.0, 200.0)).height.min(90.0);
        let btn = |title: &str, tag: isize, on: bool| {
            let t = Tok { text: title.to_string(), reading: String::new(), word: true, key: String::new(), status: if on { 1 } else { 0 } };
            word_button(mtm, &self.clicker, &t, 13.0, tag)
        };
        let learning = btn("Learning", -2, status == 1);
        let known = btn("Known", -3, status == 2);
        let close = btn("✕", -1, false);
        let copy = btn("Copy", -4, false);
        // The reading and form, small and grey under the word.
        let small = (!sub.is_empty()).then(|| label(mtm, sub, 11.5, true));
        let sh = small.as_ref().map(|l| l.frame().size.height + 1.0).unwrap_or(0.0);
        let h = 12.0 + word.frame().size.height + sh + 4.0 + mh + 10.0 + 22.0 + 10.0;
        let mut y = h - 12.0 - word.frame().size.height;
        word.setFrame(rect(12.0, y, w - 50.0, word.frame().size.height));
        close.setFrame(rect(w - 30.0, h - 30.0, 20.0, 20.0));
        if let Some(l) = &small {
            y -= sh;
            l.setFrame(rect(12.0, y, w - 24.0, sh));
            content.addSubview(l);
        }
        y -= 4.0 + mh;
        mean.setFrame(rect(12.0, y, w - 24.0, mh));
        learning.setFrame(rect(12.0, 10.0, 90.0, 22.0));
        known.setFrame(rect(110.0, 10.0, 90.0, 22.0));
        copy.setFrame(rect(208.0, 10.0, 80.0, 22.0));
        for v in [&*word as &objc2_app_kit::NSView, &*mean, &*learning, &*known, &*copy, &*close] {
            content.addSubview(v);
        }
        self.card_size.set((w, h));
        self.place_card(mtm);
        self.card_bg.setFrame(rect(0.0, 0.0, w, h));
        if !self.card_open.get() {
            self.card_open.set(true);
            fade(&self.card, true, self.card_open.clone());
        }
    }

    pub fn close_card(&self) {
        if self.card_open.get() {
            self.card_open.set(false);
            fade(&self.card, false, self.card_open.clone());
        }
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
    fn known_stays_visible_as_the_card_grows_near_the_bottom() {
        // Short translation in the toolbar, then above the composer.
        for y in [45., 166.] {
            let preview = Rect { x: 1027., y, w: 272., h: 32. };
            for h in [115., 190.] {
                assert_eq!(card_spot(preview, (300., h), VIS), (1305., y));
            }
        }
    }

    #[test]
    fn card_uses_the_preview_displays_visible_edges() {
        let vis = Rect { x: -1440., y: -300., w: 1440., h: 850. };
        let preview = Rect { x: -350., y: 505., w: 300., h: 32. };
        assert_eq!(card_spot(preview, (300., 180.), vis), (-656., 357.));
        let low = Rect { x: -1420., y: -299., ..preview };
        assert_eq!(card_spot(low, (300., 180.), vis), (-1114., -296.));
    }

    #[test]
    fn a_wide_preview_keeps_the_card_clear_of_the_translation() {
        let vis = Rect { w: 1024., ..VIS };
        let preview = Rect { x: 72., y: 100., w: 880., h: 54. };
        assert_eq!(card_spot(preview, (300., 180.), vis), (362., 160.));
        let high = Rect { y: 950., ..preview };
        assert_eq!(card_spot(high, (300., 180.), vis), (362., 764.));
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
    fn a_short_chat_preview_is_above_the_whole_composer() {
        let frame = Rect { x: 665., y: 940., w: 997., h: 57. };
        let place = Place { frame: Some(frame), caret: None };
        for size in [(550., 32.), (880., 54.)] {
            let (x, y) = spot(size, place, H, VIS, true);
            assert_eq!(x + size.0 / 2., frame.x + frame.w / 2.);
            assert_eq!(H - y, 914.);
        }
        let top = Rect { y: 40., ..frame };
        let (_, y) = spot(SIZE, Place { frame: Some(top), caret: None }, H, VIS, true);
        assert!(span(y).0 >= top.y + top.h + 60.);
    }

    #[test]
    fn a_message_box_at_the_foot_is_kept_clear() {
        // Claude's box, no cursor position given: over the box, not on it.
        let frame = Rect { x: 672.0, y: 979.0, w: 921.0, h: 53.0 };
        let (x, y) = spot(SIZE, Place { caret: None, frame: Some(frame) }, H, VIS, false);
        let (_, bottom) = span(y);
        assert!(bottom <= frame.y, "covers the box: {bottom} > {}", frame.y);
        // Centred on the box (owner, 2026-11-13), cursor or none.
        assert_eq!(x, centred(frame));
        let caret = Rect { x: 900.0, y: 995.0, w: 1.0, h: 18.0 };
        let (x, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(span(y).1 <= frame.y);
        assert_eq!(x, centred(frame));
        // A cursor guessed off the end of a wrapped line (Claude gives none): still centred.
        let guessed = Rect { x: 1580.0, y: 1000.0, w: 1.0, h: 18.0 };
        assert_eq!(spot(SIZE, Place { caret: Some(guessed), frame: Some(frame) }, H, VIS, false).0, centred(frame));
    }

    /// Where a panel centred on `f` starts.
    fn centred(f: Rect) -> f64 {
        f.x + (f.w - SIZE.0) / 2.0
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
        let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(!covers(at, frame), "covers the composer: {at:?}");
        assert_eq!(at.0, centred(frame));
        // A guessed cursor a few lines short of the real one (line heights differ): still clear.
        let guess = Rect { x: 900.0, y: 900.0, w: 2.0, h: 20.0 };
        assert!(!covers(spot(SIZE, Place { caret: Some(guess), frame: Some(frame) }, H, VIS, false), frame));
        // Higher up the screen: under it.
        let frame = Rect { x: 672.0, y: 100.0, w: 921.0, h: 300.0 };
        let caret = Rect { x: 900.0, y: 370.0, w: 1.0, h: 18.0 };
        let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(span(at.1).0 >= frame.y + frame.h);
        assert!(span(at.1).0 - (frame.y + frame.h) < 10.0, "not just under the field");
    }

    #[test]
    fn a_bogus_cursor_falls_back_to_the_field() {
        let frame = Rect { x: 672.0, y: 700.0, w: 921.0, h: 200.0 };
        for caret in [None, Some(Rect::default()), Some(Rect { x: 0.0, y: 0.0, w: 0.0, h: 18.0 }), Some(Rect { x: 50.0, y: 40.0, w: 1.0, h: 18.0 })] {
            let at = spot(SIZE, Place { caret, frame: Some(frame) }, H, VIS, false);
            assert_eq!(at.0, centred(frame), "{caret:?}");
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
                let at = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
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
        let (_, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(span(y).0 >= frame.y + frame.h);
    }

    #[test]
    fn a_document_keeps_the_cursor_line_clear() {
        // TextEdit's page is far too big to step around: under the line typed on.
        let frame = Rect { x: 200.0, y: 80.0, w: 900.0, h: 2400.0 };
        let caret = Rect { x: 500.0, y: 300.0, w: 1.0, h: 16.0 };
        let (x, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(span(y).0 >= caret.y + caret.h);
        // Centred on the cursor there.
        assert_eq!(x, caret.x - SIZE.0 / 2.0);
        // Near the foot of the screen: over the line instead.
        let caret = Rect { x: 500.0, y: 1000.0, w: 1.0, h: 16.0 };
        let (_, y) = spot(SIZE, Place { caret: Some(caret), frame: Some(frame) }, H, VIS, false);
        assert!(span(y).1 <= caret.y);
    }

    #[test]
    fn nothing_to_go_by_is_the_foot_of_the_screen() {
        let (x, y) = spot(SIZE, Place::default(), H, VIS, false);
        assert_eq!((x, y), (760.0, 24.0));
    }

    #[test]
    fn never_off_the_right_edge() {
        let caret = Rect { x: 1900.0, y: 300.0, w: 1.0, h: 16.0 };
        let (x, _) = spot(SIZE, Place { caret: Some(caret), frame: None }, H, VIS, false);
        assert!(x + SIZE.0 <= VIS.w);
    }
}
