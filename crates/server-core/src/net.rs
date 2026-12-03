//! The network thread: one UDP socket, the server, and a loop that
//! sleeps until a datagram, a command or the next deadline — never on
//! a short fixed timer.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use inject::{Injector, Mixer};
use protocol::DeviceInfo;
use transport::{Budget, Driver, DriverHost, Fingerprint, ServerIdentity, SocketWatcher, UdpIo};

use crate::server::{Identity, Server};
use crate::store::DeviceStore;
use crate::{Command, ServerEvent};

/// How the server starts.
#[derive(Debug, Clone)]
pub struct Config {
    /// Where the identity key and the paired phones are kept.
    pub data_dir: PathBuf,
    /// The UDP port to listen on (0: any free one).
    pub port: u16,
    /// Phones connected at once.
    pub max_phones: usize,
    /// What the computer says it is.
    pub computer: DeviceInfo,
}

/// Why the server did not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The port is taken (another copy of the app, or another program).
    #[error("port {0} is in use")]
    PortInUse(u16),
    /// The identity key could not be loaded or made.
    #[error("identity: {0}")]
    Identity(#[from] transport::IdentityError),
    /// The paired phones could not be read.
    #[error("paired phones: {0}")]
    Store(std::io::Error),
    /// Anything else about the socket or the thread.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

enum Wake {
    Readable,
    Command(Command),
    Stop,
}

/// The window's handle on the running server.
pub struct Handle {
    tx: Sender<Wake>,
    /// What the server reports.
    pub events: Receiver<ServerEvent>,
    /// The computer's key: what phones pin.
    pub fingerprint: Fingerprint,
    /// The port it listens on.
    pub port: u16,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    /// Send a command to the server.
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(Wake::Command(command));
    }
}

impl Drop for Handle {
    /// Close every connection and wait for the thread.
    fn drop(&mut self) {
        let _ = self.tx.send(Wake::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Start the server on its own thread.
///
/// # Errors
/// The port is taken, the identity or the paired phones cannot be
/// loaded, or the socket or thread cannot be made.
pub fn spawn(config: Config, injector: Box<dyn Injector>) -> Result<Handle, StartError> {
    let (identity, _) = ServerIdentity::load_or_create(&config.data_dir)?;
    let store = DeviceStore::load(&config.data_dir).map_err(StartError::Store)?;
    let budget = Budget::server();
    let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.port));
    let udp = UdpIo::bind(addr, budget.socket_buffer_bytes).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            StartError::PortInUse(config.port)
        } else {
            StartError::Io(e)
        }
    })?;
    // The port asked for, or the one the system picked for port 0.
    let port = udp.local_addr()?.port();
    let driver = Driver::new_server(&identity, config.max_phones, &budget)?;
    let fingerprint = identity.fingerprint();
    let (tx, rx) = crossbeam_channel::unbounded();
    let (events_tx, events) = crossbeam_channel::unbounded();
    let watcher_tx = tx.clone();
    let watcher = SocketWatcher::spawn(udp.read_waiter()?, move || {
        watcher_tx.send(Wake::Readable).is_ok()
    })?;
    let server = Server::new(
        driver,
        Mixer::new(injector, inject::current_os()),
        store,
        Identity {
            computer: config.computer,
            port,
            fingerprint,
        },
        config.max_phones,
        events_tx,
    );
    let thread = thread::Builder::new()
        .name("network".into())
        .spawn(move || run(server, udp, &watcher, &rx))?;
    log::info!("listening on UDP {addr}, identity {fingerprint}");
    Ok(Handle {
        tx,
        events,
        fingerprint,
        port,
        thread: Some(thread),
    })
}

fn run(mut server: Server, mut udp: UdpIo, watcher: &SocketWatcher, rx: &Receiver<Wake>) {
    loop {
        let wake = match server.next_deadline() {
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
                let driver = server.driver();
                if let Err(e) = udp.recv_batch(|d| driver.handle_datagram(now, d)) {
                    log::warn!("receive failed: {e}");
                }
                watcher.ack();
            }
            Some(Wake::Command(command)) => server.handle_command(now, command),
            Some(Wake::Stop) => {
                server.shutdown(now);
                flush(&mut server, &mut udp);
                return;
            }
            None => {}
        }
        server.pump(now);
        flush(&mut server, &mut udp);
    }
}

fn flush(server: &mut Server, udp: &mut UdpIo) {
    let driver = server.driver();
    driver.set_max_gso_segments(udp.max_gso_segments());
    while let Some(t) = driver.poll_transmit() {
        udp.send(&t);
    }
}
