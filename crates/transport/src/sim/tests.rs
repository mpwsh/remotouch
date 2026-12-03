//! The transport's behaviour on the simulated network.

use std::net::SocketAddr;
use std::time::Duration;

use protocol::Lane;

use super::{LinkSpec, NodeId, SimNet};
use crate::config::Budget;
use crate::driver::{DisconnectReason, Driver, Event, PeerId};
use crate::identity::{ServerIdentity, CLIENT_AUTH_EXPORTER_LABEL, PAIR_EXPORTER_LABEL};

const TICK: Duration = Duration::from_millis(2);
const SERVER_ADDR: &str = "10.0.0.1:47600";
const CLIENT_ADDR: &str = "10.0.0.2:5000";

fn addr(s: &str) -> SocketAddr {
    s.parse().expect("addr")
}

struct Pair {
    net: SimNet,
    server: NodeId,
    client: NodeId,
}

fn pair_with(client: impl FnOnce(&ServerIdentity) -> Driver) -> Pair {
    let _ = env_logger::builder().is_test(true).try_init();
    let identity = ServerIdentity::generate();
    let server_driver = Driver::new_server(&identity, 8, &Budget::server()).expect("server");
    let client_driver = client(&identity);
    let mut net = SimNet::new(7);
    let server = net.add_node(server_driver, addr(SERVER_ADDR));
    let client = net.add_node(client_driver, addr(CLIENT_ADDR));
    net.set_link(server, client, LinkSpec::clean(Duration::from_millis(3)));
    Pair {
        net,
        server,
        client,
    }
}

fn pair() -> Pair {
    pair_with(|id| Driver::new_client(id.fingerprint(), &Budget::client()).expect("client"))
}

/// Connect and wait for both sides: `(client's id for the server,
/// server's id for the client)`.
fn connect(p: &mut Pair) -> (PeerId, PeerId) {
    let now = p.net.now();
    let server_peer = p
        .net
        .driver(p.client)
        .connect(now, addr(SERVER_ADDR))
        .expect("connect");
    let (server, client) = (p.server, p.client);
    let mut client_peer = None;
    let ok = p.net.run_until(Duration::from_secs(2), TICK, |net| {
        for ev in net.driver(server).drain_events() {
            if let Event::Connected { peer, .. } = ev {
                client_peer = Some(peer);
            }
        }
        client_peer.is_some() && net.driver(client).is_connected(server_peer)
    });
    assert!(ok, "the handshake did not complete");
    (server_peer, client_peer.expect("accepted"))
}

fn client_disconnect_reason(p: &mut Pair, within: Duration) -> Option<DisconnectReason> {
    let client = p.client;
    let mut reason = None;
    p.net.run_until(within, TICK, |net| {
        for ev in net.driver(client).drain_events() {
            if let Event::Disconnected { reason: r, .. } = ev {
                reason = Some(r);
            }
        }
        reason.is_some()
    });
    reason
}

#[test]
fn control_frames_cross_in_both_directions_in_order() {
    let mut p = pair();
    let (server_peer, client_peer) = connect(&mut p);
    let (server, client) = (p.server, p.client);
    let now = p.net.now();
    for word in [&b"one"[..], b"two", b"three"] {
        p.net
            .driver(client)
            .send(now, server_peer, Lane::Control, word)
            .expect("send");
    }
    let mut got = Vec::new();
    p.net.run_until(Duration::from_secs(1), TICK, |net| {
        while let Some(f) = net.driver(server).recv(client_peer, Lane::Control) {
            got.push(f.to_vec());
        }
        got.len() == 3
    });
    assert_eq!(got, [b"one".to_vec(), b"two".to_vec(), b"three".to_vec()]);

    let now = p.net.now();
    p.net
        .driver(server)
        .send(now, client_peer, Lane::Control, b"welcome")
        .expect("reply");
    let mut reply = None;
    p.net.run_until(Duration::from_secs(1), TICK, |net| {
        reply = net.driver(client).recv(server_peer, Lane::Control);
        reply.is_some()
    });
    assert_eq!(reply.as_deref(), Some(&b"welcome"[..]));
}

#[test]
fn motion_datagrams_arrive_without_their_tag() {
    let mut p = pair();
    let (server_peer, client_peer) = connect(&mut p);
    let (server, client) = (p.server, p.client);
    let now = p.net.now();
    p.net
        .driver(client)
        .send(now, server_peer, Lane::Motion, &[1, 2, 3])
        .expect("send");
    let mut got = None;
    p.net.run_until(Duration::from_secs(1), TICK, |net| {
        got = net.driver(server).recv(client_peer, Lane::Motion);
        got.is_some()
    });
    assert_eq!(got.as_deref(), Some(&[1u8, 2, 3][..]));
}

#[test]
fn a_motion_packet_over_budget_is_refused_before_it_leaves() {
    let mut p = pair();
    let (server_peer, _) = connect(&mut p);
    let client = p.client;
    let now = p.net.now();
    let big = vec![0u8; Lane::Motion.max_frame_bytes() + 1];
    assert!(p
        .net
        .driver(client)
        .send(now, server_peer, Lane::Motion, &big)
        .is_err());
}

#[test]
fn both_ends_derive_the_same_exporters_and_another_connection_differs() {
    let mut p = pair();
    let (server_peer, client_peer) = connect(&mut p);
    let (server, client) = (p.server, p.client);
    let at_client = p
        .net
        .driver(client)
        .exporter(server_peer, PAIR_EXPORTER_LABEL);
    let at_server = p
        .net
        .driver(server)
        .exporter(client_peer, PAIR_EXPORTER_LABEL);
    assert!(at_client.is_some());
    assert_eq!(at_client, at_server);
    let auth = p
        .net
        .driver(client)
        .exporter(server_peer, CLIENT_AUTH_EXPORTER_LABEL);
    assert_ne!(auth, at_client, "labels separate the two exporters");

    let mut q = pair();
    let (other_server_peer, _) = connect(&mut q);
    let other = q
        .net
        .driver(q.client)
        .exporter(other_server_peer, PAIR_EXPORTER_LABEL);
    assert_ne!(other, at_client, "each connection has its own exporter");
}

#[test]
fn a_computer_with_another_key_is_refused_in_the_handshake() {
    let impostor = ServerIdentity::generate();
    let mut p = pair_with(|_| {
        Driver::new_client(impostor.fingerprint(), &Budget::client()).expect("client")
    });
    let now = p.net.now();
    p.net
        .driver(p.client)
        .connect(now, addr(SERVER_ADDR))
        .expect("connect");
    let reason = client_disconnect_reason(&mut p, Duration::from_secs(2));
    assert!(
        matches!(reason, Some(DisconnectReason::IdentityChanged { .. })),
        "{reason:?}"
    );
}

#[test]
fn an_app_speaking_another_protocol_version_is_told_so() {
    let mut p = pair_with(|id| {
        Driver::new_client_with_alpn(id.fingerprint(), &Budget::client(), b"remotouch/0")
            .expect("client")
    });
    let now = p.net.now();
    p.net
        .driver(p.client)
        .connect(now, addr(SERVER_ADDR))
        .expect("connect");
    let reason = client_disconnect_reason(&mut p, Duration::from_secs(2));
    assert_eq!(reason, Some(DisconnectReason::AlpnMismatch));
}

#[test]
fn a_phone_that_goes_silent_is_dropped_within_the_idle_timeout() {
    let mut p = pair();
    let (_, client_peer) = connect(&mut p);
    let (server, client) = (p.server, p.client);
    p.net.set_link(
        server,
        client,
        LinkSpec::clean(Duration::from_millis(3)).with_loss(1.0),
    );
    let started = p.net.now();
    let mut gone_after = None;
    p.net.run_until(Duration::from_secs(10), TICK, |net| {
        let now = net.now();
        for ev in net.driver(server).drain_events() {
            if let Event::Disconnected { peer, reason } = ev {
                assert_eq!(peer, client_peer);
                assert_eq!(reason, DisconnectReason::TimedOut);
                gone_after = Some(now - started);
            }
        }
        gone_after.is_some()
    });
    let gone_after = gone_after.expect("the server noticed");
    assert!(gone_after <= Duration::from_secs(6), "{gone_after:?}");
}

#[test]
fn unadmitted_connections_from_one_address_are_capped() {
    let identity = ServerIdentity::generate();
    let server_driver = Driver::new_server(&identity, 8, &Budget::server()).expect("server");
    let mut net = SimNet::new(3);
    let server = net.add_node(server_driver, addr(SERVER_ADDR));
    let mut clients = Vec::new();
    for port in 5000..5004 {
        let driver = Driver::new_client(identity.fingerprint(), &Budget::client()).expect("c");
        let node = net.add_node(driver, addr(&format!("10.0.0.2:{port}")));
        net.set_link(server, node, LinkSpec::clean(Duration::from_millis(3)));
        let now = net.now();
        let peer = net
            .driver(node)
            .connect(now, addr(SERVER_ADDR))
            .expect("connect");
        clients.push((node, peer));
        net.run_for(Duration::from_millis(100), TICK);
    }
    let connected = clients
        .iter()
        .filter(|(node, peer)| net.driver(*node).is_connected(*peer))
        .count();
    assert_eq!(connected, 3, "three seats per address in the waiting room");
}
