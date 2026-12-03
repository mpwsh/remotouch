//! The scroll strip (SPEC.md §7.3): a drag scrolls, a flick keeps
//! scrolling and slows down, a touch stops it.

use std::time::{Duration, Instant};

/// Points of drag per wheel notch.
pub const POINTS_PER_NOTCH: f32 = 24.0;
/// A flick slows by `e` every this long (iOS's normal deceleration).
const DECAY: Duration = Duration::from_millis(325);
/// Release faster than this, in points a second, and it keeps going…
const FLING_MIN: f32 = 200.0;
/// …until it slows below this.
const FLING_STOP: f32 = 30.0;

/// One finger on the strip, and the flick it may leave behind.
#[derive(Debug)]
pub struct Strip {
    /// Content follows the finger, as on a touchscreen.
    pub natural: bool,
    last: Option<(Instant, f32)>,
    /// Points a second, smoothed; positive = finger moving down.
    velocity: f32,
    fling: Option<Instant>,
    /// Notches not yet a tick of haptic feedback.
    tick_rest: f32,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            natural: true,
            last: None,
            velocity: 0.0,
            fling: None,
            tick_rest: 0.0,
        }
    }
}

/// What the strip did on a call: notches to scroll (positive moves the
/// view down), and whether a notch boundary passed (for a haptic tick).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Scrolled {
    /// Notches; positive moves the view down.
    pub notches: f32,
    /// A whole notch passed: tick.
    pub tick: bool,
}

impl Strip {
    /// A finger touched the strip at height `y` (points): any flick stops.
    pub fn down(&mut self, now: Instant, y: f32) {
        self.fling = None;
        self.velocity = 0.0;
        self.last = Some((now, y));
    }

    /// The finger moved to `y`.
    pub fn moved(&mut self, now: Instant, y: f32) -> Scrolled {
        let Some((at, last_y)) = self.last else {
            return Scrolled::default();
        };
        let dy = y - last_y;
        let dt = now.saturating_duration_since(at).as_secs_f32();
        if dt > 0.0 {
            // Smoothed: one jittery event does not decide the flick.
            self.velocity = 0.6 * (dy / dt) + 0.4 * self.velocity;
        }
        self.last = Some((now, y));
        self.scroll_by_finger(dy)
    }

    /// The finger lifted: a fast one leaves a flick.
    pub fn up(&mut self, now: Instant) {
        if let Some((at, _)) = self.last.take()
            && now.saturating_duration_since(at) < Duration::from_millis(80)
            && self.velocity.abs() >= FLING_MIN
        {
            self.fling = Some(now);
        }
    }

    /// Whether a flick is running: the host ticks only then.
    #[must_use]
    pub fn flinging(&self) -> bool {
        self.fling.is_some()
    }

    /// Time passed: a flick scrolls on and slows.
    pub fn tick(&mut self, now: Instant) -> Scrolled {
        let Some(at) = self.fling else {
            return Scrolled::default();
        };
        let dt = now.saturating_duration_since(at).as_secs_f32();
        self.fling = Some(now);
        let decayed = self.velocity * (-dt / DECAY.as_secs_f32()).exp();
        // The distance covered while slowing from one to the other.
        let travelled = (self.velocity - decayed) * DECAY.as_secs_f32();
        self.velocity = decayed;
        if decayed.abs() < FLING_STOP {
            self.fling = None;
        }
        self.scroll_by_finger(travelled)
    }

    fn scroll_by_finger(&mut self, dy: f32) -> Scrolled {
        // Natural: the finger moving up drags the content up, which
        // moves the view down.
        let sign = if self.natural { -1.0 } else { 1.0 };
        let notches = sign * dy / POINTS_PER_NOTCH;
        let before = self.tick_rest.floor();
        self.tick_rest += notches.abs();
        Scrolled {
            notches,
            tick: self.tick_rest.floor() > before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn dragging_up_moves_the_view_down_when_natural() {
        let mut s = Strip::default();
        let t = Instant::now();
        s.down(t, 100.0);
        let out = s.moved(at(t, 16), 100.0 - POINTS_PER_NOTCH);
        assert!((out.notches - 1.0).abs() < 1e-5, "{out:?}");
        assert!(out.tick);
    }

    #[test]
    fn reversed_scrolling_goes_the_other_way() {
        let mut s = Strip {
            natural: false,
            ..Strip::default()
        };
        let t = Instant::now();
        s.down(t, 100.0);
        assert!(s.moved(at(t, 16), 76.0).notches < 0.0);
    }

    #[test]
    fn a_flick_keeps_scrolling_then_stops() {
        let mut s = Strip::default();
        let t = Instant::now();
        s.down(t, 300.0);
        for i in 1..=5 {
            s.moved(at(t, 10 * i), 300.0 - 20.0 * i as f32);
        }
        s.up(at(t, 55));
        assert!(s.flinging());
        let mut total = 0.0;
        let mut ms = 55;
        while s.flinging() && ms < 5000 {
            ms += 16;
            total += s.tick(at(t, ms)).notches;
        }
        assert!(!s.flinging(), "it stops by itself");
        assert!(total > 1.0, "it went on scrolling: {total}");
    }

    #[test]
    fn a_slow_release_does_not_fling() {
        let mut s = Strip::default();
        let t = Instant::now();
        s.down(t, 100.0);
        s.moved(at(t, 100), 98.0);
        s.up(at(t, 120));
        assert!(!s.flinging());
    }

    #[test]
    fn a_touch_stops_a_flick() {
        let mut s = Strip::default();
        let t = Instant::now();
        s.down(t, 300.0);
        for i in 1..=5 {
            s.moved(at(t, 10 * i), 300.0 - 20.0 * i as f32);
        }
        s.up(at(t, 55));
        s.down(at(t, 70), 200.0);
        assert!(!s.flinging());
    }
}
