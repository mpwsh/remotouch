//! The computer's identity: its key on disk and the certificate it
//! presents. Compiled only with the `server` feature — a phone verifies
//! certificates and never makes one.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use log::info;
use rcgen::{CertificateParams, KeyPair, PublicKeyData, PKCS_ED25519};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use super::{write_private, Fingerprint, IdentityError, SERVER_NAME};

/// Certificate validity. Cosmetic — the phone ignores expiry.
const CERT_VALIDITY_YEARS: i32 = 20;
/// Mean Gregorian year, for turning the wall clock into a year number.
const SECONDS_PER_YEAR: u64 = 31_556_952;
/// The key's file name in the identity directory.
const KEY_FILE: &str = "identity.key";

/// The computer's key and its current certificate.
pub struct ServerIdentity {
    key: KeyPair,
    cert_der: Vec<u8>,
    fingerprint: Fingerprint,
}

impl ServerIdentity {
    /// A fresh in-memory identity (tests and the simulator).
    ///
    /// # Panics
    /// Only if the crypto provider cannot generate an Ed25519 key.
    #[must_use]
    pub fn generate() -> Self {
        let key = KeyPair::generate_for(&PKCS_ED25519).expect("Ed25519 keygen");
        Self::from_key(key).expect("self-signed certificate")
    }

    fn from_key(key: KeyPair) -> Result<Self, IdentityError> {
        let cert_der = issue_certificate(&key)?;
        let fingerprint = Fingerprint::of_spki(&key.subject_public_key_info());
        Ok(Self {
            key,
            cert_der,
            fingerprint,
        })
    }

    /// Load `<dir>/identity.key`, creating the directory and a new key
    /// if absent. Returns whether a key was created.
    ///
    /// # Errors
    /// Filesystem or key-parse failures; a corrupt key file is an error,
    /// never silently replaced (every paired phone pins it).
    pub fn load_or_create(dir: &Path) -> Result<(Self, bool), IdentityError> {
        fs::create_dir_all(dir).map_err(|e| IdentityError::Io(dir.to_path_buf(), e))?;
        let key_path = dir.join(KEY_FILE);
        let (key, created) = if key_path.exists() {
            let pem = fs::read_to_string(&key_path)
                .map_err(|e| IdentityError::Io(key_path.clone(), e))?;
            let key =
                KeyPair::from_pem(&pem).map_err(|e| IdentityError::Key(key_path.clone(), e))?;
            (key, false)
        } else {
            let key = KeyPair::generate_for(&PKCS_ED25519).map_err(IdentityError::Certificate)?;
            write_private(&key_path, key.serialize_pem().as_bytes())?;
            info!("generated a new identity key at {}", key_path.display());
            (key, true)
        };
        Ok((Self::from_key(key)?, created))
    }

    /// The key's fingerprint: what phones pin.
    #[must_use]
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The certificate's DER bytes, for the pinning tests.
    #[cfg(test)]
    #[must_use]
    pub fn cert_der(&self) -> &[u8] {
        &self.cert_der
    }

    /// The rustls server configuration: TLS 1.3 only, our ALPN, no
    /// early data.
    ///
    /// # Errors
    /// rustls rejects the key/certificate pair (cannot happen for a key
    /// just generated, but the error is passed on, not unwrapped).
    pub fn server_crypto(&self) -> Result<Arc<rustls::ServerConfig>, IdentityError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.serialize_der()));
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(IdentityError::Tls)?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(self.cert_der.clone())], key)
            .map_err(IdentityError::Tls)?;
        config.alpn_protocols = vec![protocol::ALPN.to_vec()];
        config.max_early_data_size = 0;
        Ok(Arc::new(config))
    }
}

fn issue_certificate(key: &KeyPair) -> Result<Vec<u8>, IdentityError> {
    let mut params = CertificateParams::new(vec![SERVER_NAME.to_string()])
        .map_err(IdentityError::Certificate)?;
    // Validity is cosmetic and the certificate is made again on every
    // start, so whole years are precise enough.
    let year = 1970
        + i32::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
                / SECONDS_PER_YEAR,
        )
        .unwrap_or(2026);
    params.not_before = rcgen::date_time_ymd(year - 1, 1, 1);
    params.not_after = rcgen::date_time_ymd(year + CERT_VALIDITY_YEARS, 1, 1);
    let cert = params
        .self_signed(key)
        .map_err(IdentityError::Certificate)?;
    Ok(cert.der().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_identity_keeps_its_fingerprint() {
        let dir = std::env::temp_dir().join(format!("remotouch-id-{}", rand::random::<u64>()));
        let (first, created) = ServerIdentity::load_or_create(&dir).expect("create");
        assert!(created);
        let (again, created) = ServerIdentity::load_or_create(&dir).expect("reload");
        assert!(!created);
        assert_eq!(again.fingerprint(), first.fingerprint());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_key_file_is_an_error_not_a_new_key() {
        let dir = std::env::temp_dir().join(format!("remotouch-bad-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join(KEY_FILE), "not a key").expect("write");
        assert!(ServerIdentity::load_or_create(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
