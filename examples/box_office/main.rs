//! One concert, one ticket ledger. The driver plays the three external callers.
mod booking;
mod gate;

use booking::{Buyer, Ledger, PRICE_CENTS, Seat};
use gate::Gate;

fn main() -> Result<(), &'static str> {
    let mut tickets = Ledger::default();
    let mut gate = Gate::default();
    let seat = Seat(12);
    let buyer = Buyer(42);

    tickets.reserve(seat, buyer)?;
    println!(
        "Seat 12 reserved. Scan before payment: {:?}",
        gate.scan(&mut tickets, seat, buyer)
    );

    tickets.confirm_payment(seat, PRICE_CENTS)?;
    println!(
        "Scan after payment: {:?}",
        gate.scan(&mut tickets, seat, buyer)
    );
    println!("Repeat scan: {:?}", gate.scan(&mut tickets, seat, buyer));
    println!("Gate audit log: {:?}", gate.log);
    Ok(())
}
