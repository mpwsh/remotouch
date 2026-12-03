//! The window and the tray, wired to the server.
//!
//! Everything here runs on the UI thread. The server's events arrive
//! through a thread that blocks on its channel and hands each one to
//! the event loop; the app state lives in a thread-local the callbacks
//! and timers reach through [`with_app`].

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use i18n::t;
use server_core::{Command, Config, DeviceId, DeviceView, Handle, OfferView, ServerEvent};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::settings::Settings;
use crate::ui::{AppState, DeviceRow, Logic, MainWindow, RemotouchTray, Tr};
use crate::{platform, qr, words};

include!(concat!(env!("OUT_DIR"), "/fill_tr.rs"));

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_millis(2500);
/// How often the "last used" times and the pairing countdown update.
const COUNTDOWN_EVERY: Duration = Duration::from_secs(1);
const RELATIVE_TIMES_EVERY: Duration = Duration::from_mins(1);
/// While Accessibility is missing, how often to look whether it was
/// granted (the banner goes away by itself).
const PERMISSION_EVERY: Duration = Duration::from_secs(2);
/// While a phone is connected, how often to read the keyboard layout
/// again (the user may switch it).
const LAYOUT_EVERY: Duration = Duration::from_secs(10);

struct App {
    ui: MainWindow,
    tray: Option<RemotouchTray>,
    handle: Option<Handle>,
    devices: Vec<DeviceView>,
    offer: Option<OfferView>,
    paused: bool,
    forget_target: Option<DeviceId>,
    toast_timer: Timer,
    countdown_timer: Timer,
    minute_timer: Timer,
    permission_timer: Timer,
    layout_timer: Timer,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        if let Some(app) = cell.borrow_mut().as_mut() {
            f(app);
        }
    });
}

/// Build the window and the tray, start the server, run until Quit.
///
/// # Errors
/// The window or the event loop could not be made.
pub fn run(data_dir: PathBuf, settings: &Settings) -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    fill_tr_from_ftl(&ui.global::<Tr>());
    let computer = platform::computer_info();
    let state = ui.global::<AppState>();
    state.set_own_frame(platform::OWN_FRAME);
    state.set_computer_name(computer.name.clone().into());

    let started = server_core::spawn(
        Config {
            data_dir,
            port: settings.port,
            max_phones: settings.max_phones,
            computer,
        },
        inject::backend(),
    );
    let handle = match started {
        Ok(handle) => {
            let events = handle.events.clone();
            std::thread::Builder::new()
                .name("server-events".into())
                .spawn(move || {
                    while let Ok(event) = events.recv() {
                        let delivered = slint::invoke_from_event_loop(move || {
                            with_app(|app| app.on_event(event));
                        });
                        if delivered.is_err() {
                            return;
                        }
                    }
                })
                .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
            Some(handle)
        }
        Err(e) => {
            let text = match e {
                server_core::StartError::PortInUse(port) => t!("pc-port-in-use", "port" => port),
                other => t!("pc-start-failed", "error" => other.to_string()),
            };
            state.set_error(text.into());
            None
        }
    };

    let tray = make_tray(&ui);
    let app = App {
        ui: ui.clone_strong(),
        tray,
        handle,
        devices: Vec::new(),
        offer: None,
        paused: false,
        forget_target: None,
        toast_timer: Timer::default(),
        countdown_timer: Timer::default(),
        minute_timer: Timer::default(),
        permission_timer: Timer::default(),
        layout_timer: Timer::default(),
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    with_app(|app| {
        app.show_addresses();
        app.start_timers();
        app.check_permission(true);
    });
    wire_logic(&ui);

    // Closing the window keeps remotouch running in the tray; Quit is in
    // the tray's menu.
    let has_tray = APP.with(|cell| cell.borrow().as_ref().is_some_and(|a| a.tray.is_some()));
    ui.window().on_close_requested(move || {
        if has_tray {
            // Hidden in the tray: no code left valid on a screen nobody
            // sees, and nothing to keep up to date.
            with_app(App::hidden);
            slint::CloseRequestResponse::HideWindow
        } else {
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        }
    });

    ui.show()?;
    slint::run_event_loop_until_quit()?;
    // Dropping the app drops the server's handle: it closes every
    // connection, releasing what phones held, and its thread ends.
    APP.with(|cell| cell.borrow_mut().take());
    Ok(())
}

fn make_tray(ui: &MainWindow) -> Option<RemotouchTray> {
    let tray = match RemotouchTray::new() {
        Ok(tray) => tray,
        Err(e) => {
            log::warn!("no tray icon: {e}");
            return None;
        }
    };
    tray.set_open_label(t!("pc-tray-open").into());
    tray.set_pause_label(t!("pc-pause").into());
    tray.set_quit_label(t!("pc-tray-quit").into());
    let weak = ui.as_weak();
    tray.on_open_app(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.show();
            with_app(|app| {
                app.show_addresses();
                app.show_devices();
                app.start_timers();
            });
        }
    });
    tray.on_toggle_pause(|| with_app(App::toggle_pause));
    tray.on_quit_app(|| {
        let _ = slint::quit_event_loop();
    });
    Some(tray)
}

fn wire_logic(ui: &MainWindow) {
    let logic = ui.global::<Logic>();
    logic.on_toggle_pause(|| with_app(App::toggle_pause));
    // The title bar's own controls (SPEC.md D48). Close goes the way the
    // OS's close button would: to the tray, or out.
    let weak = ui.as_weak();
    logic.on_minimize(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().set_minimized(true);
        }
    });
    let weak = ui.as_weak();
    logic.on_toggle_maximize(move || {
        if let Some(ui) = weak.upgrade() {
            let maximized = !ui.window().is_maximized();
            ui.window().set_maximized(maximized);
            ui.global::<AppState>().set_maximized(maximized);
        }
    });
    let weak = ui.as_weak();
    logic.on_close_window(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::CloseRequested);
        }
    });
    logic.on_open_permission_settings(|| {
        inject::request_permission();
        inject::open_permission_settings();
    });
    logic.on_pair(|| with_app(App::open_pairing));
    logic.on_new_code(|| with_app(|app| app.send(Command::NewOffer)));
    logic.on_close_pair(|| with_app(App::close_pairing));
    logic.on_copy_link(|| with_app(App::copy_link));
    logic.on_disconnect(|id| {
        with_app(|app| app.send(Command::Disconnect(DeviceId(id.to_string()))));
    });
    logic.on_forget(|id| with_app(|app| app.ask_forget(&id)));
    logic.on_confirm_forget(|| {
        with_app(|app| {
            if let Some(id) = app.forget_target.take() {
                app.send(Command::Forget(id));
            }
            app.state().set_forget_open(false);
        });
    });
    logic.on_cancel_forget(|| {
        with_app(|app| {
            app.forget_target = None;
            app.state().set_forget_open(false);
        });
    });
}

impl App {
    fn state(&self) -> AppState<'_> {
        self.ui.global::<AppState>()
    }

    fn send(&self, command: Command) {
        if let Some(handle) = &self.handle {
            handle.send(command);
        }
    }

    fn on_event(&mut self, event: ServerEvent) {
        match event {
            ServerEvent::Devices(devices) => {
                self.devices = devices;
                self.show_devices();
            }
            ServerEvent::Offer(offer) => {
                let state = self.state();
                match &offer {
                    Some(view) => {
                        state.set_qr(qr::image(&view.link.to_url()));
                        state.set_pair_expired(false);
                    }
                    None => state.set_pair_expired(true),
                }
                self.offer = offer;
                self.show_countdown();
            }
            ServerEvent::Paired { name } => {
                self.close_pairing();
                self.toast(t!("pc-paired", "name" => name));
            }
            ServerEvent::Paused(paused) => {
                self.paused = paused;
                self.state().set_paused(paused);
                if let Some(tray) = &self.tray {
                    let label = if paused { "pc-resume" } else { "pc-pause" };
                    tray.set_pause_label(i18n::translate(label, None).into());
                }
            }
        }
    }

    fn toggle_pause(&mut self) {
        self.send(Command::SetPaused(!self.paused));
    }

    fn open_pairing(&mut self) {
        self.send(Command::RefreshAddresses);
        self.send(Command::NewOffer);
        self.show_addresses();
        self.state().set_pair_expired(false);
        self.state().set_pair_expires(SharedString::new());
        self.state().set_pair_open(true);
        self.countdown_timer
            .start(TimerMode::Repeated, COUNTDOWN_EVERY, || {
                with_app(App::show_countdown);
            });
    }

    fn close_pairing(&mut self) {
        if self.state().get_pair_open() {
            self.send(Command::CancelOffer);
        }
        self.countdown_timer.stop();
        self.state().set_pair_open(false);
    }

    fn show_countdown(&mut self) {
        let left = self
            .offer
            .as_ref()
            .map(|o| o.expires_at.saturating_duration_since(Instant::now()));
        let text = left.map_or_else(
            String::new,
            |left| t!("pc-pair-expires", "time" => words::countdown(left)),
        );
        self.state().set_pair_expires(text.into());
    }

    fn copy_link(&mut self) {
        let Some(offer) = &self.offer else {
            return;
        };
        let url = offer.link.to_url();
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(url)) {
            Ok(()) => self.toast(t!("pc-link-copied")),
            Err(e) => log::warn!("could not copy the link: {e}"),
        }
    }

    fn ask_forget(&mut self, id: &str) {
        let Some(device) = self.devices.iter().find(|d| d.id.0 == id) else {
            return;
        };
        let title = t!("pc-forget-title", "name" => device.name.clone());
        self.forget_target = Some(device.id.clone());
        let state = self.state();
        state.set_forget_title(title.into());
        state.set_forget_open(true);
    }

    fn toast(&mut self, text: String) {
        self.state().set_toast(text.into());
        self.toast_timer
            .start(TimerMode::SingleShot, TOAST_FOR, || {
                with_app(|app| app.state().set_toast(SharedString::new()));
            });
    }

    fn show_addresses(&mut self) {
        let addresses = server_core::addresses::lan_addresses();
        let text = if addresses.is_empty() {
            t!("pc-no-network")
        } else {
            let port = self.handle.as_ref().map_or(0, |h| h.port);
            addresses
                .iter()
                .map(|a| format!("{a}:{port}"))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        self.state().set_addresses(text.into());
    }

    fn show_devices(&mut self) {
        let now = server_core::store::unix_now();
        let rows: Vec<DeviceRow> = self
            .devices
            .iter()
            .map(|d| DeviceRow {
                id: d.id.0.clone().into(),
                name: d.name.clone().into(),
                detail: words::device_detail(&d.model, d.os, &d.os_version).into(),
                status: if d.connected_since.is_some() {
                    t!("pc-connected")
                } else {
                    t!("pc-last-used", "when" => i18n::ago(now.saturating_sub(d.last_seen)))
                }
                .into(),
                connected: d.connected_since.is_some(),
            })
            .collect();
        self.state()
            .set_devices(ModelRc::from(Rc::new(VecModel::from(rows))));
        let any_connected = self.devices.iter().any(|d| d.connected_since.is_some());
        if any_connected && !self.layout_timer.running() {
            inject::refresh_layout();
            self.layout_timer
                .start(TimerMode::Repeated, LAYOUT_EVERY, inject::refresh_layout);
        } else if !any_connected {
            self.layout_timer.stop();
        }
    }

    /// The window went to the tray.
    fn hidden(&mut self) {
        self.close_pairing();
        self.minute_timer.stop();
    }

    fn start_timers(&mut self) {
        self.minute_timer
            .start(TimerMode::Repeated, RELATIVE_TIMES_EVERY, || {
                with_app(App::show_devices);
            });
    }

    /// Show the Accessibility banner while it is missing; look again
    /// every few seconds until it is granted. The first time, ask macOS
    /// to prompt.
    fn check_permission(&mut self, first: bool) {
        let missing = inject::permission() == inject::Permission::Missing;
        self.state().set_permission_missing(missing);
        if missing && first {
            inject::request_permission();
            self.permission_timer
                .start(TimerMode::Repeated, PERMISSION_EVERY, || {
                    with_app(|app| app.check_permission(false));
                });
        } else if !missing {
            self.permission_timer.stop();
        }
    }
}
