# Where code goes during search

## Scope

This model covers indexing a Git revision and answering a code search through the MCP server. It compares two [embedding profiles](../retrieval.md#embedding-profiles) with their default endpoints. A deployment chooses one profile per index. The two providers in the overview are alternatives.

## Assets

A workspace holds source excerpts, paths, revision identifiers and vectors. Both profiles store the full query input alongside its vector in `query-cache/`. Treat the cache as private even after removing a snapshot. The hosted profile also uses an API key.

## Architecture

The developer controls the checkout, the workspace and which MCP client can read the results. The client can request excerpts from any workspace the operator attaches. Give it access only to repositories it may read.

[Local embeddings](TM-01-local.md) send text to a process on the workstation. [Hosted embeddings](TM-02-hosted.md) send it outside the workstation. The arrows show the inputs to each operation. The provider returns vectors, and the MCP client receives cited results over stdio. The offline graph and model commands skip both providers.

<!-- threatmap:start -->

## Visualization

```mermaid
flowchart LR
    n0["Git revision"]
    n1["Indexer"]
    n0 --> n1
    n2["Local model"]
    n1 --> n2
    n3["Snapshot"]
    n1 --> n3
    n4["Retrieval"]
    n3 --> n4
    n5["MCP client"]
    n5 --> n4
    n4 --> n2
    n6["OpenRouter"]
    n1 --> n6
    n4 --> n6
```

## Threat model index

- [TM-01 Local embeddings](TM-01-local.md) · [Diagram](TM-01-local.md#visualization) — Keep source and query text on the workstation when using the local profile.
- [TM-02 Hosted embeddings](TM-02-hosted.md) · [Diagram](TM-02-hosted.md#visualization) — Identify the text that crosses the provider boundary before enabling hosted search.

<!-- threatmap:end -->
