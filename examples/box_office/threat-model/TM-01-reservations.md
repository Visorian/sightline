# TM-01 Booking overwrite

Summary: High impact. Tampering. When two buyers request seat 12, the second request must leave the first hold intact.

## Requirements

TM-01-R1: A new reservation must leave an occupied seat unchanged.

Context: Each seat belongs to one concert. The example has no cancellations or hold expiry.

Observed behavior: The booking handler inserts a hold only when the seat has no ledger entry.

## Architecture

Asset: Reservation integrity. Seat 12 belongs to buyer 42 until admission.

Zones: Untrusted buyer input, box office, private ticket ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Ticket buyer | Seat allocation | Seat 12, buyer 42 | Buyer requests a seat |
| Seat allocation | Ticket ledger | Vacant to held | Box office can insert a hold only on a vacant seat |

## Threats and controls

TM-01-T1: A second booking replaces the first buyer's hold.

Impact: High. The original buyer loses the seat.

Likelihood: Likely during a busy sale. Two buyers may see the same seat as available.

TM-01-C1: The handler requires a vacant ledger entry before inserting a hold.

TM-01-V1: Run `cargo test --example box_office booking_twice_preserves_the_original_buyer`. Buyer 77 receives an error and seat 12 still belongs to buyer 42.

Residual risk: An unpaid hold lasts for the whole run. The same rule that protects ownership also keeps that seat off sale.

## Mappings

Code: `examples/box_office/booking.rs`

Tests: `examples/box_office/booking.rs`

## Review

Status: active

Owner: Box office team

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Changes to seat allocation, cancellation or hold expiry

Standards: STRIDE, tampering

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Ticket buyer"]
    n1["Seat allocation"]
    n0 -->|"Seat 12, buyer 42"| n1
    n2["Ticket ledger"]
    n1 -->|"Vacant to held"| n2
```

<!-- threatmap:end -->
