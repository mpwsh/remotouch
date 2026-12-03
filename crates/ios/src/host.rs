//! What only iOS can do for the remote (`remote_ui::Host`).

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_foundation::{NSDictionary, NSURL};
use objc2_ui_kit::{
    UIApplication, UIApplicationOpenSettingsURLString, UIDevice, UIImpactFeedbackGenerator,
    UIPasteboard, UISelectionFeedbackGenerator,
};
use protocol::{DeviceInfo, Os};
use remote_ui::{Haptic, Host};

use crate::scanner::Scanner;

/// A tap's impact, against a click's full one.
const LIGHT: f64 = 0.5;

/// The iPhone side of the remote. Lives on the main thread, like every
/// `UIKit` object it holds.
pub struct IosHost {
    mtm: MainThreadMarker,
    /// One impact generator, at two intensities: the style-based
    /// initialiser is deprecated and its replacement needs iOS 17.5.
    impact: Retained<UIImpactFeedbackGenerator>,
    selection: Retained<UISelectionFeedbackGenerator>,
    scanner: Scanner,
}

impl IosHost {
    /// Make the host.
    ///
    /// # Panics
    /// Off the main thread, where `UIKit` may not be used.
    pub fn new() -> Self {
        let mtm = MainThreadMarker::new().expect("the iOS host is made on the main thread");
        Self {
            mtm,
            impact: UIImpactFeedbackGenerator::new(mtm),
            selection: UISelectionFeedbackGenerator::new(mtm),
            scanner: Scanner::new(mtm),
        }
    }
}

impl Host for IosHost {
    fn device(&self) -> DeviceInfo {
        let device = UIDevice::currentDevice(self.mtm);
        DeviceInfo {
            // Since iOS 16 this is the model ("iPhone") unless the app
            // has Apple's user-assigned-name entitlement; the user can
            // rename the phone in Settings.
            name: device.name().to_string(),
            model: hardware_model().unwrap_or_else(|| device.model().to_string()),
            os: Os::Ios,
            os_version: device.systemVersion().to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    fn haptic(&self, haptic: Haptic) {
        match haptic {
            Haptic::Light => self.impact.impactOccurredWithIntensity(LIGHT),
            Haptic::Medium => self.impact.impactOccurredWithIntensity(1.0),
            Haptic::Selection => self.selection.selectionChanged(),
        }
    }

    fn keep_awake(&self, on: bool) {
        UIApplication::sharedApplication(self.mtm).setIdleTimerDisabled(on);
    }

    fn start_scanner(&self, x: f32, y: f32, width: f32, height: f32) {
        self.scanner.start(x, y, width, height);
    }

    fn stop_scanner(&self) {
        self.scanner.stop();
    }

    fn paste_text(&self) -> Option<String> {
        // SAFETY: the general pasteboard is a process-wide singleton,
        // read on the main thread.
        let text = unsafe { UIPasteboard::generalPasteboard().string() };
        text.map(|s| s.to_string())
    }

    fn open_app_settings(&self) {
        // SAFETY: an immutable UIKit static.
        let link = unsafe { UIApplicationOpenSettingsURLString };
        let Some(url) = NSURL::URLWithString(link) else {
            return;
        };
        let options = NSDictionary::new();
        // SAFETY: an empty options dictionary and no completion handler
        // are both allowed.
        unsafe {
            UIApplication::sharedApplication(self.mtm)
                .openURL_options_completionHandler(&url, &options, None);
        }
    }
}

/// The hardware identifier ("iPhone16,1"), which says more than
/// `UIDevice`'s "iPhone". `None` in the simulator, where it is the
/// Mac's.
fn hardware_model() -> Option<String> {
    if std::env::var_os("SIMULATOR_MODEL_IDENTIFIER").is_some() {
        return None;
    }
    let mut name = std::mem::MaybeUninit::<Utsname>::zeroed();
    // SAFETY: `uname` fills the struct it is given and returns 0 on
    // success; a zeroed struct is a valid starting value.
    let status = unsafe { uname(name.as_mut_ptr()) };
    if status != 0 {
        return None;
    }
    // SAFETY: initialised by the successful call above.
    let name = unsafe { name.assume_init() };
    let machine = &name.machine;
    let end = machine
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(machine.len());
    let bytes: Vec<u8> = machine[..end].iter().map(|&b| b as u8).collect();
    String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
}

/// Darwin's `struct utsname`: five fields of 256 bytes.
#[repr(C)]
struct Utsname {
    sysname: [std::ffi::c_char; 256],
    nodename: [std::ffi::c_char; 256],
    release: [std::ffi::c_char; 256],
    version: [std::ffi::c_char; 256],
    machine: [std::ffi::c_char; 256],
}

unsafe extern "C" {
    fn uname(name: *mut Utsname) -> std::ffi::c_int;
}
