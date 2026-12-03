//! The touchpad's gestures (SPEC.md §7.2), from one finger's touches.
//!
//! | gesture                                   | result                 |
//! |-------------------------------------------|------------------------|
//! | one finger moves                          | the pointer moves      |
//! | tap (short, still)                        | left click             |
//! | two taps                                  | two clicks (a double)  |
//! | tap, then touch again and move            | drag with left held    |
//! | long press, still                         | right click            |
//!
//! Pure: times come in with every call, and a held touch needs
//! [`Gestures::tick`] for the long press.

use std::time::{Duration, Instant};

/// A tap is shorter than this…
pub const TAP_MAX: Duration = Duration::from_millis(180);
/// …and moves less than this, in points.
pub const SLOP: f32 = 6.0;
/// A touch this soon after a tap can start a drag.
pub const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(300);
/// A still touch this long is a right click.
pub const LONG_PRESS: Duration = Duration::from_millis(500);

/// What a touch did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    /// The finger moved this far, in points, over `dt`.
    Move {
        /// Rightward, points.
        dx: f32,
        /// Downward, points.
        dy: f32,
        /// Time since the previous move.
        dt: Duration,
    },
    /// A left click (a tap).
    Click,
    /// A right click (a long press).
    RightClick,
    /// A drag started: press the left button.
    DragStart,
    /// The drag ended: release the left button.
    DragEnd,
}

#[derive(Debug, Clone, Copy)]
struct Touch {
    start: Instant,
    origin: (f32, f32),
    last: (f32, f32),
    last_at: Instant,
    /// The farthest the finger got from where it went down.
    reach: f32,
    /// It came right after a tap: moving makes it a drag.
    after_tap: bool,
    dragging: bool,
    long_pressed: bool,
}

/// One finger's state machine.
#[derive(Debug, Default)]
pub struct Gestures {
    touch: Option<Touch>,
    last_tap: Option<Instant>,
}

impl Gestures {
    /// The finger went down at `(x, y)`.
    pub fn down(&mut self, now: Instant, x: f32, y: f32) -> Vec<Gesture> {
        // Read before ending any touch still open: ending one forgets it.
        let after_tap = self
            .last_tap
            .is_some_and(|t| now.saturating_duration_since(t) <= DOUBLE_TAP_WINDOW);
        let ended = self.cancel();
        self.touch = Some(Touch {
            start: now,
            origin: (x, y),
            last: (x, y),
            last_at: now,
            reach: 0.0,
            after_tap,
            dragging: false,
            long_pressed: false,
        });
        ended
    }

    /// The finger moved to `(x, y)`.
    pub fn moved(&mut self, now: Instant, x: f32, y: f32) -> Vec<Gesture> {
        let Some(touch) = self.touch.as_mut() else {
            return Vec::new();
        };
        if touch.long_pressed {
            return Vec::new();
        }
        let mut out = Vec::new();
        let (dx, dy) = (x - touch.last.0, y - touch.last.1);
        let dt = now.saturating_duration_since(touch.last_at);
        touch.last = (x, y);
        touch.last_at = now;
        touch.reach = touch
            .reach
            .max((x - touch.origin.0).hypot(y - touch.origin.1));
        if touch.after_tap && !touch.dragging && touch.reach > SLOP {
            touch.dragging = true;
            out.push(Gesture::DragStart);
        }
        if dx != 0.0 || dy != 0.0 {
            out.push(Gesture::Move { dx, dy, dt });
        }
        out
    }

    /// The finger lifted.
    pub fn up(&mut self, now: Instant) -> Vec<Gesture> {
        let Some(touch) = self.touch.take() else {
            return Vec::new();
        };
        self.last_tap = None;
        if touch.dragging {
            return vec![Gesture::DragEnd];
        }
        if touch.long_pressed {
            return Vec::new();
        }
        if now.saturating_duration_since(touch.start) <= TAP_MAX && touch.reach <= SLOP {
            self.last_tap = Some(now);
            return vec![Gesture::Click];
        }
        Vec::new()
    }

    /// The touch was taken away (the system took it, the view went).
    pub fn cancel(&mut self) -> Vec<Gesture> {
        self.last_tap = None;
        match self.touch.take() {
            Some(t) if t.dragging => vec![Gesture::DragEnd],
            _ => Vec::new(),
        }
    }

    /// Time passed with the finger down: a still touch becomes a long
    /// press. A touch right after a tap never does — holding it starts
    /// a drag when it moves.
    pub fn tick(&mut self, now: Instant) -> Vec<Gesture> {
        let Some(touch) = self.touch.as_mut() else {
            return Vec::new();
        };
        if !touch.after_tap
            && !touch.long_pressed
            && !touch.dragging
            && touch.reach <= SLOP
            && now.saturating_duration_since(touch.start) >= LONG_PRESS
        {
            touch.long_pressed = true;
            return vec![Gesture::RightClick];
        }
        Vec::new()
    }

    /// Whether a finger is down: the host ticks only then.
    #[must_use]
    pub fn touching(&self) -> bool {
        self.touch.is_some()
    }
}

/// Pointer acceleration: points of finger to pixels of pointer.
///
/// Slow movement is precise (`base` px per point); fast movement
/// covers the screen (up to `2.5 ×` that above 1500 points a second).
/// `speed` is the user's pointer speed setting, 0.5 to 2.
#[must_use]
pub fn pointer_gain(dx: f32, dy: f32, dt: Duration, speed: f32) -> f32 {
    const BASE: f32 = 1.6;
    const SLOW: f32 = 150.0;
    const FAST: f32 = 1500.0;
    const MAX_BOOST: f32 = 1.5;
    // A first move after a pause has no meaningful rate; a burst of two
    // events in the same instant neither.
    let secs = dt.as_secs_f32().max(0.004);
    let velocity = dx.hypot(dy) / secs;
    let ramp = ((velocity - SLOW) / (FAST - SLOW)).clamp(0.0, 1.0);
    BASE * speed.clamp(0.5, 2.0) * (1.0 + MAX_BOOST * ramp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_quick_still_touch_is_a_click() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 10.0, 10.0);
        g.moved(at(t, 50), 11.0, 10.0);
        assert_eq!(g.up(at(t, 100)), [Gesture::Click]);
    }

    #[test]
    fn a_slow_touch_is_not_a_click() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 10.0, 10.0);
        assert_eq!(g.up(at(t, 300)), []);
    }

    #[test]
    fn a_moving_touch_moves_and_does_not_click() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        let out = g.moved(at(t, 16), 20.0, 5.0);
        assert!(
            matches!(out[..], [Gesture::Move { dx, dy, .. }]
                if (dx - 20.0).abs() < f32::EPSILON && (dy - 5.0).abs() < f32::EPSILON),
            "{out:?}"
        );
        assert_eq!(g.up(at(t, 100)), []);
    }

    #[test]
    fn two_taps_are_two_clicks() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        assert_eq!(g.up(at(t, 80)), [Gesture::Click]);
        g.down(at(t, 150), 0.0, 0.0);
        assert_eq!(g.up(at(t, 220)), [Gesture::Click]);
    }

    #[test]
    fn tap_then_touch_and_move_drags() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        g.up(at(t, 80));
        g.down(at(t, 200), 0.0, 0.0);
        let out = g.moved(at(t, 230), 12.0, 0.0);
        assert_eq!(out[0], Gesture::DragStart, "{out:?}");
        assert_eq!(g.up(at(t, 600)), [Gesture::DragEnd]);
    }

    #[test]
    fn a_touch_long_after_a_tap_does_not_drag() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        g.up(at(t, 80));
        g.down(at(t, 900), 0.0, 0.0);
        let out = g.moved(at(t, 930), 12.0, 0.0);
        assert!(!out.contains(&Gesture::DragStart), "{out:?}");
    }

    #[test]
    fn a_long_still_press_is_a_right_click_once() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        assert_eq!(g.tick(at(t, 300)), []);
        assert_eq!(g.tick(at(t, 520)), [Gesture::RightClick]);
        assert_eq!(g.tick(at(t, 700)), []);
        assert_eq!(
            g.moved(at(t, 710), 30.0, 0.0),
            [],
            "the rest of it is ignored"
        );
        assert_eq!(g.up(at(t, 800)), [], "and it is not also a click");
    }

    #[test]
    fn a_cancelled_drag_releases_the_button() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.down(t, 0.0, 0.0);
        g.up(at(t, 80));
        g.down(at(t, 200), 0.0, 0.0);
        g.moved(at(t, 230), 12.0, 0.0);
        assert_eq!(g.cancel(), [Gesture::DragEnd]);
    }

    #[test]
    fn faster_movement_gains_more_up_to_a_cap() {
        let frame = Duration::from_millis(16);
        let slow = pointer_gain(1.0, 0.0, frame, 1.0);
        let fast = pointer_gain(20.0, 0.0, frame, 1.0);
        let faster = pointer_gain(200.0, 0.0, frame, 1.0);
        assert!(fast > slow, "{slow} {fast}");
        assert!((faster - slow * 2.5).abs() < 1e-4, "{slow} {faster}");
    }
}
