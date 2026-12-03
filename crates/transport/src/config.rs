//! Per-side transport budgets, from baucord's, sized for a LAN remote:
//! tiny buffers, a short idle timeout so a phone that walks away is
//! dropped (and its keys released) within seconds.

use std::sync::Arc;
use std::time::Duration;

use quinn_proto::{AckFrequencyConfig, IdleTimeout, MtuDiscoveryConfig, TransportConfig, VarInt};

/// One side's transport budget.
#[derive(Debug, Clone)]
pub struct Budget {
    /// No traffic for this long ⇒ the connection is dead.
    pub max_idle_timeout: Duration,
    /// Send a PING when idle for this long.
    pub keep_alive_interval: Option<Duration>,
    /// Peer-advertised ack delay bound.
    pub max_ack_delay: Duration,
    /// Buffered inbound DATAGRAM frames not yet read by the app.
    pub datagram_receive_buffer: usize,
    /// Outbound DATAGRAM frames waiting for a packet. When full, the
    /// oldest goes: Motion totals make the newest the only one that
    /// matters.
    pub datagram_send_buffer: usize,
    /// Flow-control credit we grant the peer per stream.
    pub stream_receive_window: u64,
    /// Flow-control credit we grant the peer for the whole connection.
    pub receive_window: u64,
    /// Unacknowledged stream data we hold.
    pub send_window: u64,
    /// What the congestion controller assumes the round trip is before
    /// it has measured one.
    pub initial_rtt: Duration,
    /// Kernel UDP socket buffer target, send and receive.
    pub socket_buffer_bytes: usize,
}

/// Datagram MTU everything assumes until discovery raises it.
pub const INITIAL_MTU: u16 = 1200;

/// How long either side waits without a packet before the connection
/// is dead (SPEC.md §4.1). Short on purpose: the computer releases what
/// a phone holds when it goes.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(5);

impl Budget {
    /// The phone: it keeps the connection alive, once a second.
    #[must_use]
    pub fn client() -> Self {
        Self {
            max_idle_timeout: IDLE_TIMEOUT,
            keep_alive_interval: Some(Duration::from_secs(1)),
            max_ack_delay: Duration::from_millis(10),
            datagram_receive_buffer: 16 * 1024,
            datagram_send_buffer: 4 * 1024,
            stream_receive_window: 64 * 1024,
            receive_window: 256 * 1024,
            send_window: 256 * 1024,
            initial_rtt: Duration::from_millis(20),
            socket_buffer_bytes: 256 * 1024,
        }
    }

    /// The computer: a few phones at most.
    #[must_use]
    pub fn server() -> Self {
        Self {
            max_idle_timeout: IDLE_TIMEOUT,
            keep_alive_interval: Some(Duration::from_secs(2)),
            max_ack_delay: Duration::from_millis(10),
            datagram_receive_buffer: 64 * 1024,
            datagram_send_buffer: 4 * 1024,
            stream_receive_window: 64 * 1024,
            receive_window: 256 * 1024,
            send_window: 256 * 1024,
            initial_rtt: Duration::from_millis(20),
            socket_buffer_bytes: 1024 * 1024,
        }
    }

    /// The quinn-proto configuration for this budget: one bidi stream
    /// (Control), no unidirectional ones.
    ///
    /// # Panics
    /// If a window exceeds the QUIC varint range (2^62), which no budget
    /// here approaches.
    #[must_use]
    pub fn transport_config(&self) -> Arc<TransportConfig> {
        let mut cfg = TransportConfig::default();
        cfg.max_idle_timeout(Some(
            IdleTimeout::try_from(self.max_idle_timeout).expect("idle timeout fits a varint"),
        ));
        cfg.keep_alive_interval(self.keep_alive_interval);
        let mut ack = AckFrequencyConfig::default();
        ack.max_ack_delay(Some(self.max_ack_delay));
        cfg.ack_frequency_config(Some(ack));
        cfg.datagram_receive_buffer_size(Some(self.datagram_receive_buffer));
        cfg.datagram_send_buffer_size(self.datagram_send_buffer);
        cfg.stream_receive_window(varint(self.stream_receive_window));
        cfg.receive_window(varint(self.receive_window));
        cfg.send_window(self.send_window);
        cfg.max_concurrent_uni_streams(VarInt::from_u32(0));
        cfg.max_concurrent_bidi_streams(VarInt::from_u32(1));
        cfg.initial_rtt(self.initial_rtt);
        cfg.initial_mtu(INITIAL_MTU);
        cfg.min_mtu(INITIAL_MTU);
        cfg.mtu_discovery_config(Some(MtuDiscoveryConfig::default()));
        Arc::new(cfg)
    }
}

fn varint(v: u64) -> VarInt {
    VarInt::from_u64(v).expect("window fits a varint")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_budgets_build_a_transport_config() {
        let _ = Budget::client().transport_config();
        let _ = Budget::server().transport_config();
    }

    #[test]
    fn both_sides_keep_alive_well_inside_the_idle_timeout() {
        for budget in [Budget::client(), Budget::server()] {
            let every = budget.keep_alive_interval.expect("a keep-alive");
            assert!(every * 2 <= budget.max_idle_timeout, "{every:?}");
        }
    }
}
