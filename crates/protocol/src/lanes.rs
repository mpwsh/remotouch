//! The two carriers (SPEC.md §4.2).
//!
//! | lane      | carrier                         | reliability       |
//! |-----------|---------------------------------|-------------------|
//! | `Control` | one bidi stream, client-opened  | reliable, ordered |
//! | `Motion`  | DATAGRAM frames                 | unreliable        |
//!
//! Anything whose loss would leave the computer in a wrong state (a key
//! up, a button up) goes on `Control`. Pointer and scroll movement go
//! on `Motion`, as running totals ([`crate::Motion`]), so a lost packet
//! never stalls the cursor behind a retransmission.
//!
//! The stream begins with one tag byte and every datagram is prefixed
//! with it, so a later lane can be told apart without a version change.

/// Application lanes. The discriminant is the on-wire tag byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lane {
    /// Hello/Welcome, keys, text, buttons: reliable and ordered.
    Control = 0,
    /// Pointer and scroll totals: one datagram each.
    Motion = 1,
}

impl Lane {
    /// The tag byte that prefixes the stream and every datagram.
    #[must_use]
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// Parse a tag byte.
    #[must_use]
    pub const fn from_tag(tag: u8) -> Option<Lane> {
        match tag {
            0 => Some(Lane::Control),
            1 => Some(Lane::Motion),
            _ => None,
        }
    }

    /// Largest frame (Control) or datagram payload (Motion) the receiver
    /// accepts, without the tag byte. More is a protocol violation.
    #[must_use]
    pub const fn max_frame_bytes(self) -> usize {
        match self {
            Lane::Control => crate::MAX_CONTROL_MESSAGE_BYTES,
            Lane::Motion => MOTION_DATAGRAM_BUDGET,
        }
    }

    /// The lane's name in logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Lane::Control => "control",
            Lane::Motion => "motion",
        }
    }
}

impl std::fmt::Display for Lane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Largest Motion payload: a `Motion` is at most 25 bytes encoded
/// (five varints); the budget leaves room for fields appended later.
pub const MOTION_DATAGRAM_BUDGET: usize = 64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_roundtrip_for_every_lane() {
        for lane in [Lane::Control, Lane::Motion] {
            assert_eq!(Lane::from_tag(lane.tag()), Some(lane));
        }
    }

    #[test]
    fn an_unknown_tag_is_rejected() {
        assert_eq!(Lane::from_tag(2), None);
        assert_eq!(Lane::from_tag(255), None);
    }
}
