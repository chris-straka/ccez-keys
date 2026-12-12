//! Keys sent to the app in front, as if typed: for putting a translation in
//! place of the sentence where the app won't take it through Accessibility.

use std::ffi::c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
    fn CGEventKeyboardSetUnicodeString(event: *mut c_void, len: usize, chars: *const u16);
    fn CGEventPostToPid(pid: i32, event: *mut c_void);
    fn CFRelease(r: *const c_void);
}

/// Only send to the verified process. Stop between chunks if the editor
/// loses focus, including when the user changes windows within the same app.
pub fn type_text(pid: i32, text: &str, valid: impl Fn() -> bool) -> bool {
    let mut chars = text.chars().peekable();
    while chars.peek().is_some() {
        let mut chunk = [0u16; 16];
        let mut len = 0;
        while let Some(ch) = chars.next_if(|c| len + c.len_utf16() <= chunk.len()) {
            len += ch.encode_utf16(&mut chunk[len..]).len();
        }
        if !valid() {
            return false;
        }
        for down in [true, false] {
            unsafe {
                let event = CGEventCreateKeyboardEvent(std::ptr::null(), 0, down);
                if event.is_null() {
                    return false;
                }
                CGEventKeyboardSetUnicodeString(event, len, chunk.as_ptr());
                CGEventPostToPid(pid, event);
                CFRelease(event);
            }
        }
        if chars.peek().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
    true
}
