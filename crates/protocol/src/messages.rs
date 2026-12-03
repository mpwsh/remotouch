//! Every message (SPEC.md §4.4), `postcard`-encoded.
//!
//! **Append-only**: never insert, remove or reorder a field or a
//! variant. `tests::encodings_never_change` holds the bytes of a few
//! messages fixed so an accidental reorder fails the build's tests.

use serde::{Deserialize, Serialize};

/// Pointer totals count sixteenths of a pixel: slow finger movement
/// still adds up to whole pixels instead of rounding to nothing.
pub const POINTER_UNITS_PER_PX: i32 = 16;

/// Scroll totals count 1/120 of a wheel notch, as Windows' wheel delta
/// does: a phone's smooth drag maps onto it without losing precision.
pub const SCROLL_UNITS_PER_NOTCH: i32 = 120;

/// An operating system, as either side reports its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Os {
    /// macOS.
    MacOs,
    /// Windows.
    Windows,
    /// Linux (any desktop).
    Linux,
    /// iOS (iPhone).
    Ios,
    /// Android.
    Android,
    /// Anything else.
    Other,
}

impl Os {
    /// The name the OS goes by. Product names: never translated.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Os::MacOs => "macOS",
            Os::Windows => "Windows",
            Os::Linux => "Linux",
            Os::Ios => "iOS",
            Os::Android => "Android",
            Os::Other => "",
        }
    }
}

/// Who is on the other end: shown in the computer's phone list and in
/// the phone's computer list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// The name the user knows it by ("Mara's iPhone", "office-mac").
    pub name: String,
    /// The hardware model ("iPhone 15 Pro", "Pixel 8"); empty if unknown.
    pub model: String,
    /// Its operating system.
    pub os: Os,
    /// The OS version as the OS reports it ("17.5", "14").
    pub os_version: String,
    /// The remotouch version it runs.
    pub app_version: String,
}

/// Proof that a phone scanned this computer's pairing code
/// (SPEC.md §5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairProof {
    /// Which pairing offer the code carried.
    pub offer: [u8; 8],
    /// `HMAC-SHA256(secret, label ‖ exporter ‖ device key)`.
    pub mac: [u8; 32],
}

/// The phone's first message on every connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Feature bits the phone speaks.
    pub features: u64,
    /// The phone's Ed25519 device key (public).
    pub device_key: [u8; 32],
    /// The device key's signature over this connection's
    /// client-auth exporter: the phone holds the key's private half.
    pub signature: Vec<u8>,
    /// Name, model, OS and version.
    pub device: DeviceInfo,
    /// Present on the first connection after scanning a code.
    pub pair: Option<PairProof>,
}

/// Modifier keys, as a set. Logical, not per side: `META` is ⌘ on a
/// Mac, the Windows key on Windows, Super on Linux.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mods(pub u8);

impl Mods {
    /// No modifier.
    pub const NONE: Mods = Mods(0);
    /// Control.
    pub const CTRL: Mods = Mods(1);
    /// Alt, ⌥ Option on a Mac.
    pub const ALT: Mods = Mods(1 << 1);
    /// Shift.
    pub const SHIFT: Mods = Mods(1 << 2);
    /// ⌘ Command, the Windows key, Super.
    pub const META: Mods = Mods(1 << 3);

    /// Whether every modifier in `other` is in `self`.
    #[must_use]
    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no modifier is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// `self` with `other` added.
    #[must_use]
    pub const fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    /// `self` with `other` removed.
    #[must_use]
    pub const fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }
}

/// The key a chord ends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChordKey {
    /// A character: the computer finds the key that types it on its
    /// current layout, so ⌘Z is right on AZERTY too.
    Char(char),
    /// A physical key by USB HID usage ([`crate::keys`]).
    Hid(u16),
}

/// A shortcut the computer translates for its own OS (SPEC.md §6.4):
/// `Copy` is ⌘C on a Mac and Ctrl+C elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    /// Copy the selection.
    Copy,
    /// Cut the selection.
    Cut,
    /// Paste.
    Paste,
    /// Undo.
    Undo,
    /// Redo.
    Redo,
    /// Select all.
    SelectAll,
    /// Find.
    Find,
    /// Switch to the previous app.
    SwitchApp,
    /// A new tab.
    NewTab,
    /// Close the tab.
    CloseTab,
    /// Show the desktop.
    ShowDesktop,
    /// Play or pause media.
    PlayPause,
    /// Next track.
    NextTrack,
    /// Previous track.
    PrevTrack,
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Mute or unmute.
    Mute,
}

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The middle button.
    Middle,
}

/// A point in running-total units ([`POINTER_UNITS_PER_PX`] or
/// [`SCROLL_UNITS_PER_NOTCH`]). Totals wrap: compare them with
/// `wrapping_sub`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// Rightward.
    pub x: i32,
    /// Downward.
    pub y: i32,
}

impl Point {
    /// The change from `earlier` to `self`, wrap-safe.
    #[must_use]
    pub const fn since(self, earlier: Point) -> Point {
        Point {
            x: self.x.wrapping_sub(earlier.x),
            y: self.y.wrapping_sub(earlier.y),
        }
    }
}

/// Everything the phone sends on the Control lane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMessage {
    /// The first message of every connection.
    Hello(Hello),
    /// A key went down or up.
    Key {
        /// The key, by USB HID usage.
        usage: u16,
        /// `true` for down, `false` for up.
        down: bool,
    },
    /// Type this text.
    Text(String),
    /// Press these modifiers with this key, then release them all.
    Chord {
        /// The modifiers held.
        mods: Mods,
        /// The key pressed with them.
        key: ChordKey,
    },
    /// Do this shortcut, the way this computer's OS spells it.
    Action(Action),
    /// A mouse button went down or up.
    Button {
        /// Which button.
        button: MouseButton,
        /// `true` for down, `false` for up.
        down: bool,
        /// The pointer total when it happened: the computer catches up
        /// to it before the click (SPEC.md §4.3).
        at: Point,
        /// The `seq` of the last Motion sent before it: older Motion
        /// datagrams that arrive after the click are dropped, or they
        /// would move the pointer back.
        seq: u32,
    },
    /// Let go of everything this phone holds: the remote screen closed
    /// or the app left the foreground.
    ReleaseAll,
    /// The phone was renamed.
    Rename(String),
}

/// Why the computer turned a phone away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// This computer does not know this phone: scan a code again.
    Unpaired,
    /// The scanned code expired.
    PairingExpired,
    /// The scanned code was already used.
    PairingUsed,
    /// The pairing proof did not check out.
    BadProof,
    /// As many phones as the computer allows are connected.
    Full,
    /// The phone's app is too old for this computer.
    Outdated,
}

/// Why the computer ended a phone's connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KickReason {
    /// The user disconnected this phone on the computer.
    Disconnected,
    /// The user forgot this phone: it has to scan a code again.
    Forgotten,
}

/// The computer's answer to a `Hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Feature bits the computer speaks.
    pub features: u64,
    /// The computer's name, OS and version.
    pub computer: DeviceInfo,
    /// The computer's keyboard layout name, for display; may be empty.
    pub keyboard_layout: String,
    /// `true` when this connection just paired the phone.
    pub paired: bool,
    /// The computer is ignoring input until the user resumes it.
    pub input_paused: bool,
}

/// Everything the computer sends on the Control lane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// The phone is in.
    Welcome(Welcome),
    /// The phone is not; the connection closes next.
    Refused(Refusal),
    /// The computer ended the connection; it closes next.
    Kicked(KickReason),
    /// The user paused (`true`) or resumed (`false`) input on the
    /// computer.
    InputPaused(bool),
}

/// One Motion-lane datagram: running totals since the connection began
/// (SPEC.md §4.3). A lost packet merges into the next one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Motion {
    /// Increases by one per datagram, wrapping; older ones are dropped.
    pub seq: u32,
    /// Pointer total, in [`POINTER_UNITS_PER_PX`].
    pub pointer: Point,
    /// Scroll total, in [`SCROLL_UNITS_PER_NOTCH`].
    pub scroll: Point,
}

impl Motion {
    /// Whether `self` was sent after `earlier`, wrap-safe.
    #[must_use]
    pub const fn is_newer_than(&self, earlier: &Motion) -> bool {
        (self.seq.wrapping_sub(earlier.seq) as i32) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode, encode};

    fn device() -> DeviceInfo {
        DeviceInfo {
            name: "Mara's iPhone".into(),
            model: "iPhone 15 Pro".into(),
            os: Os::Ios,
            os_version: "18.1".into(),
            app_version: "0.1.0".into(),
        }
    }

    #[test]
    fn every_client_message_roundtrips() {
        let messages = [
            ClientMessage::Hello(Hello {
                features: 3,
                device_key: [7; 32],
                signature: vec![9; 64],
                device: device(),
                pair: Some(PairProof {
                    offer: [1; 8],
                    mac: [2; 32],
                }),
            }),
            ClientMessage::Key {
                usage: 0x28,
                down: true,
            },
            ClientMessage::Text("héllo ✓".into()),
            ClientMessage::Chord {
                mods: Mods::META.with(Mods::SHIFT),
                key: ChordKey::Char('z'),
            },
            ClientMessage::Action(Action::Mute),
            ClientMessage::Button {
                button: MouseButton::Right,
                down: false,
                at: Point { x: -5, y: 12 },
                seq: 9,
            },
            ClientMessage::ReleaseAll,
            ClientMessage::Rename("desk phone".into()),
        ];
        for message in messages {
            let back: ClientMessage = decode(&encode(&message)).expect("decodes");
            assert_eq!(back, message);
        }
    }

    #[test]
    fn every_server_message_roundtrips() {
        let messages = [
            ServerMessage::Welcome(Welcome {
                features: 0,
                computer: device(),
                keyboard_layout: "U.S.".into(),
                paired: true,
                input_paused: false,
            }),
            ServerMessage::Refused(Refusal::PairingExpired),
            ServerMessage::Kicked(KickReason::Forgotten),
            ServerMessage::InputPaused(true),
        ];
        for message in messages {
            let back: ServerMessage = decode(&encode(&message)).expect("decodes");
            assert_eq!(back, message);
        }
    }

    /// The bytes of shipped messages never change. A failure here means
    /// a field or variant was inserted or reordered: append instead.
    #[test]
    fn encodings_never_change() {
        assert_eq!(
            encode(&ClientMessage::Key {
                usage: 0x28,
                down: true
            }),
            [1, 0x28, 1]
        );
        assert_eq!(encode(&ClientMessage::Action(Action::Paste)), [4, 2]);
        assert_eq!(encode(&ClientMessage::ReleaseAll), [6]);
        assert_eq!(
            encode(&Motion {
                seq: 1,
                pointer: Point { x: 1, y: -1 },
                scroll: Point::default(),
            }),
            [1, 2, 1, 0, 0]
        );
        assert_eq!(encode(&ServerMessage::InputPaused(true)), [3, 1]);
        assert_eq!(encode(&ServerMessage::Refused(Refusal::Full)), [1, 4]);
    }

    #[test]
    fn a_motion_after_the_seq_wraps_is_still_newer() {
        let before = Motion {
            seq: u32::MAX,
            ..Motion::default()
        };
        let after = Motion {
            seq: 0,
            ..Motion::default()
        };
        assert!(after.is_newer_than(&before));
        assert!(!before.is_newer_than(&after));
        assert!(!after.is_newer_than(&after));
    }

    #[test]
    fn a_pointer_total_that_wraps_still_gives_the_small_step() {
        let earlier = Point {
            x: i32::MAX - 1,
            y: i32::MIN,
        };
        let later = Point {
            x: i32::MIN + 2,
            y: i32::MAX,
        };
        assert_eq!(later.since(earlier), Point { x: 4, y: -1 });
    }

    #[test]
    fn mods_combine_and_test_as_a_set() {
        let mods = Mods::CTRL.with(Mods::SHIFT);
        assert!(mods.contains(Mods::CTRL));
        assert!(!mods.contains(Mods::META));
        assert_eq!(mods.without(Mods::CTRL), Mods::SHIFT);
        assert!(Mods::NONE.is_empty());
    }
}
