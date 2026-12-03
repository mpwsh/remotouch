//! The pairing proof (SPEC.md §5.3): a phone shows it scanned the
//! computer's code without sending the code's secret.
//!
//! `mac = HMAC-SHA256(secret, LABEL ‖ exporter ‖ device key)`, where
//! `exporter` is this connection's TLS exporter under
//! [`crate::identity::PAIR_EXPORTER_LABEL`]. The exporter makes the
//! proof good for one connection only; the device key makes it good for
//! one phone only. Nothing in it reveals the secret.

use ring::hmac;

/// Domain separation for the MAC. Stable forever.
const LABEL: &[u8] = b"remotouch/pair/v1";

/// The proof a phone sends in `Hello`.
#[must_use]
pub fn pair_mac(secret: &[u8; 16], exporter: &[u8; 32], device_key: &[u8; 32]) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(LABEL);
    ctx.update(exporter);
    ctx.update(device_key);
    let mut out = [0u8; 32];
    out.copy_from_slice(ctx.sign().as_ref());
    out
}

/// Whether `mac` is the proof for this secret, connection and phone.
/// Constant-time.
#[must_use]
pub fn verify_pair_mac(
    secret: &[u8; 16],
    exporter: &[u8; 32],
    device_key: &[u8; 32],
    mac: &[u8; 32],
) -> bool {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let mut message = Vec::with_capacity(LABEL.len() + 64);
    message.extend_from_slice(LABEL);
    message.extend_from_slice(exporter);
    message.extend_from_slice(device_key);
    hmac::verify(&key, &message, mac).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proof_checks_out_for_the_same_inputs() {
        let mac = pair_mac(&[1; 16], &[2; 32], &[3; 32]);
        assert!(verify_pair_mac(&[1; 16], &[2; 32], &[3; 32], &mac));
    }

    #[test]
    fn the_proof_fails_for_another_secret_connection_or_phone() {
        let mac = pair_mac(&[1; 16], &[2; 32], &[3; 32]);
        assert!(
            !verify_pair_mac(&[9; 16], &[2; 32], &[3; 32], &mac),
            "secret"
        );
        assert!(
            !verify_pair_mac(&[1; 16], &[9; 32], &[3; 32], &mac),
            "connection"
        );
        assert!(
            !verify_pair_mac(&[1; 16], &[2; 32], &[9; 32], &mac),
            "phone"
        );
    }
}
