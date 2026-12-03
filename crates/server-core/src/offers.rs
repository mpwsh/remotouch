//! Pairing offers (SPEC.md §5.2): what a QR code carries besides the
//! address. One offer is live at a time; it ends when it is used, when
//! it expires, after too many bad proofs, or when the panel closes.

use std::time::{Duration, Instant};

use protocol::Refusal;

/// How long a code stays valid.
pub const OFFER_LIFETIME: Duration = Duration::from_mins(2);

/// Bad proofs an offer takes before it is withdrawn. With a 128-bit
/// secret guessing is hopeless anyway; this keeps a confused phone from
/// trying forever.
const MAX_FAILURES: u8 = 5;

/// Offers that ended, remembered so a late scan hears why.
const REMEMBERED: usize = 16;

/// The live offer.
#[derive(Debug, Clone)]
pub struct Offer {
    /// The offer's id, in the code.
    pub id: [u8; 8],
    /// The secret, in the code only.
    pub secret: [u8; 16],
    /// When it stops being valid.
    pub expires_at: Instant,
    failures: u8,
}

/// The live offer and the ones that ended.
#[derive(Debug, Default)]
pub struct Offers {
    live: Option<Offer>,
    /// Ended offers: id, and whether it was used (rather than expired).
    ended: Vec<([u8; 8], bool)>,
}

impl Offers {
    /// Make a new offer, replacing the live one.
    pub fn create(&mut self, now: Instant) -> &Offer {
        self.end(false);
        self.live.insert(Offer {
            id: rand::random(),
            secret: rand::random(),
            expires_at: now + OFFER_LIFETIME,
            failures: 0,
        })
    }

    /// The live offer, if any and not expired.
    #[must_use]
    pub fn live(&self, now: Instant) -> Option<&Offer> {
        self.live.as_ref().filter(|o| now < o.expires_at)
    }

    /// Withdraw the live offer (the panel closed).
    pub fn cancel(&mut self) {
        self.end(false);
    }

    /// The secret of offer `id`, if a phone may still use it.
    ///
    /// # Errors
    /// Why not: the offer was used, or expired or was withdrawn.
    pub fn check(&self, id: &[u8; 8], now: Instant) -> Result<[u8; 16], Refusal> {
        match &self.live {
            Some(offer) if &offer.id == id && now < offer.expires_at => Ok(offer.secret),
            _ if self.ended.iter().any(|(e, used)| e == id && *used) => Err(Refusal::PairingUsed),
            _ => Err(Refusal::PairingExpired),
        }
    }

    /// Offer `id` paired a phone: it is spent.
    pub fn spend(&mut self, id: &[u8; 8]) {
        if self.live.as_ref().is_some_and(|o| &o.id == id) {
            self.end(true);
        }
    }

    /// A bad proof for offer `id`. `true` when the offer was withdrawn
    /// for it.
    pub fn failed(&mut self, id: &[u8; 8]) -> bool {
        let Some(offer) = self.live.as_mut().filter(|o| &o.id == id) else {
            return false;
        };
        offer.failures += 1;
        if offer.failures >= MAX_FAILURES {
            self.end(false);
            return true;
        }
        false
    }

    fn end(&mut self, used: bool) {
        if let Some(offer) = self.live.take() {
            self.ended.push((offer.id, used));
            if self.ended.len() > REMEMBERED {
                self.ended.remove(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_offer_gives_its_secret() {
        let mut offers = Offers::default();
        let now = Instant::now();
        let (id, secret) = {
            let o = offers.create(now);
            (o.id, o.secret)
        };
        assert_eq!(offers.check(&id, now), Ok(secret));
    }

    #[test]
    fn an_offer_expires_after_its_lifetime() {
        let mut offers = Offers::default();
        let now = Instant::now();
        let id = offers.create(now).id;
        let later = now + OFFER_LIFETIME;
        assert_eq!(offers.check(&id, later), Err(Refusal::PairingExpired));
        assert!(offers.live(later).is_none());
    }

    #[test]
    fn a_used_offer_says_it_was_used() {
        let mut offers = Offers::default();
        let now = Instant::now();
        let id = offers.create(now).id;
        offers.spend(&id);
        assert_eq!(offers.check(&id, now), Err(Refusal::PairingUsed));
    }

    #[test]
    fn a_new_offer_ends_the_previous_one() {
        let mut offers = Offers::default();
        let now = Instant::now();
        let first = offers.create(now).id;
        let _ = offers.create(now);
        assert_eq!(offers.check(&first, now), Err(Refusal::PairingExpired));
    }

    #[test]
    fn too_many_bad_proofs_withdraw_the_offer() {
        let mut offers = Offers::default();
        let now = Instant::now();
        let id = offers.create(now).id;
        for _ in 0..MAX_FAILURES - 1 {
            assert!(!offers.failed(&id));
        }
        assert!(offers.failed(&id));
        assert_eq!(offers.check(&id, now), Err(Refusal::PairingExpired));
    }
}
