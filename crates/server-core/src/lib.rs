//! The computer's side of remotouch, without a UI (SPEC.md §5, §6).
//!
//! [`spawn`] starts the network thread: it listens for phones, checks
//! pairing proofs and device keys, keeps the paired phones, and drives
//! input through [`inject::Mixer`]. The window talks to it with
//! [`Command`]s and hears back through [`ServerEvent`]s.
//!
//! [`server::Server`] is the logic itself, sans-IO, so the end-to-end
//! tests run it on the transport's simulator.

#![warn(missing_docs)]

pub mod addresses;
mod net;
pub mod offers;
pub mod server;
pub mod store;

use std::time::Instant;

pub use net::{spawn, Config, Handle, StartError};
use protocol::pairing::PairingLink;
use protocol::Os;
pub use store::DeviceId;

/// What the window asks of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Show a new pairing code.
    NewOffer,
    /// The pairing panel closed: withdraw the code.
    CancelOffer,
    /// End this phone's connection; it may come back.
    Disconnect(DeviceId),
    /// Unpair this phone: it has to scan a code again.
    Forget(DeviceId),
    /// Pause (`true`) or resume input.
    SetPaused(bool),
    /// Read the network addresses again (the window was reopened, the
    /// network may have changed).
    RefreshAddresses,
}

/// A paired phone as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceView {
    /// Its id, for commands.
    pub id: DeviceId,
    /// Its name.
    pub name: String,
    /// Its model.
    pub model: String,
    /// Its OS.
    pub os: Os,
    /// Its OS version.
    pub os_version: String,
    /// Connected since, in seconds since the Unix epoch; `None` when it
    /// is not connected.
    pub connected_since: Option<u64>,
    /// Last connected, in seconds since the Unix epoch.
    pub last_seen: u64,
}

/// The live pairing code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferView {
    /// What the QR code says.
    pub link: PairingLink,
    /// When it stops working.
    pub expires_at: Instant,
}

/// What the server tells the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerEvent {
    /// Every paired phone, after any change.
    Devices(Vec<DeviceView>),
    /// The pairing code changed: a new one, or none (expired, used,
    /// withdrawn).
    Offer(Option<OfferView>),
    /// A phone paired.
    Paired {
        /// The phone's name.
        name: String,
    },
    /// Input was paused (`true`) or resumed.
    Paused(bool),
}
