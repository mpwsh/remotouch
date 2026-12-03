//! The sans-IO driver, baucord's trimmed to remotouch's two lanes:
//! everything `quinn-proto` hands back to its embedder — endpoint
//! routing, the connection table, timers, transmit draining, endpoint
//! and application events, stream and datagram bookkeeping.
//!
//! Nothing here touches a socket or a clock. `now` is an argument to
//! every entry point, inbound datagrams are pushed in, outbound ones are
//! pulled out. That is what lets the same code run against a real UDP
//! socket ([`crate::udp`]) and the in-process simulator ([`crate::sim`]).
//!
//! After *every* interaction with a connection, endpoint events are
//! forwarded, application events are drained, pending stream writes are
//! flushed and transmits are polled until `None`. A missed step stalls a
//! connection silently.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use log::{debug, info, warn};
use protocol::{frame, Lane};
use quinn_proto::crypto::rustls::QuicClientConfig;
use quinn_proto::{
    ClientConfig, Connection, ConnectionError, ConnectionHandle, DatagramEvent, Dir, Endpoint,
    EndpointConfig, Event as QuicEvent, SendDatagramError, StreamEvent, StreamId, VarInt,
    WriteError,
};

use crate::config::Budget;
use crate::identity::{Fingerprint, IdentityError, Observation, PinnedVerifier};

/// Transport-level identity of a connection: random, non-zero.
pub type PeerId = u64;

/// Anything that owns a [`Driver`]: a bare driver, or an application
/// that embeds one. The simulator pumps the driver through this and
/// reaches the application by downcasting.
pub trait DriverHost: std::any::Any {
    /// The driver this host owns.
    fn driver(&mut self) -> &mut Driver;
}

impl DriverHost for Driver {
    fn driver(&mut self) -> &mut Driver {
        self
    }
}

/// A datagram on its way in.
#[derive(Debug)]
pub struct InboundDatagram {
    /// Where the datagram came from.
    pub remote: SocketAddr,
    /// The local address it arrived on, when the socket says.
    pub local_ip: Option<IpAddr>,
    /// The ECN marking, when the socket reports one.
    pub ecn: Option<quinn_proto::EcnCodepoint>,
    /// The bytes.
    pub data: BytesMut,
}

/// A datagram (or a GSO batch of them) on its way out.
#[derive(Debug, Clone)]
pub struct Transmit {
    /// Where to send it.
    pub destination: SocketAddr,
    /// The ECN marking to send it with, if any.
    pub ecn: Option<quinn_proto::EcnCodepoint>,
    /// The bytes.
    pub contents: Bytes,
    /// `Some(n)`: `contents` is several datagrams of `n` bytes each
    /// (the last may be shorter) — send with GSO or split.
    pub segment_size: Option<usize>,
    /// The local address to send from, when the path was bound to one.
    pub src_ip: Option<IpAddr>,
}

/// Why a connection ended, in application terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    /// We closed it.
    LocallyClosed,
    /// The peer closed it with an application code.
    ApplicationClosed {
        /// The application error code the peer sent.
        code: u64,
        /// The reason text the peer sent.
        reason: String,
    },
    /// No traffic for the idle timeout.
    TimedOut,
    /// The peer no longer knows this connection (it restarted).
    Reset,
    /// The computer turned the connection away at the door: full.
    Refused,
    /// The peer runs another version of the protocol (ALPN refused in
    /// the TLS handshake).
    AlpnMismatch,
    /// The computer's key is not the pinned one.
    IdentityChanged {
        /// The pinned key.
        expected: Fingerprint,
        /// The key the computer presented.
        observed: Fingerprint,
    },
    /// Anything else the transport reported.
    Transport(String),
}

impl DisconnectReason {
    /// The connection died for network reasons and a fresh one with the
    /// same parameters is the sensible next step.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::TimedOut | Self::Reset)
    }
}

impl std::fmt::Display for DisconnectReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DisconnectReason::LocallyClosed => f.write_str("closed locally"),
            DisconnectReason::ApplicationClosed { code, reason } if reason.is_empty() => {
                write!(f, "closed by peer (code {code})")
            }
            DisconnectReason::ApplicationClosed { reason, .. } => f.write_str(reason),
            DisconnectReason::TimedOut => f.write_str("timed out"),
            DisconnectReason::Reset => f.write_str("reset by the peer"),
            DisconnectReason::Refused => f.write_str("refused (full)"),
            DisconnectReason::AlpnMismatch => f.write_str("another protocol version"),
            DisconnectReason::IdentityChanged { .. } => f.write_str("identity changed"),
            DisconnectReason::Transport(s) => f.write_str(s),
        }
    }
}

/// Events the application drains after each pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The handshake completed; the lanes are usable.
    Connected {
        /// The peer's id for every later call.
        peer: PeerId,
        /// The peer's address.
        remote: SocketAddr,
    },
    /// The connection is gone. Emitted exactly once per peer.
    Disconnected {
        /// The peer that is gone.
        peer: PeerId,
        /// Why.
        reason: DisconnectReason,
    },
}

/// Why a `send` was refused before anything left.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SendError {
    /// No peer has that id.
    #[error("unknown peer")]
    UnknownPeer,
    /// The peer's handshake has not finished, or it is gone.
    #[error("peer is not connected")]
    NotConnected,
    /// A packet larger than the lane's budget.
    #[error("a {0} packet of {1} bytes exceeds the lane's budget")]
    TooLarge(Lane, usize),
    /// The Control stream is not open (yet, or any more).
    #[error("no open control stream")]
    NoStream,
}

/// Path statistics for a peer, cumulative since the connection opened.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LinkStats {
    /// The smoothed round-trip time.
    pub rtt: Duration,
    /// Packets declared lost so far.
    pub lost_packets: u64,
    /// Packets sent so far.
    pub sent_packets: u64,
    /// Datagrams received so far.
    pub datagrams_rx: u64,
}

/// Application error code when a stream carries an invalid tag or frame.
const PROTOCOL_VIOLATION_CODE: VarInt = VarInt::from_u32(2);
/// Close code for application-initiated closes.
const APP_CLOSE_CODE: VarInt = VarInt::from_u32(0);
/// How long an accepted connection may take to finish its handshake.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);
/// TLS alert `no_application_protocol`, as a QUIC `CRYPTO_ERROR` code.
const ALPN_MISMATCH_CODE: u64 = 0x100 + 120;
/// QUIC's `CONNECTION_REFUSED` transport error code (RFC 9000 §20.1).
const CONNECTION_REFUSED_CODE: u64 = 0x2;

// ── Per-stream output queue ─────────────────────────────────────────────

/// Bytes accepted from the application but not yet by the transport.
#[derive(Debug, Default)]
struct OutQueue {
    pending: VecDeque<Bytes>,
    /// Bytes of `pending.front()` already written.
    offset: usize,
}

impl OutQueue {
    fn push(&mut self, chunk: Bytes) {
        if !chunk.is_empty() {
            self.pending.push_back(chunk);
        }
    }

    /// Write as much as the transport takes.
    fn flush(&mut self, conn: &mut Connection, id: StreamId) {
        while let Some(front) = self.pending.front() {
            let mut chunk = [front.slice(self.offset..)];
            match conn.send_stream(id).write_chunks(&mut chunk) {
                Ok(written) => {
                    self.offset += written.bytes;
                    if self.offset >= front.len() {
                        self.pending.pop_front();
                        self.offset = 0;
                    }
                }
                Err(WriteError::Blocked) => return,
                Err(WriteError::Stopped(_) | WriteError::ClosedStream) => {
                    self.pending.clear();
                    self.offset = 0;
                    return;
                }
            }
        }
    }
}

// ── Per-peer state ──────────────────────────────────────────────────────

#[derive(Debug)]
struct ControlLane {
    stream: StreamId,
    decoder: frame::Decoder,
    out: OutQueue,
}

// connected / lost / admitted / dirty are separate facts about a
// connection, each read on its own.
#[allow(clippy::struct_excessive_bools)]
struct Peer {
    id: PeerId,
    conn: Connection,
    connected: bool,
    /// `ConnectionLost` was seen; the peer lingers until drained so the
    /// endpoint can retire its ids.
    lost: bool,
    /// The application admitted it ([`Driver::admit`]).
    admitted: bool,
    /// The address group it arrived from ([`address_group`]).
    arrived_from: IpAddr,
    /// The application queued something since the last drain.
    dirty: bool,
    close_at: Option<Instant>,
    control: Option<ControlLane>,
    /// An accepted bidi stream whose tag byte hasn't arrived yet.
    untagged: Option<StreamId>,
    inbox_control: VecDeque<Bytes>,
    inbox_motion: VecDeque<Bytes>,
}

impl Peer {
    fn new(id: PeerId, conn: Connection) -> Self {
        Self {
            id,
            arrived_from: address_group(conn.remote_address().ip()),
            conn,
            connected: false,
            lost: false,
            admitted: false,
            dirty: false,
            close_at: None,
            control: None,
            untagged: None,
            inbox_control: VecDeque::new(),
            inbox_motion: VecDeque::new(),
        }
    }

    fn next_deadline(&mut self) -> Option<Instant> {
        earliest(
            self.conn.poll_timeout(),
            self.close_at.filter(|_| !self.lost),
        )
    }

    fn stats(&self) -> LinkStats {
        let s = self.conn.stats();
        LinkStats {
            rtt: s.path.rtt,
            lost_packets: s.path.lost_packets,
            sent_packets: s.path.sent_packets,
            datagrams_rx: s.udp_rx.datagrams,
        }
    }
}

// ── The driver ──────────────────────────────────────────────────────────

enum Role {
    Client {
        config: ClientConfig,
        verifier: Arc<PinnedVerifier>,
    },
    // Made by `Driver::new_server`, which a phone build leaves out.
    #[cfg_attr(not(any(test, feature = "server")), allow(dead_code))]
    Server {
        max_peers: usize,
        waiting: WaitingRoom,
    },
}

/// Where a computer keeps connections it has not admitted yet
/// ([`Driver::admit`]): a few seats of their own, so connections that
/// never say a word cannot take the seats of paired phones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingRoom {
    /// Unadmitted connections at once, from anywhere.
    pub seats: usize,
    /// …and from one address (an IPv6 /64 counts as one).
    pub per_address: usize,
}

impl Default for WaitingRoom {
    fn default() -> Self {
        Self {
            seats: 8,
            per_address: 3,
        }
    }
}

impl WaitingRoom {
    /// Above this many waiting connections a new one must prove its
    /// source address first (a QUIC Retry).
    fn retry_above(self) -> usize {
        self.seats / 2
    }
}

/// What one address is counted under in the waiting room: an IPv4
/// address as it is, an IPv6 address by its /64.
fn address_group(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(
            || IpAddr::V6((u128::from(v6) & !u128::from(u64::MAX)).into()),
            IpAddr::V4,
        ),
    }
}

/// What to do with a first packet.
enum Gate {
    Accept,
    /// Answer with a Retry: come back with proof of the address.
    Retry,
    Refuse,
}

/// One `quinn-proto` endpoint per socket, driven by the caller.
pub struct Driver {
    endpoint: Endpoint,
    role: Role,
    peers: HashMap<ConnectionHandle, Peer>,
    ids: HashMap<PeerId, ConnectionHandle>,
    events: VecDeque<Event>,
    transmits: VecDeque<Transmit>,
    buf: Vec<u8>,
    /// GSO segments the socket can send per call (1 without GSO).
    max_gso_segments: usize,
    /// Peers the application queued something for since their last
    /// drain, drained once when the host next asks for transmits.
    dirty: Vec<ConnectionHandle>,
    dirty_at: Option<Instant>,
}

impl Driver {
    /// A phone's endpoint, accepting only the computer whose key is
    /// `pin`.
    ///
    /// # Errors
    /// rustls configuration failure (should not happen with `ring`).
    pub fn new_client(pin: Fingerprint, budget: &Budget) -> Result<Self, IdentityError> {
        Self::client_with_alpn(pin, budget, protocol::ALPN)
    }

    /// A phone offering another ALPN — only for the simulator, to run
    /// the "outdated app" path.
    ///
    /// # Errors
    /// rustls configuration failure.
    #[cfg(any(test, feature = "sim"))]
    pub fn new_client_with_alpn(
        pin: Fingerprint,
        budget: &Budget,
        alpn: &[u8],
    ) -> Result<Self, IdentityError> {
        Self::client_with_alpn(pin, budget, alpn)
    }

    fn client_with_alpn(
        pin: Fingerprint,
        budget: &Budget,
        alpn: &[u8],
    ) -> Result<Self, IdentityError> {
        let verifier = PinnedVerifier::new(pin);
        let mut crypto = (*verifier.client_crypto()?).clone();
        crypto.alpn_protocols = vec![alpn.to_vec()];
        let quic = QuicClientConfig::try_from(Arc::new(crypto)).map_err(|e| {
            IdentityError::Tls(rustls::Error::General(format!("quic client config: {e}")))
        })?;
        let mut config = ClientConfig::new(Arc::new(quic));
        config.transport_config(budget.transport_config());
        let endpoint = Endpoint::new(Arc::new(EndpointConfig::default()), None, true, None);
        Ok(Self::with_endpoint(
            endpoint,
            Role::Client { config, verifier },
        ))
    }

    /// A computer's endpoint presenting `identity`, admitting at most
    /// `max_peers` connections plus the waiting room.
    ///
    /// # Errors
    /// rustls configuration failure.
    #[cfg(any(test, feature = "server"))]
    pub fn new_server(
        identity: &crate::identity::ServerIdentity,
        max_peers: usize,
        budget: &Budget,
    ) -> Result<Self, IdentityError> {
        use quinn_proto::crypto::rustls::QuicServerConfig;
        use quinn_proto::ServerConfig;
        let crypto = identity.server_crypto()?;
        let quic = QuicServerConfig::try_from(crypto).map_err(|e| {
            IdentityError::Tls(rustls::Error::General(format!("quic server config: {e}")))
        })?;
        let mut config = ServerConfig::with_crypto(Arc::new(quic));
        config.transport_config(budget.transport_config());
        config.migration(true);
        let endpoint = Endpoint::new(
            Arc::new(EndpointConfig::default()),
            Some(Arc::new(config)),
            true,
            None,
        );
        Ok(Self::with_endpoint(
            endpoint,
            Role::Server {
                max_peers,
                waiting: WaitingRoom::default(),
            },
        ))
    }

    fn with_endpoint(endpoint: Endpoint, role: Role) -> Self {
        Self {
            endpoint,
            role,
            peers: HashMap::new(),
            ids: HashMap::new(),
            events: VecDeque::new(),
            transmits: VecDeque::new(),
            buf: Vec::with_capacity(64 * 1024),
            max_gso_segments: 1,
            dirty: Vec::new(),
            dirty_at: None,
        }
    }

    /// The application let `peer` in: its seat in the waiting room is
    /// free for the next arrival.
    pub fn admit(&mut self, peer: PeerId) {
        if let Some(p) = self.peer_mut(peer) {
            p.admitted = true;
        }
    }

    /// Whether a first packet from `remote` gets a connection.
    fn gate(&self, remote: SocketAddr, validated: bool, may_retry: bool) -> Gate {
        let Role::Server { max_peers, waiting } = &self.role else {
            return Gate::Refuse;
        };
        let group = address_group(remote.ip());
        let (mut live, mut waiting_now, mut from_here) = (0usize, 0usize, 0usize);
        for p in self.peers.values().filter(|p| !p.lost) {
            live += 1;
            if !p.admitted {
                waiting_now += 1;
                if p.arrived_from == group {
                    from_here += 1;
                }
            }
        }
        if waiting_now >= waiting.seats
            || from_here >= waiting.per_address
            || live >= max_peers.saturating_add(waiting.seats)
        {
            Gate::Refuse
        } else if waiting_now >= waiting.retry_above() && !validated && may_retry {
            Gate::Retry
        } else {
            Gate::Accept
        }
    }

    /// Tell the driver how many GSO segments one transmit may carry.
    pub fn set_max_gso_segments(&mut self, segments: usize) {
        self.max_gso_segments = segments.max(1);
    }

    /// Whether `peer` has finished its handshake and is not lost.
    #[must_use]
    pub fn is_connected(&self, peer: PeerId) -> bool {
        self.peer(peer).is_some_and(|p| p.connected && !p.lost)
    }

    /// The address datagrams for `peer` go to, if the peer is known.
    #[must_use]
    pub fn remote_address(&self, peer: PeerId) -> Option<SocketAddr> {
        self.peer(peer).map(|p| p.conn.remote_address())
    }

    /// The connection's counters for `peer`, if the peer is known.
    #[must_use]
    pub fn stats(&self, peer: PeerId) -> Option<LinkStats> {
        self.peer(peer).map(Peer::stats)
    }

    /// What the phone's verifier saw in the last handshake.
    #[must_use]
    pub fn observation(&self) -> Option<Observation> {
        match &self.role {
            Role::Client { verifier, .. } => verifier.observation(),
            Role::Server { .. } => None,
        }
    }

    fn peer(&self, id: PeerId) -> Option<&Peer> {
        self.ids.get(&id).and_then(|h| self.peers.get(h))
    }

    fn peer_mut(&mut self, id: PeerId) -> Option<&mut Peer> {
        let handle = *self.ids.get(&id)?;
        self.peers.get_mut(&handle)
    }

    // ── Connecting / closing ────────────────────────────────────────

    /// Phone: start a connection to `remote`. Returns the id the
    /// computer will be known by locally.
    ///
    /// # Errors
    /// Called on a computer's driver, or quinn refused.
    pub fn connect(&mut self, now: Instant, remote: SocketAddr) -> Result<PeerId, String> {
        let Role::Client { config, .. } = &self.role else {
            return Err("connect() on a server driver".to_string());
        };
        let (handle, conn) = self
            .endpoint
            .connect(now, config.clone(), remote, PinnedVerifier::server_name())
            .map_err(|e| e.to_string())?;
        let id = fresh_peer_id(&self.ids);
        self.peers.insert(handle, Peer::new(id, conn));
        self.ids.insert(id, handle);
        self.drain_peer(handle, now);
        Ok(id)
    }

    /// Close a connection now. A `Disconnected` event follows once the
    /// transport has drained.
    pub fn close(&mut self, now: Instant, peer: PeerId, reason: &str) {
        let Some(handle) = self.ids.get(&peer).copied() else {
            return;
        };
        // What was queued for it goes to the transport first.
        if self.peers.get(&handle).is_some_and(|p| p.dirty) {
            self.drain_peer(handle, now);
        }
        if let Some(p) = self.peers.get_mut(&handle) {
            p.conn.close(
                now,
                APP_CLOSE_CODE,
                Bytes::copy_from_slice(reason.as_bytes()),
            );
            p.close_at = None;
        }
        self.drain_peer(handle, now);
    }

    /// Close after `delay`, giving a queued message (a `Refused`) time
    /// to reach the peer first.
    pub fn close_after(&mut self, now: Instant, peer: PeerId, delay: Duration) {
        if let Some(p) = self.peer_mut(peer) {
            p.close_at = Some(now + delay);
        }
    }

    /// The TLS exporter under `label` for this connection; `None` until
    /// the handshake completed.
    #[must_use]
    pub fn exporter(&self, peer: PeerId, label: &[u8]) -> Option<[u8; 32]> {
        let p = self.peer(peer)?;
        if !p.connected {
            return None;
        }
        let mut out = [0u8; 32];
        p.conn
            .crypto_session()
            .export_keying_material(&mut out, label, b"")
            .ok()?;
        Some(out)
    }

    // ── Inbound datagrams ───────────────────────────────────────────

    /// Feed one received datagram.
    pub fn handle_datagram(&mut self, now: Instant, dgram: InboundDatagram) {
        let InboundDatagram {
            remote,
            local_ip,
            ecn,
            data,
        } = dgram;
        let Some(event) = self
            .endpoint
            .handle(now, remote, local_ip, ecn, data, &mut self.buf)
        else {
            return;
        };
        match event {
            DatagramEvent::ConnectionEvent(handle, ev) => {
                if let Some(p) = self.peers.get_mut(&handle) {
                    p.conn.handle_event(ev);
                    self.drain_peer(handle, now);
                }
            }
            DatagramEvent::NewConnection(incoming) => {
                let gate = self.gate(
                    remote,
                    incoming.remote_address_validated(),
                    incoming.may_retry(),
                );
                let incoming = match gate {
                    Gate::Accept => incoming,
                    Gate::Refuse => {
                        let t = self.endpoint.refuse(incoming, &mut self.buf);
                        self.push_transmit(&t);
                        return;
                    }
                    Gate::Retry => {
                        let t = match self.endpoint.retry(incoming, &mut self.buf) {
                            Ok(t) => t,
                            Err(e) => self.endpoint.refuse(e.into_incoming(), &mut self.buf),
                        };
                        self.push_transmit(&t);
                        return;
                    }
                };
                match self.endpoint.accept(incoming, now, &mut self.buf, None) {
                    Ok((handle, conn)) => {
                        let id = fresh_peer_id(&self.ids);
                        debug!("accepted a connection from {remote} as peer {id:#x}");
                        let mut peer = Peer::new(id, conn);
                        // A handshake that never finishes would hold its
                        // seat until the idle timeout.
                        peer.close_at = Some(now + HANDSHAKE_DEADLINE);
                        self.peers.insert(handle, peer);
                        self.ids.insert(id, handle);
                        self.drain_peer(handle, now);
                    }
                    Err(e) => {
                        debug!("refused a connection from {remote}: {}", e.cause);
                        if let Some(t) = e.response {
                            self.push_transmit(&t);
                        }
                    }
                }
            }
            DatagramEvent::Response(t) => self.push_transmit(&t),
        }
    }

    // ── Timers ──────────────────────────────────────────────────────

    /// The latest instant [`Self::handle_timeouts`] must run by if no
    /// datagram arrives first. A loop sleeps until then or until the
    /// socket is readable; it never ticks on a short fixed interval.
    ///
    /// Poll transmits until `None` before asking.
    #[must_use]
    pub fn next_deadline(&mut self) -> Option<Instant> {
        self.flush_dirty();
        self.peers
            .values_mut()
            .fold(None, |at, p| earliest(at, p.next_deadline()))
    }

    /// Fire every timer at or before `now`, for the peers that have
    /// one due or something queued.
    pub fn handle_timeouts(&mut self, now: Instant) {
        let due: Vec<ConnectionHandle> = self
            .peers
            .iter_mut()
            .filter_map(|(handle, p)| {
                (p.dirty || p.next_deadline().is_some_and(|at| at <= now)).then_some(*handle)
            })
            .collect();
        self.dirty.clear();
        self.dirty_at = None;
        for handle in due {
            let Some(p) = self.peers.get_mut(&handle) else {
                continue;
            };
            if p.conn.poll_timeout().is_some_and(|t| t <= now) {
                p.conn.handle_timeout(now);
            }
            if p.close_at.is_some_and(|t| t <= now) && !p.lost {
                p.close_at = None;
                p.conn.close(now, APP_CLOSE_CODE, Bytes::new());
            }
            self.drain_peer(handle, now);
        }
    }

    /// The application queued something for this peer: drain it once,
    /// when the host next asks for transmits or timers.
    fn touch(&mut self, handle: ConnectionHandle, now: Instant) {
        if let Some(p) = self.peers.get_mut(&handle)
            && !p.dirty
        {
            p.dirty = true;
            self.dirty.push(handle);
        }
        self.dirty_at = Some(self.dirty_at.map_or(now, |at| at.max(now)));
    }

    fn flush_dirty(&mut self) {
        let Some(now) = self.dirty_at.take() else {
            return;
        };
        for handle in std::mem::take(&mut self.dirty) {
            if self.peers.get(&handle).is_some_and(|p| p.dirty) {
                self.drain_peer(handle, now);
            }
        }
    }

    // ── Outbound datagrams ──────────────────────────────────────────

    /// The next datagram (batch) to put on the wire, if any.
    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        if self.transmits.is_empty() {
            self.flush_dirty();
        }
        self.transmits.pop_front()
    }

    fn push_transmit(&mut self, t: &quinn_proto::Transmit) {
        let contents = Bytes::copy_from_slice(&self.buf[..t.size]);
        self.buf.clear();
        self.transmits.push_back(Transmit {
            destination: t.destination,
            ecn: t.ecn,
            contents,
            segment_size: t.segment_size,
            src_ip: t.src_ip,
        });
    }

    // ── Events ──────────────────────────────────────────────────────

    /// Application events since the last drain.
    pub fn drain_events(&mut self) -> impl Iterator<Item = Event> + '_ {
        self.events.drain(..)
    }

    // ── Lanes ───────────────────────────────────────────────────────

    /// Send on a lane: a length-prefixed frame on the Control stream, or
    /// one Motion datagram (the oldest queued one gives way when the
    /// send buffer is full: only the newest total matters).
    ///
    /// # Errors
    /// Unknown or unconnected peer, a packet over its budget, or no
    /// Control stream.
    pub fn send(
        &mut self,
        now: Instant,
        peer: PeerId,
        lane: Lane,
        bytes: &[u8],
    ) -> Result<(), SendError> {
        let handle = *self.ids.get(&peer).ok_or(SendError::UnknownPeer)?;
        let p = self.peers.get_mut(&handle).ok_or(SendError::UnknownPeer)?;
        if !p.connected || p.lost {
            return Err(SendError::NotConnected);
        }
        if bytes.len() > lane.max_frame_bytes() {
            return Err(SendError::TooLarge(lane, bytes.len()));
        }
        match lane {
            Lane::Control => {
                let control = p.control.as_mut().ok_or(SendError::NoStream)?;
                control.out.push(frame::encode(bytes));
            }
            Lane::Motion => {
                let mut d = BytesMut::with_capacity(1 + bytes.len());
                d.extend_from_slice(&[lane.tag()]);
                d.extend_from_slice(bytes);
                match p.conn.datagrams().send(d.freeze(), true) {
                    Ok(()) | Err(SendDatagramError::Blocked(_)) => {}
                    Err(SendDatagramError::TooLarge) => {
                        return Err(SendError::TooLarge(lane, bytes.len()));
                    }
                    Err(SendDatagramError::UnsupportedByPeer | SendDatagramError::Disabled) => {
                        return Err(SendError::NotConnected);
                    }
                }
            }
        }
        self.touch(handle, now);
        Ok(())
    }

    /// The peers with something to read, so a computer asks only those.
    #[must_use]
    pub fn readable(&self) -> Vec<PeerId> {
        self.peers
            .values()
            .filter(|p| !(p.inbox_control.is_empty() && p.inbox_motion.is_empty()))
            .map(|p| p.id)
            .collect()
    }

    /// Pop the next frame on Control, or the next datagram on Motion.
    pub fn recv(&mut self, peer: PeerId, lane: Lane) -> Option<Bytes> {
        let p = self.peer_mut(peer)?;
        match lane {
            Lane::Control => p.inbox_control.pop_front(),
            Lane::Motion => p.inbox_motion.pop_front(),
        }
    }

    // ── The per-connection drain ────────────────────────────────────

    /// After any interaction with a connection: forward endpoint events,
    /// process application events, flush writes, poll transmits, and
    /// retire the peer once drained.
    fn drain_peer(&mut self, handle: ConnectionHandle, now: Instant) {
        if let Some(p) = self.peers.get_mut(&handle) {
            p.dirty = false;
        }
        loop {
            let Some(p) = self.peers.get_mut(&handle) else {
                return;
            };
            let Some(ev) = p.conn.poll_endpoint_events() else {
                break;
            };
            let drained = ev.is_drained();
            if let Some(cev) = self.endpoint.handle_event(handle, ev)
                && let Some(p) = self.peers.get_mut(&handle)
            {
                p.conn.handle_event(cev);
            }
            if drained {
                // A timed-out connection is drained in the same pass that
                // reports `ConnectionLost`; surface that event first.
                self.process_app_events(handle);
                self.retire(handle);
                return;
            }
        }

        self.process_app_events(handle);

        let Some(p) = self.peers.get_mut(&handle) else {
            return;
        };
        if p.connected
            && !p.lost
            && let Some(control) = p.control.as_mut()
        {
            control.out.flush(&mut p.conn, control.stream);
        }

        loop {
            let Some(p) = self.peers.get_mut(&handle) else {
                return;
            };
            let Some(t) = p
                .conn
                .poll_transmit(now, self.max_gso_segments, &mut self.buf)
            else {
                break;
            };
            self.push_transmit(&t);
        }
    }

    fn retire(&mut self, handle: ConnectionHandle) {
        if let Some(p) = self.peers.remove(&handle) {
            self.ids.remove(&p.id);
            debug!("peer {:#x} drained", p.id);
        }
    }

    fn process_app_events(&mut self, handle: ConnectionHandle) {
        let is_client = matches!(self.role, Role::Client { .. });
        loop {
            let Some(p) = self.peers.get_mut(&handle) else {
                return;
            };
            let Some(ev) = p.conn.poll() else {
                return;
            };
            match ev {
                QuicEvent::HandshakeDataReady
                | QuicEvent::DatagramsUnblocked
                | QuicEvent::Stream(
                    StreamEvent::Writable { .. }
                    | StreamEvent::Available { .. }
                    | StreamEvent::Finished { .. }
                    | StreamEvent::Stopped { .. },
                ) => {}
                QuicEvent::Connected => {
                    p.connected = true;
                    p.close_at = None;
                    if is_client {
                        open_control(p);
                    }
                    let remote = p.conn.remote_address();
                    info!("peer {:#x} connected from {remote}", p.id);
                    self.events
                        .push_back(Event::Connected { peer: p.id, remote });
                }
                QuicEvent::ConnectionLost { reason } => {
                    if p.lost {
                        continue;
                    }
                    p.lost = true;
                    let observation = match &self.role {
                        Role::Client { verifier, .. } => verifier.observation(),
                        Role::Server { .. } => None,
                    };
                    let mapped = map_connection_error(&reason, observation, is_client);
                    info!("peer {:#x} disconnected: {mapped}", p.id);
                    self.events.push_back(Event::Disconnected {
                        peer: p.id,
                        reason: mapped,
                    });
                }
                QuicEvent::Stream(StreamEvent::Opened { dir }) => {
                    while let Some(id) = p.conn.streams().accept(dir) {
                        if dir == Dir::Bi && p.control.is_none() && p.untagged.is_none() {
                            p.untagged = Some(id);
                            read_stream(p, id);
                        } else {
                            // One Control stream per connection, nothing else.
                            let _ = p.conn.recv_stream(id).stop(PROTOCOL_VIOLATION_CODE);
                        }
                    }
                }
                QuicEvent::Stream(StreamEvent::Readable { id }) => read_stream(p, id),
                QuicEvent::DatagramReceived => {
                    while let Some(d) = p.conn.datagrams().recv() {
                        if d.first() == Some(&Lane::Motion.tag())
                            && d.len() - 1 <= Lane::Motion.max_frame_bytes()
                        {
                            p.inbox_motion.push_back(d.slice(1..));
                        }
                    }
                }
            }
        }
    }
}

// ── Free helpers on a peer ──────────────────────────────────────────────

fn fresh_peer_id(ids: &HashMap<PeerId, ConnectionHandle>) -> PeerId {
    loop {
        let id: u64 = rand::random();
        if id != 0 && !ids.contains_key(&id) {
            return id;
        }
    }
}

/// Phone side: open the Control stream right after the handshake and
/// stamp it with its tag byte.
fn open_control(p: &mut Peer) {
    let Some(stream) = p.conn.streams().open(Dir::Bi) else {
        warn!("could not open the control stream: no credit");
        return;
    };
    let mut out = OutQueue::default();
    out.push(Bytes::copy_from_slice(&[Lane::Control.tag()]));
    p.control = Some(ControlLane {
        stream,
        decoder: frame::Decoder::new(Lane::Control.max_frame_bytes()),
        out,
    });
}

/// Read everything available on `id` into the Control inbox.
fn read_stream(p: &mut Peer, id: StreamId) {
    let mut chunks: Vec<Bytes> = Vec::new();
    {
        let mut recv = p.conn.recv_stream(id);
        let Ok(mut reader) = recv.read(true) else {
            return;
        };
        // Until finished, reset or blocked: a finished or reset Control
        // stream means the peer is going; the close follows.
        while let Ok(Some(chunk)) = reader.next(usize::MAX) {
            chunks.push(chunk.bytes);
        }
        let _ = reader.finalize();
    }

    // Untagged: the first byte names the lane.
    if p.untagged == Some(id) {
        let Some(first) = chunks.iter().find_map(|c| c.first().copied()) else {
            return;
        };
        p.untagged = None;
        if Lane::from_tag(first) != Some(Lane::Control) {
            let _ = p.conn.recv_stream(id).stop(PROTOCOL_VIOLATION_CODE);
            return;
        }
        if let Some(i) = chunks.iter().position(|c| !c.is_empty()) {
            chunks[i] = chunks[i].slice(1..);
        }
        p.control = Some(ControlLane {
            stream: id,
            decoder: frame::Decoder::new(Lane::Control.max_frame_bytes()),
            out: OutQueue::default(),
        });
    }

    let peer_id = p.id;
    let Some(control) = p.control.as_mut().filter(|c| c.stream == id) else {
        return;
    };
    for c in &chunks {
        control.decoder.push(c);
    }
    loop {
        match control.decoder.next_frame() {
            Ok(Some(f)) => p.inbox_control.push_back(f),
            Ok(None) => break,
            Err(e) => {
                warn!("peer {peer_id:#x}: control stream: {e}");
                let _ = p.conn.recv_stream(id).stop(PROTOCOL_VIOLATION_CODE);
                break;
            }
        }
    }
}

/// The earlier of two optional instants.
fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

fn map_connection_error(
    e: &ConnectionError,
    observation: Option<Observation>,
    is_client: bool,
) -> DisconnectReason {
    if let Some(Observation::Rejected { expected, observed }) = observation {
        return DisconnectReason::IdentityChanged { expected, observed };
    }
    match e {
        ConnectionError::TimedOut => DisconnectReason::TimedOut,
        ConnectionError::Reset => DisconnectReason::Reset,
        ConnectionError::LocallyClosed => DisconnectReason::LocallyClosed,
        ConnectionError::ApplicationClosed(close) => DisconnectReason::ApplicationClosed {
            code: close.error_code.into_inner(),
            reason: String::from_utf8_lossy(&close.reason).into_owned(),
        },
        ConnectionError::ConnectionClosed(close)
            if u64::from(close.error_code) == ALPN_MISMATCH_CODE =>
        {
            DisconnectReason::AlpnMismatch
        }
        ConnectionError::ConnectionClosed(close)
            if u64::from(close.error_code) == CONNECTION_REFUSED_CODE =>
        {
            DisconnectReason::Refused
        }
        ConnectionError::TransportError(te) if u64::from(te.code) == ALPN_MISMATCH_CODE => {
            DisconnectReason::AlpnMismatch
        }
        ConnectionError::TransportError(te)
            if is_client && u64::from(te.code) >= 0x100 && u64::from(te.code) < 0x200 =>
        {
            DisconnectReason::Transport(format!("TLS handshake failed: {te}"))
        }
        other => DisconnectReason::Transport(other.to_string()),
    }
}
