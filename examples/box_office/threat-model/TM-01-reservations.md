# TM-01 Seat reservations

Summary: Preserve the first buyer's reservation when two requests name the same seat.

## Requirements

TM-01-R1: A new reservation must leave an occupied seat unchanged.

Context: Each seat belongs to one concert. The example has no cancellations or hold expiry.

Observed behavior: The booking handler inserts a hold only when the seat has no ledger entry.

## Architecture

Asset: The link between a reserved seat and its buyer

Zones: Buyer, box office, private ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Buyer | Booking handler | Seat and buyer ID | Buyer |
| Booking handler | Ticket ledger | Insert hold | Box office |

## Threats and controls

TM-01-T1: A second booking replaces the first buyer's hold.

Impact: High. The original buyer loses the seat.

Likelihood: Two customers can select the same seat before the seating chart refreshes.

TM-01-C1: The handler requires a vacant ledger entry before inserting a hold.

TM-01-V1: Run `cargo test --example box_office booking_twice_preserves_the_original_buyer`. Check that the first buyer still owns the hold.

Residual risk: An unpaid hold lasts for the whole run and can keep a seat unavailable.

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
    n0["Buyer"]
    n1["Booking handler"]
    n0 -->|"Seat and buyer ID"| n1
    n2["Ticket ledger"]
    n1 -->|"Insert hold"| n2
```

<!-- threatmap:end -->
