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

/// The caller has just verified the selection. Confirm each chunk in the
/// original field before continuing and before reporting success.
pub fn type_text(pid: i32, text: &str, confirm: impl Fn(&str, &str) -> bool) -> bool {
    send_chunks(text, confirm, |chunk| {
        for down in [true, false] {
            unsafe {
                let event = CGEventCreateKeyboardEvent(std::ptr::null(), 0, down);
                if event.is_null() {
                    return false;
                }
                CGEventKeyboardSetUnicodeString(event, chunk.len(), chunk.as_ptr());
                CGEventPostToPid(pid, event);
                CFRelease(event);
            }
        }
        true
    })
}

fn send_chunks(text: &str, confirm: impl Fn(&str, &str) -> bool, mut send: impl FnMut(&[u16]) -> bool) -> bool {
    let mut chars = text.chars().peekable();
    let mut end = 0;
    while chars.peek().is_some() {
        let previous = end;
        let mut chunk = [0u16; 16];
        let mut len = 0;
        while let Some(ch) = chars.next_if(|c| len + c.len_utf16() <= chunk.len()) {
            len += ch.encode_utf16(&mut chunk[len..]).len();
            end += ch.len_utf8();
        }
        if !send(&chunk[..len]) || !confirm(&text[..previous], &text[..end]) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_preserves_surrogate_pairs_and_checks_the_final_chunk() {
        let text = "123456789012345🚂 À bientôt !";
        let mut sent = Vec::new();
        let checks = std::cell::Cell::new(0);
        let ok = send_chunks(
            text,
            |old, new| {
                assert!(new.starts_with(old) && new.len() > old.len());
                checks.set(checks.get() + 1);
                new != text
            },
            |chunk| {
                sent.push(String::from_utf16(chunk).unwrap());
                true
            },
        );
        assert!(!ok);
        assert_eq!(checks.get(), sent.len());
        assert_eq!(sent[0], "123456789012345");
        assert_eq!(sent.concat(), text);
    }

    #[test]
    fn no_later_chunks_after_an_unconfirmed_edit() {
        let mut count = 0;
        assert!(!send_chunks(
            "La gare est à cinq minutes de la maison.",
            |_, _| false,
            |_| {
                count += 1;
                true
            }
        ));
        assert_eq!(count, 1);
    }
}
