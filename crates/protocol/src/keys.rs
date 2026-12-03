//! USB HID usages (Keyboard/Keypad page 0x07) for the keys a phone
//! sends as keys rather than as text: the special keys of the keys
//! strip, Enter and Backspace from Live typing, and the modifiers.
//! The computer maps each to its own key code (`inject` crate).

/// `a`. Letters run contiguously to `z` (`A + 25`).
pub const A: u16 = 0x04;
/// `1`. Digits run `1`–`9` from here, then `0`.
pub const DIGIT_1: u16 = 0x1E;
/// `0`.
pub const DIGIT_0: u16 = 0x27;
/// Enter / Return.
pub const ENTER: u16 = 0x28;
/// Escape.
pub const ESCAPE: u16 = 0x29;
/// Backspace (Delete on a Mac keyboard).
pub const BACKSPACE: u16 = 0x2A;
/// Tab.
pub const TAB: u16 = 0x2B;
/// Space.
pub const SPACE: u16 = 0x2C;
/// F1. F-keys run contiguously to F12 (`F1 + 11`).
pub const F1: u16 = 0x3A;
/// F12.
pub const F12: u16 = 0x45;
/// Insert.
pub const INSERT: u16 = 0x49;
/// Home.
pub const HOME: u16 = 0x4A;
/// Page Up.
pub const PAGE_UP: u16 = 0x4B;
/// Forward Delete.
pub const DELETE: u16 = 0x4C;
/// End.
pub const END: u16 = 0x4D;
/// Page Down.
pub const PAGE_DOWN: u16 = 0x4E;
/// Right arrow.
pub const RIGHT: u16 = 0x4F;
/// Left arrow.
pub const LEFT: u16 = 0x50;
/// Down arrow.
pub const DOWN: u16 = 0x51;
/// Up arrow.
pub const UP: u16 = 0x52;
/// Left Control.
pub const LEFT_CTRL: u16 = 0xE0;
/// Left Shift.
pub const LEFT_SHIFT: u16 = 0xE1;
/// Left Alt / ⌥ Option.
pub const LEFT_ALT: u16 = 0xE2;
/// Left ⌘ Command / Windows / Super.
pub const LEFT_META: u16 = 0xE3;

/// The F-key with this number (1–12), if it is one.
#[must_use]
pub const fn f_key(n: u16) -> Option<u16> {
    if n >= 1 && n <= 12 {
        Some(F1 + n - 1)
    } else {
        None
    }
}

/// The usage of an ASCII letter or digit, if `c` is one: what a chord
/// falls back to when the computer's layout has no key for `c`.
#[must_use]
pub fn of_ascii(c: char) -> Option<u16> {
    let lower = c.to_ascii_lowercase();
    match lower {
        'a'..='z' => Some(A + (lower as u16 - 'a' as u16)),
        '1'..='9' => Some(DIGIT_1 + (lower as u16 - '1' as u16)),
        '0' => Some(DIGIT_0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_digits_map_to_their_usages() {
        assert_eq!(of_ascii('a'), Some(0x04));
        assert_eq!(of_ascii('Z'), Some(0x1D));
        assert_eq!(of_ascii('1'), Some(0x1E));
        assert_eq!(of_ascii('9'), Some(0x26));
        assert_eq!(of_ascii('0'), Some(0x27));
        assert_eq!(of_ascii('é'), None);
    }

    #[test]
    fn f_keys_are_one_to_twelve() {
        assert_eq!(f_key(1), Some(F1));
        assert_eq!(f_key(12), Some(F12));
        assert_eq!(f_key(0), None);
        assert_eq!(f_key(13), None);
    }
}
