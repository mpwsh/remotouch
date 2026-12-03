//! Identities (SPEC.md §5.1), from baucord's: the computer's Ed25519
//! key with the self-signed certificate made from it at start, the
//! phone's device key, and the phone's pinning verifier.
//!
//! The phone pins the computer's [`Fingerprint`] — SHA-256 over the
//! certificate's `SubjectPublicKeyInfo` — that the pairing code carried.
//! A certificate with any other key is refused inside the TLS
//! handshake, before the phone sends a byte. Expiry and CA chains play
//! no part. There is no key rotation in 1.0: a computer that loses its
//! key is paired again.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fmt, fs};

use base64::Engine;
use log::info;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

use crate::der;

#[cfg(any(test, feature = "server"))]
mod server;
#[cfg(any(test, feature = "server"))]
pub use server::ServerIdentity;

/// TLS exporter label for the device-key proof in `Hello`. Stable
/// forever.
pub const CLIENT_AUTH_EXPORTER_LABEL: &[u8] = b"remotouch-client-auth";
/// TLS exporter label for the pairing proof (SPEC.md §5.3). Stable
/// forever.
pub const PAIR_EXPORTER_LABEL: &[u8] = b"remotouch-pair";
/// Length of either exported value.
pub const EXPORTER_BYTES: usize = 32;

/// The name the phone dials; the verifier ignores it.
const SERVER_NAME: &str = "remotouch";

// ── Fingerprint ─────────────────────────────────────────────────────────

/// SHA-256 over a `SubjectPublicKeyInfo` DER: the pinned identity.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// The fingerprint of a public key given as its DER
    /// `SubjectPublicKeyInfo`.
    #[must_use]
    pub fn of_spki(spki_der: &[u8]) -> Self {
        Self(crate::sha256::digest(spki_der))
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SHA256:{}",
            base64::engine::general_purpose::STANDARD_NO_PAD.encode(self.0)
        )
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

// ── Device key ──────────────────────────────────────────────────────────

/// The phone's own Ed25519 key: generated on first launch, stored as
/// PKCS#8 in app storage, never leaves the phone. Its signature over
/// the connection's exporter in `Hello` is how the computer knows a
/// paired phone again.
pub struct ClientKey {
    key: ring::signature::Ed25519KeyPair,
}

impl fmt::Debug for ClientKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientKey")
            .field("public_key", &short_hex(&self.public_key()))
            .finish_non_exhaustive()
    }
}

impl ClientKey {
    /// Load the key at `path`, or generate one there.
    ///
    /// # Errors
    /// I/O failure, or an unreadable existing key (never overwritten).
    pub fn load_or_create(path: &Path) -> Result<Self, IdentityError> {
        if path.exists() {
            let der = fs::read(path).map_err(|e| IdentityError::Io(path.to_path_buf(), e))?;
            return Self::from_pkcs8(&der)
                .map_err(|e| IdentityError::ClientKey(path.to_path_buf(), e));
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| IdentityError::Io(dir.to_path_buf(), e))?;
        }
        let rng = ring::rand::SystemRandom::new();
        let doc = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| IdentityError::ClientKey(path.to_path_buf(), "keygen failed".into()))?;
        write_private(path, doc.as_ref())?;
        info!("generated a device key at {}", path.display());
        Self::from_pkcs8(doc.as_ref()).map_err(|e| IdentityError::ClientKey(path.to_path_buf(), e))
    }

    /// A fresh key that lives only in memory, for tests.
    ///
    /// # Panics
    /// If the system RNG fails, which `ring` treats as unrecoverable.
    #[must_use]
    pub fn generate() -> Self {
        let rng = ring::rand::SystemRandom::new();
        let doc =
            ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("system RNG available");
        Self::from_pkcs8(doc.as_ref()).expect("freshly generated key parses")
    }

    /// # Errors
    /// Not a PKCS#8 Ed25519 key.
    pub fn from_pkcs8(der: &[u8]) -> Result<Self, String> {
        ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(der)
            .map(|key| Self { key })
            .map_err(|e| format!("not an Ed25519 PKCS#8 key: {e}"))
    }

    /// The raw 32-byte public key.
    #[must_use]
    pub fn public_key(&self) -> [u8; 32] {
        use ring::signature::KeyPair as _;
        let mut out = [0u8; 32];
        out.copy_from_slice(self.key.public_key().as_ref());
        out
    }

    /// Sign `message` (the client-auth exporter); 64 bytes.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key.sign(message).as_ref().to_vec()
    }
}

/// Verify an Ed25519 signature with a raw 32-byte public key.
#[must_use]
pub fn verify_ed25519(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(message, signature)
        .is_ok()
}

fn short_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().take(8).fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

// ── Errors ──────────────────────────────────────────────────────────────

/// What went wrong loading or making the computer's identity or a
/// device key.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    /// A key file could not be read or written.
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    /// The computer's key could not be made or parsed.
    #[cfg(any(test, feature = "server"))]
    #[error("identity key {0}: {1}")]
    Key(PathBuf, rcgen::Error),
    /// The device key file is unusable.
    #[error("device key {0}: {1}")]
    ClientKey(PathBuf, String),
    /// The self-signed certificate could not be made from the key.
    #[cfg(any(test, feature = "server"))]
    #[error("certificate generation: {0}")]
    Certificate(rcgen::Error),
    /// rustls refused the configuration built from the identity.
    #[error("TLS configuration: {0}")]
    Tls(rustls::Error),
}

/// Write a new private key file, readable by its owner only. Refuses to
/// overwrite.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), IdentityError> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| IdentityError::Io(path.to_path_buf(), e))?;
    file.write_all(bytes)
        .map_err(|e| IdentityError::Io(path.to_path_buf(), e))
}

// ── Pinning ─────────────────────────────────────────────────────────────

/// What the verifier saw during the last handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    /// The presented key was the pinned one.
    Accepted {
        /// The computer's key.
        fingerprint: Fingerprint,
    },
    /// Refused: another key.
    Rejected {
        /// The pinned key.
        expected: Fingerprint,
        /// The key presented.
        observed: Fingerprint,
    },
}

/// A rustls verifier that accepts one public key instead of walking a
/// CA chain.
#[derive(Debug)]
pub struct PinnedVerifier {
    pin: Fingerprint,
    observation: Mutex<Option<Observation>>,
    provider: Arc<CryptoProvider>,
}

impl PinnedVerifier {
    /// A verifier that accepts `pin` only.
    #[must_use]
    pub fn new(pin: Fingerprint) -> Arc<Self> {
        Arc::new(Self {
            pin,
            observation: Mutex::new(None),
            provider: Arc::new(rustls::crypto::ring::default_provider()),
        })
    }

    /// What the last handshake presented.
    ///
    /// # Panics
    /// If the lock is poisoned: a panic while recording, a bug.
    #[must_use]
    pub fn observation(&self) -> Option<Observation> {
        *self.observation.lock().expect("observation lock")
    }

    /// The rustls client configuration built around this verifier: TLS
    /// 1.3 only, our ALPN, no early data.
    ///
    /// # Errors
    /// Only if rustls refuses the protocol-version selection.
    pub fn client_crypto(self: &Arc<Self>) -> Result<Arc<rustls::ClientConfig>, IdentityError> {
        let mut config = rustls::ClientConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(IdentityError::Tls)?
            .dangerous()
            .with_custom_certificate_verifier(self.clone())
            .with_no_client_auth();
        config.alpn_protocols = vec![protocol::ALPN.to_vec()];
        config.enable_early_data = false;
        Ok(Arc::new(config))
    }

    /// The server name to dial with; the verifier ignores it.
    #[must_use]
    pub fn server_name() -> &'static str {
        SERVER_NAME
    }

    /// Decide on a presented certificate. Pure; exposed for tests.
    #[must_use]
    pub fn decide(&self, cert_der: &[u8]) -> Option<Observation> {
        let observed = Fingerprint::of_spki(der::certificate_spki(cert_der)?);
        Some(if observed == self.pin {
            Observation::Accepted {
                fingerprint: observed,
            }
        } else {
            Observation::Rejected {
                expected: self.pin,
                observed,
            }
        })
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let Some(obs) = self.decide(end_entity.as_ref()) else {
            return Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::BadEncoding,
            ));
        };
        *self.observation.lock().expect("observation lock") = Some(obs);
        match obs {
            Observation::Accepted { .. } => Ok(ServerCertVerified::assertion()),
            Observation::Rejected { .. } => Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            )),
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        // QUIC is TLS 1.3 only.
        Err(rustls::Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_key_survives_a_reload_and_signs_verifiably() {
        let dir = std::env::temp_dir().join(format!("remotouch-ck-{}", rand::random::<u64>()));
        let path = dir.join("device.key");
        let key = ClientKey::load_or_create(&path).expect("create");
        let again = ClientKey::load_or_create(&path).expect("load");
        assert_eq!(key.public_key(), again.public_key());
        let sig = key.sign(b"exporter");
        assert!(verify_ed25519(&key.public_key(), b"exporter", &sig));
        assert!(!verify_ed25519(&key.public_key(), b"other", &sig));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_verifier_accepts_the_pinned_key() {
        let id = ServerIdentity::generate();
        let v = PinnedVerifier::new(id.fingerprint());
        assert_eq!(
            v.decide(id.cert_der()),
            Some(Observation::Accepted {
                fingerprint: id.fingerprint()
            })
        );
    }

    #[test]
    fn the_verifier_rejects_any_other_key() {
        let pinned = ServerIdentity::generate();
        let other = ServerIdentity::generate();
        let v = PinnedVerifier::new(pinned.fingerprint());
        assert_eq!(
            v.decide(other.cert_der()),
            Some(Observation::Rejected {
                expected: pinned.fingerprint(),
                observed: other.fingerprint()
            })
        );
    }
}
