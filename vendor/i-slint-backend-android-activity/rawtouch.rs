// remotouch addition (see VENDORED.md): every raw touch, every finger,
// for an app that recognises its own multi-finger gestures. Slint's
// core turns two fingers into pinch and rotation only; a two-finger
// pan or tap never reaches the app.

use crate::android_activity::input::{MotionAction, MotionEvent, Pointer};
use std::cell::RefCell;

/// What one finger did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawTouchPhase {
    /// It went down.
    Down,
    /// It moved.
    Moved,
    /// It lifted.
    Up,
    /// The system took it away.
    Cancelled,
}

type Listener = Box<dyn Fn(i32, f32, f32, RawTouchPhase)>;

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Hear every finger of every touch, in the window's logical
/// coordinates, before Slint handles it. Call on the UI thread; one
/// listener, a second call replaces the first.
pub fn set_raw_touch_listener(listener: impl Fn(i32, f32, f32, RawTouchPhase) + 'static) {
    LISTENER.with(|l| *l.borrow_mut() = Some(Box::new(listener)));
}

/// Pass a motion event's fingers to the listener, if there is one.
pub(crate) fn report(event: &MotionEvent<'_>, position: impl Fn(&Pointer<'_>) -> (f32, f32)) {
    LISTENER.with(|l| {
        let Ok(listener) = l.try_borrow() else { return };
        let Some(listener) = listener.as_ref() else { return };
        let one = |index: usize, phase: RawTouchPhase| {
            if let Some(p) = event.pointers().nth(index) {
                let (x, y) = position(&p);
                listener(p.pointer_id(), x, y, phase);
            }
        };
        let all = |phase: RawTouchPhase| {
            for p in event.pointers() {
                let (x, y) = position(&p);
                listener(p.pointer_id(), x, y, phase);
            }
        };
        match event.action() {
            MotionAction::Down => one(0, RawTouchPhase::Down),
            MotionAction::PointerDown => one(event.pointer_index(), RawTouchPhase::Down),
            MotionAction::Up => one(0, RawTouchPhase::Up),
            MotionAction::PointerUp => one(event.pointer_index(), RawTouchPhase::Up),
            MotionAction::Move => all(RawTouchPhase::Moved),
            MotionAction::Cancel | MotionAction::Outside => all(RawTouchPhase::Cancelled),
            _ => {}
        }
    });
}
