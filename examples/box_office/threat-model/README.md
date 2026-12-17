# Concert box office

Read the [single-file threat model](../threat-model.md) for a worked example with seat 12. This directory supplies the flow tables for the [diagram](../../../docs/box-office.svg) and the evidence behind each decision.

## Scope

One concert sells reserved seats for €25 each. The [driver](../main.rs) plays the buyer, payment provider and gate scanner. The example assumes that the scanner has checked the buyer's identity and the box office has verified the sender of each payment event. Those checks happen outside the model.

## Assets

The box office owns the seat ledger. It records the buyer ID while a seat is held or paid. A successful scan replaces that record with `Used`. The gate keeps an ordered list of decisions for venue staff. All state disappears when the process exits.

## Architecture

The [booking and payment handlers](../booking.rs) and [gate](../gate.rs) share a ledger. They run in one process and handle requests one at a time. The arrows show the logical boundaries declared in the decision tables. The example uses Harbor Hall's fictional risk ratings and review schedule.

| Boundary | What crosses it | What the receiver can change |
| --- | --- | --- |
| Buyer to seat allocation | A requested seat and buyer ID | Create a hold for a vacant seat |
| Provider to payment validation | Seat and settlement amount | Move a held seat to paid |
| Scanner to admission control | Seat and verified buyer ID | Consume a paid ticket once |
| Admission control to audit log | An outcome | Append one decision without identifiers |

Run the example and its tests from the repository root.

```nu
cargo run --locked --example box_office
cargo test --locked --example box_office
```

The first scan fails because the seat is unpaid. After payment, the same buyer gets one admission. A repeat scan fails. The audit log contains `[Deny, Admit, Deny]`.

[Rebuild the overview and open the individual decisions](../../../docs/diagram.md#concert-box-office).

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Buyer"]
    n1["Seat allocation"]
    n0 --> n1
    n2["Ticket ledger"]
    n1 --> n2
    n3["Payment provider"]
    n4["Payment validation"]
    n3 --> n4
    n4 --> n2
    n5["Gate scanner"]
    n6["Admission control"]
    n5 --> n6
    n6 --> n2
    n7["Audit log (no IDs)"]
    n6 --> n7
```

## Threat model index

- [TM-01 Reservation overwrite (high impact)](TM-01-reservations.md) · [Diagram](TM-01-reservations.md#visualization) — Tampering. When two buyers request seat 12, the second request must leave the first hold intact.
- [TM-02 Payment integrity (high impact)](TM-02-payments.md) · [Diagram](TM-02-payments.md#visualization) — Tampering. A one-cent settlement must leave a €25 seat on hold. Repeated confirmations must never reopen a used ticket.
- [TM-03 Ticket replay (high impact)](TM-03-admission.md) · [Diagram](TM-03-admission.md#visualization) — Elevation of privilege. Only the paid buyer may enter, and a second scan must fail even after a payment retry.
- [TM-04 Attendance disclosure (medium impact)](TM-04-audit.md) · [Diagram](TM-04-audit.md#visualization) — Information disclosure. Staff can count admissions but cannot use the log alone to reconstruct buyer 42's movements.

<!-- threatmap:end -->
