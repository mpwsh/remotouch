//! macOS: Quartz events (SPEC.md §6.3).
//!
//! - Posting events needs the Accessibility permission. Without it
//!   macOS drops them without an error, so the app checks
//!   [`permission`] and shows how to grant it.
//! - The pointer takes absolute positions: the current location plus
//!   the step, kept on a display. While a button is held, movement is
//!   sent as a drag, or apps see a move with the button up.
//! - A second click within the double-click time sets the click count
//!   on the event, or apps see two single clicks.
//! - Text goes as Unicode strings on key events, whatever the layout.
//! - A chord's character is found on the current layout through a table
//!   built on the main thread ([`refresh_layout`]); Text Input Sources
//!   assert the main thread on recent macOS.
//! - Media keys are system-defined `NSEvent`s, as the keyboard's are.

use std::collections::HashMap;
use std::ffi::{c_char, c_ulong, c_void};
use std::sync::RwLock;
use std::time::{Duration, Instant};

use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGError, CGEvent, CGEventField, CGEventFlags,
    CGEventTapLocation, CGEventType, CGGetActiveDisplayList, CGMouseButton, CGScrollEventUnit,
};
use objc2_foundation::NSPoint;
use protocol::{keys, ChordKey, Mods, MouseButton};

use crate::{Injector, MediaKey, Permission};

/// Pixels one wheel notch scrolls. A mouse notch scrolls about three
/// lines of ~13 px in most Mac apps.
const PIXELS_PER_NOTCH: f64 = 40.0;
/// Two clicks closer than this, and closer than [`DOUBLE_CLICK_SLOP`],
/// count as a double click. macOS's default is 0.5 s.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
/// How far apart two clicks of a double click may be, in points.
const DOUBLE_CLICK_SLOP: f64 = 6.0;
/// `CGEventKeyboardSetUnicodeString` takes at most this many UTF-16
/// units per event.
const UNICODE_CHUNK: usize = 20;

// ── Virtual key codes (Carbon's kVK_*) ──────────────────────────────────

const KVK_RETURN: u16 = 0x24;
const KVK_TAB: u16 = 0x30;
const KVK_SHIFT: u16 = 0x38;
const KVK_COMMAND: u16 = 0x37;
const KVK_OPTION: u16 = 0x3A;
const KVK_CONTROL: u16 = 0x3B;

/// Letters `a`–`z` on the ANSI layout, by position.
const KVK_LETTERS: [u16; 26] = [
    0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23,
    0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
];
/// Digits `1`–`9`, then `0`.
const KVK_DIGITS: [u16; 10] = [0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19, 0x1D];
/// F1–F12.
const KVK_F: [u16; 12] = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F,
];

/// The Mac key code for a HID usage, if the Mac has that key.
fn kvk_of(usage: u16) -> Option<u16> {
    Some(match usage {
        u if (keys::A..keys::A + 26).contains(&u) => KVK_LETTERS[usize::from(u - keys::A)],
        u if (keys::DIGIT_1..=keys::DIGIT_0).contains(&u) => {
            KVK_DIGITS[usize::from(u - keys::DIGIT_1)]
        }
        u if (keys::F1..=keys::F12).contains(&u) => KVK_F[usize::from(u - keys::F1)],
        keys::ENTER => KVK_RETURN,
        keys::ESCAPE => 0x35,
        keys::BACKSPACE => 0x33,
        keys::TAB => KVK_TAB,
        keys::SPACE => 0x31,
        keys::INSERT => 0x72, // Help, where a Mac keyboard has Insert
        keys::HOME => 0x73,
        keys::PAGE_UP => 0x74,
        keys::DELETE => 0x75,
        keys::END => 0x77,
        keys::PAGE_DOWN => 0x79,
        keys::LEFT => 0x7B,
        keys::RIGHT => 0x7C,
        keys::DOWN => 0x7D,
        keys::UP => 0x7E,
        keys::LEFT_CTRL => KVK_CONTROL,
        keys::LEFT_SHIFT => KVK_SHIFT,
        keys::LEFT_ALT => KVK_OPTION,
        keys::LEFT_META => KVK_COMMAND,
        _ => return None,
    })
}

/// The flags a real Mac keyboard puts on a key's own events, whatever
/// modifiers are held: function and navigation keys carry Fn, and the
/// arrows the keypad flag too. The system's shortcuts are matched with
/// them, so without them F11 reaches the front app instead of showing
/// the desktop, and ⌃→ does not switch Spaces.
fn key_flags(code: u16) -> CGEventFlags {
    match code {
        0x7B..=0x7E => CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad,
        0x72..=0x77 | 0x79 => CGEventFlags::MaskSecondaryFn,
        code if KVK_F.contains(&code) => CGEventFlags::MaskSecondaryFn,
        _ => CGEventFlags::empty(),
    }
}

/// The event flag a modifier key sets.
fn modifier_flag(usage: u16) -> Option<CGEventFlags> {
    match usage {
        keys::LEFT_CTRL => Some(CGEventFlags::MaskControl),
        keys::LEFT_SHIFT => Some(CGEventFlags::MaskShift),
        keys::LEFT_ALT => Some(CGEventFlags::MaskAlternate),
        keys::LEFT_META => Some(CGEventFlags::MaskCommand),
        _ => None,
    }
}

/// A chord's modifiers as `(key code, flag)`, in pressing order.
fn chord_modifiers(mods: Mods) -> Vec<(u16, CGEventFlags)> {
    [
        (Mods::CTRL, KVK_CONTROL, CGEventFlags::MaskControl),
        (Mods::ALT, KVK_OPTION, CGEventFlags::MaskAlternate),
        (Mods::SHIFT, KVK_SHIFT, CGEventFlags::MaskShift),
        (Mods::META, KVK_COMMAND, CGEventFlags::MaskCommand),
    ]
    .into_iter()
    .filter(|(m, _, _)| mods.contains(*m))
    .map(|(_, code, flag)| (code, flag))
    .collect()
}

// ── The injector ────────────────────────────────────────────────────────

/// Quartz events for the whole session.
pub struct MacInjector {
    /// Buttons held, for drag events.
    held: [bool; 3],
    /// Modifier flags held through `key` calls (a sticky modifier held
    /// for a click: ⌘-click).
    flags: CGEventFlags,
    /// The last left click: when, where, and its click count.
    last_click: Option<(Instant, CGPoint, i64)>,
    /// The click count of the left press in progress.
    click_count: i64,
    /// Fractions of a scroll pixel carried to the next scroll.
    scroll_rest: (f64, f64),
}

impl MacInjector {
    pub fn new() -> Self {
        Self {
            held: [false; 3],
            flags: CGEventFlags::empty(),
            last_click: None,
            click_count: 1,
            scroll_rest: (0.0, 0.0),
        }
    }
}

fn button_index(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
    }
}

fn post(event: Option<&CGEvent>) {
    if event.is_some() {
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
    }
}

/// Where the pointer is now.
fn pointer_location() -> CGPoint {
    let event = CGEvent::new(None);
    CGEvent::location(event.as_deref())
}

/// The bounds of every active display, in global coordinates.
fn display_bounds() -> Vec<CGRect> {
    let mut ids: [CGDirectDisplayID; 16] = [0; 16];
    let mut count: u32 = 0;
    // SAFETY: `ids` holds 16 entries and the call writes at most the
    // count it is given; `count` is a valid out-pointer.
    let err = unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &raw mut count) };
    if err != CGError::Success {
        return Vec::new();
    }
    ids.iter()
        .take(count as usize)
        .map(|id| CGDisplayBounds(*id))
        .collect()
}

fn contains(rect: &CGRect, p: CGPoint) -> bool {
    p.x >= rect.origin.x
        && p.y >= rect.origin.y
        && p.x < rect.origin.x + rect.size.width
        && p.y < rect.origin.y + rect.size.height
}

/// `to` if it is on a display; otherwise the closest point on the
/// display `from` is on.
fn keep_on_screen(from: CGPoint, to: CGPoint) -> CGPoint {
    let displays = display_bounds();
    if displays.iter().any(|d| contains(d, to)) {
        return to;
    }
    let Some(home) = displays
        .iter()
        .find(|d| contains(d, from))
        .or(displays.first())
    else {
        return to;
    };
    CGPoint {
        x: to
            .x
            .clamp(home.origin.x, home.origin.x + home.size.width - 1.0),
        y: to
            .y
            .clamp(home.origin.y, home.origin.y + home.size.height - 1.0),
    }
}

fn post_key(code: u16, down: bool, flags: CGEventFlags) {
    let event = CGEvent::new_keyboard_event(None, code, down);
    CGEvent::set_flags(event.as_deref(), flags | key_flags(code));
    post(event.as_deref());
}

fn press_key(code: u16, flags: CGEventFlags) {
    post_key(code, true, flags);
    post_key(code, false, flags);
}

fn type_chunk(units: &[u16]) {
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, 0, down);
        CGEvent::set_flags(event.as_deref(), CGEventFlags::empty());
        // SAFETY: `units` is a live slice of at most UNICODE_CHUNK UTF-16
        // units, and its length is passed with it.
        unsafe {
            CGEvent::keyboard_set_unicode_string(
                event.as_deref(),
                units.len() as c_ulong,
                units.as_ptr(),
            );
        }
        post(event.as_deref());
    }
}

impl Injector for MacInjector {
    fn move_by(&mut self, dx: f64, dy: f64) {
        let from = pointer_location();
        let to = keep_on_screen(
            from,
            CGPoint {
                x: from.x + dx,
                y: from.y + dy,
            },
        );
        let (kind, button) = if self.held[0] {
            (CGEventType::LeftMouseDragged, CGMouseButton::Left)
        } else if self.held[1] {
            (CGEventType::RightMouseDragged, CGMouseButton::Right)
        } else if self.held[2] {
            (CGEventType::OtherMouseDragged, CGMouseButton::Center)
        } else {
            (CGEventType::MouseMoved, CGMouseButton::Left)
        };
        let event = CGEvent::new_mouse_event(None, kind, to, button);
        CGEvent::set_flags(event.as_deref(), self.flags);
        post(event.as_deref());
    }

    fn button(&mut self, button: MouseButton, down: bool) {
        let at = pointer_location();
        let (kind, cg_button) = match (button, down) {
            (MouseButton::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (MouseButton::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (MouseButton::Right, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (MouseButton::Right, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (MouseButton::Middle, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (MouseButton::Middle, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        if button == MouseButton::Left && down {
            let now = Instant::now();
            self.click_count = match self.last_click {
                Some((when, where_, count))
                    if now.duration_since(when) <= DOUBLE_CLICK_TIME
                        && (where_.x - at.x).abs() <= DOUBLE_CLICK_SLOP
                        && (where_.y - at.y).abs() <= DOUBLE_CLICK_SLOP =>
                {
                    (count % 3) + 1
                }
                _ => 1,
            };
        }
        let event = CGEvent::new_mouse_event(None, kind, at, cg_button);
        CGEvent::set_flags(event.as_deref(), self.flags);
        let clicks = if button == MouseButton::Left {
            self.click_count
        } else {
            1
        };
        CGEvent::set_integer_value_field(
            event.as_deref(),
            CGEventField::MouseEventClickState,
            clicks,
        );
        post(event.as_deref());
        self.held[button_index(button)] = down;
        if button == MouseButton::Left && !down {
            self.last_click = Some((Instant::now(), at, self.click_count));
        }
    }

    fn scroll(&mut self, notches_x: f64, notches_y: f64) {
        // Quartz: a positive wheel value moves the view up (or left).
        let x = -notches_x * PIXELS_PER_NOTCH + self.scroll_rest.0;
        let y = -notches_y * PIXELS_PER_NOTCH + self.scroll_rest.1;
        let (whole_x, whole_y) = (x.trunc(), y.trunc());
        self.scroll_rest = (x - whole_x, y - whole_y);
        if whole_x == 0.0 && whole_y == 0.0 {
            return;
        }
        let event = CGEvent::new_scroll_wheel_event2(
            None,
            CGScrollEventUnit::Pixel,
            2,
            whole_y as i32,
            whole_x as i32,
            0,
        );
        post(event.as_deref());
    }

    fn key(&mut self, usage: u16, down: bool) {
        let Some(code) = kvk_of(usage) else {
            log::debug!("no Mac key for HID usage {usage:#x}");
            return;
        };
        if let Some(flag) = modifier_flag(usage) {
            if down {
                self.flags.insert(flag);
            } else {
                self.flags.remove(flag);
            }
        }
        post_key(code, down, self.flags);
    }

    fn text(&mut self, text: &str) {
        let mut units: Vec<u16> = Vec::with_capacity(UNICODE_CHUNK);
        for c in text.chars() {
            // Line breaks and tabs as their keys: apps treat a Return
            // key differently from a typed newline character.
            let special = match c {
                '\n' | '\r' => Some(KVK_RETURN),
                '\t' => Some(KVK_TAB),
                _ => None,
            };
            if let Some(code) = special {
                if !units.is_empty() {
                    type_chunk(&units);
                    units.clear();
                }
                press_key(code, CGEventFlags::empty());
                continue;
            }
            let mut buf = [0u16; 2];
            let encoded = c.encode_utf16(&mut buf);
            if units.len() + encoded.len() > UNICODE_CHUNK {
                type_chunk(&units);
                units.clear();
            }
            units.extend_from_slice(encoded);
        }
        if !units.is_empty() {
            type_chunk(&units);
        }
    }

    fn chord(&mut self, mods: Mods, key: ChordKey) {
        let (code, needs_shift) = match key {
            ChordKey::Hid(usage) => match kvk_of(usage) {
                Some(code) => (code, false),
                None => return,
            },
            ChordKey::Char(c) => {
                let Some(found) = key_for_char(c) else {
                    log::debug!("no key types {c:?} on this layout");
                    return;
                };
                found
            }
        };
        let mods = if needs_shift {
            mods.with(Mods::SHIFT)
        } else {
            mods
        };
        let modifiers = chord_modifiers(mods);
        let mut flags = self.flags;
        for (mod_code, flag) in &modifiers {
            flags.insert(*flag);
            post_key(*mod_code, true, flags);
        }
        press_key(code, flags);
        for (mod_code, flag) in modifiers.iter().rev() {
            flags.remove(*flag);
            post_key(*mod_code, false, flags);
        }
    }

    fn media(&mut self, key: MediaKey) {
        // NX_KEYTYPE_* from IOKit's ev_keymap.h.
        let nx: isize = match key {
            MediaKey::VolumeUp => 0,
            MediaKey::VolumeDown => 1,
            MediaKey::Mute => 7,
            MediaKey::PlayPause => 16,
            MediaKey::Next => 17,
            MediaKey::Previous => 18,
        };
        for down in [true, false] {
            // NX_KEYDOWN (0xA) or NX_KEYUP (0xB) in the flags' second
            // byte, as the keyboard driver sends them.
            let state: usize = if down { 0xA } else { 0xB };
            let data1 = (nx << 16) | ((state as isize) << 8);
            let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                NSEventType::SystemDefined,
                NSPoint { x: 0.0, y: 0.0 },
                NSEventModifierFlags(state << 8),
                0.0,
                0,
                None,
                8, // NX_SUBTYPE_AUX_CONTROL_BUTTONS
                data1,
                -1,
            );
            if let Some(cg) = event.as_ref().and_then(|e| e.CGEvent()) {
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&*cg));
            }
        }
    }
}

// ── The layout table (main thread) ─────────────────────────────────────

struct Layout {
    name: String,
    /// What each character is typed with: key code, and whether Shift.
    keys: HashMap<char, (u16, bool)>,
}

static LAYOUT: RwLock<Option<Layout>> = RwLock::new(None);

/// The key that types `c` on the current layout: from the table, or by
/// ANSI position for a letter or digit when there is no table.
fn key_for_char(c: char) -> Option<(u16, bool)> {
    if let Ok(guard) = LAYOUT.read()
        && let Some(layout) = guard.as_ref()
    {
        if let Some(found) = layout.keys.get(&c) {
            return Some(*found);
        }
        // An uppercase letter is its lowercase key with Shift.
        let lower = c.to_lowercase().next().unwrap_or(c);
        if lower != c
            && let Some((code, _)) = layout.keys.get(&lower)
        {
            return Some((*code, true));
        }
    }
    let usage = keys::of_ascii(c)?;
    kvk_of(usage).map(|code| (code, c.is_ascii_uppercase()))
}

pub fn layout_name() -> String {
    LAYOUT
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|l| l.name.clone()))
        .unwrap_or_default()
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *mut c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        virtual_key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_length: c_ulong,
        actual_length: *mut c_ulong,
        unicode_string: *mut u16,
    ) -> i32;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    static kTISPropertyLocalizedName: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(cf: *const c_void);
    fn CFStringGetCString(
        string: *const c_void,
        buffer: *mut c_char,
        size: isize,
        encoding: u32,
    ) -> u8;
}

/// `kCFStringEncodingUTF8`.
const CF_UTF8: u32 = 0x0800_0100;
/// `kUCKeyActionDown`.
const UC_KEY_ACTION_DOWN: u16 = 0;
/// `kUCKeyTranslateNoDeadKeysMask`.
const UC_NO_DEAD_KEYS: u32 = 1;
/// Shift in `UCKeyTranslate`'s modifier state (`shiftKey >> 8`).
const UC_SHIFT: u32 = 0x02;

pub fn refresh_layout() {
    // SAFETY: called on the main thread (the caller's contract, as Text
    // Input Sources require); the source is released below and the
    // properties read from it are not retained past that.
    let layout = unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return;
        }
        let name = cf_string(TISGetInputSourceProperty(source, kTISPropertyLocalizedName));
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let keys = if data.is_null() {
            HashMap::new()
        } else {
            translate_all(CFDataGetBytePtr(data).cast())
        };
        CFRelease(source);
        Layout { name, keys }
    };
    log::info!(
        "keyboard layout: {} ({} characters)",
        layout.name,
        layout.keys.len()
    );
    if let Ok(mut guard) = LAYOUT.write() {
        *guard = Some(layout);
    }
}

/// Every character the layout types without dead keys, with its key,
/// preferring no Shift and the lower key codes (the main block).
///
/// # Safety
/// `layout` points at a `UCKeyboardLayout` that outlives the call.
unsafe fn translate_all(layout: *const c_void) -> HashMap<char, (u16, bool)> {
    let mut table = HashMap::new();
    // SAFETY: plain FFI with no arguments.
    let keyboard_type = u32::from(unsafe { LMGetKbdType() });
    for shift in [false, true] {
        for code in 0u16..0x80 {
            let mut dead: u32 = 0;
            let mut len: c_ulong = 0;
            let mut chars = [0u16; 4];
            // SAFETY: `layout` is live (the caller's contract) and every
            // out-pointer is a local of the stated size.
            let status = unsafe {
                UCKeyTranslate(
                    layout,
                    code,
                    UC_KEY_ACTION_DOWN,
                    if shift { UC_SHIFT } else { 0 },
                    keyboard_type,
                    UC_NO_DEAD_KEYS,
                    &raw mut dead,
                    chars.len() as c_ulong,
                    &raw mut len,
                    chars.as_mut_ptr(),
                )
            };
            if status != 0 || len != 1 {
                continue;
            }
            if let Some(c) = char::from_u32(u32::from(chars[0]))
                && !c.is_control()
            {
                table.entry(c).or_insert((code, shift));
            }
        }
    }
    table
}

/// A `CFStringRef` as a `String`; empty for null or unconvertible.
///
/// # Safety
/// `string` is null or a live `CFStringRef`.
unsafe fn cf_string(string: *const c_void) -> String {
    if string.is_null() {
        return String::new();
    }
    let mut buf = [0 as c_char; 256];
    // SAFETY: `string` is live (the caller's contract); `buf` holds the
    // size passed.
    let ok = unsafe { CFStringGetCString(string, buf.as_mut_ptr(), 256, CF_UTF8) };
    if ok == 0 {
        return String::new();
    }
    // SAFETY: on success the buffer holds a NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

// ── Accessibility permission ────────────────────────────────────────────

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
}

pub fn permission() -> Permission {
    // SAFETY: plain FFI with no arguments.
    if unsafe { AXIsProcessTrusted() } != 0 {
        Permission::Granted
    } else {
        Permission::Missing
    }
}

pub fn request_permission() {
    // SAFETY: a one-entry dictionary of two static CF constants, with
    // the standard CF callbacks; released after the call.
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        AXIsProcessTrustedWithOptions(options);
        if !options.is_null() {
            CFRelease(options);
        }
    }
}

pub fn open_permission_settings() {
    let url = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
    if let Err(e) = std::process::Command::new("open").arg(url).spawn() {
        log::warn!("could not open the Accessibility settings: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_and_digit_has_a_mac_key() {
        for c in ('a'..='z').chain('0'..='9') {
            let usage = keys::of_ascii(c).expect("ascii");
            assert!(kvk_of(usage).is_some(), "{c}");
        }
    }

    #[test]
    fn a_chord_presses_modifiers_in_order() {
        let order: Vec<u16> = chord_modifiers(Mods::META.with(Mods::SHIFT))
            .into_iter()
            .map(|(code, _)| code)
            .collect();
        assert_eq!(order, [KVK_SHIFT, KVK_COMMAND]);
    }
}
