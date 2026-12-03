//! Two fingers on the touchpad, as on a laptop's: they scroll, up and
//! down and sideways, with the same flick as the scroll strip; tapped
//! together, they right-click.
//!
//! Slint's touch areas see one finger, so the host passes every raw
//! touch here as well. Two fingers take over only when the first is
//! already on the pad (the controller says so). From then until every
//! finger has lifted, the pad's one-finger gestures are off: the
//! second finger must not end in a click, and the finger left behind
//! must not move the pointer.
//!
//! Pure: times come in with every call.

use std::time::{Duration, Instant};

use crate::scroll::{Scrolled, Strip};

/// Two fingers down and up within this, and still, are a tap…
pub const TAP_MAX: Duration = Duration::from_millis(250);
/// …moving less than this, in points. Past it, they scroll.
pub const SLOP: f32 = 8.0;

/// A raw touch's phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A finger went down.
    Down,
    /// It moved.
    Moved,
    /// It lifted.
    Up,
    /// The system took it away.
    Cancelled,
}

/// What two fingers did on one call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Out {
    /// Two fingers took over: end any one-finger gesture.
    Began,
    /// Scroll by this many notches; positive moves the view right and
    /// down.
    Scroll {
        /// Sideways.
        x: f32,
        /// Up and down.
        y: f32,
    },
    /// A two-finger tap.
    RightClick,
}

#[derive(Debug, Clone, Copy)]
struct Touch {
    id: u64,
    x: f32,
    y: f32,
}

/// The fingers on the screen, and two of them on the pad.
#[derive(Debug, Default)]
pub struct TwoFingers {
    touches: Vec<Touch>,
    /// Two fingers have the pad until every finger lifts.
    engaged: bool,
    /// When they took over, and where their middle was then.
    start: Option<(Instant, f32, f32)>,
    /// They moved past the slop: scrolling, not a tap.
    scrolling: bool,
    /// One of the two lifted: what is left is ignored.
    finished: bool,
    x: Strip,
    y: Strip,
}

impl TwoFingers {
    /// Scroll with the fingers (natural) or against them.
    pub fn set_natural(&mut self, natural: bool) {
        self.x.natural = natural;
        self.y.natural = natural;
    }

    /// Whether two fingers have the pad: the one-finger gestures wait
    /// until every finger has lifted.
    #[must_use]
    pub fn engaged(&self) -> bool {
        self.engaged
    }

    /// Whether a flick is running.
    #[must_use]
    pub fn flinging(&self) -> bool {
        self.x.flinging() || self.y.flinging()
    }

    /// A raw touch, in points. `pad_touched`: the first finger is on
    /// the pad right now.
    pub fn touch(
        &mut self,
        now: Instant,
        id: u64,
        x: f32,
        y: f32,
        phase: Phase,
        pad_touched: bool,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        match phase {
            Phase::Down => {
                self.touches.retain(|t| t.id != id);
                self.touches.push(Touch { id, x, y });
                if self.touches.len() == 2 && pad_touched && !self.engaged {
                    self.begin(now);
                    out.push(Out::Began);
                }
            }
            Phase::Moved => {
                if let Some(t) = self.touches.iter_mut().find(|t| t.id == id) {
                    t.x = x;
                    t.y = y;
                }
                if let Some(scroll) = self.moved(now) {
                    out.push(scroll);
                }
            }
            Phase::Up | Phase::Cancelled => {
                let was_pair = self.engaged && !self.finished && self.is_pair(id);
                self.touches.retain(|t| t.id != id);
                if was_pair {
                    self.finished = true;
                    if self.scrolling {
                        self.x.up(now);
                        self.y.up(now);
                    } else if phase == Phase::Up
                        && self
                            .start
                            .is_some_and(|(at, _, _)| now.saturating_duration_since(at) <= TAP_MAX)
                    {
                        out.push(Out::RightClick);
                    }
                }
                if self.touches.is_empty() {
                    self.engaged = false;
                    self.finished = false;
                    self.scrolling = false;
                    self.start = None;
                }
            }
        }
        out
    }

    /// Time passed: a flick scrolls on.
    pub fn tick(&mut self, now: Instant) -> Option<Out> {
        let x = self.x.tick(now);
        let y = self.y.tick(now);
        scroll_of(x, y)
    }

    fn begin(&mut self, now: Instant) {
        let (cx, cy) = self.middle();
        self.engaged = true;
        self.finished = false;
        self.scrolling = false;
        self.start = Some((now, cx, cy));
        // A touch stops any flick, like on the strip.
        self.x.down(now, cx);
        self.y.down(now, cy);
    }

    fn moved(&mut self, now: Instant) -> Option<Out> {
        if !self.engaged || self.finished || self.touches.len() < 2 {
            return None;
        }
        let (cx, cy) = self.middle();
        if !self.scrolling {
            let (_, sx, sy) = self.start?;
            if (cx - sx).hypot(cy - sy) <= SLOP {
                return None;
            }
            // Scrolling starts here, without the slop's jump.
            self.scrolling = true;
            self.x.down(now, cx);
            self.y.down(now, cy);
            return None;
        }
        let x = self.x.moved(now, cx);
        let y = self.y.moved(now, cy);
        scroll_of(x, y)
    }

    /// The middle of the first two fingers.
    fn middle(&self) -> (f32, f32) {
        match self.touches.as_slice() {
            [a, b, ..] => (f32::midpoint(a.x, b.x), f32::midpoint(a.y, b.y)),
            [a] => (a.x, a.y),
            [] => (0.0, 0.0),
        }
    }

    fn is_pair(&self, id: u64) -> bool {
        self.touches.iter().take(2).any(|t| t.id == id)
    }
}

fn scroll_of(x: Scrolled, y: Scrolled) -> Option<Out> {
    (x.notches != 0.0 || y.notches != 0.0).then_some(Out::Scroll {
        x: x.notches,
        y: y.notches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_second_finger_on_the_pad_takes_over() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 100.0, Phase::Down, false);
        let out = f.touch(at(t, 20), 2, 160.0, 100.0, Phase::Down, true);
        assert_eq!(out, [Out::Began]);
    }

    #[test]
    fn a_second_finger_elsewhere_does_nothing() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 100.0, Phase::Down, false);
        let out = f.touch(at(t, 20), 2, 160.0, 100.0, Phase::Down, false);
        assert!(out.is_empty() && !f.engaged(), "{out:?}");
    }

    #[test]
    fn two_fingers_tapped_together_right_click() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 100.0, Phase::Down, true);
        f.touch(at(t, 10), 2, 160.0, 100.0, Phase::Down, true);
        let out = f.touch(at(t, 120), 1, 100.0, 100.0, Phase::Up, true);
        assert_eq!(out, [Out::RightClick]);
    }

    #[test]
    fn the_finger_left_behind_does_not_click_again() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 100.0, Phase::Down, true);
        f.touch(at(t, 10), 2, 160.0, 100.0, Phase::Down, true);
        f.touch(at(t, 120), 1, 100.0, 100.0, Phase::Up, true);
        let out = f.touch(at(t, 150), 2, 160.0, 100.0, Phase::Up, true);
        assert!(out.is_empty(), "{out:?}");
        assert!(!f.engaged(), "free again once every finger is up");
    }

    #[test]
    fn two_fingers_moving_up_scroll_the_view_down() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 300.0, Phase::Down, true);
        f.touch(at(t, 10), 2, 160.0, 300.0, Phase::Down, true);
        let mut down = 0.0;
        for i in 1..=10_u16 {
            let y = 300.0 - 10.0 * f32::from(i);
            let ms = 10 + 16 * u64::from(i);
            let mut outs = f.touch(at(t, ms), 1, 100.0, y, Phase::Moved, true);
            outs.extend(f.touch(at(t, ms + 2), 2, 160.0, y, Phase::Moved, true));
            for out in outs {
                if let Out::Scroll { y, .. } = out {
                    down += y;
                }
            }
        }
        assert!(down > 2.0, "natural: fingers up, view down: {down}");
    }

    #[test]
    fn a_scroll_is_not_a_tap() {
        let mut f = TwoFingers::default();
        let t = Instant::now();
        f.touch(t, 1, 100.0, 300.0, Phase::Down, true);
        f.touch(at(t, 10), 2, 160.0, 300.0, Phase::Down, true);
        f.touch(at(t, 40), 1, 100.0, 250.0, Phase::Moved, true);
        f.touch(at(t, 42), 2, 160.0, 250.0, Phase::Moved, true);
        let out = f.touch(at(t, 100), 1, 100.0, 250.0, Phase::Up, true);
        assert!(!out.contains(&Out::RightClick), "{out:?}");
    }
}
