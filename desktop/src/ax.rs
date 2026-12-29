//! The text field being typed in, read through macOS Accessibility (the
//! one permission the app asks for): its text before the cursor and where
//! the cursor is on screen. Never keystrokes.

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2_foundation::NSString;

type Ref = *const c_void;

// HIServices/AXError.h
const AX_FAILURE: i32 = -25200;
const AX_ILLEGAL_ARGUMENT: i32 = -25201;
const AX_UNSUPPORTED: i32 = -25205;
const AX_NOT_IMPLEMENTED: i32 = -25208;

pub use crate::model::{Field, Place, Rect};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CFRange {
    location: isize,
    length: isize,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateSystemWide() -> Ref;
    fn AXUIElementGetPid(element: Ref, pid: *mut i32) -> i32;
    fn AXUIElementIsAttributeSettable(element: Ref, attribute: Ref, settable: *mut u8) -> i32;
    fn AXUIElementCopyAttributeValue(element: Ref, attribute: Ref, value: *mut Ref) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(element: Ref, attribute: Ref, parameter: Ref, value: *mut Ref) -> i32;
    fn AXValueGetValue(value: Ref, kind: u32, out: *mut c_void) -> bool;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Ref;
    fn AXIsProcessTrustedWithOptions(options: Ref) -> bool;
    fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> i32;
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementSetAttributeValue(element: Ref, attribute: Ref, value: Ref) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    /// On while any password box has the keyboard (or Terminal's secure entry).
    fn IsSecureEventInputEnabled() -> bool;
}

pub fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() }
}

/// Electron counts both switches together. Clearing AXEnhancedUserInterface
/// after setting AXManualAccessibility cancels the request before it takes effect.
/// ChatGPT's Chromium build lacks the manual switch. Keep the alternative
/// scoped to that app and this session (it caused flicker in other apps).
fn request_accessibility(bundle: &str, mut enable: impl FnMut(&str) -> i32) -> bool {
    if enable("AXManualAccessibility") == AX_UNSUPPORTED && bundle == "com.openai.codex" {
        // Chromium can apply the request and still return not-implemented.
        return matches!(enable("AXEnhancedUserInterface"), 0 | AX_NOT_IMPLEMENTED);
    }
    false
}

pub struct Enhanced {
    app: Owned,
}

impl Drop for Enhanced {
    fn drop(&mut self) {
        let name = s("AXEnhancedUserInterface");
        unsafe { AXUIElementSetAttributeValue(self.app.0, Retained::as_ptr(&name) as Ref, kCFBooleanFalse) };
    }
}

pub fn wake(pid: i32) -> Option<Enhanced> {
    let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?;
    if front.processIdentifier() != pid {
        return None;
    }
    let app = Owned(unsafe { AXUIElementCreateApplication(pid) });
    unsafe { AXUIElementSetMessagingTimeout(app.0, 0.5) };
    // Asking for the role also wakes Chromium's basic accessibility tree.
    let _ = attr(app.0, "AXRole");
    let enhanced = request_accessibility(&front.bundleIdentifier()?.to_string(), |key| {
        let name = s(key);
        unsafe { AXUIElementSetAttributeValue(app.0, Retained::as_ptr(&name) as Ref, kCFBooleanTrue) }
    });
    if enhanced { Some(Enhanced { app }) } else { None }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(r: Ref);
    fn CFRetain(r: Ref) -> Ref;
    fn CFEqual(a: Ref, b: Ref) -> u8;
    fn CFGetTypeID(r: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFURLGetTypeID() -> usize;
    fn CFURLGetString(url: Ref) -> Ref;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
}

const AX_CGPOINT: u32 = 1;
const AX_CGSIZE: u32 = 2;
const AX_CGRECT: u32 = 3;
const AX_CFRANGE: u32 = 4;

fn s(t: &str) -> Retained<NSString> {
    NSString::from_str(t)
}

/// A CF object we own, released when dropped.
struct Owned(Ref);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

fn attr(el: Ref, name: &str) -> Option<Owned> {
    let mut out: Ref = std::ptr::null();
    let name = s(name);
    let err = unsafe { AXUIElementCopyAttributeValue(el, Retained::as_ptr(&name) as Ref, &mut out) };
    (err == 0 && !out.is_null()).then_some(Owned(out))
}

fn string(r: &Owned) -> Option<String> {
    // Only a string is read as one (an app may answer a number or nothing).
    if unsafe { CFGetTypeID(r.0) != CFStringGetTypeID() } {
        return None;
    }
    // CFString and NSString are the same object.
    let ns = unsafe { &*(r.0 as *const NSString) };
    Some(ns.to_string())
}

/// Asks once for Accessibility (macOS shows its own prompt); true when granted.
pub fn trusted(prompt: bool) -> bool {
    use objc2_foundation::{NSDictionary, NSNumber};
    let key = s("AXTrustedCheckOptionPrompt");
    let dict = NSDictionary::from_slices(&[&*key], &[&*NSNumber::new_bool(prompt)]);
    unsafe { AXIsProcessTrustedWithOptions(&*dict as *const _ as Ref) }
}

/// Where the field is on screen: its frame, from AXPosition and AXSize.
fn frame_of(el: Ref) -> Option<Rect> {
    let mut r = Rect::default();
    let pos = attr(el, "AXPosition")?;
    let size = attr(el, "AXSize")?;
    let mut p = [0f64; 2];
    let mut z = [0f64; 2];
    if !unsafe { AXValueGetValue(pos.0, AX_CGPOINT, p.as_mut_ptr() as *mut c_void) && AXValueGetValue(size.0, AX_CGSIZE, z.as_mut_ptr() as *mut c_void) } {
        return None;
    }
    (r.x, r.y, r.w, r.h) = (p[0], p[1], z[0], z[1]);
    (r.w > 0.0 && r.h > 0.0).then_some(r)
}

/// The front window as idle words see it.
#[derive(Default)]
pub struct Layout {
    /// The window itself.
    pub window: Option<Rect>,
    /// Its content: text, pictures, controls.
    pub content: Vec<Rect>,
    /// What in it has a video's shape (idle::Videos says which are videos).
    pub videos: Vec<crate::idle::Video>,
    /// The page's address, when it's a browser's (its web area says).
    pub url: Option<String>,
    /// Text-bearing elements seen (text, headings, links, fields, cells).
    pub texts: usize,
    /// The walk got through the window: not stopped by `most` or `budget`.
    pub complete: bool,
}

/// Roles that carry text a word must never cover.
const TEXT_ROLES: [&str; 8] = ["AXStaticText", "AXTextArea", "AXTextField", "AXLink", "AXHeading", "AXCell", "AXSearchField", "AXComboBox"];

/// Whether the front window's layout can be trusted to say where its text
/// isn't: a walk that stopped early, or one that found a window but no text
/// in it (a Chromium app whose accessibility is off or switched itself off
/// again shows only empty groups: owner, 2026-11-18, words over a Claude
/// chat), can't. Then the whole window counts as taken.
pub fn layout_known(texts: usize, complete: bool) -> bool {
    complete && texts > 0
}

/// A URL attribute as text (a CFURL, or a string).
fn url_text(r: &Owned) -> Option<String> {
    if unsafe { CFGetTypeID(r.0) == CFURLGetTypeID() } {
        let s = unsafe { CFURLGetString(r.0) };
        // Got, not copied: the URL owns it.
        return (!s.is_null()).then(|| unsafe { &*(s as *const NSString) }.to_string());
    }
    string(r)
}

/// An element's children (none for a leaf or an app that won't say).
fn children(el: Ref) -> Vec<Owned> {
    let Some(a) = attr(el, "AXChildren").filter(|a| unsafe { CFGetTypeID(a.0) == CFArrayGetTypeID() }) else {
        return Vec::new();
    };
    (0..unsafe { CFArrayGetCount(a.0) }).map(|i| unsafe { CFArrayGetValueAtIndex(a.0, i) }).filter(|c| !c.is_null()).map(|c| Owned(unsafe { CFRetain(c) })).collect()
}

/// A web element's classes (Chromium's AXDOMClassList).
fn classes(el: Ref) -> Vec<String> {
    let Some(a) = attr(el, "AXDOMClassList").filter(|a| unsafe { CFGetTypeID(a.0) == CFArrayGetTypeID() }) else {
        return Vec::new();
    };
    (0..unsafe { CFArrayGetCount(a.0) })
        .map(|i| unsafe { CFArrayGetValueAtIndex(a.0, i) })
        .filter(|c| !c.is_null() && unsafe { CFGetTypeID(*c) == CFStringGetTypeID() })
        .map(|c| unsafe { &*(c as *const NSString) }.to_string())
        .collect()
}

/// A video's controls, when they're up (its time slider is among its
/// children): whether its play button says paused (its class "pause"),
/// looked for among the controls and one level into them, where Chromium
/// keeps it.
fn controls(video: Ref) -> Option<bool> {
    let role = |el: Ref| attr(el, "AXRole").and_then(|r| string(&r)).unwrap_or_default();
    let kids = children(video);
    if !kids.iter().skip(1).any(|c| role(c.0) == "AXSlider") {
        return None;
    }
    let is_mark = |el: Ref| role(el) == "AXButton" && classes(el).iter().any(|c| c == "pause");
    Some(kids.iter().skip(1).any(|c| is_mark(c.0) || children(c.0).iter().any(|g| is_mark(g.0))))
}

/// Where the front window's content is (its text, pictures and controls,
/// from its Accessibility tree), the window itself, and what in it has a
/// video's shape: what idle words keep clear of. Stops after `most` elements
/// or `budget`, whichever comes first.
pub fn content_frames(pid: i32, most: usize, budget: std::time::Duration) -> Layout {
    const CONTENT: [&str; 16] = [
        "AXStaticText",
        "AXTextArea",
        "AXTextField",
        "AXLink",
        "AXButton",
        "AXImage",
        "AXHeading",
        "AXCheckBox",
        "AXPopUpButton",
        "AXMenuButton",
        "AXRadioButton",
        "AXComboBox",
        "AXSearchField",
        "AXSlider",
        "AXCell",
        "AXIncrementor",
    ];
    let start = std::time::Instant::now();
    let app = Owned(unsafe { AXUIElementCreateApplication(pid) });
    unsafe { AXUIElementSetMessagingTimeout(app.0, 0.25) };
    let Some(window) = attr(app.0, "AXFocusedWindow").or_else(|| attr(app.0, "AXMainWindow")) else {
        return Layout::default();
    };
    let frame = frame_of(window.0);
    let mut out = Vec::new();
    let mut videos = Vec::new();
    let mut url = None;
    // Each element; a first child comes with its parent and how many
    // children that has (a video is told by its first child).
    let mut queue: std::collections::VecDeque<(Owned, Option<(Owned, isize)>)> = std::collections::VecDeque::new();
    queue.push_back((window, None));
    let mut seen = 0;
    let mut texts = 0;
    let mut complete = true;
    let hits = |a: &Rect, b: &Rect| a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    while let Some((el, up)) = queue.pop_front() {
        seen += 1;
        if seen > most || start.elapsed() > budget {
            complete = false;
            break;
        }
        let kids = attr(el.0, "AXChildren").filter(|a| unsafe { CFGetTypeID(a.0) == CFArrayGetTypeID() });
        let n = kids.as_ref().map(|a| unsafe { CFArrayGetCount(a.0) }).unwrap_or(0);
        let role = attr(el.0, "AXRole").and_then(|r| string(&r)).unwrap_or_default();
        let at = frame_of(el.0);
        // Scrolled out of the window: nothing in it can be under a word, and
        // a long page's hidden part used to use up the walk (owner,
        // 2026-11-18). A window with no frame, or an element without one: look in.
        if let (Some(f), Some(w)) = (at, frame)
            && !hits(&f, &w)
        {
            continue;
        }
        if TEXT_ROLES.contains(&role.as_str()) {
            texts += 1;
        }
        if url.is_none() && role == "AXWebArea" {
            url = attr(el.0, "AXURL").and_then(|r| url_text(&r));
        }
        // Content, and any small leaf with a size (a web page's text runs, an
        // icon). A big empty leaf is a backdrop (a web app's panes), not content.
        let small = |f: &Rect| frame.is_none_or(|w| f.w * f.h < w.w * w.h * 0.08);
        if (CONTENT.contains(&role.as_str()) || n == 0)
            && let Some(f) = frame_of(el.0)
        {
            // A video's picture (the browser gives it no class): noted, with
            // its controls when they're up. More than the picture and no time
            // slider: not a video.
            if n == 0
                && let Some((parent, siblings)) = &up
                && let Some(v) = crate::idle::video_frame(&role, f, || Some((attr(parent.0, "AXRole").and_then(|r| string(&r))?, frame_of(parent.0)?)))
                && classes(el.0).is_empty()
            {
                match (*siblings, controls(parent.0)) {
                    (_, Some(paused)) => videos.push(crate::idle::Video { frame: v, controls: true, paused }),
                    (1, None) => videos.push(crate::idle::Video { frame: v, controls: false, paused: false }),
                    _ => {}
                }
            }
            if frame.is_none_or(|w| f.w < w.w * 0.95 || f.h < w.h * 0.95) && (CONTENT.contains(&role.as_str()) || small(&f)) {
                out.push(f);
                if CONTENT.contains(&role.as_str()) && role != "AXCell" {
                    continue;
                }
            }
        }
        if let Some(a) = kids {
            for i in 0..n {
                let c = unsafe { CFArrayGetValueAtIndex(a.0, i) };
                if !c.is_null() {
                    let up = (i == 0).then(|| (Owned(unsafe { CFRetain(el.0) }), n));
                    queue.push_back((Owned(unsafe { CFRetain(c) }), up));
                }
            }
        }
    }
    Layout { window: frame, content: out, videos, url, texts, complete }
}

/// A run of text's width in points in the system font at 15 pt (what web
/// text boxes mostly use), for guessing where their cursor is.
fn text_width(t: &str) -> f64 {
    use objc2_foundation::{NSAttributedString, NSDictionary};
    let font = objc2_app_kit::NSFont::systemFontOfSize(15.0);
    let attrs = unsafe { NSDictionary::<NSString, objc2::runtime::AnyObject>::from_slices(&[objc2_app_kit::NSFontAttributeName], &[&*font as &objc2::runtime::AnyObject]) };
    let a = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(t), &attrs) };
    objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*a).width
}

fn string_for_range(el: Ref, start: usize, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    let r = CFRange { location: start as isize, length: len as isize };
    let param = Owned(unsafe { AXValueCreate(AX_CFRANGE, &r as *const _ as *const c_void) });
    let name = s("AXStringForRange");
    let mut out: Ref = std::ptr::null();
    let err = unsafe { AXUIElementCopyParameterizedAttributeValue(el, Retained::as_ptr(&name) as Ref, param.0, &mut out) };
    (err == 0 && !out.is_null()).then(|| Owned(out)).and_then(|o| string(&o))
}

fn is_bullet_masked(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| matches!(c, '•' | '●' | '∙' | '*'))
}

/// A padded chat composer can grow upwards while its text field stays put.
/// Look only at the bounds of controls above the field, never file contents.
fn expanded_composer(field: Rect, parent: Rect) -> bool {
    let inset = field.x - parent.x;
    let bottom = parent.y + parent.h - field.y - field.h;
    (0.0..=40.0).contains(&inset)
        && (0.0..=40.0).contains(&(parent.w - field.w - inset))
        && (0.0..=100.0).contains(&bottom)
        && field.y - parent.y >= 56.0
}

fn attachment_bounds(field: Rect, parent: Rect, items: impl Iterator<Item = Rect>) -> Rect {
    // The rightmost thumbnail or remove button marks the occupied edge.
    // With no reliable bounds, keep the whole row clear.
    let right = items
        .filter(|r| r.y >= parent.y - 2.0 && r.y + r.h <= field.y + 2.0 && r.w >= 12.0 && r.h >= 12.0)
        .map(|r| r.x + r.w)
        .filter(|x| *x >= field.x + 36.0 && *x <= parent.x + parent.w + 2.0)
        .reduce(f64::max)
        .unwrap_or(parent.x + parent.w);
    Rect { x: parent.x, y: parent.y, w: right - parent.x, h: field.y - parent.y }
}

fn attachments(el: Ref, field: Rect) -> Option<Rect> {
    let parent = attr(el, "AXParent")?;
    let bounds = frame_of(parent.0).filter(|p| expanded_composer(field, *p))?;
    let mut items = Vec::new();
    for child in children(parent.0).iter().take(24) {
        let Some(r) = frame_of(child.0).filter(|r| r.y < field.y) else { continue };
        // Some editors report the row as a single full-width group.
        if r.w >= field.w - 4.0 {
            items.extend(children(child.0).iter().take(24).filter_map(|item| frame_of(item.0)));
        } else {
            items.push(r);
        }
    }
    Some(attachment_bounds(field, bounds, items.into_iter()))
}

/// Stateful reader for the focused text field: caches label attributes per
/// AXUIElement across polls and reads only a window around the cursor when the
/// app supports `AXStringForRange`.
#[derive(Default)]
pub struct FocusReader {
    // Distinguish two editors containing the same text without sending
    // AX objects across threads.
    pub element_id: u64,
    skip_empty_geometry: bool,
    last_el: Option<Owned>,
    last_selection: Option<(usize, usize)>,
    last_secret_label: bool,
    // Avoid walking the same composer on each rapid recheck after a key.
    last_layout: Option<(u64, Rect, std::time::Instant, Option<Rect>)>,
}

impl FocusReader {
    pub fn for_preview() -> Self {
        Self { skip_empty_geometry: true, ..Default::default() }
    }

    pub fn read_preview(&mut self, chat: bool) -> Option<Field> {
        let mut field = self.read()?;
        if chat && !field.secure && let (Some(el), Some(frame)) = (&self.last_el, field.frame) {
            field.attachments = match self.last_layout {
                Some((id, f, at, files)) if id == self.element_id && f == frame && at.elapsed().as_millis() < 250 => files,
                _ => {
                    let files = attachments(el.0, frame);
                    self.last_layout = Some((self.element_id, frame, std::time::Instant::now(), files));
                    files
                }
            };
        } else {
            self.last_layout = None;
        }
        Some(field)
    }

    pub fn read(&mut self) -> Option<Field> {
        if secure_input() {
            return Some(Field { secure: true, ..Default::default() });
        }
        let el = focused_element(0.25)?;
        self.read_element(&el)
    }

    fn read_element(&mut self, el: &Owned) -> Option<Field> {
        let role = attr(el.0, "AXRole").and_then(|r| string(&r)).unwrap_or_default();
        let subrole = attr(el.0, "AXSubrole").and_then(|r| string(&r)).unwrap_or_default();
        if role == "AXSecureTextField" || subrole == "AXSecureTextField" {
            return Some(Field { secure: true, ..Default::default() });
        }
        if !matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXWebArea") {
            return None;
        }
        // A password box labelled as one: cache the 4 label reads per focused element.
        let same = self.last_el.as_ref().is_some_and(|prev| unsafe { CFEqual(prev.0, el.0) != 0 });
        let secret_label = if same {
            self.last_secret_label
        } else {
            let label: String = ["AXPlaceholderValue", "AXDescription", "AXTitle", "AXHelp"]
                .iter()
                .filter_map(|a| attr(el.0, a).and_then(|r| string(&r)))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let sec = [
                "password", "passcode", "passphrase", "pin", "otp", "one-time", "token", "api key", "secret", "2fa",
                "verification code", "mot de passe", "passwort", "contraseña", "パスワード", "密码",
            ]
            .iter()
            .any(|w| if *w == "pin" || *w == "otp" { label.split(|c: char| !c.is_alphanumeric()).any(|t| t == *w) } else { label.contains(w) });
            self.element_id += 1;
            self.last_el = Some(Owned(unsafe { CFRetain(el.0) }));
            self.last_secret_label = sec;
            sec
        };
        if secret_label {
            return Some(Field { secure: true, ..Default::default() });
        }
        let mut range = CFRange::default();
        let sel = attr(el.0, "AXSelectedTextRange")?;
        if !unsafe { AXValueGetValue(sel.0, AX_CFRANGE, &mut range as *mut _ as *mut c_void) } {
            return None;
        }
        let at = range.location.max(0) as usize;
        let sel_len = range.length.max(0) as usize;
        self.last_selection = Some((at, sel_len));
        // Nothing before the cursor and no selection means no preview.
        // Don't wait on three more AX requests for bounds just to hide it.
        if self.skip_empty_geometry && at == 0 && sel_len == 0 {
            return Some(Field::default());
        }
        const BEFORE_WIN: usize = 2000;
        const SEL_WIN: usize = 400;
        let start = at.saturating_sub(BEFORE_WIN);
        let before_part = if at == 0 {
            Some(String::new())
        } else {
            string_for_range(el.0, start, at - start).filter(|s| !s.is_empty())
        };
        let sel_part = if sel_len == 0 {
            Some(String::new())
        } else {
            string_for_range(el.0, at, sel_len.min(SEL_WIN)).filter(|s| !s.is_empty())
        };
        let (before, selected) = match (before_part, sel_part) {
            (Some(b), Some(s)) => {
                if is_bullet_masked(&b) || is_bullet_masked(&s) {
                    return Some(Field { secure: true, ..Default::default() });
                }
                (b, s)
            }
            _ => {
                let value = attr(el.0, "AXValue").and_then(|r| string(&r))?;
                if is_bullet_masked(&value) {
                    return Some(Field { secure: true, ..Default::default() });
                }
                let units: Vec<u16> = value.encode_utf16().collect();
                let clamped_at = at.min(units.len());
                let end = (clamped_at + sel_len).min(units.len());
                (String::from_utf16_lossy(&units[..clamped_at]), String::from_utf16_lossy(&units[clamped_at..end]))
            }
        };
        // Where the cursor is: the bounds of the character before it (or of the empty range).
        let caret = {
            let r = CFRange { location: (at as isize - 1).max(0), length: if at > 0 { 1 } else { 0 } };
            let param = Owned(unsafe { AXValueCreate(AX_CFRANGE, &r as *const _ as *const c_void) });
            let name = s("AXBoundsForRange");
            let mut out: Ref = std::ptr::null();
            let err = unsafe { AXUIElementCopyParameterizedAttributeValue(el.0, Retained::as_ptr(&name) as Ref, param.0, &mut out) };
            if err == 0 && !out.is_null() {
                let o = Owned(out);
                let mut rect = Rect::default();
                unsafe { AXValueGetValue(o.0, AX_CGRECT, &mut rect as *mut _ as *mut c_void) }.then_some(rect).filter(|r| r.h > 0.0)
            } else {
                None
            }
        };
        // Some apps (Electron) answer with nothing or a zero box: kept only when it's inside the field.
        let frame = frame_of(el.0);
        let caret = caret.filter(|c| (c.x != 0.0 || c.y != 0.0) && frame.is_none_or(|f| c.y + c.h >= f.y - 2.0 && c.y <= f.y + f.h + 2.0));
        // No cursor from the app (Claude's box, other web text boxes): where the
        // text typed ends, laid out in the box (owner, 2026-11-11: the preview
        // sat at the box's left edge, far from the cursor).
        let caret = caret.or_else(|| frame.map(|f| crate::model::estimate_caret(f, &before, text_width, 20.0, 2.0)));
        Some(Field { secure: false, before, caret, frame, selected, attachments: None })
    }
}

/// The field being typed in, None when the focus isn't on editable text.
pub fn focused() -> Option<Field> {
    FocusReader::default().read()
}

/// The element with the keyboard: asked of the whole system, or else of the
/// app in front (Electron apps sometimes answer only that).
fn focused_element(timeout: f32) -> Option<Owned> {
    let sys = Owned(unsafe { AXUIElementCreateSystemWide() });
    unsafe { AXUIElementSetMessagingTimeout(sys.0, timeout) };
    if let Some(el) = attr(sys.0, "AXFocusedUIElement") {
        return Some(el);
    }
    let pid = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?.processIdentifier();
    let app = Owned(unsafe { AXUIElementCreateApplication(pid) });
    unsafe { AXUIElementSetMessagingTimeout(app.0, timeout) };
    attr(app.0, "AXFocusedUIElement")
}

/// For `--probe`: the focused element's role, subrole and frame, whatever it is;
/// with nothing focused, what the front app answers (its error codes, its window).
pub fn describe() -> String {
    let Some(el) = focused_element(0.5) else {
        let trusted = trusted(false);
        let Some(pid) = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()) else {
            return format!("nothing focused; trusted={trusted}; no front app");
        };
        let app = Owned(unsafe { AXUIElementCreateApplication(pid) });
        let code = |el: Ref, a: &str| {
            let mut out: Ref = std::ptr::null();
            let name = s(a);
            let err = unsafe { AXUIElementCopyAttributeValue(el, Retained::as_ptr(&name) as Ref, &mut out) };
            if !out.is_null() {
                unsafe { CFRelease(out) };
            }
            err
        };
        let win = attr(app.0, "AXFocusedWindow");
        let wrole = win.as_ref().and_then(|w| attr(w.0, "AXRole")).and_then(|r| string(&r)).unwrap_or_default();
        return format!(
            "nothing focused; trusted={trusted}; app focused={} window={} manual={} role={wrole}",
            code(app.0, "AXFocusedUIElement"),
            code(app.0, "AXFocusedWindow"),
            code(app.0, "AXManualAccessibility"),
        );
    };
    let get = |a: &str| attr(el.0, a).and_then(|r| string(&r)).unwrap_or_default();
    format!("role={} subrole={} frame={:?}", get("AXRole"), get("AXSubrole"), frame_of(el.0))
}

/// What putting text in place of a range came to.
#[derive(Debug, PartialEq)]
pub enum Put {
    /// The field holds it now.
    Done,
    /// The field still shows the pending edit's selection or previous state.
    Selected,
    /// The edit was cancelled or its result is uncertain. Never retry it.
    Nothing,
}

/// Retain the exact field and selection from the shortcut until the local
/// translation completes. Equal text alone does not identify a field.
pub struct SwapTarget {
    el: Owned,
    pid: i32,
    value: String,
    selection: (usize, usize),
    start: usize,
    pub text: String,
    method: EditMethod,
}

fn swap_span(value: &str, (at, len): (usize, usize), chat: bool) -> Option<(usize, String)> {
    let units: Vec<_> = value.encode_utf16().collect();
    let end = at.checked_add(len)?;
    if end > units.len() {
        return None;
    }
    let (a, b) = if len > 0 {
        (at, end)
    } else if chat {
        (0, units.len())
    } else {
        let newline = |c: &u16| matches!(*c, 10 | 13 | 0x2028 | 0x2029);
        let a = units[..at].iter().rposition(newline).map_or(0, |i| i + 1);
        let b = units[at..].iter().position(newline).map_or(units.len(), |i| at + i);
        (a, b)
    };
    let span = String::from_utf16(&units[a..b]).ok()?;
    let text = span.trim();
    if text.is_empty() || is_bullet_masked(text) || ccez_keys_core::text::looks_secret(text.into()) {
        return None;
    }
    let leading = &span[..span.len() - span.trim_start().len()];
    Some((a + leading.encode_utf16().count(), text.into()))
}

fn same_focus(el: Ref, pid: i32) -> bool {
    if unsafe { IsSecureEventInputEnabled() } {
        return false;
    }
    let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication();
    front.is_some_and(|a| a.processIdentifier() == pid)
        && focused_element(0.08).is_some_and(|now| unsafe { CFEqual(el, now.0) != 0 })
}

/// A request from a displayed line. Only the reader thread owns its AX
/// element, so do the edit there too. Never use a new field at the same offset.
pub struct PreviewEdit {
    pub element: u64,
    pub pid: i32,
    pub source: String,
    pub translation: String,
}

impl FocusReader {
    pub fn replace_preview(&self, request: &PreviewEdit) -> bool {
        let Some(original) = &self.last_el else { return false };
        if self.element_id != request.element {
            return false;
        }
        let Some(target) = SwapTarget::capture_for(request.pid, Some(&request.source)) else { return false };
        if unsafe { CFEqual(original.0, target.el.0) } == 0 || Some(target.selection) != self.last_selection {
            return false;
        }
        target.replace(&request.translation)
    }
}

fn preview_span(value: &str, (at, len): (usize, usize), expected: &str) -> Option<(usize, String)> {
    use ccez_keys_core::text::{looks_secret, sentence_of};
    if expected.is_empty() || is_bullet_masked(expected) || looks_secret(expected.into()) {
        return None;
    }
    let units: Vec<_> = value.encode_utf16().collect();
    let before = String::from_utf16(units.get(..at)?).ok()?;
    if looks_secret(before.clone()) {
        return None;
    }
    if len != 0 {
        let selected = String::from_utf16(units.get(at..at.checked_add(len)?)?).ok()?;
        return (selected.trim() == expected).then(|| (at + selected[..selected.len() - selected.trim_start().len()].encode_utf16().count(), expected.into()));
    }
    if sentence_of(before.clone()) != expected {
        return None;
    }
    let start = before.trim_end().strip_suffix(expected)?.encode_utf16().count();
    Some((start, expected.into()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditMethod {
    Direct,
    DirectOrType,
    Type,
}

fn edit_method(el: Ref, allow_typing: bool) -> Option<EditMethod> {
    let writable = |attr: &str| {
        let mut yes = 0;
        let name = s(attr);
        match unsafe { AXUIElementIsAttributeSettable(el, Retained::as_ptr(&name) as Ref, &mut yes) } {
            0 => Some(yes != 0),
            AX_UNSUPPORTED => Some(false),
            _ => None,
        }
    };
    if !writable("AXSelectedTextRange")? {
        return None;
    }
    let direct = writable("AXSelectedText")?;
    // WebKit can report success without applying AXSelectedText. Choose one
    // path up front so a delayed web edit cannot race a second insertion.
    if allow_typing && (!direct || attr(el, "AXDOMClassList").is_some()) && writable("AXValue")? {
        return Some(EditMethod::Type);
    }
    direct.then_some(if allow_typing { EditMethod::DirectOrType } else { EditMethod::Direct })
}

impl SwapTarget {
    pub fn capture(pid: i32) -> Option<Self> {
        Self::capture_for(pid, None)
    }

    fn capture_for(pid: i32, sentence: Option<&str>) -> Option<Self> {
        if unsafe { IsSecureEventInputEnabled() } {
            return None;
        }
        let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?;
        if front.processIdentifier() != pid {
            return None;
        }
        let chat = crate::chatswap::APPS.contains(&front.bundleIdentifier()?.to_string().as_str());
        let el = focused_element(0.08)?;
        let mut owner = 0;
        if unsafe { AXUIElementGetPid(el.0, &mut owner) } != 0 || owner != pid {
            return None;
        }
        let method = edit_method(el.0, chat || sentence.is_some())?;
        if FocusReader::default().read_element(&el)?.secure {
            return None;
        }
        let selection = selection_in(el.0)?;
        let value = attr(el.0, "AXValue").and_then(|r| string(&r))?;
        let (start, text) = match sentence {
            Some(expected) => preview_span(&value, selection, expected)?,
            None => swap_span(&value, selection, chat)?,
        };
        same_focus(el.0, pid).then_some(Self { el, pid, value, selection, start, text, method })
    }

    pub fn replace(&self, out: &str) -> bool {
        let el = self.el.0;
        if out.trim().is_empty() || out == self.text || !same_focus(el, self.pid)
            || !FocusReader::default().read_element(&self.el).is_some_and(|f| !f.secure)
        {
            return false;
        }
        let len = self.text.encode_utf16().count();
        let target = (self.start, len);
        match replace_in(el, self.selection, target, &self.value, out, self.method, || same_focus(el, self.pid)) {
            Put::Done => true,
            // An editor can advertise writing support but reject the actual edit.
            Put::Selected => {
                if !same_focus(el, self.pid) || attr(el, "AXValue").and_then(|r| string(&r)).as_ref() != Some(&self.value)
                    || selection_in(el) != Some(target)
                {
                    return false;
                }
                if self.method != EditMethod::Direct {
                    return self.type_over(target, out);
                }
                if self.selection != target {
                    select_in(el, self.selection.0, self.selection.1);
                }
                false
            }
            Put::Nothing => false,
        }
    }

    // Recheck after every chunk, including the last. A focus check alone
    // cannot catch a user moving the caret within the same field.
    fn type_over(&self, target: (usize, usize), out: &str) -> bool {
        let el = self.el.0;
        crate::keys::type_text(self.pid, out, |previous, inserted| {
            wait_while_unchanged(350, Put::Selected, || {
                if !same_focus(el, self.pid) {
                    return Put::Nothing;
                }
                let Some(after) = attr(el, "AXValue").and_then(|r| string(&r)) else { return Put::Nothing };
                typed_state(&self.value, target, previous, inserted, &after, selection_in(el))
            }) == Put::Done
        })
    }
}

fn selection_in(el: Ref) -> Option<(usize, usize)> {
    let r = attr(el, "AXSelectedTextRange")?;
    let mut got = CFRange::default();
    let ok = unsafe { AXValueGetValue(r.0, AX_CFRANGE, &mut got as *mut _ as *mut c_void) };
    (ok && got.location >= 0 && got.length >= 0).then_some((got.location as usize, got.length as usize))
}

fn select_in(el: Ref, start: usize, len: usize) {
    let range = CFRange { location: start as isize, length: len as isize };
    let value = Owned(unsafe { AXValueCreate(AX_CFRANGE, &range as *const _ as *const c_void) });
    let name = s("AXSelectedTextRange");
    unsafe { AXUIElementSetAttributeValue(el, Retained::as_ptr(&name) as Ref, value.0) };
}

/// AX setters are synchronous in many editors. Only wait while the editor
/// still reports the old state. Poll on the edit worker, never the UI thread.
fn wait_while_unchanged<T: PartialEq>(limit_ms: u64, old: T, mut read: impl FnMut() -> T) -> T {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_millis(limit_ms);
    let mut delay = Duration::from_millis(4);
    loop {
        let current = read();
        let left = deadline.saturating_duration_since(Instant::now());
        if current != old || left.is_zero() {
            return current;
        }
        std::thread::sleep(delay.min(left));
        delay = (delay * 2).min(Duration::from_millis(32));
    }
}

/// A third range, missing field or changed draft cancels the edit. Only
/// the original range can mean that the editor hasn't applied selection yet.
fn select_for_edit(
    original: (usize, usize),
    target: (usize, usize),
    mut read: impl FnMut() -> Option<(usize, usize)>,
    select: impl FnOnce(),
) -> bool {
    if read() != Some(original) {
        return false;
    }
    if original == target {
        return true;
    }
    select();
    wait_while_unchanged(120, Some(original), read) == Some(target)
}

/// Compare in AX's UTF-16 offsets, preserving both sides of the edit.
/// Web editors may use nonbreaking spaces around the inserted words.
fn matches_edit(before: &str, (start, len): (usize, usize), text: &str, after: &str) -> bool {
    let space = |u| match u {
        0xa0 | 0x202f => 0x20,
        _ => u,
    };
    let expected = before.encode_utf16().take(start).chain(text.encode_utf16()).chain(before.encode_utf16().skip(start + len));
    expected.map(space).eq(after.encode_utf16().map(space))
}

fn typed_state(before: &str, target: (usize, usize), previous: &str, inserted: &str, after: &str, selection: Option<(usize, usize)>) -> Put {
    let caret = |s: &str| Some((target.0 + s.encode_utf16().count(), 0));
    let old = if previous.is_empty() { Some(target) } else { caret(previous) };
    let new = caret(inserted);
    if selection != old && selection != new {
        return Put::Nothing;
    }
    // AXValue and AXSelectedTextRange can update between the two reads.
    // Wait for both to agree, and stop on any other text or position.
    if matches_edit(before, target, inserted, after) {
        return if selection == new { Put::Done } else { Put::Selected };
    }
    let unchanged = if previous.is_empty() { before == after } else { matches_edit(before, target, previous, after) };
    if unchanged { Put::Selected } else { Put::Nothing }
}

fn check_write(err: i32, mut read: impl FnMut() -> Put) -> Put {
    match err {
        // Only an explicit rejection allows typing over the verified selection.
        AX_ILLEGAL_ARGUMENT | AX_UNSUPPORTED => read(),
        // Chromium can apply the edit asynchronously even with "not implemented".
        // A deadline is never proof that a write won't arrive later.
        0 | AX_FAILURE | AX_NOT_IMPLEMENTED => match wait_while_unchanged(350, Put::Selected, read) {
            Put::Done => Put::Done,
            _ => Put::Nothing,
        },
        _ => Put::Nothing,
    }
}

fn replace_in(
    el: Ref,
    original: (usize, usize),
    target: (usize, usize),
    before: &str,
    text: &str,
    method: EditMethod,
    focused: impl Fn() -> bool,
) -> Put {
    let value = || attr(el, "AXValue").and_then(|r| string(&r));
    // AXSelectedText operates on the editor's real selection. Check focus
    // and the full draft on each read, including just before writing.
    let read = || {
        if !focused() || value().as_deref() != Some(before) {
            return None;
        }
        selection_in(el)
    };
    if !select_for_edit(original, target, read, || select_in(el, target.0, target.1)) {
        return Put::Nothing;
    }
    if method == EditMethod::Type {
        return Put::Selected;
    }
    let new = s(text);
    let name = s("AXSelectedText");
    let err = unsafe { AXUIElementSetAttributeValue(el, Retained::as_ptr(&name) as Ref, Retained::as_ptr(&new) as Ref) };

    check_write(err, || {
        if !focused() {
            return Put::Nothing;
        }
        match value() {
            Some(after) if after == before && selection_in(el) == Some(target) => Put::Selected,
            Some(after) if after != before && matches_edit(before, target, text, &after) => Put::Done,
            _ => Put::Nothing,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_a_matching_selection_without_selecting_again() {
        let range = (3, 7);
        let mut reads = 0;
        assert!(select_for_edit(range, range, || {
            reads += 1;
            Some(range)
        }, || panic!("already selected")));
        assert_eq!(reads, 1);
        assert!(!select_for_edit(range, range, || None, || panic!("lost focus")));
    }

    #[test]
    fn selection_can_arrive_late_but_is_requested_only_once() {
        let (caret, target) = ((10, 0), (3, 7));
        for delayed in [false, true] {
            let mut reads = vec![Some(caret)];
            if delayed {
                reads.push(Some(caret));
            }
            reads.push(Some(target));
            let mut samples = reads.into_iter();
            let mut requested = false;
            assert!(select_for_edit(caret, target, || samples.next().unwrap(), || requested = true));
            assert!(requested && samples.next().is_none());
        }
    }

    #[test]
    fn a_stale_or_moved_selection_never_authorizes_a_write() {
        let (caret, target) = ((10, 0), (3, 7));
        assert!(!select_for_edit(caret, target, || Some(target), || panic!("selection already changed")));
        for changed in [None, Some((5, 0)), Some((3, 6))] {
            let mut samples = [Some(caret), changed, Some(target)].into_iter();
            assert!(!select_for_edit(caret, target, || samples.next().unwrap(), || {}));
            assert_eq!(samples.next(), Some(Some(target)));
        }
    }

    #[test]
    fn confirmed_writes_and_explicit_rejections_need_only_one_check() {
        let mut states = [Put::Done].into_iter();
        assert_eq!(check_write(0, || states.next().unwrap()), Put::Done);
        let mut states = [Put::Selected].into_iter();
        assert_eq!(check_write(AX_UNSUPPORTED, || states.next().unwrap()), Put::Selected);
        assert_eq!(check_write(AX_UNSUPPORTED, || Put::Nothing), Put::Nothing);
    }

    #[test]
    fn never_type_again_after_a_late_change_or_messaging_timeout() {
        let mut states = [Put::Selected, Put::Done].into_iter();
        assert_eq!(check_write(0, || states.next().unwrap()), Put::Done);
        let mut states = [Put::Selected, Put::Nothing].into_iter();
        assert_eq!(check_write(AX_NOT_IMPLEMENTED, || states.next().unwrap()), Put::Nothing);
        assert_eq!(check_write(-25204, || Put::Selected), Put::Nothing);
    }

    #[test]
    fn an_accepted_but_unconfirmed_edit_never_turns_into_typing() {
        assert_eq!(check_write(0, || Put::Selected), Put::Nothing);
    }

    #[test]
    fn only_the_requested_edit_counts_even_with_nonbreaking_spaces() {
        let before = "🚂 Ça va ?  Salut.";
        let matches = |after| matches_edit(before, (3, 7), "Wie geht’s?", after);
        assert!(matches("🚂 Wie geht’s?  Salut."));
        assert!(matches("🚂 Wie\u{a0}geht’s? \u{202f}Salut."));
        assert!(!matches("🚂 Bonjour !  Salut."));
        assert!(!matches("Wie geht’s?  Salut."));
        assert!(!matches("🚂 Wie geht’s?  Salut !"));
        assert!(!matches("🚂 Wie geht’s?Wie geht’s?  Salut."));
    }

    #[test]
    fn fallback_stops_on_a_moved_caret_or_unrelated_edit_in_the_same_field() {
        let before = "🚂 Salut !";
        let target = (3, 5);
        let first = |text, sel| typed_state(before, target, "", "おはよう", text, sel);
        assert_eq!(first(before, Some(target)), Put::Selected);
        assert_eq!(first(before, Some((7, 0))), Put::Selected);
        assert_eq!(first("🚂 おはよう !", Some(target)), Put::Selected);
        assert_eq!(first("🚂 おはよう !", Some((7, 0))), Put::Done);
        let next = |text, sel| typed_state(before, target, "おはよう", "おはようございます", text, sel);
        assert_eq!(next("🚂 おはよう !", Some((7, 0))), Put::Selected);
        assert_eq!(next("🚂 おはよう !", Some((6, 0))), Put::Nothing);
        assert_eq!(next("🚂 おはよう ?", Some((7, 0))), Put::Nothing);
        assert_eq!(next("🚂 おはようございます !", None), Put::Nothing);
        assert_eq!(next("🚂 おはようございます !", Some((12, 0))), Put::Done);
    }

    #[test]
    fn double_click_matches_the_whole_sentence_or_selection_at_a_utf16_offset() {
        let prefix = "🚂 ".repeat(750) + "Alors. ";
        let n = prefix.encode_utf16().count();
        let value = prefix + "Ça va ?  Salut.";
        assert_eq!(preview_span(&value, (n + 9, 0), "Ça va ?"), Some((n, "Ça va ?".into())));
        assert_eq!(preview_span(&value, (n + 1, 0), "Ça va ?"), None);
        assert_eq!(preview_span(&value, (n + 8, 6), "Salut"), Some((n + 9, "Salut".into())));
        assert_eq!(preview_span(&value, (n + 8, 7), "Salut"), None);
        assert_eq!(preview_span("Ça va ?", (7, 0), "Ça va !"), None);
        assert_eq!(preview_span("🚂", (1, 0), "🚂"), None);
    }

    #[test]
    fn distinguish_attachments_from_normal_padding_and_toolbars() {
        let f = Rect { x: 665., y: 940., w: 997., h: 57. };
        let composer = Rect { x: 648., y: 738., w: 1031., h: 320. };
        assert!(expanded_composer(f, composer));
        assert!(!expanded_composer(f, Rect { y: 920., h: 138., ..composer }));
        assert!(!expanded_composer(f, Rect { x: 0., w: 1920., ..composer }));
        let item = Rect { x: 665., y: 756., w: 170., h: 170. };
        let second = Rect { x: 842., ..item };
        let toolbar = Rect { x: 1628., y: 1007., w: 40., h: 40. };
        let row = attachment_bounds(f, composer, [item, f, second, toolbar].into_iter());
        assert_eq!(row.x + row.w, 1012.);
        assert_eq!(attachment_bounds(f, composer, [f, toolbar].into_iter()).w, composer.w);
    }

    #[test]
    fn shortcut_targets_a_selection_then_a_draft_or_one_paragraph() {
        let draft = "🇫🇷 Ça va ?\n  Très bien.  \nÀ bientôt.";
        let at = "🇫🇷 Ça va ?\n  ".encode_utf16().count();
        assert_eq!(swap_span(draft, (at, 0), false), Some((at, "Très bien.".into())));
        assert_eq!(swap_span(draft, (at, 0), true), Some((0, draft.into())));
        for chat in [false, true] {
            assert_eq!(swap_span(draft, (at, 4), chat), Some((at, "Très".into())));
            assert_eq!(swap_span(draft, (1, 1), chat), None);
            assert_eq!(swap_span(draft, (at, usize::MAX), chat), None);
            for empty in ["", "   ", "••••", "sk-abcdefghijk"] {
                assert_eq!(swap_span(empty, (0, 0), chat), None);
            }
        }
    }

    #[test]
    fn wake_requests_one_switch_and_limits_the_fallback_to_chatgpt() {
        for (bundle, result, fallback) in [
            ("com.anthropic.claudefordesktop", 0, false),
            ("com.google.antigravity", 0, false),
            ("com.openai.codex", 0, false),
            ("com.openai.codex", -25205, true),
            ("com.openai.codex", -25211, false),
            ("other", -25205, false),
        ] {
            let mut keys = Vec::new();
            let enhanced = request_accessibility(bundle, |key| {
                keys.push(key.to_owned());
                if key == "AXEnhancedUserInterface" { -25208 } else { result }
            });
            assert_eq!(enhanced, fallback);
            assert_eq!(keys[0], "AXManualAccessibility");
            assert_eq!(keys.len(), if fallback { 2 } else { 1 });
            if fallback {
                assert_eq!(keys[1], "AXEnhancedUserInterface");
            }
        }
    }

    #[test]
    fn a_window_whose_text_was_not_seen_is_not_trusted() {
        assert!(layout_known(12, true));
        assert!(!layout_known(0, true), "no text seen: a Chromium app with its accessibility off");
        assert!(!layout_known(40, false), "a walk that stopped early");
    }
}
