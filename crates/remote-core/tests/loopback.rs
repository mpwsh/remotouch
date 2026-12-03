//! The phone's session against the real server, over loopback UDP, each
//! on its own threads as in the apps: pair with a code, type, move,
//! reconnect without the code.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use inject::mock::{Call, Recorder};
use protocol::{ClientMessage, DeviceInfo, Motion, Os, Point};
use remote_core::{Session, SessionEvent, Target};
use server_core::{Command, Config, Handle, ServerEvent};
use transport::ClientKey;

const WAIT: Duration = Duration::from_secs(5);

fn device(name: &str, os: Os) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
        model: "test".into(),
        os,
        os_version: "1".into(),
        app_version: "0.1.0".into(),
    }
}

fn server() -> (Handle, Recorder, std::path::PathBuf) {
    let _ = env_logger::builder().is_test(true).try_init();
    let dir = std::env::temp_dir().join(format!("remotouch-loop-{}", rand::random::<u64>()));
    let recorder = Recorder::default();
    let handle = server_core::spawn(
        Config {
            data_dir: dir.clone(),
            port: 0,
            max_phones: 4,
            computer: device("test-mac", Os::MacOs),
        },
        Box::new(recorder.clone()),
    )
    .expect("the server starts");
    (handle, recorder, dir)
}

fn next<T: Clone>(rx: &Receiver<T>, mut want: impl FnMut(&T) -> bool) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = rx.recv_timeout(left).expect("the event came in time");
        if want(&event) {
            return event;
        }
    }
}

fn wait_for(recorder: &Recorder, want: impl Fn(&[Call]) -> bool) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if want(&recorder.calls()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("not injected in time: {:?}", recorder.calls());
}

#[test]
fn a_phone_pairs_types_moves_and_comes_back() {
    let (server, recorder, dir) = server();
    server.send(Command::NewOffer);
    let ServerEvent::Offer(Some(offer)) =
        next(&server.events, |e| matches!(e, ServerEvent::Offer(Some(_))))
    else {
        unreachable!("next() waited for an offer");
    };
    let localhost = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let key_dir = dir.join("phone");
    let key = ClientKey::load_or_create(&key_dir.join("device.key")).expect("key");
    let phone = Session::spawn(key, device("Ana's iPhone", Os::Ios)).expect("session");

    phone.connect(Target {
        fingerprint: offer.link.fingerprint,
        addresses: localhost.clone(),
        port: server.port,
        pair: Some((offer.link.offer, offer.link.secret)),
    });
    let welcome = next(&phone.events, |e| matches!(e, SessionEvent::Welcome(_)));
    assert!(
        matches!(welcome, SessionEvent::Welcome(ref w) if w.paired && w.computer.name == "test-mac")
    );

    phone.control(ClientMessage::Text("hola".into()));
    phone.motion(Motion {
        seq: 1,
        pointer: Point { x: 160, y: 0 },
        scroll: Point::default(),
    });
    wait_for(&recorder, |calls| {
        calls.contains(&Call::Text("hola".into())) && calls.contains(&Call::Move(10.0, 0.0))
    });

    // A new session with the same key needs no code.
    drop(phone);
    let key = ClientKey::load_or_create(&key_dir.join("device.key")).expect("key");
    let phone = Session::spawn(key, device("Ana's iPhone", Os::Ios)).expect("session");
    phone.connect(Target {
        fingerprint: offer.link.fingerprint,
        addresses: localhost,
        port: server.port,
        pair: None,
    });
    let welcome = next(&phone.events, |e| matches!(e, SessionEvent::Welcome(_)));
    assert!(matches!(welcome, SessionEvent::Welcome(ref w) if !w.paired));
    drop(phone);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_computer_that_is_not_there_is_unreachable() {
    let key = ClientKey::generate();
    let phone = Session::spawn(key, device("x", Os::Ios)).expect("session");
    phone.connect(Target {
        fingerprint: [9; 32],
        // TEST-NET-1: never answers.
        addresses: vec!["192.0.2.1".parse().expect("ip")],
        port: 47600,
        pair: None,
    });
    let event = phone
        .events
        .recv_timeout(remote_core::session::DIAL_TIMEOUT + Duration::from_secs(3))
        .expect("an answer");
    assert_eq!(event, SessionEvent::Unreachable);
}
