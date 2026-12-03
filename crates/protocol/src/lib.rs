//! remotouch's wire (SPEC.md §4): what a phone and a computer say to
//! each other, and the pairing link the computer shows as a QR code.
//!
//! - [`lanes`]: the two carriers, a reliable stream and datagrams.
//! - [`frame`]: the length prefix on the stream.
//! - [`messages`]: every message, `postcard`-encoded.
//! - [`keys`]: USB HID usages for the keys a phone can send.
//! - [`pairing`]: the `remotouch://pair?…` link.
//!
//! **The wire is append-only.** Never insert, remove or reorder a field
//! or an enum variant of a shipped message: postcard is positional. A
//! new message is a new variant at the end, announced by a feature bit
//! ([`FEATURES`]); [`ALPN`] changes only for a deliberate break.

#![warn(missing_docs)]

pub mod frame;
pub mod keys;
pub mod lanes;
pub mod messages;
pub mod pairing;

pub use lanes::Lane;
pub use messages::{
    Action, ChordKey, ClientMessage, DeviceInfo, Hello, KickReason, Mods, Motion, MouseButton, Os,
    PairProof, Point, Refusal, ServerMessage, Welcome,
};

/// ALPN token negotiated in the TLS handshake: `remotouch/<wire
/// version>`. A peer offering another one is refused inside the
/// handshake.
pub const ALPN: &[u8] = b"remotouch/1";

/// The UDP port a computer listens on unless its settings say otherwise.
pub const DEFAULT_PORT: u16 = 47600;

/// Feature bits this build speaks, exchanged in `Hello` and `Welcome`.
/// None yet: 1.0 is the baseline every later bit is added to.
pub const FEATURES: u64 = 0;

/// Largest message either side sends on the Control lane. A `Text` is
/// capped well below it ([`MAX_TEXT_CHARS`]).
pub const MAX_CONTROL_MESSAGE_BYTES: usize = 16 * 1024;

/// Largest piece of text one `Text` message carries: a Compose send
/// longer than this goes as several messages.
pub const MAX_TEXT_CHARS: usize = 2000;

/// Longest device or computer name accepted, in characters; longer ones
/// are cut.
pub const MAX_NAME_CHARS: usize = 64;

/// Encode a message for the wire.
///
/// # Panics
/// Never for this crate's message types: postcard only fails on types
/// it cannot represent (maps with non-string keys and the like).
#[must_use]
pub fn encode<T: serde::Serialize>(message: &T) -> Vec<u8> {
    postcard::to_stdvec(message).expect("protocol messages always encode")
}

/// Decode a message from the wire.
///
/// # Errors
/// The bytes are not a `T` (a peer from another version, or garbage).
pub fn decode<'a, T: serde::Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, postcard::Error> {
    postcard::from_bytes(bytes)
}

/// `name` cut to [`MAX_NAME_CHARS`] characters, trimmed.
#[must_use]
pub fn clamp_name(name: &str) -> String {
    name.trim().chars().take(MAX_NAME_CHARS).collect()
}
