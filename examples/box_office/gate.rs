use crate::booking::{Buyer, Ledger, Seat, Ticket};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Admit,
    Deny,
}

#[derive(Default)]
pub struct Gate {
    pub log: Vec<Decision>,
}

impl Gate {
    pub fn scan(&mut self, tickets: &mut Ledger, seat: Seat, buyer: Buyer) -> Decision {
        let decision = match tickets.0.get_mut(&seat) {
            Some(ticket) if matches!(*ticket, Ticket::Paid(owner) if owner == buyer) => {
                *ticket = Ticket::Used;
                Decision::Admit
            }
            _ => Decision::Deny,
        };
        self.log.push(decision);
        decision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_paid_buyer_enters_once() {
        let mut tickets = Ledger::default();
        let mut gate = Gate::default();
        let seat = Seat(12);
        let buyer = Buyer(42);
        tickets.reserve(seat, buyer).unwrap();
        assert_eq!(gate.scan(&mut tickets, seat, buyer), Decision::Deny);
        tickets.confirm_payment(seat, 2500).unwrap();
        assert_eq!(gate.scan(&mut tickets, seat, Buyer(77)), Decision::Deny);
        assert_eq!(gate.scan(&mut tickets, seat, buyer), Decision::Admit);
        assert!(tickets.confirm_payment(seat, 2500).is_err());
        assert_eq!(gate.scan(&mut tickets, seat, buyer), Decision::Deny);
    }

    #[test]
    fn audit_records_only_the_scan_outcomes() {
        let mut tickets = Ledger::default();
        let mut gate = Gate::default();
        tickets.reserve(Seat(8), Buyer(17)).unwrap();
        tickets.confirm_payment(Seat(8), 2500).unwrap();
        gate.scan(&mut tickets, Seat(8), Buyer(17));
        gate.scan(&mut tickets, Seat(9), Buyer(21));
        assert_eq!(format!("{:?}", gate.log), "[Admit, Deny]");
    }
}
