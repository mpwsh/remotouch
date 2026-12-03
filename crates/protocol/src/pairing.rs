//! The pairing link (SPEC.md §5.2), shown by the computer as a QR code:
//!
//! ```text
//! remotouch://pair?v=1&n=<name>&a=<addr>,<addr>&p=<port>&f=<fingerprint>&i=<offer>&s=<secret>
//! ```
//!
//! The secret proves the phone scanned the code in person; it is never
//! sent over the network ([`crate::PairProof`]). A link is a URL so the
//! phone's own camera app can open it too.
//!
//! ```
//! use protocol::pairing::PairingLink;
//!
//! let link = PairingLink {
//!     name: "office-mac".into(),
//!     addresses: vec!["192.168.1.20".parse().unwrap()],
//!     port: 47600,
//!     fingerprint: [1; 32],
//!     offer: [2; 8],
//!     secret: [3; 16],
//! };
//! let url = link.to_url();
//! assert!(url.starts_with("remotouch://pair?v=1&"));
//! assert_eq!(url.parse::<PairingLink>(), Ok(link));
//! ```

use std::fmt::{self, Write as _};
use std::net::IpAddr;
use std::str::FromStr;

use base64::Engine;

/// The link's scheme and path.
pub const PREFIX: &str = "remotouch://pair?";

/// The link format this build writes and reads.
const VERSION: &str = "1";

/// Addresses a link may carry; more are ignored.
pub const MAX_ADDRESSES: usize = 8;

/// Everything a phone needs to find, trust and pair with a computer.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingLink {
    /// The computer's name, for the phone's list.
    pub name: String,
    /// Every LAN address the computer has, IPv4 first.
    pub addresses: Vec<IpAddr>,
    /// The UDP port it listens on.
    pub port: u16,
    /// SHA-256 of the computer's public key: the phone pins it.
    pub fingerprint: [u8; 32],
    /// Which pairing offer this is.
    pub offer: [u8; 8],
    /// The pairing secret.
    pub secret: [u8; 16],
}

impl fmt::Debug for PairingLink {
    /// Everything but the secret, which never goes to a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingLink")
            .field("name", &self.name)
            .field("addresses", &self.addresses)
            .field("port", &self.port)
            .field("offer", &b64(&self.offer))
            .finish_non_exhaustive()
    }
}

impl PairingLink {
    /// The link as a URL, for the QR code.
    #[must_use]
    pub fn to_url(&self) -> String {
        let addresses = self
            .addresses
            .iter()
            .take(MAX_ADDRESSES)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{PREFIX}v={VERSION}&n={}&a={addresses}&p={}&f={}&i={}&s={}",
            percent_encode(&self.name),
            self.port,
            b64(&self.fingerprint),
            b64(&self.offer),
            b64(&self.secret),
        )
    }
}

/// Why a scanned text is not a pairing link this build can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// It is not a `remotouch://pair` link at all.
    NotALink,
    /// A newer app made it.
    NewerVersion,
    /// A part is missing or malformed: the name of the part.
    Malformed(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::NotALink => f.write_str("not a remotouch pairing link"),
            ParseError::NewerVersion => f.write_str("pairing link from a newer version"),
            ParseError::Malformed(part) => write!(f, "pairing link: bad or missing `{part}`"),
        }
    }
}

impl std::error::Error for ParseError {}

impl FromStr for PairingLink {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        let query = text
            .trim()
            .strip_prefix(PREFIX)
            .ok_or(ParseError::NotALink)?;
        let mut version = None;
        let mut name = None;
        let mut addresses = None;
        let mut port = None;
        let mut fingerprint = None;
        let mut offer = None;
        let mut secret = None;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "v" => version = Some(value),
                "n" => name = percent_decode(value),
                "a" => addresses = Some(value),
                "p" => port = value.parse::<u16>().ok(),
                "f" => fingerprint = unb64::<32>(value),
                "i" => offer = unb64::<8>(value),
                "s" => secret = unb64::<16>(value),
                // A later version may add parts; this one ignores them.
                _ => {}
            }
        }
        match version {
            Some(VERSION) => {}
            Some(_) => return Err(ParseError::NewerVersion),
            None => return Err(ParseError::Malformed("v")),
        }
        let addresses: Vec<IpAddr> = addresses
            .ok_or(ParseError::Malformed("a"))?
            .split(',')
            .filter_map(|a| a.parse().ok())
            .take(MAX_ADDRESSES)
            .collect();
        if addresses.is_empty() {
            return Err(ParseError::Malformed("a"));
        }
        Ok(Self {
            name: crate::clamp_name(&name.ok_or(ParseError::Malformed("n"))?),
            addresses,
            port: port.filter(|p| *p != 0).ok_or(ParseError::Malformed("p"))?,
            fingerprint: fingerprint.ok_or(ParseError::Malformed("f"))?,
            offer: offer.ok_or(ParseError::Malformed("i"))?,
            secret: secret.ok_or(ParseError::Malformed("s"))?,
        })
    }
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64<const N: usize>(text: &str) -> Option<[u8; N]> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .ok()?
        .try_into()
        .ok()
}

/// Percent-encode everything but RFC 3986's unreserved characters.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Undo [`percent_encode`]; `+` reads as a space, as forms write it.
/// `None` for a broken escape or bytes that are not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut input = text.bytes();
    while let Some(byte) = input.next() {
        match byte {
            b'%' => {
                let hi = char::from(input.next()?).to_digit(16)?;
                let lo = char::from(input.next()?).to_digit(16)?;
                bytes.push(u8::try_from(hi * 16 + lo).ok()?);
            }
            b'+' => bytes.push(b' '),
            other => bytes.push(other),
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PairingLink {
        PairingLink {
            name: "Mara's MacBook Pro".into(),
            addresses: vec![
                "192.168.1.20".parse().unwrap(),
                "fd00::1:2".parse().unwrap(),
            ],
            port: 47600,
            fingerprint: [0xAB; 32],
            offer: [0x01; 8],
            secret: [0xFE; 16],
        }
    }

    #[test]
    fn a_link_roundtrips_through_its_url() {
        let link = sample();
        assert_eq!(link.to_url().parse::<PairingLink>(), Ok(link));
    }

    #[test]
    fn a_name_with_spaces_and_accents_survives() {
        let mut link = sample();
        link.name = "Escritorio de Iñaki & co".into();
        let url = link.to_url();
        assert!(!url.contains(' '), "{url}");
        assert_eq!(url.parse::<PairingLink>().map(|l| l.name), Ok(link.name));
    }

    #[test]
    fn other_text_is_not_a_link() {
        assert_eq!(
            "https://example.com".parse::<PairingLink>(),
            Err(ParseError::NotALink)
        );
    }

    #[test]
    fn a_newer_version_is_named_as_such() {
        let url = sample().to_url().replace("v=1", "v=2");
        assert_eq!(url.parse::<PairingLink>(), Err(ParseError::NewerVersion));
    }

    #[test]
    fn a_short_secret_is_malformed() {
        let url = sample().to_url();
        let cut = &url[..url.len() - 4];
        assert_eq!(cut.parse::<PairingLink>(), Err(ParseError::Malformed("s")));
    }

    #[test]
    fn a_link_with_no_usable_address_is_malformed() {
        let mut link = sample();
        link.addresses.clear();
        assert_eq!(
            link.to_url().parse::<PairingLink>(),
            Err(ParseError::Malformed("a"))
        );
    }

    #[test]
    fn debug_output_never_shows_the_secret() {
        let shown = format!("{:?}", sample());
        assert!(!shown.contains("secret"), "{shown}");
        assert!(!shown.contains(&b64(&[0xFE; 16])), "{shown}");
    }
}
