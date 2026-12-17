# Concert box office threat model

**Can one payment admit two people?** At the fictional Harbor Hall, two scanners report attempts to use seat 12. The venue wants to know whether the ticket worked twice and whether staff can identify the buyer from the gate log.

This is the single-file version of the [box office model](threat-model/README.md). Threatmap can check this file and map a change to the decisions below. The [interactive diagram](../../docs/diagram.md#concert-box-office) uses the directory version, which also includes flow tables.

![The ticket ledger protects bookings, payments and admissions. The audit log records outcomes without buyer or seat IDs.](../../docs/box-office.svg)

## Scope and trust boundaries

The example covers one show at €25 per seat. The [driver](main.rs) simulates all three callers in one process. It handles one request at a time and discards the ledger and log on exit.

| Boundary | Input | What the box office checks | What it assumes |
| --- | --- | --- | --- |
| Buyer to booking | Seat and buyer ID | The seat has no existing entry | The caller supplies the buyer ID |
| Payment provider to settlement | Seat and amount in cents | The seat is held and the amount is exactly 2,500 | The sender and currency were verified upstream |
| Scanner to gate | Seat and buyer ID | The buyer owns a paid, unused ticket | The scanner verified the guest's identity |
| Gate to audit log | Admission outcome | The record can hold only an outcome | Staff need counts, not a record of attendance |

## Follow seat 12

The [example run](main.rs) produces the following sequence. The ledger column shows the state behind each decision. Only the last column goes to the gate log.

| Event | Ledger after the event | Audit entry |
| --- | --- | --- |
| Buyer 42 reserves seat 12 | `Held(42)` | None |
| The buyer scans before payment | `Held(42)` | `Deny` |
| The provider confirms €25 | `Paid(42)` | None |
| The buyer scans again | `Used` | `Admit` |
| A scanner presents the same ticket | `Used` | `Deny` |

The ledger enforces one admission in this run. The log alone cannot prove that the two denials concern the same ticket. It contains no buyer ID, seat, timestamp or scanner ID. That limit on investigations is the privacy trade-off in TM-04.

## Risk decisions

The venue treats loss of a paid seat, revenue or admission control as high impact. It rates disclosure of attendance to internal staff as medium impact. Likelihood describes a plausible event before controls. The ratings, owners and review dates are fictional.

### TM-01 Booking overwrite

A second request must leave the original hold intact.

Asset: Ownership of a reserved seat

Flow: Ticket buyer to seat allocation to ticket ledger

Threat: A later booking assigns an occupied seat to a different buyer.

Impact: High. The original buyer loses the reservation.

Likelihood: Likely during a busy sale when buyers see the same seat as available.

Mitigation: Insert the buyer only into a vacant ledger entry.

Verification: `booking_twice_preserves_the_original_buyer` checks that buyer 42 keeps seat 12 after buyer 77 requests it.

Residual risk: Unpaid holds never expire during a run. Revisit availability before opening a long-running sale.

Code: `examples/box_office/booking.rs`

Tests: `examples/box_office/booking.rs`

Standards: STRIDE, tampering

Owner: Box office team

Status: active

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Hold expiry, resale or cancellation

### TM-02 Payment tampering

Only a full payment can move a held seat to paid.

Asset: Ticket revenue

Flow: Payment provider to payment validation to ticket ledger

Threat: The venue issues a €25 ticket on receipt of a partial payment.

Impact: High. The venue grants admission without collecting the full price.

Likelihood: Possible when the provider reports partial settlements.

Mitigation: Require 2,500 cents and a held seat. Reject a repeat confirmation.

Verification: `only_full_payment_issues_a_ticket` checks that one cent leaves the hold intact and only one full payment succeeds. `only_the_paid_buyer_enters_once` covers a payment retry after admission.

Residual risk: The example trusts the sender. The amount check cannot establish where an event came from.

Code: `examples/box_office/booking.rs`

Tests: `examples/box_office/booking.rs`, `examples/box_office/gate.rs`

Standards: STRIDE, tampering

Owner: Payments team

Status: active

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Provider changes, discounts or multiple currencies

### TM-03 Ticket replay

A paid seat grants its buyer one admission, even if a payment confirmation arrives again.

Asset: The admission count

Flow: Gate scanner to admission control to ticket ledger

Threat: A repeated scan or a late payment event grants a second admission.

Impact: High. Two guests could enter on one paid seat.

Likelihood: Possible when guests retry a scan or the provider redelivers an event.

Mitigation: Match the buyer, mark the ticket used before admitting the guest and reject payments for used tickets.

Verification: `only_the_paid_buyer_enters_once` covers an unpaid seat, a different buyer, a valid scan, a repeated confirmation and a second scan.

Residual risk: The test covers sequential requests. Two gates with independent copies of the ledger would change the trust assumption.

Code: `examples/box_office/gate.rs`, `examples/box_office/booking.rs`

Tests: `examples/box_office/gate.rs`

Standards: STRIDE, elevation of privilege

Owner: Admissions team

Status: active

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: Offline scanners, concurrent scans or changes to payment retries

### TM-04 PII disclosure

Staff can count outcomes without keeping personally identifiable information (PII) about guests.

Asset: Buyer identity and attendance history

Flow: Admission control to the audit log

Threat: Recording the full scan request exposes buyer and seat IDs to log readers.

Impact: Medium. Staff can associate a buyer with attendance at the event.

Likelihood: Possible when a diagnostic change adds request details to a log.

Mitigation: Store only the two outcomes `Admit` and `Deny`.

Verification: `audit_records_only_the_scan_outcomes` checks the exact text of the decision list after one admission and one denial.

Residual risk: An observer who knows the queue order may still correlate outcomes with guests.

Code: `examples/box_office/gate.rs`, `examples/box_office/main.rs`

Tests: `examples/box_office/gate.rs`

Standards: STRIDE, information disclosure

Owner: Admissions team

Status: active

Reviewed: 2026-12-17

Review by: 2027-06-17

Triggers: New log fields, retention changes or access by a third party

## Check the evidence

Run these commands at the root of the Threatmap checkout. The model check validates the fields and file mappings. The Rust tests exercise the controls.

```nu
let model = 'examples/box_office/threat-model.md'
threatmap model --repo . --threat-model $model
cargo test --locked --example box_office
cargo run --locked --example box_office
```

On a branch based on a revision that contains this file, run `threatmap impact --repo . --base origin/main --head HEAD --threat-model $model`. A change to [gate.rs](gate.rs) brings TM-03 and TM-04 back into review. It also touches TM-02 because that file tests payment retries after admission.
