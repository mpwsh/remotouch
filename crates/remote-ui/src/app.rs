//! The phone app's state and wiring, on the UI thread.
//!
//! The session's events arrive through a thread that blocks on its
//! channel and hands each to the event loop; everything else is
//! callbacks and timers. The state lives in a thread-local the
//! callbacks reach through [`with_app`].

use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use i18n::t;
use protocol::pairing::PairingLink;
use protocol::{ChordKey, DeviceInfo, KickReason, Mods, MouseButton, Os, Refusal};
use remote_core::accent::{self, Family, Rgb};
use remote_core::saved::{Computer, Saved};
use remote_core::strip::{self, Glyph, Page as StripPage, Press, StripKey};
use remote_core::{Controller, Session, SessionEvent, Target};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use transport::ClientKey;

use crate::ui::{Actions, ComputerRow, KeyCap, Link, ModKey, Page, Phone, RemoteWindow, Theme, Tr};
use crate::Host;

include!(concat!(env!("OUT_DIR"), "/fill_tr.rs"));

/// How often a held finger or a flick is looked at.
const TICK: Duration = Duration::from_millis(16);
/// A held key starts repeating after this, then repeats this often.
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(33);
/// What was typed shows over the pad this long after the last key.
const ECHO_FOR: Duration = Duration::from_secs(6);
/// Holding a custom button this long opens its picker.
const CUSTOM_HOLD: Duration = Duration::from_millis(500);

struct App {
    ui: RemoteWindow,
    host: Rc<dyn Host>,
    saved: Saved,
    controller: Controller<Session>,
    device: DeviceInfo,
    /// The computer the remote is for, by fingerprint.
    current: Option<String>,
    /// Its scanned code's offer and secret, until it welcomes us.
    pending_pair: Option<([u8; 8], [u8; 16])>,
    /// A computer first added by a scan that has not welcomed us yet:
    /// leaving the remote before it does removes it again.
    unconfirmed: Option<String>,
    /// Its OS, from its `Welcome`.
    os: Os,
    strip_page: StripPage,
    strip_keys: Vec<StripKey>,
    /// The keys beside the modifiers while the keyboard is up.
    typing_keys: Vec<StripKey>,
    /// The custom button being made or changed.
    editor: Option<Editor>,
    remove_target: Option<String>,
    /// The remote was showing when the app went to the background.
    resume: bool,
    tick_timer: Timer,
    repeat_timer: Timer,
    hold_timer: Timer,
    echo_timer: Timer,
    /// The echo's version on screen.
    echo_shown: u64,
    /// The modifier levels on screen.
    mods_shown: Vec<strip::Level>,
}

// Clippy's lint misreads the `const` initialiser on Android, where
// `thread_local!` expands differently.
#[cfg_attr(target_os = "android", allow(clippy::missing_const_for_thread_local))]
mod app_cell {
    use std::cell::RefCell;

    thread_local! {
        pub(super) static APP: RefCell<Option<super::App>> = const { RefCell::new(None) };
    }
}
use app_cell::APP;

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        if let Some(app) = cell.borrow_mut().as_mut() {
            f(app);
        }
    });
}

pub fn run(host: Rc<dyn Host>, data_dir: &Path) -> Result<(), slint::PlatformError> {
    let _ = i18n::init(None);
    let ui = RemoteWindow::new()?;
    fill_tr_from_ftl(&ui.global::<Tr>());

    let saved = Saved::load(data_dir);
    let key = ClientKey::load_or_create(&data_dir.join("device.key"))
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    let mut device = host.device();
    if !saved.settings.phone_name.trim().is_empty() {
        device.name = protocol::clamp_name(&saved.settings.phone_name);
    }
    let session = Session::spawn(key, device.clone())
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    let events = session.events.clone();
    std::thread::Builder::new()
        .name("session-events".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let delivered = slint::invoke_from_event_loop(move || {
                    with_app(|app| app.on_session(event));
                });
                if delivered.is_err() {
                    return;
                }
            }
        })
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;

    let mut controller = Controller::new(session);
    controller.speed = saved.settings.pointer_speed;
    controller.vibration = saved.settings.vibration;
    controller.set_natural_scroll(saved.settings.natural_scroll);

    let phone = ui.global::<Phone>();
    phone.set_pages(ModelRc::from(Rc::new(VecModel::from(
        StripPage::ALL
            .iter()
            .map(|p| SharedString::from(p.label()))
            .collect::<Vec<_>>(),
    ))));
    let typing_keys = strip::typing_keys();
    phone.set_typing_keys(ModelRc::from(Rc::new(VecModel::from(
        typing_keys.iter().map(key_cap).collect::<Vec<_>>(),
    ))));
    phone.set_live_text(remote_core::live::LiveField::initial().into());
    phone.set_system_hides_keyboard(cfg!(target_os = "android"));
    phone.set_show_clicks(saved.settings.show_clicks);
    phone.set_show_scroll_strip(saved.settings.show_scroll_strip);
    phone.set_show_keys(saved.settings.show_keys);
    phone.set_accent_presets(ModelRc::from(Rc::new(VecModel::from(
        accent::PRESETS
            .iter()
            .map(|&c| colour(c))
            .collect::<Vec<_>>(),
    ))));
    show_accent(&ui, saved.settings.accent);
    phone.set_bubble_x(saved.settings.keyboard_bubble.0);
    phone.set_bubble_y(saved.settings.keyboard_bubble.1);

    let app = App {
        ui: ui.clone_strong(),
        host,
        saved,
        controller,
        device,
        current: None,
        pending_pair: None,
        unconfirmed: None,
        os: Os::Other,
        strip_page: StripPage::Keys,
        strip_keys: Vec::new(),
        typing_keys,
        editor: None,
        remove_target: None,
        resume: false,
        tick_timer: Timer::default(),
        repeat_timer: Timer::default(),
        hold_timer: Timer::default(),
        echo_timer: Timer::default(),
        echo_shown: 0,
        mods_shown: Vec::new(),
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    with_app(|app| {
        app.show_computers();
        app.show_strip();
    });
    wire(&ui);
    #[cfg(not(target_os = "android"))]
    watch_touches(&ui);
    ui.run()
}

/// A raw touch's phase, as the hosts report it.
pub use remote_core::twofinger::Phase as TouchPhase;

/// Every raw touch, beside Slint's one-finger events: two-finger
/// gestures on the pad need all of them (`remote_core::twofinger`).
/// In the window's logical points. The iPhone's come from winit
/// (below); Android's from the patched backend's listener (D45).
pub fn raw_touch(id: u64, x: f32, y: f32, phase: TouchPhase) {
    // Called before Slint sees the touch, never from inside a callback;
    // a busy APP would only mean a lost gesture.
    APP.with(|cell| {
        if let Ok(mut app) = cell.try_borrow_mut()
            && let Some(app) = app.as_mut()
            && app.phone().get_page() == Page::Remote
        {
            app.controller.touch(Instant::now(), id, x, y, phase);
            app.after_input();
        }
    });
}

#[cfg(not(target_os = "android"))]
fn watch_touches(ui: &RemoteWindow) {
    use slint::winit_030::winit::event::{TouchPhase as Winit, WindowEvent};
    use slint::winit_030::{EventResult, WinitWindowAccessor};

    ui.window().on_winit_window_event(|window, event| {
        if let WindowEvent::Touch(touch) = event {
            let scale = f64::from(window.scale_factor());
            let phase = match touch.phase {
                Winit::Started => TouchPhase::Down,
                Winit::Moved => TouchPhase::Moved,
                Winit::Ended => TouchPhase::Up,
                Winit::Cancelled => TouchPhase::Cancelled,
            };
            #[expect(clippy::cast_possible_truncation, reason = "points on a phone screen")]
            raw_touch(
                touch.id,
                (touch.location.x / scale) as f32,
                (touch.location.y / scale) as f32,
                phase,
            );
        }
        EventResult::Propagate
    });
}

pub fn scanned(text: &str) {
    with_app(|app| app.use_link(text));
}

/// The system's Back: close what is open, else go one page up.
/// `false` on the first page, where Back leaves the app.
pub fn back() -> bool {
    // The callbacks take the app themselves: only a UI handle here.
    let ui = APP.with(|cell| cell.borrow().as_ref().map(|app| app.ui.clone_strong()));
    let Some(ui) = ui else {
        return false;
    };
    let phone = ui.global::<Phone>();
    let actions = ui.global::<Actions>();
    if phone.get_accent_open() {
        actions.invoke_accent_cancel();
    } else if phone.get_picker_open() {
        actions.invoke_close_picker();
    } else if phone.get_remove_open() {
        actions.invoke_cancel_remove();
    } else if phone.get_settings_open() {
        actions.invoke_close_settings();
    } else {
        match phone.get_page() {
            Page::Scanner => actions.invoke_close_scanner(),
            Page::Remote => actions.invoke_back(),
            Page::Computers => return false,
        }
    }
    true
}

pub fn camera_denied() {
    with_app(|app| app.phone().set_camera_denied(true));
}

pub fn background() {
    with_app(|app| {
        app.host.stop_scanner();
        if app.phone().get_page() == Page::Remote {
            app.resume = true;
            app.leave_remote();
        }
    });
}

pub fn foreground() {
    with_app(|app| {
        if std::mem::take(&mut app.resume)
            && let Some(id) = app.current.clone()
        {
            app.connect(&id);
        } else if app.phone().get_page() == Page::Scanner {
            // The scanner reports its place again when it is laid out;
            // until then there is no camera to show.
            app.phone().set_page(Page::Computers);
        }
    });
}

pub fn set_insets(top: f32, left: f32, bottom: f32, right: f32) {
    with_app(|app| {
        let phone = app.phone();
        phone.set_host_inset_top(top);
        phone.set_host_inset_left(left);
        phone.set_host_inset_bottom(bottom);
        phone.set_host_inset_right(right);
    });
}

#[allow(clippy::too_many_lines)] // one callback per action, in the order of globals.slint
fn wire(ui: &RemoteWindow) {
    let actions = ui.global::<Actions>();

    // Computers
    actions.on_open_computer(|i| {
        with_app(|app| {
            if let Some(id) = app
                .saved
                .computers
                .get(usize::try_from(i).unwrap_or(usize::MAX))
                .map(|c| c.fingerprint.clone())
            {
                app.pending_pair = None;
                app.connect(&id);
            }
        });
    });
    actions.on_add_computer(|| {
        with_app(|app| {
            let phone = app.phone();
            phone.set_notice(SharedString::new());
            phone.set_camera_denied(false);
            phone.set_page(Page::Scanner);
        });
    });
    actions.on_remove_computer(|i| {
        with_app(|app| {
            let Some(computer) = app
                .saved
                .computers
                .get(usize::try_from(i).unwrap_or(usize::MAX))
            else {
                return;
            };
            let title = t!("phone-remove-title", "name" => computer.name.clone());
            app.remove_target = Some(computer.fingerprint.clone());
            let phone = app.phone();
            phone.set_remove_title(title.into());
            phone.set_remove_open(true);
        });
    });
    actions.on_confirm_remove(|| {
        with_app(|app| {
            if let Some(id) = app.remove_target.take() {
                // Removing the computer the remote is for leaves it.
                if app.current.as_deref() == Some(id.as_str()) {
                    app.leave_remote();
                    app.current = None;
                }
                app.saved.remove(&id);
            }
            app.phone().set_remove_open(false);
            app.show_computers();
        });
    });
    actions.on_cancel_remove(|| {
        with_app(|app| {
            app.remove_target = None;
            app.phone().set_remove_open(false);
        });
    });

    // Scanner
    actions.on_scanner_shown(|x, y, w, h| {
        with_app(|app| {
            if app.phone().get_page() == Page::Scanner {
                app.host.start_scanner(x, y, w, h);
            }
        });
    });
    actions.on_paste_link(|| {
        with_app(|app| {
            let text = app.host.paste_text().unwrap_or_default();
            app.use_link(&text);
        });
    });
    actions.on_close_scanner(|| {
        with_app(|app| {
            app.host.stop_scanner();
            app.phone().set_notice(SharedString::new());
            app.phone().set_page(Page::Computers);
        });
    });
    actions.on_open_app_settings(|| with_app(|app| app.host.open_app_settings()));

    // Remote
    actions.on_back(|| {
        with_app(|app| {
            app.leave_remote();
            app.show_computers();
        });
    });
    actions.on_retry(|| {
        with_app(|app| {
            if let Some(id) = app.current.clone() {
                app.connect(&id);
            }
        });
    });
    actions.on_pad_down(|x, y| {
        with_app(|app| {
            app.controller.pad_down(Instant::now(), x, y);
            app.after_input();
        });
    });
    actions.on_pad_move(|x, y| {
        with_app(|app| {
            app.controller.pad_move(Instant::now(), x, y);
            app.after_input();
        });
    });
    actions.on_pad_up(|| {
        with_app(|app| {
            app.controller.pad_up(Instant::now());
            app.after_input();
        });
    });
    actions.on_pad_cancel(|| {
        with_app(|app| {
            app.controller.pad_cancel();
            app.after_input();
        });
    });
    actions.on_strip_down(|y| {
        with_app(|app| {
            app.controller.strip_down(Instant::now(), y);
            app.after_input();
        });
    });
    actions.on_strip_move(|y| {
        with_app(|app| {
            app.controller.strip_move(Instant::now(), y);
            app.after_input();
        });
    });
    actions.on_strip_up(|| {
        with_app(|app| {
            app.controller.strip_up(Instant::now());
            app.after_input();
        });
    });
    actions.on_mouse_button(|left, down| {
        with_app(|app| {
            let button = if left {
                MouseButton::Left
            } else {
                MouseButton::Right
            };
            app.controller.button(button, down);
            app.after_input();
        });
    });
    actions.on_modifier(|i| {
        with_app(|app| {
            let keys = strip::modifier_keys(app.os);
            if let Some(m) = keys.get(usize::try_from(i).unwrap_or(usize::MAX)) {
                app.controller.tap_modifier(m.mods);
            }
            app.after_input();
        });
    });
    actions.on_show_page(|i| {
        with_app(|app| {
            if let Some(page) = StripPage::ALL.get(usize::try_from(i).unwrap_or(usize::MAX)) {
                app.strip_page = *page;
                app.phone().set_page_index(i);
                app.show_strip();
            }
        });
    });
    actions
        .on_key(|i, down| with_app(|app| app.key(usize::try_from(i).unwrap_or(usize::MAX), down)));
    actions.on_typing_key(|i, down| {
        with_app(|app| {
            if let Some(key) = app
                .typing_keys
                .get(usize::try_from(i).unwrap_or(usize::MAX))
            {
                let key = key.clone();
                app.press_key(&key, down);
            }
        });
    });
    actions.on_live_edited(|text, preedit| {
        with_app(|app| {
            let shown = format!("{text}{preedit}");
            let reset = app.controller.live_changed(&shown, !preedit.is_empty());
            if let Some(text) = reset {
                app.phone().set_live_text(text.into());
            }
            app.after_input();
        });
    });
    actions.on_live_accepted(|| {
        with_app(|app| {
            app.controller.live_enter();
            app.after_input();
        });
    });
    actions.on_live_backspace(|| {
        with_app(|app| {
            app.controller.backspace();
            app.after_input();
        });
    });
    actions.on_typing_changed(|typing| {
        with_app(|app| {
            if !typing {
                app.controller.clear_echo();
                app.show_echo();
            }
        });
    });

    // Sheets
    actions.on_open_settings(|| {
        with_app(|app| {
            let settings = app.saved.settings.clone();
            let phone = app.phone();
            phone.set_pointer_speed(settings.pointer_speed);
            phone.set_natural_scroll(settings.natural_scroll);
            phone.set_vibration(settings.vibration);
            phone.set_phone_name(app.device.name.clone().into());
            phone.set_settings_open(true);
        });
    });
    actions.on_settings_changed(|| with_app(App::read_settings));
    actions.on_bubble_moved(|| {
        with_app(|app| {
            let phone = app.phone();
            app.saved.settings.keyboard_bubble = (phone.get_bubble_x(), phone.get_bubble_y());
            app.saved.save();
        });
    });

    // The accent colour (SPEC.md D47): a preset applies and saves at
    // once; the picker shows its colour everywhere as it moves, and
    // saves or puts the old one back.
    actions.on_pick_accent(|i| {
        with_app(|app| {
            let Some(&chosen) = usize::try_from(i).ok().and_then(|i| accent::PRESETS.get(i)) else {
                return;
            };
            app.saved.settings.accent = chosen;
            app.saved.save();
            show_accent(&app.ui, chosen);
        });
    });
    actions.on_open_accent(|| {
        with_app(|app| {
            let (hue, saturation) = accent::hue_saturation(app.saved.settings.accent);
            let phone = app.phone();
            phone.set_accent_hue(hue);
            phone.set_accent_saturation(saturation);
            phone.set_accent_vivid(colour(accent::from_hue(hue, 1.0)));
            phone.set_accent_open(true);
        });
    });
    actions.on_accent_changed(|| {
        with_app(|app| {
            let phone = app.phone();
            let hue = phone.get_accent_hue();
            phone.set_accent_vivid(colour(accent::from_hue(hue, 1.0)));
            let picked = accent::from_hue(hue, phone.get_accent_saturation());
            show_accent(&app.ui, picked);
        });
    });
    actions.on_accent_save(|| {
        with_app(|app| {
            let phone = app.phone();
            let picked = accent::from_hue(phone.get_accent_hue(), phone.get_accent_saturation());
            app.saved.settings.accent = picked;
            app.saved.save();
            show_accent(&app.ui, picked);
            app.phone().set_accent_open(false);
        });
    });
    actions.on_accent_cancel(|| {
        with_app(|app| {
            show_accent(&app.ui, app.saved.settings.accent);
            app.phone().set_accent_open(false);
        });
    });
    actions.on_close_settings(|| {
        with_app(|app| {
            app.read_settings();
            app.phone().set_settings_open(false);
            let name = protocol::clamp_name(&app.phone().get_phone_name());
            if !name.is_empty() && name != app.device.name {
                app.device.name.clone_from(&name);
                app.saved.settings.phone_name.clone_from(&name);
                app.saved.save();
                app.controller.sink().set_device(app.device.clone());
                app.controller
                    .sink()
                    .control(protocol::ClientMessage::Rename(name));
            }
        });
    });
    actions.on_pick(|i| with_app(|app| app.editor_pick(index(i))));
    actions.on_picker_mod(|i| with_app(|app| app.editor_mod(index(i))));
    actions.on_picker_typed_key(|text| with_app(|app| app.editor_typed(&text)));
    actions.on_picker_save(|| with_app(App::editor_save));
    actions.on_picker_remove(|| with_app(App::editor_remove));
    actions.on_close_picker(|| with_app(App::close_editor));
}

impl App {
    fn phone(&self) -> Phone<'_> {
        self.ui.global::<Phone>()
    }

    fn computer(&self) -> Option<&Computer> {
        self.current.as_deref().and_then(|id| self.saved.get(id))
    }

    fn computer_name(&self) -> String {
        self.computer().map(|c| c.name.clone()).unwrap_or_default()
    }

    // ── Computers ───────────────────────────────────────────────────

    fn show_computers(&mut self) {
        let now = unix_now();
        let rows: Vec<ComputerRow> = self
            .saved
            .computers
            .iter()
            .map(|c| {
                let used = c.last_used.map_or_else(
                    || t!("phone-never-used"),
                    |at| t!("phone-last-used", "when" => i18n::ago(now.saturating_sub(at))),
                );
                let os = c.os.map(Os::name).unwrap_or_default();
                let detail = [os, used.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                ComputerRow {
                    name: c.name.clone().into(),
                    detail: detail.into(),
                }
            })
            .collect();
        let phone = self.phone();
        phone.set_computers(ModelRc::from(Rc::new(VecModel::from(rows))));
        phone.set_page(Page::Computers);
    }

    /// A code was scanned or pasted.
    fn use_link(&mut self, text: &str) {
        match text.parse::<PairingLink>() {
            Ok(link) => {
                self.host.stop_scanner();
                let fingerprint = Computer::from_link(&link).fingerprint;
                let known = self.saved.get(&fingerprint).is_some();
                let id = self.saved.remember(&link);
                self.unconfirmed = (!known).then(|| id.clone());
                self.pending_pair = Some((link.offer, link.secret));
                self.phone().set_notice(SharedString::new());
                self.connect(&id);
            }
            Err(e) => {
                log::info!("not a pairing link: {e}");
                self.phone().set_notice(t!("phone-not-a-code").into());
            }
        }
    }

    // ── The remote ──────────────────────────────────────────────────

    fn connect(&mut self, id: &str) {
        let Some(computer) = self.saved.get(id).cloned() else {
            return;
        };
        let Some(fingerprint) = computer.fingerprint_bytes() else {
            return;
        };
        self.current = Some(id.to_string());
        self.os = computer.os.unwrap_or(Os::Other);
        self.controller.sink().connect(Target {
            fingerprint,
            addresses: computer.addresses.clone(),
            port: computer.port,
            pair: self.pending_pair,
        });
        let phone = self.phone();
        phone.set_computer_name(computer.name.into());
        phone.set_link(Link::Connecting);
        phone.set_paused(false);
        phone.set_page(Page::Remote);
        self.host.keep_awake(true);
        self.show_strip();
    }

    fn leave_remote(&mut self) {
        self.controller.release_all();
        self.controller.sink().disconnect();
        self.tick_timer.stop();
        self.repeat_timer.stop();
        self.hold_timer.stop();
        self.show_echo();
        self.host.keep_awake(false);
        let phone = self.phone();
        phone.set_settings_open(false);
        self.close_editor();
        // A scan that never got through leaves nothing behind.
        if let Some(id) = self.unconfirmed.take() {
            self.saved.remove(&id);
        }
    }

    fn on_session(&mut self, event: SessionEvent) {
        let name = self.computer_name();
        // A handle of its own: `self` changes below while it is in use.
        let ui = self.ui.clone_strong();
        let phone = ui.global::<Phone>();
        match event {
            SessionEvent::Welcome(welcome) => {
                self.pending_pair = None;
                self.unconfirmed = None;
                self.os = welcome.computer.os;
                if let Some(id) = self.current.clone() {
                    self.saved.used(&id, welcome.computer.os, unix_now());
                }
                self.controller.connected();
                phone.set_link(Link::Connected);
                phone.set_paused(welcome.input_paused);
                phone.set_notice(SharedString::new());
                self.show_strip();
            }
            SessionEvent::Paused(paused) => phone.set_paused(paused),
            SessionEvent::Reconnecting => phone.set_link(Link::Reconnecting),
            SessionEvent::Refused(refusal) => {
                let why = match refusal {
                    Refusal::Unpaired => t!("phone-unpaired", "name" => name),
                    Refusal::PairingExpired => t!("phone-code-expired"),
                    Refusal::PairingUsed => t!("phone-code-used"),
                    Refusal::BadProof => t!("phone-bad-proof"),
                    Refusal::Full => t!("phone-full", "name" => name),
                    Refusal::Outdated => t!("phone-outdated"),
                };
                self.fail(why);
            }
            SessionEvent::Kicked(reason) => {
                let why = match reason {
                    KickReason::Disconnected => t!("phone-disconnected", "name" => name),
                    KickReason::Forgotten => t!("phone-forgotten", "name" => name),
                };
                self.fail(why);
            }
            SessionEvent::Unreachable => self.fail(t!("phone-unreachable", "name" => name)),
            SessionEvent::IdentityChanged => self.fail(t!("phone-identity-changed")),
            SessionEvent::Outdated => self.fail(t!("phone-outdated")),
        }
    }

    fn fail(&mut self, why: String) {
        self.controller.release_all();
        self.show_echo();
        let phone = self.phone();
        phone.set_failure(why.into());
        phone.set_link(Link::Failed);
    }

    /// After any touch or key: play haptics, keep ticking while needed,
    /// and show the modifiers as they are now.
    fn after_input(&mut self) {
        for haptic in self.controller.take_haptics() {
            self.host.haptic(haptic);
        }
        if self.controller.needs_ticks() && !self.tick_timer.running() {
            self.tick_timer.start(TimerMode::Repeated, TICK, || {
                with_app(|app| {
                    app.controller.tick(Instant::now());
                    for haptic in app.controller.take_haptics() {
                        app.host.haptic(haptic);
                    }
                    if !app.controller.needs_ticks() {
                        app.tick_timer.stop();
                    }
                    app.show_modifiers();
                });
            });
        }
        self.show_modifiers();
        self.show_echo();
    }

    /// Show what was typed, when it changed, and hide it a while after
    /// the last change.
    fn show_echo(&mut self) {
        let version = self.controller.echo_version();
        if version == self.echo_shown {
            return;
        }
        self.echo_shown = version;
        let text = self.controller.echo();
        let phone = self.phone();
        if text.is_empty() {
            // The old text stays while the label fades.
            phone.set_echo_shown(false);
            self.echo_timer.stop();
            return;
        }
        phone.set_echo_text(text.into());
        phone.set_echo_shown(true);
        self.echo_timer.start(TimerMode::SingleShot, ECHO_FOR, || {
            with_app(|app| {
                app.controller.clear_echo();
                app.show_echo();
            });
        });
    }

    // ── The strip ───────────────────────────────────────────────────

    fn custom(&self) -> Vec<Press> {
        self.computer()
            .map(|c| c.custom.clone())
            .unwrap_or_default()
    }

    fn show_strip(&mut self) {
        self.strip_keys = strip::page_keys(self.strip_page, &self.custom(), self.os);
        let caps: Vec<KeyCap> = self
            .strip_keys
            .iter()
            .map(|k| KeyCap {
                dim: k.glyph == Glyph::Add,
                ..key_cap(k)
            })
            .collect();
        self.phone()
            .set_keys(ModelRc::from(Rc::new(VecModel::from(caps))));
        // The labels follow the computer's OS: build them afresh.
        self.mods_shown.clear();
        self.show_modifiers();
    }

    /// Show the modifiers' levels, when they changed: this runs after
    /// every touch, so it compares before it builds anything.
    fn show_modifiers(&mut self) {
        let keys = strip::modifier_keys(self.os);
        let levels: Vec<strip::Level> = keys
            .iter()
            .map(|m| self.controller.modifier_level(m.mods))
            .collect();
        if levels == self.mods_shown {
            return;
        }
        let mods: Vec<ModKey> = keys
            .into_iter()
            .zip(&levels)
            .map(|(m, level)| ModKey {
                label: m.label.into(),
                glyph: glyph_number(m.glyph),
                level: match level {
                    strip::Level::Off => 0,
                    strip::Level::Once => 1,
                    strip::Level::Locked => 2,
                },
            })
            .collect();
        self.mods_shown = levels;
        self.phone()
            .set_modifiers(ModelRc::from(Rc::new(VecModel::from(mods))));
    }

    fn key(&mut self, i: usize, down: bool) {
        let Some(key) = self.strip_keys.get(i).cloned() else {
            return;
        };
        if self.strip_page == StripPage::Custom {
            self.custom_key(i, down);
            return;
        }
        self.press_key(&key, down);
    }

    /// A strip key down or up; a key that repeats starts repeating
    /// after a pause, like a held key.
    fn press_key(&mut self, key: &StripKey, down: bool) {
        self.controller.press(key.press, down);
        self.repeat_timer.stop();
        if down && key.repeats {
            let press = key.press;
            self.repeat_timer
                .start(TimerMode::SingleShot, REPEAT_DELAY, move || {
                    with_app(|app| {
                        app.repeat_timer
                            .start(TimerMode::Repeated, REPEAT_EVERY, move || {
                                with_app(|app| {
                                    app.controller.press(press, true);
                                    app.show_echo();
                                });
                            });
                    });
                });
        }
        self.after_input();
    }

    /// A custom button sends on release; held long, it opens the
    /// editor. The add button after them opens it for a new one.
    fn custom_key(&mut self, slot: usize, down: bool) {
        let custom = self.custom();
        let Some(press) = custom.get(slot).copied() else {
            if !down {
                self.open_editor(None);
            }
            return;
        };
        if down {
            self.hold_timer
                .start(TimerMode::SingleShot, CUSTOM_HOLD, move || {
                    with_app(|app| app.open_editor(Some(slot)));
                });
            return;
        }
        let held_long = !self.hold_timer.running();
        self.hold_timer.stop();
        if held_long {
            return; // the editor is open
        }
        self.controller.press(press, true);
        self.controller.press(press, false);
        self.after_input();
    }

    // ── The custom button editor ────────────────────────────────────

    fn open_editor(&mut self, slot: Option<usize>) {
        let (mods, key) = slot
            .and_then(|i| self.custom().get(i).copied())
            .map_or((Mods::NONE, None), strip::split);
        let choices = strip::choices();
        let caps: Vec<KeyCap> = choices.iter().map(key_cap).collect();
        self.editor = Some(Editor {
            slot,
            mods,
            key,
            choices,
        });
        let phone = self.phone();
        phone.set_picker_keys(ModelRc::from(Rc::new(VecModel::from(caps))));
        phone.set_picker_editing(slot.is_some());
        phone.set_picker_typed(SharedString::new());
        self.show_editor();
        self.phone().set_picker_open(true);
        if slot.is_some() {
            self.host.haptic(remote_core::Haptic::Medium);
        }
    }

    fn show_editor(&self) {
        let Some(editor) = &self.editor else {
            return;
        };
        let mods: Vec<ModKey> = strip::combo_modifiers(self.os)
            .into_iter()
            .map(|m| ModKey {
                label: m.label.into(),
                glyph: 0,
                level: if editor.mods.contains(m.mods) { 2 } else { 0 },
            })
            .collect();
        let combo = editor
            .key
            .map(|key| strip::combo_label(editor.mods, key, self.os))
            .unwrap_or_default();
        let selected = editor
            .key
            .and_then(|key| match key {
                ChordKey::Hid(usage) => editor
                    .choices
                    .iter()
                    .position(|k| k.press == Press::Key(usage)),
                ChordKey::Char(_) => None,
            })
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1);
        let phone = self.phone();
        phone.set_picker_mods(ModelRc::from(Rc::new(VecModel::from(mods))));
        phone.set_picker_combo(combo.into());
        phone.set_picker_selected(selected);
    }

    fn editor_mod(&mut self, i: usize) {
        let os = self.os;
        if let Some(editor) = &mut self.editor
            && let Some(m) = strip::combo_modifiers(os).get(i)
        {
            editor.mods = if editor.mods.contains(m.mods) {
                editor.mods.without(m.mods)
            } else {
                editor.mods.with(m.mods)
            };
        }
        self.host.haptic(remote_core::Haptic::Selection);
        self.show_editor();
    }

    /// The keyboard typed in the key field: its last character is the
    /// key. Letters are kept small: Shift is a modifier of its own.
    fn editor_typed(&mut self, text: &str) {
        let Some(c) = text.chars().last() else {
            return;
        };
        if let Some(editor) = &mut self.editor {
            editor.key = Some(match c {
                ' ' => ChordKey::Hid(protocol::keys::SPACE),
                c => ChordKey::Char(c.to_lowercase().next().unwrap_or(c)),
            });
        }
        self.phone().set_picker_typed(SharedString::new());
        self.show_editor();
    }

    /// A picked key becomes the shortcut's key; a picked shortcut or
    /// media key is the button as it is.
    fn editor_pick(&mut self, i: usize) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(press) = editor.choices.get(i).map(|k| k.press) else {
            return;
        };
        match press {
            Press::Key(usage) => {
                editor.key = Some(ChordKey::Hid(usage));
                self.show_editor();
            }
            Press::Action(_) | Press::Chord(..) => self.store_custom(Some(press)),
        }
    }

    fn editor_save(&mut self) {
        let press = self
            .editor
            .as_ref()
            .and_then(|e| e.key.map(|key| strip::combo(e.mods, key)));
        if press.is_some() {
            self.store_custom(press);
        }
    }

    fn editor_remove(&mut self) {
        self.store_custom(None);
    }

    fn close_editor(&mut self) {
        self.editor = None;
        self.phone().set_picker_open(false);
    }

    /// Put `press` in the edited button, or remove it (`None`); a new
    /// button goes last.
    fn store_custom(&mut self, press: Option<Press>) {
        let slot = self.editor.as_ref().and_then(|e| e.slot);
        if let Some(id) = self.current.clone()
            && let Some(computer) = self.saved.get_mut(&id)
        {
            match (slot, press) {
                (Some(i), Some(press)) if i < computer.custom.len() => computer.custom[i] = press,
                (Some(i), None) if i < computer.custom.len() => {
                    computer.custom.remove(i);
                }
                (None, Some(press)) if computer.custom.len() < strip::MAX_CUSTOM => {
                    computer.custom.push(press);
                }
                _ => {}
            }
            self.saved.save();
        }
        self.close_editor();
        self.show_strip();
    }

    fn read_settings(&mut self) {
        let ui = self.ui.clone_strong();
        let phone = ui.global::<Phone>();
        let settings = &mut self.saved.settings;
        settings.pointer_speed = phone.get_pointer_speed();
        settings.natural_scroll = phone.get_natural_scroll();
        settings.vibration = phone.get_vibration();
        settings.show_clicks = phone.get_show_clicks();
        settings.show_scroll_strip = phone.get_show_scroll_strip();
        settings.show_keys = phone.get_show_keys();
        self.controller.speed = settings.pointer_speed;
        self.controller.vibration = settings.vibration;
        self.controller.set_natural_scroll(settings.natural_scroll);
        self.saved.save();
    }
}

/// Draw the interface in `base`'s shades, and mark which colour of
/// the settings' row it is (-1: the person's own).
fn show_accent(ui: &RemoteWindow, base: Rgb) {
    let family = Family::of(base);
    let theme = ui.global::<Theme>();
    theme.set_highlight(colour(family.highlight));
    theme.set_highlight_pressed(colour(family.pressed));
    theme.set_highlight_text(colour(family.text));
    theme.set_highlight_top(colour(family.face_top));
    theme.set_highlight_bottom(colour(family.face_bottom));
    theme.set_highlight_pressed_top(colour(family.pressed_top));
    theme.set_header_top(colour(family.header_top));
    let index = accent::PRESETS.iter().position(|&p| p == base);
    ui.global::<Phone>()
        .set_accent_index(index.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
}

fn colour(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.0, c.1, c.2)
}

/// A key as the strip draws it.
fn key_cap(key: &StripKey) -> KeyCap {
    KeyCap {
        label: key.label.clone().into(),
        glyph: glyph_number(key.glyph),
        dim: false,
    }
}

/// The custom button being made or changed.
struct Editor {
    /// Which button; `None` adds one.
    slot: Option<usize>,
    mods: Mods,
    key: Option<ChordKey>,
    /// What the list offers, in its order.
    choices: Vec<StripKey>,
}

/// The glyph's number in keys.slint.
/// A list index from Slint.
fn index(i: i32) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}

fn glyph_number(glyph: Glyph) -> i32 {
    match glyph {
        Glyph::Text => 0,
        Glyph::Left => 1,
        Glyph::Right => 2,
        Glyph::Up => 3,
        Glyph::Down => 4,
        Glyph::Enter => 5,
        Glyph::Backspace => 6,
        Glyph::Previous => 7,
        Glyph::PlayPause => 8,
        Glyph::Next => 9,
        Glyph::VolumeDown => 10,
        Glyph::VolumeUp => 11,
        Glyph::Mute => 12,
        Glyph::Command => 13,
        Glyph::Option => 14,
        Glyph::Add => 15,
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
