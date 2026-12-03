//! Keeps the app clear of the status bar, the notch and the home
//! indicator (baucord IOS-SPEC.md §14 D34, D39, D46).
//!
//! Slint reads the window's safe area when winit reports a resize, and
//! winit reports one from its view's `layoutSubviews`. Two things went
//! wrong with that alone:
//!
//! - After a rotation the simulator kept the portrait insets in
//!   landscape — 62 pt at the top and 34 at the bottom, none at the
//!   sides: the content under the Dynamic Island. The layout evidently runs
//!   before `UIKit` has given the window its new safe area, and nothing
//!   asks again (D34).
//! - On an iPhone SE the main page started right under the status bar:
//!   whatever Slint had, its top inset was 0 where `UIKit`'s is 20 pt
//!   (D39). Except that on the user's SE `UIKit` said 0 as well ("safe
//!   area: top 0 …" in the log, the status bar plainly on screen): a
//!   window on a phone without a notch need not count the status bar
//!   in its safe area. So the top is also at least the status bar's
//!   height while the scene shows one (`UIStatusBarManager`) — D46.
//!
//! So a probe — an empty, non-interactive view behind winit's, as large
//! as the window — is told `safeAreaInsetsDidChange` whenever the
//! window's safe area changes. It then does two things: asks winit's
//! view to lay out again (winit re-sends the resize and Slint re-reads
//! its insets), and hands `UIKit`'s own numbers to the app, which keeps
//! its pages clear of the larger of the two (`Phone.host-inset-*`).
//! The probe also reports from `layoutSubviews` — it is resized with
//! the window, so a rotation reaches it even when the safe area stays
//! put and only the status bar came or went. The numbers go to the log
//! once per change: "safe area: top 20 … (status bar 20)".
//!
//! On iOS 26 and later the numbers read during a turn can still be the
//! old orientation's, and nothing reports again when `UIKit` catches up:
//! on its side the status bar's clock and battery then sat on the title
//! bar and the pad. So every layout also asks again once the turn has
//! settled (`SETTLE`, then once more), and a late change still arrives.
//!
//! That was not the whole story on the user's iPhone SE: on its side
//! `UIKit` reports no status bar at all — hidden, or no height — while
//! it plainly draws one (the app asks for the status bar everywhere,
//! `UIViewControllerBasedStatusBarAppearance` off, where an iPhone
//! would normally hide it on its side). A phone with no insets at the
//! sides in landscape is a home-button iPhone, whose status bar is
//! drawn the same height on its side as upright: so there the top keeps
//! the status bar's height as last measured upright (20 pt on those
//! phones, the default if the app started on its side) — D51. Phones
//! with a notch or an island have side insets on their side and keep
//! `UIKit`'s numbers.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly, Message};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use objc2_ui_kit::{
    UIResponder, UIView, UIViewAutoresizing, UIWindow, UIWindowDidBecomeKeyNotification,
};

define_class!(
    // SAFETY: UIView may be subclassed; this one only overrides
    // `safeAreaInsetsDidChange` and `layoutSubviews`, calling UIView's
    // first, and has no `Drop`.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct SafeAreaProbe;

    impl SafeAreaProbe {
        #[unsafe(method(safeAreaInsetsDidChange))]
        fn safe_area_insets_did_change(&self) {
            // SAFETY: UIView's own implementation, as the docs ask.
            let _: () = unsafe { msg_send![super(self), safeAreaInsetsDidChange] };
            let window = self.window();
            relayout(window.as_deref());
            report(window.as_deref());
            report_once_settled();
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            // SAFETY: UIView's own implementation, as the docs ask.
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };
            // Only the report: a changed number reaches Slint through
            // the app's own insets, and winit's view lays itself out
            // on the same pass.
            report(self.window().as_deref());
            report_once_settled();
        }
    }
);

/// Ask winit's view (the window's root view) for a layout pass, which
/// makes winit send `Resized` and Slint re-read the safe area.
fn relayout(window: Option<&UIWindow>) {
    if let Some(view) = window
        .and_then(UIWindow::rootViewController)
        .and_then(|controller| controller.view())
    {
        view.setNeedsLayout();
    }
}

thread_local! {
    /// The probe is added to the first window that becomes key —
    /// winit's, the app's only one.
    static PROBED: Cell<bool> = const { Cell::new(false) };
    /// The safe area last reported (pt: top, left, bottom, right, as
    /// bits: compared for change, never for closeness).
    static REPORTED: Cell<Option<[u64; 4]>> = const { Cell::new(None) };
    /// The status bar's height the last time `UIKit` reported one.
    static STATUS_BAR: Cell<f64> = const { Cell::new(HOME_BUTTON_STATUS_BAR) };
    /// Restarted by every layout: fires once the turn has settled.
    static SETTLE: slint::Timer = slint::Timer::default();
    /// winit's window, for the camera preview to sit in (scanner.rs).
    static WINDOW: RefCell<Option<Retained<UIWindow>>> = const { RefCell::new(None) };
}

/// The app's window, once `UIKit` has made it key.
pub fn window() -> Option<Retained<UIWindow>> {
    WINDOW.with_borrow(Clone::clone)
}

/// Report again once layouts stop, and once more a little later:
/// `UIKit` can hand out the old orientation's numbers mid-turn (and the
/// status bar can come back after the turn's last layout). Unchanged
/// numbers stop at `report`'s check, so the extra asks cost nothing.
fn report_once_settled() {
    SETTLE.with(|settle| {
        settle.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(300),
            || {
                report(window().as_deref());
                slint::Timer::single_shot(Duration::from_millis(700), || {
                    report(window().as_deref());
                });
            },
        );
    });
}

/// A home-button iPhone's status bar, in points, in either orientation.
const HOME_BUTTON_STATUS_BAR: f64 = 20.0;

/// The status bar's height while the window's scene shows one, else 0.
fn status_bar_height(window: &UIWindow) -> f64 {
    window
        .windowScene()
        .and_then(|scene| scene.statusBarManager())
        .filter(|bar| !bar.isStatusBarHidden())
        .map_or(0.0, |bar| bar.statusBarFrame().size.height)
}

/// Hand the window's safe area to the app (and the log) when it
/// changed: `UIKit`'s, with the top raised to the status bar.
fn report(window: Option<&UIWindow>) {
    let Some(window) = window else {
        return;
    };
    let insets = window.safeAreaInsets();
    let measured = status_bar_height(window);
    if measured > 0.0 {
        STATUS_BAR.set(measured);
    }
    let size = window.bounds().size;
    // On its side with nothing at the sides: a home-button iPhone,
    // which draws its status bar even when `UIKit` says there is none.
    let home_button_on_its_side =
        size.width > size.height && insets.left <= 0.0 && insets.right <= 0.0;
    let status_bar = if measured <= 0.0 && home_button_on_its_side {
        STATUS_BAR.get()
    } else {
        measured
    };
    let edges = [
        insets.top.max(status_bar),
        insets.left,
        insets.bottom,
        insets.right,
    ];
    let bits = edges.map(f64::to_bits);
    if REPORTED.replace(Some(bits)) == Some(bits) {
        return;
    }
    log::info!(
        "safe area: top {} left {} bottom {} right {} pt (status bar {status_bar}, UIKit says {measured}, UIKit top {})",
        edges[0],
        edges[1],
        edges[2],
        edges[3],
        insets.top
    );
    // Points are Slint's logical pixels (its scale factor is the
    // screen's).
    remote_ui::set_insets(
        edges[0] as f32,
        edges[1] as f32,
        edges[2] as f32,
        edges[3] as f32,
    );
}

fn add_probe(window: &UIWindow, mtm: MainThreadMarker) {
    if PROBED.replace(true) {
        return;
    }
    WINDOW.set(Some(window.retain()));
    let this = SafeAreaProbe::alloc(mtm).set_ivars(());
    // SAFETY: UIView's designated initialiser.
    let probe: Retained<SafeAreaProbe> =
        unsafe { msg_send![super(this), initWithFrame: window.bounds()] };
    probe.setUserInteractionEnabled(false);
    probe.setAutoresizingMask(
        UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
    );
    // Behind winit's view: covered, never drawn over the app.
    window.insertSubview_atIndex(&probe, 0);
    log::debug!("safe-area probe installed");
    // The window keeps the probe; and if the app started rotated, the
    // insets Slint has may already be stale.
    relayout(Some(window));
    report(Some(window));
}

/// Watch for winit's window; install before `remote_ui::run`.
pub fn install() {
    let center = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(|note: NonNull<NSNotification>| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        // SAFETY: a valid notification for the block's duration.
        let note = unsafe { note.as_ref() };
        if let Some(window) = note.object().and_then(|o| o.downcast::<UIWindow>().ok()) {
            add_probe(&window, mtm);
        }
    });
    // SAFETY: the name is an immutable UIKit static; the block is
    // `'static` and runs on the main queue.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(UIWindowDidBecomeKeyNotification),
            None,
            Some(&queue),
            &block,
        )
    };
    // Wanted for the whole process (one window, one probe).
    std::mem::forget(token);
}
