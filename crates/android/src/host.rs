//! What only Android can do for the remote (`remote_ui::Host`), each a
//! call into `RemotouchActivity` (java.rs). Failures are logged: a
//! missing haptic must not stop the remote.

use protocol::{DeviceInfo, Os};
use remote_ui::{Haptic, Host};

use crate::java;

/// The Android side of the remote.
pub struct AndroidHost;

impl Host for AndroidHost {
    fn device(&self) -> DeviceInfo {
        let (name, model, version) = java::device_info().unwrap_or_else(|e| {
            log::warn!("device info: {e}");
            ("Android".into(), "Android".into(), String::new())
        });
        DeviceInfo {
            name,
            model,
            os: Os::Android,
            os_version: version,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    fn haptic(&self, haptic: Haptic) {
        let kind = match haptic {
            Haptic::Light => 0,
            Haptic::Medium => 1,
            Haptic::Selection => 2,
        };
        if let Err(e) = java::haptic(kind) {
            log::debug!("haptic: {e}");
        }
    }

    fn keep_awake(&self, on: bool) {
        if let Err(e) = java::keep_screen_on(on) {
            log::warn!("keep screen on: {e}");
        }
    }

    fn start_scanner(&self, x: f32, y: f32, width: f32, height: f32) {
        if let Err(e) = java::show_scanner(x, y, width, height) {
            log::warn!("scanner: {e}");
        }
    }

    fn stop_scanner(&self) {
        if let Err(e) = java::hide_scanner() {
            log::warn!("scanner: {e}");
        }
    }

    fn paste_text(&self) -> Option<String> {
        match java::clipboard_text() {
            Ok(text) => Some(text).filter(|t| !t.is_empty()),
            Err(e) => {
                log::warn!("clipboard: {e}");
                None
            }
        }
    }

    fn open_app_settings(&self) {
        if let Err(e) = java::open_app_settings() {
            log::warn!("app settings: {e}");
        }
    }
}
