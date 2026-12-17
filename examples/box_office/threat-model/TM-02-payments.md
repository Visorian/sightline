# TM-02 Payment confirmation

Summary: Issue a ticket only for a matching payment on a held seat.

## Requirements

TM-02-R1: Only the full concert price can move a seat from held to paid.

Context: The payment provider identifies a seat and reports the amount in cents. The example assumes a verified sender.

Observed behavior: The payment handler checks the price and the current state before issuing the ticket.

## Architecture

Asset: Paid admission to the concert

Zones: External payment provider, box office, private ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Payment provider | Payment handler | Seat and cents | Payment provider |
| Payment handler | Ticket ledger | Mark paid | Box office |

## Threats and controls

TM-02-T1: An incorrect payment amount causes the venue to issue a full-price ticket.

Impact: High. The venue admits a buyer who has underpaid.

Likelihood: A partial payment can arrive before settlement.

TM-02-C1: Compare the amount with the concert price of 2,500 cents and accept only a held seat. A repeat confirmation cannot reissue a used ticket.

TM-02-V1: Run `cargo test --example box_office only_full_payment_issues_a_ticket`. A partial payment must leave the seat held. A second confirmation must fail.

Residual risk: The amount alone cannot prove who sent a payment. A real integration must verify the provider and bind each event to its order.

## Mappings

Code: `examples/box_office/booking.rs`

Tests: `examples/box_office/booking.rs`

## Review

Status: active

Owner: Payments team

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Changes to pricing, currencies or payment events

Standards: STRIDE, tampering

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Payment provider"]
    n1["Payment handler"]
    n0 -->|"Seat and cents"| n1
    n2["Ticket ledger"]
    n1 -->|"Mark paid"| n2
```

<!-- threatmap:end -->
