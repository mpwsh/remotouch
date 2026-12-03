//! A thread that turns "the socket has a datagram" into a message on
//! the owner's channel, so the owner's loop blocks on one channel — its
//! commands and the socket together — until the driver's next deadline,
//! instead of polling either on a timer (baucord's rule: no worker
//! polls on a short fixed timer).
//!
//! Readiness is level-triggered: after notifying, the watcher waits for
//! the owner's [`SocketWatcher::ack`], which the owner sends once it
//! has drained the socket, before it waits on the socket again.

use std::io;
use std::thread;
use std::time::Duration;

use crate::udp::ReadWaiter;

/// How long one wait lasts before the watcher checks whether its owner
/// is gone. Nothing depends on it but how late a dropped watcher ends.
const WAIT_SLICE: Duration = Duration::from_secs(30);

/// The owner's handle on its watcher thread.
pub struct SocketWatcher {
    ack: std::sync::mpsc::SyncSender<()>,
}

impl SocketWatcher {
    /// Start watching. `notify` is called each time a datagram is
    /// waiting; it returns `false` when the owner is gone, which ends
    /// the thread.
    ///
    /// # Errors
    /// The thread could not be started.
    pub fn spawn(
        waiter: ReadWaiter,
        notify: impl Fn() -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let (ack, acks) = std::sync::mpsc::sync_channel::<()>(1);
        thread::Builder::new()
            .name("socket-watch".into())
            .spawn(move || loop {
                match waiter.wait(WAIT_SLICE) {
                    Ok(true) => {
                        if !notify() || acks.recv().is_err() {
                            return;
                        }
                    }
                    Ok(false) => {}
                    Err(e) => {
                        log::warn!("socket watch ended: {e}");
                        return;
                    }
                }
            })?;
        Ok(Self { ack })
    }

    /// The owner drained the socket after a notification: wait again.
    pub fn ack(&self) {
        let _ = self.ack.try_send(());
    }
}
