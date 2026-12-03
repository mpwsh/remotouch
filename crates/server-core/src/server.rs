//! The computer's logic (SPEC.md §5, §6), sans-IO like the driver it
//! owns: `now` comes in with every call, and the network loop
//! ([`crate::net`]) or a test's simulator moves the datagrams.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use inject::Mixer;
use protocol::pairing::PairingLink;
use protocol::{
    ClientMessage, DeviceInfo, Hello, KickReason, Lane, Motion, Refusal, ServerMessage, Welcome,
};
use transport::identity::{verify_ed25519, CLIENT_AUTH_EXPORTER_LABEL, PAIR_EXPORTER_LABEL};
use transport::pair::verify_pair_mac;
use transport::{DisconnectReason, Driver, DriverHost, Event, Fingerprint, PeerId};

use crate::offers::Offers;
use crate::store::{unix_now, DeviceId, DeviceStore};
use crate::{Command, DeviceView, OfferView, ServerEvent};

/// How long a connection may take to send its `Hello`.
pub const HELLO_DEADLINE: Duration = Duration::from_secs(5);

/// How long a refusal or a kick has to reach the phone before the
/// connection closes.
const CLOSE_GRACE: Duration = Duration::from_millis(200);

/// What the computer tells phones about itself.
#[derive(Debug, Clone)]
pub struct Identity {
    /// Name, OS and version.
    pub computer: DeviceInfo,
    /// The port it listens on.
    pub port: u16,
    /// Its key's fingerprint.
    pub fingerprint: Fingerprint,
}

#[derive(Debug)]
struct Admitted {
    id: DeviceId,
    connected_since: u64,
    last_motion: Option<Motion>,
    /// Pointer and scroll totals already applied.
    pointer: protocol::Point,
    scroll: protocol::Point,
}

#[derive(Debug)]
enum Client {
    AwaitingHello {
        deadline: Instant,
    },
    Admitted(Admitted),
    /// Refused or kicked; closing.
    Leaving,
}

/// The computer: one driver, its phones, and the input they drive.
pub struct Server {
    driver: Driver,
    mixer: Mixer,
    store: DeviceStore,
    offers: Offers,
    clients: HashMap<PeerId, Client>,
    events: Sender<ServerEvent>,
    identity: Identity,
    addresses: Vec<IpAddr>,
    max_phones: usize,
    /// The expiry the window was last told about, to say when it passes.
    offer_shown: Option<Instant>,
}

impl DriverHost for Server {
    fn driver(&mut self) -> &mut Driver {
        &mut self.driver
    }
}

impl Server {
    /// A server over `driver`, with its paired phones in `store`.
    #[must_use]
    pub fn new(
        driver: Driver,
        mixer: Mixer,
        store: DeviceStore,
        identity: Identity,
        max_phones: usize,
        events: Sender<ServerEvent>,
    ) -> Self {
        let server = Self {
            driver,
            mixer,
            store,
            offers: Offers::default(),
            clients: HashMap::new(),
            events,
            identity,
            addresses: crate::addresses::lan_addresses(),
            max_phones,
            offer_shown: None,
        };
        server.publish_devices();
        server
    }

    /// Replace the addresses the pairing code carries (tests use a
    /// simulated network's).
    pub fn set_addresses(&mut self, addresses: Vec<IpAddr>) {
        self.addresses = addresses;
    }

    /// When [`Self::pump`] must run next if nothing arrives first.
    #[must_use]
    pub fn next_deadline(&mut self) -> Option<Instant> {
        let hellos = self.clients.values().filter_map(|c| match c {
            Client::AwaitingHello { deadline } => Some(*deadline),
            _ => None,
        });
        self.driver
            .next_deadline()
            .into_iter()
            .chain(hellos)
            .chain(self.offer_shown)
            .min()
    }

    /// Do a command from the window.
    pub fn handle_command(&mut self, now: Instant, command: Command) {
        match command {
            Command::NewOffer => {
                let _ = self.offers.create(now);
                self.publish_offer(now);
            }
            Command::CancelOffer => {
                self.offers.cancel();
                self.publish_offer(now);
            }
            Command::Disconnect(id) => {
                if let Some(peer) = self.peer_of(&id) {
                    self.kick(now, peer, KickReason::Disconnected);
                }
            }
            Command::Forget(id) => {
                if let Some(peer) = self.peer_of(&id) {
                    self.kick(now, peer, KickReason::Forgotten);
                }
                self.store.forget(&id);
                self.publish_devices();
            }
            Command::SetPaused(paused) => {
                self.mixer.set_paused(paused);
                let message = protocol::encode(&ServerMessage::InputPaused(paused));
                for peer in self.admitted_peers() {
                    let _ = self.driver.send(now, peer, Lane::Control, &message);
                }
                let _ = self.events.send(ServerEvent::Paused(paused));
            }
            Command::RefreshAddresses => {
                self.addresses = crate::addresses::lan_addresses();
                self.publish_offer(now);
            }
        }
    }

    /// Everything that arrived, and every timer that is due.
    pub fn pump(&mut self, now: Instant) {
        self.driver.handle_timeouts(now);
        let events: Vec<Event> = self.driver.drain_events().collect();
        for event in events {
            match event {
                Event::Connected { peer, remote } => {
                    log::info!("connection from {remote}");
                    self.clients.insert(
                        peer,
                        Client::AwaitingHello {
                            deadline: now + HELLO_DEADLINE,
                        },
                    );
                }
                Event::Disconnected { peer, reason } => self.gone(peer, &reason),
            }
        }
        for peer in self.driver.readable() {
            while let Some(frame) = self.driver.recv(peer, Lane::Control) {
                self.on_control(now, peer, &frame);
            }
            while let Some(datagram) = self.driver.recv(peer, Lane::Motion) {
                self.on_motion(peer, &datagram);
            }
        }
        let late: Vec<PeerId> = self
            .clients
            .iter()
            .filter(|(_, c)| matches!(c, Client::AwaitingHello { deadline } if *deadline <= now))
            .map(|(peer, _)| *peer)
            .collect();
        for peer in late {
            log::info!("peer {peer:#x} sent no hello in time");
            self.clients.insert(peer, Client::Leaving);
            self.driver.close(now, peer, "no hello");
        }
        if self.offer_shown.is_some_and(|at| at <= now) {
            self.publish_offer(now);
        }
    }

    /// Close every connection (the app is quitting).
    pub fn shutdown(&mut self, now: Instant) {
        let peers: Vec<PeerId> = self.clients.keys().copied().collect();
        for peer in peers {
            self.mixer.release_all(peer);
            self.driver
                .close(now, peer, "the computer is closing remotouch");
        }
    }

    // ── Messages ────────────────────────────────────────────────────

    fn on_control(&mut self, now: Instant, peer: PeerId, frame: &[u8]) {
        let message = match protocol::decode::<ClientMessage>(frame) {
            Ok(message) => message,
            Err(e) => {
                log::warn!("peer {peer:#x}: unreadable message: {e}");
                return;
            }
        };
        match (self.clients.get(&peer), message) {
            (Some(Client::AwaitingHello { .. }), ClientMessage::Hello(hello)) => {
                self.on_hello(now, peer, &hello);
            }
            (Some(Client::Admitted(_)), message) => self.on_input(peer, message),
            (Some(Client::AwaitingHello { .. }), _) => {
                log::warn!("peer {peer:#x}: a message before hello");
                self.refuse(now, peer, Refusal::BadProof);
            }
            _ => {}
        }
    }

    fn on_hello(&mut self, now: Instant, peer: PeerId, hello: &Hello) {
        let (Some(auth), Some(pair_exporter)) = (
            self.driver.exporter(peer, CLIENT_AUTH_EXPORTER_LABEL),
            self.driver.exporter(peer, PAIR_EXPORTER_LABEL),
        ) else {
            return;
        };
        if !verify_ed25519(&hello.device_key, &auth, &hello.signature) {
            log::warn!("peer {peer:#x}: the device key's signature does not check out");
            self.refuse(now, peer, Refusal::BadProof);
            return;
        }
        let id = DeviceId::of_key(&hello.device_key);
        // Full: say so before a code is spent or a new phone is stored,
        // or it would be listed as paired without ever getting in. The
        // same phone on a new connection replaces its old one, so it
        // never counts against itself.
        if self.peer_of(&id).is_none() && self.admitted_peers().len() >= self.max_phones {
            self.refuse(now, peer, Refusal::Full);
            return;
        }
        let paired = if let Some(proof) = &hello.pair {
            let secret = match self.offers.check(&proof.offer, now) {
                Ok(secret) => secret,
                Err(refusal) => {
                    // A phone already paired that scans an old code just
                    // reconnects; anyone else hears why not.
                    if self.store.get(&id).is_none() {
                        self.refuse(now, peer, refusal);
                        return;
                    }
                    self.admit(now, peer, id, hello, false);
                    return;
                }
            };
            if !verify_pair_mac(&secret, &pair_exporter, &hello.device_key, &proof.mac) {
                log::warn!("peer {peer:#x}: a pairing proof that does not check out");
                if self.offers.failed(&proof.offer) {
                    self.publish_offer(now);
                }
                self.refuse(now, peer, Refusal::BadProof);
                return;
            }
            self.offers.spend(&proof.offer);
            self.store.pair(id.clone(), &hello.device);
            self.publish_offer(now);
            let _ = self.events.send(ServerEvent::Paired {
                name: hello.device.name.clone(),
            });
            true
        } else if self.store.get(&id).is_some() {
            false
        } else {
            self.refuse(now, peer, Refusal::Unpaired);
            return;
        };
        self.admit(now, peer, id, hello, paired);
    }

    fn admit(&mut self, now: Instant, peer: PeerId, id: DeviceId, hello: &Hello, paired: bool) {
        // The same phone on a new connection replaces its old one.
        if let Some(old) = self.peer_of(&id) {
            self.mixer.release_all(old);
            self.clients.insert(old, Client::Leaving);
            self.driver.close(now, old, "replaced by a new connection");
        }
        if self.admitted_peers().len() >= self.max_phones {
            self.refuse(now, peer, Refusal::Full);
            return;
        }
        self.store.seen(&id, Some(&hello.device));
        self.driver.admit(peer);
        self.clients.insert(
            peer,
            Client::Admitted(Admitted {
                id,
                connected_since: unix_now(),
                last_motion: None,
                pointer: protocol::Point::default(),
                scroll: protocol::Point::default(),
            }),
        );
        let welcome = ServerMessage::Welcome(Welcome {
            features: protocol::FEATURES,
            computer: self.identity.computer.clone(),
            keyboard_layout: inject::layout_name(),
            paired,
            input_paused: self.mixer.paused(),
        });
        let _ = self
            .driver
            .send(now, peer, Lane::Control, &protocol::encode(&welcome));
        log::info!("{} connected", hello.device.name);
        self.publish_devices();
    }

    fn on_input(&mut self, peer: PeerId, message: ClientMessage) {
        match message {
            ClientMessage::Key { usage, down } => self.mixer.key(peer, usage, down),
            ClientMessage::Text(text) => {
                let text: String = text.chars().take(protocol::MAX_TEXT_CHARS).collect();
                self.mixer.text(&text);
            }
            ClientMessage::Chord { mods, key } => self.mixer.chord(mods, key),
            ClientMessage::Action(action) => self.mixer.action(action),
            ClientMessage::Button {
                button,
                down,
                at,
                seq,
            } => {
                // Catch up to where the pointer was when it happened: the
                // movement before a click may still be in flight, and
                // Motion older than it must not move the pointer back.
                if let Some(Client::Admitted(a)) = self.clients.get_mut(&peer) {
                    let after = Motion {
                        seq,
                        pointer: at,
                        scroll: a.scroll,
                    };
                    if a.last_motion.is_none_or(|last| after.is_newer_than(&last)) {
                        a.last_motion = Some(after);
                    }
                }
                self.apply_pointer(peer, at);
                self.mixer.button(peer, button, down);
            }
            ClientMessage::ReleaseAll => self.mixer.release_all(peer),
            ClientMessage::Rename(name) => {
                if let Some(Client::Admitted(a)) = self.clients.get(&peer) {
                    let id = a.id.clone();
                    self.store.rename(&id, &name);
                    self.publish_devices();
                }
            }
            ClientMessage::Hello(_) => log::warn!("peer {peer:#x}: a second hello"),
        }
    }

    fn on_motion(&mut self, peer: PeerId, datagram: &[u8]) {
        let Ok(motion) = protocol::decode::<Motion>(datagram) else {
            return;
        };
        let Some(Client::Admitted(a)) = self.clients.get_mut(&peer) else {
            return;
        };
        if a.last_motion
            .is_some_and(|last| !motion.is_newer_than(&last))
        {
            return; // late or duplicated: a newer total is already applied
        }
        a.last_motion = Some(motion);
        let scroll = motion.scroll.since(a.scroll);
        a.scroll = motion.scroll;
        self.apply_pointer(peer, motion.pointer);
        let per_notch = f64::from(protocol::messages::SCROLL_UNITS_PER_NOTCH);
        self.mixer.scroll(
            f64::from(scroll.x) / per_notch,
            f64::from(scroll.y) / per_notch,
        );
    }

    fn apply_pointer(&mut self, peer: PeerId, total: protocol::Point) {
        let Some(Client::Admitted(a)) = self.clients.get_mut(&peer) else {
            return;
        };
        let step = total.since(a.pointer);
        a.pointer = total;
        let per_px = f64::from(protocol::messages::POINTER_UNITS_PER_PX);
        self.mixer
            .move_by(f64::from(step.x) / per_px, f64::from(step.y) / per_px);
    }

    // ── Leaving ─────────────────────────────────────────────────────

    fn refuse(&mut self, now: Instant, peer: PeerId, refusal: Refusal) {
        log::info!("peer {peer:#x} refused: {refusal:?}");
        let message = protocol::encode(&ServerMessage::Refused(refusal));
        let _ = self.driver.send(now, peer, Lane::Control, &message);
        self.clients.insert(peer, Client::Leaving);
        self.driver.close_after(now, peer, CLOSE_GRACE);
    }

    fn kick(&mut self, now: Instant, peer: PeerId, reason: KickReason) {
        self.mixer.release_all(peer);
        let message = protocol::encode(&ServerMessage::Kicked(reason));
        let _ = self.driver.send(now, peer, Lane::Control, &message);
        self.clients.insert(peer, Client::Leaving);
        self.driver.close_after(now, peer, CLOSE_GRACE);
        self.publish_devices();
    }

    fn gone(&mut self, peer: PeerId, reason: &DisconnectReason) {
        self.mixer.release_all(peer);
        if let Some(Client::Admitted(a)) = self.clients.remove(&peer) {
            log::info!("{} left: {reason}", a.id);
            self.store.seen(&a.id, None);
            self.publish_devices();
        }
    }

    // ── To the window ───────────────────────────────────────────────

    fn admitted_peers(&self) -> Vec<PeerId> {
        self.clients
            .iter()
            .filter(|(_, c)| matches!(c, Client::Admitted(_)))
            .map(|(peer, _)| *peer)
            .collect()
    }

    fn peer_of(&self, id: &DeviceId) -> Option<PeerId> {
        self.clients.iter().find_map(|(peer, c)| match c {
            Client::Admitted(a) if &a.id == id => Some(*peer),
            _ => None,
        })
    }

    fn publish_devices(&self) {
        let connected: HashMap<&DeviceId, u64> = self
            .clients
            .values()
            .filter_map(|c| match c {
                Client::Admitted(a) => Some((&a.id, a.connected_since)),
                _ => None,
            })
            .collect();
        let devices = self
            .store
            .devices()
            .iter()
            .map(|d| DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                model: d.model.clone(),
                os: d.os,
                os_version: d.os_version.clone(),
                connected_since: connected.get(&d.id).copied(),
                last_seen: d.last_seen,
            })
            .collect();
        let _ = self.events.send(ServerEvent::Devices(devices));
    }

    fn publish_offer(&mut self, now: Instant) {
        let view = self.offers.live(now).map(|offer| OfferView {
            link: PairingLink {
                name: self.identity.computer.name.clone(),
                addresses: self.addresses.clone(),
                port: self.identity.port,
                fingerprint: self.identity.fingerprint.0,
                offer: offer.id,
                secret: offer.secret,
            },
            expires_at: offer.expires_at,
        });
        self.offer_shown = view.as_ref().map(|v| v.expires_at);
        let _ = self.events.send(ServerEvent::Offer(view));
    }
}
