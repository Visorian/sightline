# TM-01 Local embeddings

Summary: Keep source and query text on the workstation when using the local profile.

## Requirements

TM-01-R1: The local embedding service receives no provider credential by default.

Context: The operator starts a trusted model server on the workstation and chooses `--embedding local-qwen3-0.6b` without endpoint or key overrides.

Observed behavior: The indexer calls the loopback endpoint. Retrieval uses the endpoint and key variable recorded in the snapshot.

## Architecture

Asset: Source text, file paths, queries and provider credentials

Zones: Git checkout, local workspace, MCP client and loopback model server

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Git revision | Indexer | Tracked files | Checkout reader |
| Indexer | Local model | Chunks on loopback | Local process |
| Indexer | Snapshot | Code and vectors | Workspace writer |
| Snapshot | Retrieval | Indexed code | Workspace reader |
| MCP client | Retrieval | Query via stdio | Launching user |
| Retrieval | Local model | Query on loopback | Local process |

## Threats and controls

TM-01-T1: A local model server receives a cloud API key that the developer set for another workspace.

Impact: High. Another process could use the developer's provider account.

Likelihood: A developer who switches profiles in the same shell can keep the key in the environment.

TM-01-C1: The default key selection in `src/index.rs` returns no variable for the loopback endpoint. The snapshot records the variable name, never the key value.

TM-01-V1: Run `cargo test --locked the_openrouter_key_goes_only_to_openrouter_and_ask_uses_the_recorded_key`. The test checks the requests received by a local stub.

Residual risk: The local process still sees input text. The operator must trust the process and keep the workspace private.

## Mappings

Code: `src/index.rs`, `src/ask.rs`, `src/snapshot.rs`, `src/embed.rs`

Tests: `tests/cli.rs`

## Review

Status: active

Owner: Threatmap maintainers

Reviewed: 2026-12-16

Review by: 2027-06-16

Triggers: Changes to endpoint defaults, key selection or the snapshot format

Standards: STRIDE, information disclosure

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Git revision"]
    n1["Indexer"]
    n0 -->|"Tracked files"| n1
    n2["Local model"]
    n1 -->|"Chunks on loopback"| n2
    n3["Snapshot"]
    n1 -->|"Code and vectors"| n3
    n4["Retrieval"]
    n3 -->|"Indexed code"| n4
    n5["MCP client"]
    n5 -->|"Query via stdio"| n4
    n4 -->|"Query on loopback"| n2
```

<!-- threatmap:end -->
