# TM-03 Ticket replay (high impact)

Summary: Elevation of privilege. Only the paid buyer may enter, and a second scan must fail even after a payment retry.

## Requirements

TM-03-R1: A scan must match the paid buyer and consume the ticket before the gate grants admission.

Context: The scanner supplies a verified buyer ID. All scanners use one ledger.

Observed behavior: The gate denies missing, unpaid, already used and mismatched tickets. A denial leaves the ticket unchanged.

## Architecture

Asset: Admission authorization. Each paid seat grants at most one entry.

Zones: Venue scanner, admission control, private ticket ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Gate scanner | Admission control | Seat 12, buyer 42 | Venue staff attest to the guest's identity |
| Admission control | Ticket ledger | Paid to used | The gate can consume a paid ticket only for its owner |

## Threats and controls

TM-03-T1: A second scan grants another admission for a ticket the gate already accepted.

Impact: High. The venue loses control of the admission count.

Likelihood: Possible when a guest retries at another entrance or a scanner resubmits a request.

TM-03-C1: Replace the paid ticket with `Used` before returning `Admit`. A denial leaves the state unchanged.

TM-03-V1: Run `cargo test --example box_office only_the_paid_buyer_enters_once`. Confirm that a repeated payment event after admission cannot authorize another entry.

TM-03-T2: A different buyer presents a valid seat number and consumes the owner's ticket.

TM-03-C2: Match the buyer ID supplied by the scanner to the owner in `Paid` before changing the ledger.

TM-03-V2: In the same test, buyer 77 must receive `Deny` for seat 12. Buyer 42 must still receive `Admit` on the next scan.

Residual risk: The test uses sequential scans against one ledger. It cannot establish single-use admission across gates with separate offline copies.

## Mappings

Code: `examples/box_office/gate.rs`, `examples/box_office/booking.rs`

Tests: `examples/box_office/gate.rs`

## Review

Status: active

Owner: Admissions team

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Changes to identity checks, scan handling or ledger sharing

Standards: STRIDE, elevation of privilege

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Gate scanner"]
    n1["Admission control"]
    n0 -->|"Seat 12, buyer 42"| n1
    n2["Ticket ledger"]
    n1 -->|"Paid to used"| n2
```

<!-- threatmap:end -->
