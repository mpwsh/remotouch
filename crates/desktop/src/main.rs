//! remotouch for the computer (SPEC.md §8): the window, the tray, and
//! the server they control.

// A release build on Windows is a window app: no console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod platform;
mod qr;
mod settings;
mod words;

// The generated UI: the window, the tray and their globals.
#[allow(clippy::all, clippy::pedantic)]
mod ui {
    slint::include_modules!();
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let _ = i18n::init(None);
    let data_dir = platform::data_dir();
    let settings = settings::Settings::load(&data_dir);
    // Before anything injects: the injector reads the layout table this
    // builds, and only the main thread may build it on macOS.
    inject::refresh_layout();
    // The window's frame is ours (SPEC.md D48): set how winit makes it.
    if let Err(e) = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(platform::window_attributes)
        .select()
    {
        log::warn!("window backend: {e}");
    }
    if let Err(e) = app::run(data_dir, &settings) {
        log::error!("{e}");
        std::process::exit(1);
    }
}
