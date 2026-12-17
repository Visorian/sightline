# TM-02 Payment integrity (high impact)

Summary: Tampering. A one-cent settlement must leave a €25 seat on hold. Repeated confirmations must never reopen a used ticket.

## Requirements

TM-02-R1: Only the full concert price can move a seat from held to paid.

TM-02-R2: A payment confirmation must never restore a consumed ticket.

Context: The payment provider identifies a seat and reports the amount in cents. The example assumes a verified sender.

Observed behavior: The payment handler checks the amount against 2,500 cents and requires a held seat. The example has no provider authentication or currency conversion.

## Architecture

Asset: Ticket revenue and the integrity of the paid state

Zones: External payment provider, box office, private ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Payment provider | Payment validation | Seat 12, 2500 cents | The example trusts the provider identity and currency |
| Payment validation | Ticket ledger | Held to paid | Only the full payment can issue a held ticket |

## Threats and controls

TM-02-T1: An incorrect payment amount causes the venue to issue a full-price ticket.

Impact: High. The venue admits a buyer who has underpaid.

Likelihood: Possible when the provider reports partial settlements or retries a delivery.

TM-02-C1: Compare the amount in cents with the fixed price before changing the ledger.

TM-02-V1: Run `cargo test --example box_office only_full_payment_issues_a_ticket`. One cent must leave the seat held. The full payment must issue it exactly once.

TM-02-T2: A late duplicate payment event changes a used ticket back to paid.

TM-02-C2: Allow the transition only from `Held`. Reject confirmations for both `Paid` and `Used` seats.

TM-02-V2: Run `cargo test --example box_office only_the_paid_buyer_enters_once`. The repeated confirmation after admission fails and the next scan still returns `Deny`.

Residual risk: The amount alone cannot prove who sent a payment. A real integration must verify the provider and bind each event to its order.

## Mappings

Code: `examples/box_office/booking.rs`

Tests: `examples/box_office/booking.rs`, `examples/box_office/gate.rs`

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
    n1["Payment validation"]
    n0 -->|"Seat 12, 2500 cents"| n1
    n2["Ticket ledger"]
    n1 -->|"Held to paid"| n2
```

<!-- threatmap:end -->
