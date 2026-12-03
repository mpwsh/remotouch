//! The phone's connection to one computer, on its own thread
//! (SPEC.md §5.3–5.5).
//!
//! A [`Target`] lists every address the computer gave; all are dialled
//! at once and the first to answer is kept. The `Hello` carries the
//! device key's signature over this connection, and on the first
//! connection after a scan the pairing proof. A connection that drops
//! after the computer welcomed us is dialled again until it comes back
//! or the user leaves.
//!
//! The loop blocks on one channel — commands from the UI and "the
//! socket has a datagram" from a watcher — until the driver's next
//! deadline. Nothing polls on a timer.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use protocol::{
    ClientMessage, DeviceInfo, Hello, KickReason, Lane, Motion, PairProof, Refusal, ServerMessage,
    Welcome,
};
use transport::identity::{CLIENT_AUTH_EXPORTER_LABEL, PAIR_EXPORTER_LABEL};
use transport::pair::pair_mac;
use transport::{
    Budget, ClientKey, DisconnectReason, Driver, Event, Fingerprint, PeerId, SocketWatcher, UdpIo,
};

/// How long dialling may take before the computer counts as unreachable.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(4);
/// After a drop, how long before dialling again.
const REDIAL_AFTER: Duration = Duration::from_secs(1);

/// The computer to connect to.
#[derive(Debug, Clone)]
pub struct Target {
    /// Its key: the only one accepted.
    pub fingerprint: [u8; 32],
    /// Every address it gave.
    pub addresses: Vec<IpAddr>,
    /// Its port.
    pub port: u16,
    /// The scanned code's offer and secret, on the first connection.
    pub pair: Option<([u8; 8], [u8; 16])>,
}

/// What the UI asks of the session.
#[derive(Debug)]
enum Wake {
    Connect(Target),
    Control(ClientMessage),
    Motion(Motion),
    Disconnect,
    Device(DeviceInfo),
    Readable,
    Stop,
}

/// What the session tells the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// The computer took us in: here is what it is.
    Welcome(Welcome),
    /// The computer turned us away; the connection is over.
    Refused(Refusal),
    /// The computer ended the connection; it is over.
    Kicked(KickReason),
    /// The user paused (`true`) or resumed input on the computer.
    Paused(bool),
    /// The connection dropped; dialling again.
    Reconnecting,
    /// No address answered.
    Unreachable,
    /// A computer answered with another key than the one paired.
    IdentityChanged,
    /// The computer runs another protocol version.
    Outdated,
}

/// The UI's handle on the session thread.
pub struct Session {
    tx: Sender<Wake>,
    /// What the session reports.
    pub events: Receiver<SessionEvent>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// Start the session thread with this phone's key and description.
    ///
    /// # Errors
    /// The socket or a thread could not be made.
    pub fn spawn(key: ClientKey, device: DeviceInfo) -> io::Result<Self> {
        let udp = UdpIo::bind(
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            Budget::client().socket_buffer_bytes,
        )?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let (events_tx, events) = crossbeam_channel::unbounded();
        let watcher_tx = tx.clone();
        let watcher = SocketWatcher::spawn(udp.read_waiter()?, move || {
            watcher_tx.send(Wake::Readable).is_ok()
        })?;
        let mut net = Net {
            udp,
            key,
            device,
            conn: None,
            events: events_tx,
        };
        let thread = thread::Builder::new()
            .name("session".into())
            .spawn(move || net.run(&watcher, &rx))?;
        Ok(Self {
            tx,
            events,
            thread: Some(thread),
        })
    }

    /// Connect to a computer, ending any current connection.
    pub fn connect(&self, target: Target) {
        let _ = self.tx.send(Wake::Connect(target));
    }

    /// Send a message on the Control lane (dropped while not welcomed).
    pub fn control(&self, message: ClientMessage) {
        let _ = self.tx.send(Wake::Control(message));
    }

    /// Send a Motion datagram (dropped while not welcomed).
    pub fn motion(&self, motion: Motion) {
        let _ = self.tx.send(Wake::Motion(motion));
    }

    /// End the connection.
    pub fn disconnect(&self) {
        let _ = self.tx.send(Wake::Disconnect);
    }

    /// Say this from now on in `Hello` (the phone was renamed).
    pub fn set_device(&self, device: DeviceInfo) {
        let _ = self.tx.send(Wake::Device(device));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tx.send(Wake::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Dialling every address; unreachable at the deadline.
    Dialing { deadline: Instant },
    /// Connected; `Hello` sent; waiting for the answer.
    Greeting,
    /// Welcomed: input flows.
    Welcomed,
    /// Dropped after a welcome: dial again at this time.
    Redial { at: Instant },
    /// Refused, kicked or unreachable: nothing more to do.
    Over,
}

struct Conn {
    target: Target,
    driver: Driver,
    /// Dial attempts still open, one per address.
    attempts: Vec<PeerId>,
    chosen: Option<PeerId>,
    phase: Phase,
    /// Welcomed at least once: a drop is retried, not reported.
    was_welcomed: bool,
    /// The last disconnect reason of a failed attempt.
    last_failure: Option<DisconnectReason>,
}

struct Net {
    udp: UdpIo,
    key: ClientKey,
    device: DeviceInfo,
    conn: Option<Conn>,
    events: Sender<SessionEvent>,
}

impl Net {
    fn run(&mut self, watcher: &SocketWatcher, rx: &Receiver<Wake>) {
        loop {
            let wake = match self.next_deadline() {
                Some(at) => match rx.recv_deadline(at) {
                    Ok(wake) => Some(wake),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match rx.recv() {
                    Ok(wake) => Some(wake),
                    Err(_) => return,
                },
            };
            let now = Instant::now();
            match wake {
                Some(Wake::Readable) => {
                    if let Some(conn) = self.conn.as_mut() {
                        let driver = &mut conn.driver;
                        if let Err(e) = self.udp.recv_batch(|d| driver.handle_datagram(now, d)) {
                            log::warn!("receive failed: {e}");
                        }
                    } else {
                        // Nothing to give them to: drain and drop.
                        let _ = self.udp.recv_batch(|_| {});
                    }
                    watcher.ack();
                }
                Some(Wake::Connect(target)) => {
                    self.end(now);
                    self.dial(now, target);
                }
                Some(Wake::Control(message)) => {
                    self.send(now, Lane::Control, &protocol::encode(&message));
                }
                Some(Wake::Motion(motion)) => {
                    self.send(now, Lane::Motion, &protocol::encode(&motion));
                }
                Some(Wake::Disconnect) => self.end(now),
                Some(Wake::Device(device)) => self.device = device,
                Some(Wake::Stop) => {
                    self.end(now);
                    return;
                }
                None => {}
            }
            self.pump(now);
            self.flush();
        }
    }

    fn next_deadline(&mut self) -> Option<Instant> {
        let conn = self.conn.as_mut()?;
        let own = match conn.phase {
            Phase::Dialing { deadline } => Some(deadline),
            Phase::Redial { at } => Some(at),
            _ => None,
        };
        [conn.driver.next_deadline(), own]
            .into_iter()
            .flatten()
            .min()
    }

    fn emit(&self, event: SessionEvent) {
        let _ = self.events.send(event);
    }

    /// Dial every address of `target`.
    fn dial(&mut self, now: Instant, target: Target) {
        let driver = match Driver::new_client(Fingerprint(target.fingerprint), &Budget::client()) {
            Ok(driver) => driver,
            Err(e) => {
                log::error!("could not make a connection: {e}");
                self.emit(SessionEvent::Unreachable);
                return;
            }
        };
        let mut conn = Conn {
            target,
            driver,
            attempts: Vec::new(),
            chosen: None,
            phase: Phase::Dialing {
                deadline: now + DIAL_TIMEOUT,
            },
            was_welcomed: false,
            last_failure: None,
        };
        Self::start_attempts(&mut conn, now);
        self.conn = Some(conn);
    }

    fn start_attempts(conn: &mut Conn, now: Instant) {
        conn.attempts.clear();
        conn.chosen = None;
        for ip in &conn.target.addresses {
            match conn
                .driver
                .connect(now, SocketAddr::new(*ip, conn.target.port))
            {
                Ok(peer) => conn.attempts.push(peer),
                Err(e) => log::warn!("cannot dial {ip}: {e}"),
            }
        }
        conn.phase = Phase::Dialing {
            deadline: now + DIAL_TIMEOUT,
        };
    }

    /// End the current connection, if any, telling the computer.
    fn end(&mut self, now: Instant) {
        if let Some(mut conn) = self.conn.take() {
            for peer in conn.attempts.iter().chain(conn.chosen.iter()) {
                conn.driver.close(now, *peer, "bye");
            }
            while let Some(t) = conn.driver.poll_transmit() {
                self.udp.send(&t);
            }
        }
    }

    fn send(&mut self, now: Instant, lane: Lane, bytes: &[u8]) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        if conn.phase != Phase::Welcomed {
            return;
        }
        if let Some(peer) = conn.chosen
            && let Err(e) = conn.driver.send(now, peer, lane, bytes)
        {
            log::debug!("not sent: {e}");
        }
    }

    fn pump(&mut self, now: Instant) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        conn.driver.handle_timeouts(now);
        let events: Vec<Event> = conn.driver.drain_events().collect();
        let mut out = Vec::new();
        for event in events {
            match event {
                Event::Connected { peer, remote } => {
                    if conn.chosen.is_none() {
                        log::info!("connected to {remote}");
                        conn.chosen = Some(peer);
                        conn.attempts.retain(|p| *p != peer);
                        for other in std::mem::take(&mut conn.attempts) {
                            conn.driver.close(now, other, "another address answered");
                        }
                        self.udp.mark_interactive(remote);
                        greet(conn, &self.key, &self.device, peer, now);
                    } else {
                        conn.driver.close(now, peer, "another address answered");
                    }
                }
                Event::Disconnected { peer, reason } => {
                    if conn.chosen == Some(peer) {
                        conn.chosen = None;
                        out.extend(dropped(conn, &reason, now));
                    } else {
                        conn.attempts.retain(|p| *p != peer);
                        conn.last_failure = Some(reason);
                    }
                }
            }
        }
        if let Some(peer) = conn.chosen {
            while let Some(frame) = conn.driver.recv(peer, Lane::Control) {
                match protocol::decode::<ServerMessage>(&frame) {
                    Ok(message) => out.push(answer(conn, message, now)),
                    Err(e) => log::warn!("unreadable message from the computer: {e}"),
                }
            }
        }
        // Every attempt failed, or none answered in time.
        if let Phase::Dialing { deadline } = conn.phase
            && conn.chosen.is_none()
            && (conn.attempts.is_empty() || now >= deadline)
        {
            for peer in std::mem::take(&mut conn.attempts) {
                conn.driver.close(now, peer, "gave up");
            }
            let failure = conn.last_failure.take();
            if conn.was_welcomed {
                conn.phase = Phase::Redial {
                    at: now + REDIAL_AFTER * 2,
                };
            } else {
                conn.phase = Phase::Over;
                out.push(match failure {
                    Some(DisconnectReason::IdentityChanged { .. }) => SessionEvent::IdentityChanged,
                    Some(DisconnectReason::AlpnMismatch) => SessionEvent::Outdated,
                    _ => SessionEvent::Unreachable,
                });
            }
        }
        if let Phase::Redial { at } = conn.phase
            && now >= at
        {
            Self::start_attempts(conn, now);
        }
        for event in out {
            self.emit(event);
        }
    }

    fn flush(&mut self) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        conn.driver
            .set_max_gso_segments(self.udp.max_gso_segments());
        while let Some(t) = conn.driver.poll_transmit() {
            self.udp.send(&t);
        }
    }
}

/// Send `Hello` on the chosen connection.
fn greet(conn: &mut Conn, key: &ClientKey, device: &DeviceInfo, peer: PeerId, now: Instant) {
    let (Some(auth), Some(pair_exporter)) = (
        conn.driver.exporter(peer, CLIENT_AUTH_EXPORTER_LABEL),
        conn.driver.exporter(peer, PAIR_EXPORTER_LABEL),
    ) else {
        log::error!("connected without exporters");
        return;
    };
    let device_key = key.public_key();
    let hello = Hello {
        features: protocol::FEATURES,
        device_key,
        signature: key.sign(&auth),
        device: device.clone(),
        pair: conn.target.pair.map(|(offer, secret)| PairProof {
            offer,
            mac: pair_mac(&secret, &pair_exporter, &device_key),
        }),
    };
    conn.phase = Phase::Greeting;
    let message = protocol::encode(&ClientMessage::Hello(hello));
    if let Err(e) = conn.driver.send(now, peer, Lane::Control, &message) {
        log::error!("could not send hello: {e}");
    }
}

/// The computer said something.
fn answer(conn: &mut Conn, message: ServerMessage, now: Instant) -> SessionEvent {
    match message {
        ServerMessage::Welcome(welcome) => {
            conn.phase = Phase::Welcomed;
            conn.was_welcomed = true;
            // Paired: later connections show the device key alone.
            conn.target.pair = None;
            SessionEvent::Welcome(welcome)
        }
        ServerMessage::Refused(refusal) => {
            conn.phase = Phase::Over;
            conn.was_welcomed = false;
            SessionEvent::Refused(refusal)
        }
        ServerMessage::Kicked(reason) => {
            conn.phase = Phase::Over;
            conn.was_welcomed = false;
            if let Some(peer) = conn.chosen {
                conn.driver.close(now, peer, "kicked");
            }
            SessionEvent::Kicked(reason)
        }
        ServerMessage::InputPaused(paused) => SessionEvent::Paused(paused),
    }
}

/// The chosen connection ended.
fn dropped(conn: &mut Conn, reason: &DisconnectReason, now: Instant) -> Option<SessionEvent> {
    match conn.phase {
        // Already explained by a Refused or Kicked.
        Phase::Over => None,
        _ if conn.was_welcomed => {
            log::info!("connection lost ({reason}); dialling again");
            conn.phase = Phase::Redial {
                at: now + REDIAL_AFTER,
            };
            Some(SessionEvent::Reconnecting)
        }
        _ => {
            conn.phase = Phase::Over;
            Some(match reason {
                DisconnectReason::IdentityChanged { .. } => SessionEvent::IdentityChanged,
                DisconnectReason::AlpnMismatch => SessionEvent::Outdated,
                _ => SessionEvent::Unreachable,
            })
        }
    }
}
