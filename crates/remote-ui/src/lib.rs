//! The phone app's UI (SPEC.md §7), shared by the iOS and Android
//! hosts. The host implements [`Host`] — what only the
//! platform can do — and calls [`run`]; it tells the app about the
//! platform's own events through the other functions here, on the main
//! thread.

mod app;

// The generated UI.
#[allow(clippy::all, clippy::pedantic)]
mod ui {
    slint::include_modules!();
}

use std::path::Path;
use std::rc::Rc;

use protocol::DeviceInfo;
pub use remote_core::Haptic;

pub use crate::app::{raw_touch, TouchPhase};

/// What only the platform can do.
pub trait Host {
    /// The phone as computers should see it; the name is the default
    /// the user can change in Settings.
    fn device(&self) -> DeviceInfo;
    /// Play a haptic.
    fn haptic(&self, haptic: Haptic);
    /// Keep the screen on (the remote is showing) or let it sleep.
    fn keep_awake(&self, on: bool);
    /// Show the camera in this rectangle (points, window coordinates)
    /// and look for a code; report what it reads with [`scanned`].
    fn start_scanner(&self, x: f32, y: f32, width: f32, height: f32);
    /// Hide the camera.
    fn stop_scanner(&self);
    /// The clipboard's text, if any.
    fn paste_text(&self) -> Option<String>;
    /// Open this app's page in the system settings (camera access).
    fn open_app_settings(&self);
}

/// Build the UI and run it. On iOS this never returns.
///
/// # Errors
/// The window could not be made.
pub fn run(host: Rc<dyn Host>, data_dir: &Path) -> Result<(), slint::PlatformError> {
    app::run(host, data_dir)
}

/// The scanner read a code.
pub fn scanned(text: &str) {
    app::scanned(text);
}

/// The system's Back (Android): close what is open, else go one page
/// up. `false` on the first page, where Back should leave the app.
#[must_use]
pub fn back() -> bool {
    app::back()
}

/// The camera may not be used: say how to allow it.
pub fn camera_denied() {
    app::camera_denied();
}

/// The app went to the background: let go of everything and
/// disconnect (SPEC.md D10).
pub fn background() {
    app::background();
}

/// The app came back: reconnect if the remote was showing.
pub fn foreground() {
    app::foreground();
}

/// The platform's own safe area, in points.
pub fn set_insets(top: f32, left: f32, bottom: f32, right: f32) {
    app::set_insets(top, left, bottom, right);
}
