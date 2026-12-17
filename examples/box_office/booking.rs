use std::collections::{HashMap, hash_map::Entry};

pub const PRICE_CENTS: u32 = 2500;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Seat(pub u16);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Buyer(pub u32);

pub enum Ticket {
    Held(Buyer),
    Paid(Buyer),
    Used,
}

#[derive(Default)]
pub struct Ledger(pub HashMap<Seat, Ticket>);

impl Ledger {
    pub fn reserve(&mut self, seat: Seat, buyer: Buyer) -> Result<(), &'static str> {
        let Entry::Vacant(slot) = self.0.entry(seat) else {
            return Err("seat taken");
        };
        slot.insert(Ticket::Held(buyer));
        Ok(())
    }

    // The concert uses one currency. The caller represents a verified payment event.
    pub fn confirm_payment(&mut self, seat: Seat, cents: u32) -> Result<(), &'static str> {
        if cents != PRICE_CENTS {
            return Err("incorrect amount");
        }
        let Some(ticket) = self.0.get_mut(&seat) else {
            return Err("unknown seat");
        };
        let Ticket::Held(buyer) = *ticket else {
            return Err("ticket already issued");
        };
        *ticket = Ticket::Paid(buyer);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booking_twice_preserves_the_original_buyer() {
        let mut tickets = Ledger::default();
        tickets.reserve(Seat(12), Buyer(42)).unwrap();
        assert!(tickets.reserve(Seat(12), Buyer(77)).is_err());
        assert!(matches!(tickets.0[&Seat(12)], Ticket::Held(Buyer(42))));
    }

    #[test]
    fn only_full_payment_issues_a_ticket() {
        let mut tickets = Ledger::default();
        tickets.reserve(Seat(12), Buyer(42)).unwrap();
        assert!(tickets.confirm_payment(Seat(12), 1).is_err());
        assert!(matches!(tickets.0[&Seat(12)], Ticket::Held(_)));
        tickets.confirm_payment(Seat(12), 2500).unwrap();
        assert!(tickets.confirm_payment(Seat(12), 2500).is_err());
        assert!(matches!(tickets.0[&Seat(12)], Ticket::Paid(Buyer(42))));
    }
}
