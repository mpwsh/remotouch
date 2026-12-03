//! The smallest DER reader that can pull the `SubjectPublicKeyInfo` out
//! of an X.509 certificate (from baucord, without the extensions its
//! key rotation reads).
//!
//! Why not `x509-parser`: it brings nine crates into the phone for one
//! field. rustls has already checked that the certificate is well-formed
//! enough to sign the handshake with, and any certificate this fails to
//! walk is simply refused. Only definite-length encodings are accepted
//! (DER forbids indefinite length).

/// One TLV element.
#[derive(Debug, Clone, Copy)]
struct Tlv<'a> {
    tag: u8,
    /// The content octets.
    content: &'a [u8],
    /// Tag + length + content, i.e. the whole encoded element.
    raw: &'a [u8],
}

const TAG_INTEGER: u8 = 0x02;
const TAG_SEQUENCE: u8 = 0x30;
/// `[0] EXPLICIT` (the version field).
const TAG_CTX_0: u8 = 0xA0;

/// Read one element from the front of `input`; returns it and the rest.
fn read_tlv(input: &[u8]) -> Option<(Tlv<'_>, &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first_len, rest) = rest.split_first()?;
    let (len, rest) = if first_len & 0x80 == 0 {
        (usize::from(first_len), rest)
    } else {
        let n = usize::from(first_len & 0x7F);
        // At most four length octets are plausible for anything handled
        // here; zero means indefinite length, which DER forbids.
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let mut len = 0usize;
        for &b in &rest[..n] {
            len = (len << 8) | usize::from(b);
        }
        (len, &rest[n..])
    };
    if rest.len() < len {
        return None;
    }
    let (content, after) = rest.split_at(len);
    let raw_len = input.len() - after.len();
    Some((
        Tlv {
            tag,
            content,
            raw: &input[..raw_len],
        },
        after,
    ))
}

/// Read an element and require a specific tag.
fn expect_tlv(input: &[u8], tag: u8) -> Option<(Tlv<'_>, &[u8])> {
    let (tlv, rest) = read_tlv(input)?;
    (tlv.tag == tag).then_some((tlv, rest))
}

/// The complete `SubjectPublicKeyInfo` element of a certificate, tag and
/// length included: what the fingerprint hashes.
pub(crate) fn certificate_spki(der: &[u8]) -> Option<&[u8]> {
    let (cert, _) = expect_tlv(der, TAG_SEQUENCE)?;
    let (tbs, _) = expect_tlv(cert.content, TAG_SEQUENCE)?;
    let mut rest = tbs.content;
    // version [0] EXPLICIT — optional.
    if rest.first() == Some(&TAG_CTX_0) {
        rest = read_tlv(rest)?.1;
    }
    rest = expect_tlv(rest, TAG_INTEGER)?.1; // serialNumber
    rest = expect_tlv(rest, TAG_SEQUENCE)?.1; // signature AlgorithmIdentifier
    rest = expect_tlv(rest, TAG_SEQUENCE)?.1; // issuer
    rest = expect_tlv(rest, TAG_SEQUENCE)?.1; // validity
    rest = expect_tlv(rest, TAG_SEQUENCE)?.1; // subject
    let (spki, _) = expect_tlv(rest, TAG_SEQUENCE)?;
    Some(spki.raw)
}

#[cfg(test)]
mod tests {
    use rcgen::{CertificateParams, KeyPair, PublicKeyData, PKCS_ED25519};

    use super::*;

    fn sample_cert() -> (Vec<u8>, KeyPair) {
        let key = KeyPair::generate_for(&PKCS_ED25519).expect("keygen");
        let params = CertificateParams::new(vec!["remotouch".to_string()]).expect("params");
        let cert = params.self_signed(&key).expect("sign");
        (cert.der().to_vec(), key)
    }

    #[test]
    fn the_spki_found_is_the_one_rcgen_reports() {
        let (der, key) = sample_cert();
        assert_eq!(
            certificate_spki(&der),
            Some(key.subject_public_key_info().as_slice())
        );
    }

    #[test]
    fn truncated_input_is_rejected_not_panicked() {
        let (der, _) = sample_cert();
        for cut in [0, 1, 5, der.len() / 2] {
            assert!(certificate_spki(&der[..cut]).is_none(), "cut at {cut}");
        }
        assert!(read_tlv(&[0x30, 0x84]).is_none());
        assert!(read_tlv(&[0x30, 0x80]).is_none());
    }
}
