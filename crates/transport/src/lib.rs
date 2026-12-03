//! remotouch's transport: QUIC without a runtime, from baucord's.
//!
//! `quinn-proto` is a pure state machine; this crate turns it into the
//! `send(peer, lane, bytes)` API both ends program against, driven from
//! the caller's own thread:
//!
//! - [`driver::Driver`] — endpoint, connections, timers, the two lanes
//!   (sans-IO: `now` in, datagrams in, datagrams out).
//! - [`udp::UdpIo`] — the real socket (`quinn-udp`, nonblocking).
//! - [`identity`] — the computer's key and certificate, the phone's
//!   device key and pinning verifier.
//! - [`pair`] — the pairing proof.
//! - [`config::Budget`] — buffer sizes and timers per side.
//! - [`watcher::SocketWatcher`] — wakes a loop when a datagram lands.
//! - [`sim`] (feature `sim`) — the in-process network for tests.

#![warn(missing_docs)]

pub mod config;
mod der;
pub mod driver;
pub mod identity;
pub mod pair;
pub mod sha256;
#[cfg(any(test, feature = "sim"))]
pub mod sim;
pub mod udp;
pub mod watcher;

pub use config::Budget;
pub use driver::{
    DisconnectReason, Driver, DriverHost, Event, InboundDatagram, LinkStats, PeerId, SendError,
    Transmit, WaitingRoom,
};
#[cfg(any(test, feature = "server"))]
pub use identity::ServerIdentity;
pub use identity::{ClientKey, Fingerprint, IdentityError, Observation, PinnedVerifier};
pub use protocol::Lane;
pub use udp::{ReadWaiter, RecvOutcome, UdpIo};
pub use watcher::SocketWatcher;
