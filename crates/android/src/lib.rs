//! remotouch's Android host.
//!
//! Android's `NativeActivity` (`RemotouchActivity.java`) loads
//! `libremotouch_android.so` and calls [`android_main`] on its native
//! thread. That function is the whole host: logcat and the file log,
//! the Java bridge, Slint's Android backend, and then the same
//! [`remote_ui::run`] the iPhone runs, with an [`host::AndroidHost`]
//! for what only Android can do.
//!
//! Everything here is `cfg(target_os = "android")`; on any other target
//! the crate is empty, so `cargo check -p android` on a computer only
//! validates the manifest.

#![cfg(target_os = "android")]

mod host;
mod java;
mod logging;

use std::rc::Rc;

use slint::android::android_activity::{MainEvent, PollEvent};
use slint::android::AndroidApp;

/// The entry point `android-activity` (feature `native-activity`) looks
/// up in this library. Rust ABI by design: the other side declares it
/// `extern "Rust"`.
#[unsafe(no_mangle)]
#[expect(
    clippy::no_mangle_with_rust_abi,
    reason = "android-activity declares it extern \"Rust\""
)]
fn android_main(app: AndroidApp) {
    // App-private storage: `/data/user/0/<package>/files`. The saved
    // computers, the settings, the device key and the log live here.
    let data_dir = app.internal_data_path();
    logging::init(data_dir.as_deref());
    // Every Java call goes to the Activity itself (java.rs).
    java::init(app.vm_as_ptr(), app.activity_as_ptr());
    log::info!(
        "remotouch android {} starting (sdk {})",
        env!("CARGO_PKG_VERSION"),
        AndroidApp::sdk_version()
    );

    // Before any Slint type is touched. The listener sees the
    // Activity's lifecycle: the remote lets go and disconnects when it
    // leaves the screen (SPEC.md D10), and reconnects when it is back.
    if let Err(e) = slint::android::init_with_event_listener(app, on_poll_event) {
        log::error!("slint android backend: {e}");
        std::process::exit(1);
    }

    let Some(data_dir) = data_dir else {
        // Without a folder the device key could not persist, and every
        // launch would be a new, unpaired phone.
        log::error!("no app folder; quitting");
        std::process::exit(1);
    };

    // Every finger of every touch, for two-finger scroll and right-click
    // (SPEC.md D45): Slint's core passes the app one finger only.
    i_slint_backend_android_activity::set_raw_touch_listener(|id, x, y, phase| {
        use i_slint_backend_android_activity::RawTouchPhase as Raw;
        let phase = match phase {
            Raw::Down => remote_ui::TouchPhase::Down,
            Raw::Moved => remote_ui::TouchPhase::Moved,
            Raw::Up => remote_ui::TouchPhase::Up,
            Raw::Cancelled => remote_ui::TouchPhase::Cancelled,
        };
        // Android's pointer ids are small and never negative.
        remote_ui::raw_touch(u64::try_from(id).unwrap_or_default(), x, y, phase);
    });

    if let Err(e) = java::register_natives() {
        // An APK whose manifest names the bare NativeActivity: no
        // scanner results, no Back handling.
        log::warn!("Java callbacks unavailable: {e}");
    }

    if let Err(e) = remote_ui::run(Rc::new(host::AndroidHost), &data_dir) {
        log::error!("ui: {e}");
    }

    // `android_main` returns when the Activity is destroyed (a swipe
    // from Recents). Slint's platform can be set only once per
    // process, so the next launch must start a fresh one.
    log::info!("activity destroyed; exiting the process");
    log::logger().flush();
    std::process::exit(0);
}

/// The Activity's lifecycle, on Slint's thread.
fn on_poll_event(event: &PollEvent<'_>) {
    let PollEvent::Main(main) = event else {
        return;
    };
    match main {
        MainEvent::Start => {
            log::info!("lifecycle: start");
            remote_ui::foreground();
        }
        MainEvent::Stop => {
            log::info!("lifecycle: stop");
            remote_ui::background();
            log::logger().flush();
        }
        MainEvent::Destroy => log::info!("lifecycle: destroy"),
        MainEvent::LowMemory => log::warn!("lifecycle: low memory"),
        _ => {}
    }
}
