//! The server end to end on the simulated network: real QUIC, real
//! pairing proofs, a recording injector.

use std::net::SocketAddr;
use std::time::Duration;

use crossbeam_channel::Receiver;
use inject::mock::{Call, Recorder};
use inject::Mixer;
use protocol::pairing::PairingLink;
use protocol::{
    keys, ClientMessage, DeviceInfo, Hello, KickReason, Lane, Motion, MouseButton, Os, PairProof,
    Point, Refusal, ServerMessage,
};
use server_core::server::{Identity, Server};
use server_core::store::DeviceStore;
use server_core::{Command, ServerEvent};
use transport::identity::{CLIENT_AUTH_EXPORTER_LABEL, PAIR_EXPORTER_LABEL};
use transport::pair::pair_mac;
use transport::sim::{LinkSpec, NodeId, SimNet};
use transport::{Budget, ClientKey, Driver, PeerId, ServerIdentity};

const TICK: Duration = Duration::from_millis(2);
const SERVER_ADDR: &str = "10.0.0.1:47600";

fn addr(s: &str) -> SocketAddr {
    s.parse().expect("addr")
}

struct World {
    net: SimNet,
    server: NodeId,
    events: Receiver<ServerEvent>,
    recorder: Recorder,
    fingerprint: transport::Fingerprint,
    next_port: u16,
}

struct Phone {
    node: NodeId,
    peer: PeerId,
    key: ClientKey,
}

fn world() -> World {
    let _ = env_logger::builder().is_test(true).try_init();
    let identity = ServerIdentity::generate();
    let fingerprint = identity.fingerprint();
    let driver = Driver::new_server(&identity, 4, &Budget::server()).expect("driver");
    let recorder = Recorder::default();
    let (tx, events) = crossbeam_channel::unbounded();
    let mut server = Server::new(
        driver,
        Mixer::new(Box::new(recorder.clone()), Os::MacOs),
        DeviceStore::in_memory(),
        Identity {
            computer: device("office-mac", Os::MacOs),
            port: 47600,
            fingerprint,
        },
        4,
        tx,
    );
    server.set_addresses(vec!["10.0.0.1".parse().expect("ip")]);
    let mut net = SimNet::new(11);
    let server = net.add_node(server, addr(SERVER_ADDR));
    World {
        net,
        server,
        events,
        recorder,
        fingerprint,
        next_port: 5000,
    }
}

fn device(name: &str, os: Os) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
        model: "test".into(),
        os,
        os_version: "1".into(),
        app_version: "0.1.0".into(),
    }
}

impl World {
    fn server(&mut self) -> &mut Server {
        self.net
            .host_mut::<Server>(self.server)
            .expect("the server")
    }

    fn step(&mut self) {
        self.net.step(TICK);
        let now = self.net.now();
        self.server().pump(now);
    }

    fn run_for(&mut self, total: Duration) {
        let end = self.net.now() + total;
        while self.net.now() < end {
            self.step();
        }
    }

    fn command(&mut self, command: Command) {
        let now = self.net.now();
        self.server().handle_command(now, command);
    }

    /// Ask for a pairing code and read it off the window's events.
    fn offer(&mut self) -> PairingLink {
        self.command(Command::NewOffer);
        let mut link = None;
        while let Ok(event) = self.events.try_recv() {
            if let ServerEvent::Offer(Some(view)) = event {
                link = Some(view.link);
            }
        }
        link.expect("an offer")
    }

    /// A phone with its own key, connected (QUIC only, no hello yet).
    fn connect(&mut self, key: ClientKey) -> Phone {
        let driver = Driver::new_client(self.fingerprint, &Budget::client()).expect("client");
        let port = self.next_port;
        self.next_port += 1;
        let node = self.net.add_node(driver, addr(&format!("10.0.0.2:{port}")));
        let link = LinkSpec::clean(Duration::from_millis(3));
        self.net.set_link(self.server, node, link);
        let now = self.net.now();
        let peer = self
            .net
            .driver(node)
            .connect(now, addr(SERVER_ADDR))
            .expect("connect");
        for _ in 0..500 {
            if self.net.driver(node).is_connected(peer) {
                break;
            }
            self.step();
        }
        assert!(self.net.driver(node).is_connected(peer), "QUIC connected");
        Phone { node, peer, key }
    }

    fn hello(&mut self, phone: &Phone, pair: Option<&PairingLink>) -> Hello {
        let driver = self.net.driver(phone.node);
        let auth = driver
            .exporter(phone.peer, CLIENT_AUTH_EXPORTER_LABEL)
            .expect("auth exporter");
        let pair_exporter = driver
            .exporter(phone.peer, PAIR_EXPORTER_LABEL)
            .expect("pair exporter");
        Hello {
            features: 0,
            device_key: phone.key.public_key(),
            signature: phone.key.sign(&auth),
            device: device("Ana's iPhone", Os::Ios),
            pair: pair.map(|link| PairProof {
                offer: link.offer,
                mac: pair_mac(&link.secret, &pair_exporter, &phone.key.public_key()),
            }),
        }
    }

    fn send(&mut self, phone: &Phone, message: &ClientMessage) {
        let now = self.net.now();
        self.net
            .driver(phone.node)
            .send(now, phone.peer, Lane::Control, &protocol::encode(message))
            .expect("send");
    }

    fn send_motion(&mut self, phone: &Phone, motion: Motion) {
        let now = self.net.now();
        self.net
            .driver(phone.node)
            .send(now, phone.peer, Lane::Motion, &protocol::encode(&motion))
            .expect("send motion");
    }

    /// The next message the computer sends this phone.
    fn reply(&mut self, phone: &Phone) -> ServerMessage {
        for _ in 0..500 {
            if let Some(frame) = self.net.driver(phone.node).recv(phone.peer, Lane::Control) {
                return protocol::decode(&frame).expect("a server message");
            }
            self.step();
        }
        panic!("no reply from the computer");
    }

    fn pair(&mut self) -> Phone {
        let link = self.offer();
        let phone = self.connect(ClientKey::generate());
        let hello = self.hello(&phone, Some(&link));
        self.send(&phone, &ClientMessage::Hello(hello));
        let reply = self.reply(&phone);
        assert!(
            matches!(reply, ServerMessage::Welcome(ref w) if w.paired),
            "{reply:?}"
        );
        phone
    }
}

#[test]
fn a_phone_that_scanned_the_code_pairs() {
    let mut w = world();
    let _phone = w.pair();
    let mut paired = false;
    while let Ok(event) = w.events.try_recv() {
        paired |= matches!(event, ServerEvent::Paired { ref name } if name == "Ana's iPhone");
    }
    assert!(paired, "the window hears about it");
}

#[test]
fn a_paired_phone_comes_back_without_a_code() {
    let mut w = world();
    let phone = w.pair();
    let key = phone.key;
    let again = w.connect(key);
    let hello = w.hello(&again, None);
    w.send(&again, &ClientMessage::Hello(hello));
    let reply = w.reply(&again);
    assert!(
        matches!(reply, ServerMessage::Welcome(ref welcome) if !welcome.paired),
        "{reply:?}"
    );
}

#[test]
fn a_phone_that_never_paired_is_refused() {
    let mut w = world();
    let phone = w.connect(ClientKey::generate());
    let hello = w.hello(&phone, None);
    w.send(&phone, &ClientMessage::Hello(hello));
    assert_eq!(w.reply(&phone), ServerMessage::Refused(Refusal::Unpaired));
}

#[test]
fn a_wrong_secret_is_refused() {
    let mut w = world();
    let mut link = w.offer();
    link.secret[0] ^= 1;
    let phone = w.connect(ClientKey::generate());
    let hello = w.hello(&phone, Some(&link));
    w.send(&phone, &ClientMessage::Hello(hello));
    assert_eq!(w.reply(&phone), ServerMessage::Refused(Refusal::BadProof));
}

#[test]
fn a_code_works_once() {
    let mut w = world();
    let link = w.offer();
    let first = w.connect(ClientKey::generate());
    let hello = w.hello(&first, Some(&link));
    w.send(&first, &ClientMessage::Hello(hello));
    assert!(matches!(w.reply(&first), ServerMessage::Welcome(_)));

    let second = w.connect(ClientKey::generate());
    let hello = w.hello(&second, Some(&link));
    w.send(&second, &ClientMessage::Hello(hello));
    assert_eq!(
        w.reply(&second),
        ServerMessage::Refused(Refusal::PairingUsed)
    );
}

#[test]
fn an_expired_code_is_refused() {
    let mut w = world();
    let link = w.offer();
    w.run_for(server_core::offers::OFFER_LIFETIME + Duration::from_secs(1));
    let phone = w.connect(ClientKey::generate());
    let hello = w.hello(&phone, Some(&link));
    w.send(&phone, &ClientMessage::Hello(hello));
    assert_eq!(
        w.reply(&phone),
        ServerMessage::Refused(Refusal::PairingExpired)
    );
}

#[test]
fn a_hello_replayed_on_another_connection_is_refused() {
    let mut w = world();
    let link = w.offer();
    // A hello made on one connection, captured, and sent on another.
    let victim = w.connect(ClientKey::generate());
    let captured = w.hello(&victim, Some(&link));
    let attacker = w.connect(ClientKey::generate());
    w.send(&attacker, &ClientMessage::Hello(captured));
    assert_eq!(
        w.reply(&attacker),
        ServerMessage::Refused(Refusal::BadProof)
    );
}

#[test]
fn movement_survives_lost_packets_and_clicks_land_where_the_pointer_was() {
    let mut w = world();
    let phone = w.pair();
    w.recorder.clear();
    let px = protocol::messages::POINTER_UNITS_PER_PX;
    // Packet 2 is lost: only 1 and 3 arrive.
    w.send_motion(
        &phone,
        Motion {
            seq: 1,
            pointer: Point { x: 10 * px, y: 0 },
            scroll: Point::default(),
        },
    );
    w.send_motion(
        &phone,
        Motion {
            seq: 3,
            pointer: Point {
                x: 30 * px,
                y: 5 * px,
            },
            scroll: Point::default(),
        },
    );
    // The click happened at 40 px, before its Motion arrived.
    w.send(
        &phone,
        &ClientMessage::Button {
            button: MouseButton::Left,
            down: true,
            at: Point {
                x: 40 * px,
                y: 5 * px,
            },
            seq: 4,
        },
    );
    w.run_for(Duration::from_millis(100));
    let calls = w.recorder.calls();
    let moved: (f64, f64) = calls.iter().fold((0.0, 0.0), |(x, y), c| match c {
        Call::Move(dx, dy) => (x + dx, y + dy),
        _ => (x, y),
    });
    assert_eq!(moved, (40.0, 5.0), "{calls:?}");
    assert_eq!(calls.last(), Some(&Call::Button(MouseButton::Left, true)));
}

#[test]
fn a_disconnected_phone_lets_go_of_its_keys() {
    let mut w = world();
    let phone = w.pair();
    w.send(
        &phone,
        &ClientMessage::Key {
            usage: keys::LEFT_SHIFT,
            down: true,
        },
    );
    w.run_for(Duration::from_millis(50));
    w.recorder.clear();
    let mut id = None;
    while let Ok(event) = w.events.try_recv() {
        if let ServerEvent::Devices(devices) = event {
            id = devices.first().map(|d| d.id.clone());
        }
    }
    w.command(Command::Disconnect(id.expect("a device")));
    assert_eq!(
        w.reply(&phone),
        ServerMessage::Kicked(KickReason::Disconnected)
    );
    assert!(w
        .recorder
        .calls()
        .contains(&Call::Key(keys::LEFT_SHIFT, false)));
}

#[test]
fn a_forgotten_phone_must_scan_again() {
    let mut w = world();
    let phone = w.pair();
    let mut id = None;
    while let Ok(event) = w.events.try_recv() {
        if let ServerEvent::Devices(devices) = event {
            id = devices.first().map(|d| d.id.clone());
        }
    }
    w.command(Command::Forget(id.expect("a device")));
    assert_eq!(
        w.reply(&phone),
        ServerMessage::Kicked(KickReason::Forgotten)
    );
    w.run_for(Duration::from_millis(500));
    let again = w.connect(phone.key);
    let hello = w.hello(&again, None);
    w.send(&again, &ClientMessage::Hello(hello));
    assert_eq!(w.reply(&again), ServerMessage::Refused(Refusal::Unpaired));
}

#[test]
fn pausing_tells_every_phone_and_ignores_input() {
    let mut w = world();
    let phone = w.pair();
    w.command(Command::SetPaused(true));
    assert_eq!(w.reply(&phone), ServerMessage::InputPaused(true));
    w.recorder.clear();
    w.send(&phone, &ClientMessage::Text("ignored".into()));
    w.run_for(Duration::from_millis(50));
    assert_eq!(w.recorder.calls(), []);
}

#[test]
fn a_full_computer_refuses_a_new_phone_without_pairing_it() {
    let mut w = world();
    let _phones: Vec<Phone> = (0..4).map(|_| w.pair()).collect();
    let link = w.offer();
    let fifth = w.connect(ClientKey::generate());
    let hello = w.hello(&fifth, Some(&link));
    w.send(&fifth, &ClientMessage::Hello(hello));
    assert_eq!(w.reply(&fifth), ServerMessage::Refused(Refusal::Full));
    let mut paired = false;
    while let Ok(event) = w.events.try_recv() {
        paired |= matches!(event, ServerEvent::Paired { .. });
    }
    assert!(!paired, "the refused phone is not stored as paired");
}
