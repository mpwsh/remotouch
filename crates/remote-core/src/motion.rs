//! Running totals for the Motion lane (SPEC.md §4.3): pixels and
//! notches become wire units, fractions carry over, and every packet
//! states the totals so far.

use protocol::messages::{POINTER_UNITS_PER_PX, SCROLL_UNITS_PER_NOTCH};
use protocol::{Motion, Point};

/// The totals since the connection began.
#[derive(Debug, Default)]
pub struct Totals {
    seq: u32,
    pointer: Point,
    scroll: Point,
    /// Fractions of a unit not yet in the totals.
    pointer_rest: (f32, f32),
    scroll_rest: (f32, f32),
    /// Something changed since the last packet.
    dirty: bool,
}

impl Totals {
    /// Move the pointer by this many pixels.
    pub fn add_pointer(&mut self, dx: f32, dy: f32) {
        let units = POINTER_UNITS_PER_PX as f32;
        let (x, y) = add(&mut self.pointer_rest, dx * units, dy * units);
        if x != 0 || y != 0 {
            self.pointer.x = self.pointer.x.wrapping_add(x);
            self.pointer.y = self.pointer.y.wrapping_add(y);
            self.dirty = true;
        }
    }

    /// Scroll by this many notches.
    pub fn add_scroll(&mut self, nx: f32, ny: f32) {
        let units = SCROLL_UNITS_PER_NOTCH as f32;
        let (x, y) = add(&mut self.scroll_rest, nx * units, ny * units);
        if x != 0 || y != 0 {
            self.scroll.x = self.scroll.x.wrapping_add(x);
            self.scroll.y = self.scroll.y.wrapping_add(y);
            self.dirty = true;
        }
    }

    /// The next packet, if anything changed since the last one.
    pub fn packet(&mut self) -> Option<Motion> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.seq = self.seq.wrapping_add(1);
        Some(Motion {
            seq: self.seq,
            pointer: self.pointer,
            scroll: self.scroll,
        })
    }

    /// The pointer total now, for a click: send [`Self::packet`] first.
    #[must_use]
    pub fn pointer(&self) -> Point {
        self.pointer
    }

    /// The last packet's sequence number, for a click.
    #[must_use]
    pub fn seq(&self) -> u32 {
        self.seq
    }
}

/// Add to a remainder and take out the whole units.
fn add(rest: &mut (f32, f32), x: f32, y: f32) -> (i32, i32) {
    rest.0 += x;
    rest.1 += y;
    let whole = (rest.0.trunc() as i32, rest.1.trunc() as i32);
    rest.0 -= whole.0 as f32;
    rest.1 -= whole.1 as f32;
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_movement_adds_up_instead_of_vanishing() {
        let mut t = Totals::default();
        for _ in 0..32 {
            t.add_pointer(0.01, 0.0); // a sixth of a unit each
        }
        let packet = t.packet().expect("moved");
        assert_eq!(packet.pointer.x, 5, "32 × 0.16 units = 5.12");
    }

    #[test]
    fn no_change_sends_no_packet() {
        let mut t = Totals::default();
        assert_eq!(t.packet(), None);
        t.add_pointer(1.0, 0.0);
        assert!(t.packet().is_some());
        assert_eq!(t.packet(), None);
    }

    #[test]
    fn each_packet_has_the_next_sequence_number() {
        let mut t = Totals::default();
        t.add_scroll(0.0, 1.0);
        let first = t.packet().expect("scrolled");
        t.add_scroll(0.0, 1.0);
        let second = t.packet().expect("scrolled");
        assert_eq!((first.seq, second.seq), (1, 2));
        assert_eq!(second.scroll.y, 2 * SCROLL_UNITS_PER_NOTCH);
    }
}
