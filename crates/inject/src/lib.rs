//! Input on the computer (SPEC.md §6).
//!
//! - [`Injector`]: what one OS backend can do — move, click, scroll,
//!   press keys, type text, press chords, press media keys.
//! - [`Mixer`]: the one the server talks to. It keeps what each phone
//!   holds, so a phone that leaves never leaves a key or button down,
//!   and two phones holding the same key do not let go of each other's
//!   (D11). It also turns [`Action`]s into the right keys for this OS.
//! - [`backend`]: the injector for the OS this is built for.
//! - [`mock`]: an injector that records calls, for tests.

#![warn(missing_docs)]

pub mod actions;
mod mixer;
pub mod mock;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

pub use mixer::{ClientId, Mixer};
use protocol::{ChordKey, Mods, MouseButton, Os};

/// A media key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// Play or pause.
    PlayPause,
    /// Next track.
    Next,
    /// Previous track.
    Previous,
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Mute or unmute.
    Mute,
}

/// What one OS backend can do. Every call takes effect at once; the
/// [`Mixer`] decides what to call.
pub trait Injector: Send {
    /// Move the pointer by this many pixels.
    fn move_by(&mut self, dx: f64, dy: f64);
    /// A button goes down or up where the pointer is.
    fn button(&mut self, button: MouseButton, down: bool);
    /// Scroll by this many wheel notches; `y > 0` moves the view down
    /// (as Page Down does), `x > 0` moves it right.
    fn scroll(&mut self, notches_x: f64, notches_y: f64);
    /// A key, by USB HID usage, goes down or up.
    fn key(&mut self, usage: u16, down: bool);
    /// Type this text as characters, whatever the keyboard layout.
    fn text(&mut self, text: &str);
    /// Press `mods` with `key`, then release everything.
    fn chord(&mut self, mods: Mods, key: ChordKey);
    /// Press and release a media key.
    fn media(&mut self, key: MediaKey);
}

/// The operating system this was built for, as the wire names it.
#[must_use]
pub const fn current_os() -> Os {
    if cfg!(target_os = "macos") {
        Os::MacOs
    } else if cfg!(target_os = "windows") {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        Os::Other
    }
}

/// Whether this app may inject input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// It may.
    Granted,
    /// The user has to allow it first (macOS: Accessibility).
    Missing,
}

/// The injector for this OS.
#[must_use]
pub fn backend() -> Box<dyn Injector> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacInjector::new())
    }
    #[cfg(windows)]
    {
        Box::new(windows::WinInjector::new())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Box::new(unsupported::Unsupported::default())
    }
}

/// Whether this app may inject input now.
#[must_use]
pub fn permission() -> Permission {
    #[cfg(target_os = "macos")]
    {
        macos::permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Permission::Granted
    }
}

/// Ask the OS for the permission: on macOS this shows the system's
/// Accessibility prompt the first time.
pub fn request_permission() {
    #[cfg(target_os = "macos")]
    macos::request_permission();
}

/// Open the OS settings page where the permission is granted.
pub fn open_permission_settings() {
    #[cfg(target_os = "macos")]
    macos::open_permission_settings();
}

/// Read the current keyboard layout again: its name, and on macOS the
/// table that turns a chord's character into a key.
///
/// **Call on the main thread.** macOS asserts that the Text Input
/// Sources API runs there, and the injector itself runs on the network
/// thread, so the app refreshes the table for it.
pub fn refresh_layout() {
    #[cfg(target_os = "macos")]
    macos::refresh_layout();
}

/// The current keyboard layout's name, as of the last
/// [`refresh_layout`]; empty when unknown.
#[must_use]
pub fn layout_name() -> String {
    #[cfg(target_os = "macos")]
    {
        macos::layout_name()
    }
    // Windows reads the window in front's layout when asked.
    #[cfg(windows)]
    {
        windows::layout_name()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        String::new()
    }
}
