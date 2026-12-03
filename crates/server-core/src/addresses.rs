//! The computer's LAN addresses, for the pairing code and the window.
//!
//! IPv4 only in 1.0 (D16): every home and office LAN has it, and a
//! phone on the same Wi-Fi reaches the computer by it.

use std::net::{IpAddr, Ipv4Addr};

/// Every usable IPv4 address of this computer, private ranges first:
/// no loopback, no link-local (169.254/16, a network without DHCP).
#[must_use]
pub fn lan_addresses() -> Vec<IpAddr> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut found: Vec<Ipv4Addr> = interfaces
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) if usable(v4) => Some(v4),
            _ => None,
        })
        .collect();
    found.sort_by_key(|ip| (!ip.is_private(), *ip));
    found.dedup();
    found.into_iter().map(IpAddr::V4).collect()
}

fn usable(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() && !ip.is_multicast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_and_link_local_are_not_offered() {
        assert!(!usable(Ipv4Addr::LOCALHOST));
        assert!(!usable(Ipv4Addr::new(169, 254, 3, 4)));
        assert!(usable(Ipv4Addr::new(192, 168, 1, 20)));
    }
}
