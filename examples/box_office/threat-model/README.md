# Concert box office

## Scope

One concert sells reserved seats for €25 each. The [driver](../main.rs) plays the buyer, payment provider and gate scanner. The example assumes that the scanner has checked the buyer's identity and the box office has verified the sender of each payment event. Those checks happen outside the model.

## Assets

The box office owns the seat ledger. It records the buyer ID while a seat is held or paid. A successful scan replaces that record with `Used`. The gate keeps an ordered list of decisions for venue staff. All state disappears when the process exits.

## Architecture

The [booking and payment handlers](../booking.rs) and [gate](../gate.rs) share a ledger. They run in one process and handle requests one at a time. The arrows show the logical boundaries declared in the decision tables.

Run the example and its tests from the repository root.

```nu
cargo run --locked --example box_office
cargo test --locked --example box_office
```

The first scan fails because the seat is unpaid. After payment, the same buyer gets one admission. A repeat scan fails. The audit log contains `[Deny, Admit, Deny]`.

The owners and review dates below belong to the fictional venue. [Rebuild the overview and open the individual decisions](../../../docs/diagram.md#concert-box-office).

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Buyer"]
    n1["Booking handler"]
    n0 --> n1
    n2["Ticket ledger"]
    n1 --> n2
    n3["Payment provider"]
    n4["Payment handler"]
    n3 --> n4
    n4 --> n2
    n5["Gate scanner"]
    n6["Gate handler"]
    n5 --> n6
    n6 --> n2
    n7["Audit log"]
    n6 --> n7
```

## Threat model index

- [TM-01 Seat reservations](TM-01-reservations.md) · [Diagram](TM-01-reservations.md#visualization) — Preserve the first buyer's reservation when two requests name the same seat.
- [TM-02 Payment confirmation](TM-02-payments.md) · [Diagram](TM-02-payments.md#visualization) — Issue a ticket only for a matching payment on a held seat.
- [TM-03 Single-use admission](TM-03-admission.md) · [Diagram](TM-03-admission.md#visualization) — Admit the recorded buyer once for each paid seat.
- [TM-04 Audit data minimization](TM-04-audit.md) · [Diagram](TM-04-audit.md#visualization) — Count admissions and denials without keeping buyer or seat identifiers in the gate log.

<!-- threatmap:end -->
