# TM-04 Attendance disclosure (medium impact)

Summary: Information disclosure. Staff can count admissions but cannot use the log alone to reconstruct buyer 42's movements.

## Requirements

TM-04-R1: Log one outcome per scan without recording who attended or where they sat.

Context: Venue staff need admission totals. They have no reason to see buyer IDs.

Observed behavior: The gate appends a decision to an in-memory list and the driver prints the list.

## Architecture

Asset: Buyer identity and attendance history

Zones: Admission control, staff-readable audit log

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Admission control | Audit log (no IDs) | Admit or Deny | The gate appends outcomes without buyer or seat identifiers |

## Threats and controls

TM-04-T1: A log entry includes the scan request and exposes the buyer's attendance to staff reading the log.

Impact: Medium. A buyer's attendance becomes visible outside the booking system.

Likelihood: Possible when a diagnostic change adds request details to a log.

TM-04-C1: The audit log stores only `Admit` or `Deny`. Neither variant carries a buyer or seat ID.

TM-04-V1: Run `cargo test --example box_office audit_records_only_the_scan_outcomes`. The printed list must contain exactly the two decisions in scan order.

Residual risk: Queue order can still link an outcome to a guest. Staff cannot use the outcome log alone to distinguish a ticket replay from two different denials.

## Mappings

Code: `examples/box_office/gate.rs`, `examples/box_office/main.rs`

Tests: `examples/box_office/gate.rs`

## Review

Status: active

Owner: Admissions team

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Changes to log fields, consumers or retention

Standards: STRIDE, information disclosure

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Admission control"]
    n1["Audit log (no IDs)"]
    n0 -->|"Admit or Deny"| n1
```

<!-- threatmap:end -->
