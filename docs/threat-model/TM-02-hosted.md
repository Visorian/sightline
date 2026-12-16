# TM-02 Hosted embeddings

Summary: Identify the text that crosses the provider boundary before enabling hosted search.

## Requirements

TM-02-R1: Use the hosted profile only for repositories and queries the operator may share with the provider.

Context: The default profile uses OpenRouter. The operator controls the corpus filters and which workspaces the MCP server exposes.

Observed behavior: Indexing sends paths and code chunks over HTTPS. For an uncached search, retrieval sends the query to the provider recorded in the snapshot.

## Architecture

Asset: Repository paths, source text and user queries

Zones: Workstation, MCP client and external embedding provider

| From | To | Channel | Authority |
| --- | --- | --- | --- |
| Git revision | Indexer | Tracked files | Checkout reader |
| Indexer | OpenRouter | Chunks via HTTPS | Provider account |
| Indexer | Snapshot | Code and vectors | Workspace writer |
| Snapshot | Retrieval | Indexed code | Workspace reader |
| MCP client | Retrieval | Query via stdio | Launching user |
| Retrieval | OpenRouter | Query via HTTPS | Provider account |

## Threats and controls

TM-02-T1: An operator selects a hosted profile for code that must remain on the workstation, or a client includes private material in a search query.

Impact: High. Text leaves the workstation before the operator sees the search results.

Likelihood: The hosted profile is the default when the operator omits `--embedding`.

TM-02-C1: Review the [corpus filters](../retrieval.md#corpus-selection-and-chunking) before indexing. For restricted repositories, select the local profile and use a separate workspace. Filters on files do not filter queries.

TM-02-V1: Run `cargo test --locked contracts_deployment_files_and_configuration_are_indexed_and_tests_only_on_request` to check corpus selection. Review the selected endpoint and the provider's data policy separately.

Residual risk: The provider receives every submitted input in plaintext after TLS termination. The operator must assess provider retention and downstream processing.

## Mappings

Code: `src/corpus.rs`, `src/index.rs`, `src/embed.rs`, `src/ask.rs`, `src/mcp.rs`

Tests: `tests/cli.rs`, `tests/cli/mcp.rs`

## Review

Status: active

Owner: Threatmap maintainers

Reviewed: 2026-12-16

Review by: 2027-06-16

Triggers: Changes to profiles, corpus selection, query preparation or provider terms

Standards: STRIDE, information disclosure

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Git revision"]
    n1["Indexer"]
    n0 -->|"Tracked files"| n1
    n2["OpenRouter"]
    n1 -->|"Chunks via HTTPS"| n2
    n3["Snapshot"]
    n1 -->|"Code and vectors"| n3
    n4["Retrieval"]
    n3 -->|"Indexed code"| n4
    n5["MCP client"]
    n5 -->|"Query via stdio"| n4
    n4 -->|"Query via HTTPS"| n2
```

<!-- threatmap:end -->
