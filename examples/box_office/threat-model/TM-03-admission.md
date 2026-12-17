# TM-03 Single-use admission

Summary: Admit the recorded buyer once for each paid seat.

## Requirements

TM-03-R1: A scan must match the paid buyer and consume the ticket before the gate grants admission.

Context: The scanner supplies a verified buyer ID. All scanners use one ledger.

Observed behavior: The gate denies missing, unpaid, already used and mismatched tickets. A denial leaves the ticket unchanged.

## Architecture

Asset: The right to enter the venue

Zones: Gate scanner, admission handler, private ledger

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Gate scanner | Gate handler | Seat and buyer ID | Venue staff |
| Gate handler | Ticket ledger | Check and consume | Gate handler |

## Threats and controls

TM-03-T1: A second scan grants another admission for a ticket the gate already accepted.

Impact: High. The venue loses control of the admission count.

Likelihood: A guest can present the same ticket at another entrance.

TM-03-C1: Require a paid ticket for the supplied buyer and replace it with `Used` before returning `Admit`.

TM-03-V1: Run `cargo test --example box_office only_the_paid_buyer_enters_once`. The gate must reject a different buyer and a repeat scan, including after a repeated payment confirmation.

Residual risk: The example serializes scans. Separate gate processes would need an atomic update to a shared ledger.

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
    n1["Gate handler"]
    n0 -->|"Seat and buyer ID"| n1
    n2["Ticket ledger"]
    n1 -->|"Check and consume"| n2
```

<!-- threatmap:end -->
