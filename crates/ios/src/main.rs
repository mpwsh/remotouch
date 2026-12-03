//! remotouch's iOS host (SPEC.md §7).
//!
//! Xcode bundles this binary as `remotouch.app/remotouch` and `UIKit`
//! starts it like any app's `main`. That function is the whole host:
//! the log, the app's folders, Slint's winit backend with Skia on Metal,
//! and then [`remote_ui::run`] with an [`host::IosHost`] for what only
//! iOS can do (haptics, the camera, the clipboard, the screen staying
//! on).
//!
//! `run` never returns on iOS: winit hands the main thread to
//! `UIApplicationMain`, and the OS ends the process when it wants to.
//! Saved state is written when it changes, so nothing waits for "after
//! the loop".
//!
//! Off iOS the binary only says where it belongs: the crate is a
//! workspace member, so `cargo check -p ios` on a computer validates
//! the manifest.

#[cfg(target_os = "ios")]
mod host;
#[cfg(target_os = "ios")]
mod insets;
#[cfg(target_os = "ios")]
mod lifecycle;
#[cfg(target_os = "ios")]
mod logging;
#[cfg(target_os = "ios")]
mod paths;
#[cfg(target_os = "ios")]
mod scanner;

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("this is remotouch's iPhone app; build and run it with ios/run.sh on a Mac");
    std::process::exit(2);
}

#[cfg(target_os = "ios")]
fn main() {
    use std::rc::Rc;

    let dirs = paths::AppDirs::resolve();
    logging::init(dirs.as_ref().map(|d| d.documents.as_path()));
    log::info!("remotouch ios {} starting", env!("CARGO_PKG_VERSION"));

    let Some(dirs) = dirs else {
        // Without a folder the device key could not persist, and every
        // launch would be a new, unpaired phone.
        log::error!("no app folders; quitting");
        std::process::exit(1);
    };
    // The device key is a credential: not in iCloud or computer
    // backups, which would restore it onto a second iPhone.
    paths::exclude_from_backup(&dirs.config);

    // Slint's iOS support is the winit backend with the Skia renderer
    // (Metal). Chosen before any Slint type is touched.
    if let Err(e) = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .select()
    {
        log::error!("slint backend (winit + skia): {e}");
    }

    // Slint keeps the safe area it read at the last resize; the probe
    // keeps it current and finds the window the camera goes in.
    insets::install();
    lifecycle::install();

    let host = Rc::new(host::IosHost::new());
    if let Err(e) = remote_ui::run(host, &dirs.config) {
        log::error!("ui: {e}");
        std::process::exit(1);
    }
}
