//! The phone's side of remotouch, without a UI (SPEC.md §7): what the
//! touches, keys and typing mean, what the phone keeps, and its
//! connection to the computer.
//!
//! - [`controller::Controller`]: the remote screen's logic.
//! - [`gesture`], [`twofinger`], [`scroll`], [`live`], [`motion`],
//!   [`strip`]: its parts, each pure and tested on its own.
//! - [`session::Session`]: the connection, on its own thread.
//! - [`saved::Saved`]: paired computers and settings.

#![warn(missing_docs)]

pub mod controller;
pub mod gesture;
pub mod live;
pub mod motion;
pub mod saved;
pub mod scroll;
pub mod session;
pub mod strip;
pub mod twofinger;

pub use controller::{Controller, Haptic, Sink};
pub use session::{Session, SessionEvent, Target};
