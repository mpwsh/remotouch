//! The Windows backend: `SendInput`.
//!
//! - **Pointer**: absolute moves over the whole virtual desktop, so
//!   Windows' own acceleration ("Enhance pointer precision") is not
//!   added to the phone's. The phone's deltas are logical pixels, scaled
//!   by the DPI of the monitor under the pointer, as the Mac's points
//!   are; sub-pixel remainders carry over.
//! - **Buttons**: down and up as they come. Windows counts double clicks
//!   itself from their timing and place.
//! - **Wheel**: in 1/120 notches (`WHEEL_DELTA`), both axes, so apps that
//!   scroll smoothly get the small steps.
//! - **Keys**: virtual keys with their scan codes, extended where a real
//!   keyboard's are; typed text as Unicode characters (`KEYEVENTF_UNICODE`),
//!   whatever the layout; a chord's character found on the layout of the
//!   window in front (`VkKeyScanExW`), with the Shift or `AltGr` it needs.
//! - **Media keys**: their virtual keys.
//!
//! Windows lets no app inject into a window running as administrator
//! (UIPI) unless it runs as one too: `SendInput` then refuses, and the
//! log says so once.

use protocol::keys;
use protocol::{ChordKey, Mods, MouseButton};
use windows_sys::Win32::Foundation::{GetLastError, POINT};
use windows_sys::Win32::Globalization::LCIDToLocaleName;
use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MapVirtualKeyW, SendInput, VkKeyScanExW, HKL, INPUT, INPUT_0,
    INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_F1, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_NEXT, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::{Injector, MediaKey};

/// One wheel notch (`WHEEL_DELTA`).
const WHEEL_DELTA: f64 = 120.0;
/// The DPI Windows calls 100 %.
const BASE_DPI: f64 = 96.0;
/// `ERROR_ACCESS_DENIED`: what `SendInput` leaves when UIPI blocked it.
const ACCESS_DENIED: u32 = 5;

/// The Windows injector.
#[derive(Debug, Default)]
pub struct WinInjector {
    /// The pointer's fraction of a pixel not moved yet.
    rest: (f64, f64),
    /// The wheel's fraction of 1/120 notch not sent yet.
    wheel_rest: (f64, f64),
    /// `SendInput` was refused once: said in the log, not again.
    warned: bool,
}

impl WinInjector {
    pub fn new() -> Self {
        Self::default()
    }

    fn send(&mut self, inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        let count = u32::try_from(inputs.len()).unwrap_or(u32::MAX);
        let size = i32::try_from(size_of::<INPUT>()).unwrap_or(i32::MAX);
        // SAFETY: `inputs` is a live slice of `count` initialised INPUTs
        // and `size` is the size of one.
        let sent = unsafe { SendInput(count, inputs.as_ptr(), size) };
        if sent < count && !self.warned {
            self.warned = true;
            // SAFETY: no preconditions; it reads this thread's last error.
            let error = unsafe { GetLastError() };
            if error == ACCESS_DENIED {
                log::warn!(
                    "Windows blocked the input: the window in front runs as administrator. \
                     Run remotouch as administrator to control it."
                );
            } else {
                log::warn!("SendInput sent {sent} of {count} events (error {error})");
            }
        }
    }
}

impl Injector for WinInjector {
    fn move_by(&mut self, dx: f64, dy: f64) {
        let at = cursor();
        let scale = dpi_scale(at);
        let x = f64::from(at.x) + dx * scale + self.rest.0;
        let y = f64::from(at.y) + dy * scale + self.rest.1;
        let (whole_x, whole_y) = (x.round(), y.round());
        self.rest = (x - whole_x, y - whole_y);
        let desk = VirtualDesk::now();
        let (to_x, to_y) = desk.clamp(whole_x, whole_y);
        if to_x == at.x && to_y == at.y {
            return;
        }
        let (nx, ny) = desk.normalise(to_x, to_y);
        self.send(&[mouse(
            nx,
            ny,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )]);
    }

    fn button(&mut self, button: MouseButton, down: bool) {
        let flags = match (button, down) {
            (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        self.send(&[mouse(0, 0, 0, flags)]);
    }

    fn scroll(&mut self, notches_x: f64, notches_y: f64) {
        // A positive vertical wheel moves the view up; a positive
        // horizontal one moves it right.
        let y = -notches_y * WHEEL_DELTA + self.wheel_rest.1;
        let x = notches_x * WHEEL_DELTA + self.wheel_rest.0;
        let (whole_x, whole_y) = (x.trunc(), y.trunc());
        self.wheel_rest = (x - whole_x, y - whole_y);
        let mut inputs = Vec::with_capacity(2);
        if whole_y != 0.0 {
            inputs.push(mouse(0, 0, wheel_data(whole_y), MOUSEEVENTF_WHEEL));
        }
        if whole_x != 0.0 {
            inputs.push(mouse(0, 0, wheel_data(whole_x), MOUSEEVENTF_HWHEEL));
        }
        self.send(&inputs);
    }

    fn key(&mut self, usage: u16, down: bool) {
        let Some(vk) = vk_of(usage) else {
            log::debug!("no Windows key for HID usage {usage:#x}");
            return;
        };
        self.send(&[key(vk, down)]);
    }

    fn text(&mut self, text: &str) {
        let mut inputs = Vec::with_capacity(text.len() * 2);
        for c in text.chars() {
            // Line breaks and tabs as their keys: apps treat a Return
            // key differently from a typed newline character.
            let special = match c {
                '\n' | '\r' => Some(VK_RETURN),
                '\t' => Some(VK_TAB),
                _ => None,
            };
            if let Some(vk) = special {
                inputs.push(key(vk, true));
                inputs.push(key(vk, false));
                continue;
            }
            let mut units = [0u16; 2];
            for &unit in c.encode_utf16(&mut units).iter() {
                inputs.push(unicode(unit, true));
                inputs.push(unicode(unit, false));
            }
        }
        self.send(&inputs);
    }

    fn chord(&mut self, mods: Mods, key_of_chord: ChordKey) {
        let (vk, needed) = match key_of_chord {
            ChordKey::Hid(usage) => match vk_of(usage) {
                Some(vk) => (vk, Mods::NONE),
                None => return,
            },
            ChordKey::Char(c) => {
                let Some(found) = vk_for_char(c) else {
                    log::debug!("no key types {c:?} on this layout");
                    return;
                };
                found
            }
        };
        let held = modifier_keys(mods.with(needed));
        let mut inputs = Vec::with_capacity(held.len() * 2 + 2);
        inputs.extend(held.iter().map(|&m| key(m, true)));
        inputs.push(key(vk, true));
        inputs.push(key(vk, false));
        inputs.extend(held.iter().rev().map(|&m| key(m, false)));
        self.send(&inputs);
    }

    fn media(&mut self, media: MediaKey) {
        let vk = match media {
            MediaKey::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaKey::Next => VK_MEDIA_NEXT_TRACK,
            MediaKey::Previous => VK_MEDIA_PREV_TRACK,
            MediaKey::VolumeUp => VK_VOLUME_UP,
            MediaKey::VolumeDown => VK_VOLUME_DOWN,
            MediaKey::Mute => VK_VOLUME_MUTE,
        };
        self.send(&[key(vk, true), key(vk, false)]);
    }
}

/// The virtual key for a HID usage, if Windows has that key.
fn vk_of(usage: u16) -> Option<VIRTUAL_KEY> {
    Some(match usage {
        // 'A'–'Z' and '0'–'9' are their own virtual keys.
        u if (keys::A..keys::A + 26).contains(&u) => u16::from(b'A') + (u - keys::A),
        u if (keys::DIGIT_1..keys::DIGIT_0).contains(&u) => u16::from(b'1') + (u - keys::DIGIT_1),
        keys::DIGIT_0 => u16::from(b'0'),
        u if (keys::F1..=keys::F12).contains(&u) => VK_F1 + (u - keys::F1),
        keys::ENTER => VK_RETURN,
        keys::ESCAPE => VK_ESCAPE,
        keys::BACKSPACE => VK_BACK,
        keys::TAB => VK_TAB,
        keys::SPACE => VK_SPACE,
        keys::INSERT => VK_INSERT,
        keys::HOME => VK_HOME,
        keys::PAGE_UP => VK_PRIOR,
        keys::DELETE => VK_DELETE,
        keys::END => VK_END,
        keys::PAGE_DOWN => VK_NEXT,
        keys::LEFT => VK_LEFT,
        keys::RIGHT => VK_RIGHT,
        keys::DOWN => VK_DOWN,
        keys::UP => VK_UP,
        keys::LEFT_CTRL => VK_LCONTROL,
        keys::LEFT_SHIFT => VK_LSHIFT,
        keys::LEFT_ALT => VK_LMENU,
        keys::LEFT_META => VK_LWIN,
        _ => return None,
    })
}

/// Keys a real keyboard sends with the extended flag: the navigation
/// block, the arrows, the Windows key and the media keys. Without it,
/// Home and the arrows arrive as the number pad's.
fn is_extended(vk: VIRTUAL_KEY) -> bool {
    matches!(
        vk,
        VK_INSERT
            | VK_DELETE
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_LEFT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_LWIN
            | VK_MEDIA_PLAY_PAUSE
            | VK_MEDIA_NEXT_TRACK
            | VK_MEDIA_PREV_TRACK
            | VK_VOLUME_UP
            | VK_VOLUME_DOWN
            | VK_VOLUME_MUTE
    )
}

/// A chord's modifiers as keys, in pressing order.
fn modifier_keys(mods: Mods) -> Vec<VIRTUAL_KEY> {
    [
        (Mods::CTRL, VK_LCONTROL),
        (Mods::ALT, VK_LMENU),
        (Mods::SHIFT, VK_LSHIFT),
        (Mods::META, VK_LWIN),
    ]
    .into_iter()
    .filter(|(m, _)| mods.contains(*m))
    .map(|(_, vk)| vk)
    .collect()
}

/// The key that types `c` on the layout of the window in front, and the
/// modifiers it takes (Shift; Ctrl+Alt is `AltGr`).
fn vk_for_char(c: char) -> Option<(VIRTUAL_KEY, Mods)> {
    let unit = u16::try_from(u32::from(c)).ok()?;
    // SAFETY: plain value arguments; an unknown character answers -1.
    let found = unsafe { VkKeyScanExW(unit, front_layout()) };
    if found == -1 {
        return None;
    }
    let [vk, shift_state] = found.to_le_bytes();
    let mut mods = Mods::NONE;
    if shift_state & 1 != 0 {
        mods = mods.with(Mods::SHIFT);
    }
    if shift_state & 2 != 0 {
        mods = mods.with(Mods::CTRL);
    }
    if shift_state & 4 != 0 {
        mods = mods.with(Mods::ALT);
    }
    Some((u16::from(vk), mods))
}

/// The keyboard layout of the window in front: what the user types with.
fn front_layout() -> HKL {
    // SAFETY: no preconditions; a null window gives thread 0, the
    // calling thread's layout.
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        GetKeyboardLayout(thread)
    }
}

/// The layout's language, as a locale name ("en-US", "es-AR").
pub fn layout_name() -> String {
    // The low word of a layout handle is its language id.
    let lcid = u32::from((front_layout() as usize & 0xFFFF) as u16);
    let mut name = [0u16; 85];
    let len = i32::try_from(name.len()).unwrap_or(0);
    // SAFETY: `name` is a writable buffer of `len` UTF-16 units.
    let written = unsafe { LCIDToLocaleName(lcid, name.as_mut_ptr(), len, 0) };
    let written = usize::try_from(written).unwrap_or(0);
    // `written` counts the terminating NUL.
    String::from_utf16_lossy(&name[..written.saturating_sub(1)])
}

fn key(vk: VIRTUAL_KEY, down: bool) -> INPUT {
    // SAFETY: plain value arguments.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) };
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if is_extended(vk) || scan & 0xFF00 == 0xE000 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: u16::try_from(scan & 0xFF).unwrap_or(0),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode(unit: u16, down: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | if down { 0 } else { KEYEVENTF_KEYUP },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(dx: i32, dy: i32, data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// A signed wheel amount as `mouseData` carries it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a whole number of 1/120 notches, sent as the DWORD Windows reads as signed"
)]
fn wheel_data(units: f64) -> u32 {
    (units as i32) as u32
}

fn cursor() -> POINT {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: `at` is a writable POINT.
    unsafe { GetCursorPos(&raw mut at) };
    at
}

/// Physical pixels per logical pixel on the monitor at `at`.
fn dpi_scale(at: POINT) -> f64 {
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: plain value arguments and two writable u32s.
    let ok = unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y)
    };
    if ok == 0 && x > 0 {
        f64::from(x) / BASE_DPI
    } else {
        1.0
    }
}

/// The rectangle around every monitor, in physical pixels.
struct VirtualDesk {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl VirtualDesk {
    fn now() -> Self {
        // SAFETY: plain value arguments.
        unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            }
        }
    }

    /// The nearest pixel on the desktop. Windows keeps the pointer off
    /// the gaps between monitors itself.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "whole pixels, clamped to the desktop"
    )]
    fn clamp(&self, x: f64, y: f64) -> (i32, i32) {
        let right = f64::from(self.x + self.width - 1);
        let bottom = f64::from(self.y + self.height - 1);
        (
            x.clamp(f64::from(self.x), right) as i32,
            y.clamp(f64::from(self.y), bottom) as i32,
        )
    }

    /// A pixel in `SendInput`'s 0–65535 absolute coordinates, rounded up
    /// so that Windows, which rounds down, lands on that pixel.
    fn normalise(&self, x: i32, y: i32) -> (i32, i32) {
        let along = |offset: i32, size: i32| {
            let wide = (i64::from(offset) * 65_536 + i64::from(size) - 1) / i64::from(size);
            i32::try_from(wide.clamp(0, 65_535)).unwrap_or(0)
        };
        (
            along(x - self.x, self.width),
            along(y - self.y, self.height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_and_the_navigation_block_are_extended_like_a_real_keyboards() {
        let left = vk_of(keys::LEFT).expect("Left has a Windows key");
        let a = vk_of(keys::A).expect("A has a Windows key");
        assert_eq!((is_extended(left), is_extended(a)), (true, false));
    }

    #[test]
    fn letters_digits_and_f_keys_map_to_their_virtual_keys() {
        assert_eq!(
            [
                vk_of(keys::A + 2),
                vk_of(keys::DIGIT_0),
                vk_of(keys::DIGIT_1),
                vk_of(keys::F12)
            ],
            [
                Some(u16::from(b'C')),
                Some(u16::from(b'0')),
                Some(u16::from(b'1')),
                Some(VK_F1 + 11)
            ]
        );
    }

    #[test]
    fn a_pixel_maps_into_absolute_coordinates_windows_rounds_back_to_it() {
        let desk = VirtualDesk {
            x: -1920,
            y: 0,
            width: 1920 + 2560,
            height: 1440,
        };
        let (nx, _) = desk.normalise(100, 0);
        let back = i64::from(nx) * i64::from(desk.width) / 65_536 + i64::from(desk.x);
        assert_eq!(back, 100, "normalised {nx}");
    }
}
