# Sightline

Sightline returns cited code context for questions about Git repositories and builds an interface graph of routes, service calls, operations, allow lists, trusted keys, guards, gateways, and contracts across repositories. It runs as a CLI and as an MCP server. Every excerpt, node, and edge cites a file path, inclusive line range, and full commit SHA.

## Quick start

```nu
# Build a retrieval index and ask a question
sightline index --repo ~/src/shop --db ~/.local/share/sightline/shop
sightline ask "where are refunds authorised?" --db ~/.local/share/sightline/shop
sightline mcp --db ~/.local/share/sightline/shop

# Inspect interface graphs and run boundary checks without an index
sightline graph --repo ~/src/shop --rev HEAD
sightline flows --repo ~/src/shop --repo ~/src/billing@v2 --check
sightline flows --repo ~/src/shop --check --checks shop-checks.toml
sightline diff --repo ~/src/shop --base main --head HEAD
sightline impact --repo ~/src/shop --base origin/main --head HEAD
sightline evidence --repo ~/src/shop
```

Run `sightline <command> --help` for full options. Every command exits `0` on success and `2` on an error. `flows --check` exits `1` for failing findings. With `--fail-on-new`, `diff` and `impact` exit `1` for new failing findings. `evidence` exits `1` when a selector matches nothing.

## What it does

### Code context and MCP

`sightline index` chunks tracked files at a Git revision, embeds them into an immutable snapshot outside the checkout, and reuses vectors from earlier snapshots in the same workspace when inputs do not change. `sightline ask` ranks files for questions or change descriptions and packs cited excerpts to a `cl100k_base` token budget. `sightline mcp` exposes `context_pack`, `search_code`, and `interfaces` over stdio across one or more workspaces and picks up refreshed snapshots without a restart.

### Interface graphs and checks

`sightline graph` extracts nodes, edges, and unresolved call sites from tracked Git blobs without embeddings or network access. Built-in presets cover Nitro and Nuxt routes, Dapr invocations, OpenAPI documents, contract blob pairing, and Kubernetes Gateway API `HTTPRoute` files. Each repository describes its own functions, allow lists, gateways, guards, egress calls, and corpus filters in `.sightline.toml`. It declares boundary rules, trust zones, and accepted findings in `.sightline-checks.toml`. `sightline flows` joins graphs across repositories, `sightline diff` compares two revisions against the base revision's rules, and `sightline evidence` computes digests that pin accepted findings to the code their reasons rely on.

`sightline impact` identifies the threat model sections a pull request affects. It matches changed paths and rule findings against the model on the target branch and reports edits to the model itself.

### Threat models

Keep the model in `docs/threat-model/`. Its `README.md` describes the system and links to each decision. Each `TM-*.md` page records one boundary, its requirements, declared flows, controls and tests. Both builds work offline.

```nu
sightline init --repo .
# Review the draft, then refresh the index and inline Mermaid diagrams.
sightline model --repo . --checks .sightline-checks.toml --sync
```

`model` exits `1` for drafts, overdue decisions or other review gaps. Omit `--sync` to check the files without writing. Once you commit the model, `sightline diagram --repo . --out diagrams` exports editable views of the design and the calls extracted from code. Use diagram-canvas 1.8.0 for a standalone HTML viewer or SVG.

## Builds

GitHub releases attach two Linux x86_64 binaries built on Ubuntu 22.04 (glibc 2.34 or newer), each with a SHA-256 checksum.

| Binary | Cargo command | Included commands |
| --- | --- | --- |
| `sightline-x86_64-linux` | `cargo build --release` | All commands |
| `sightline-ci-x86_64-linux` | `cargo build --release --no-default-features` | Slim CI build, about one-fifth the size. Runs `graph`, `flows`, `diff`, `init`, `model`, `diagram`, `impact` and `evidence` without an index. |

## Documentation

| Document | Contents |
| --- | --- |
| [Code retrieval](docs/retrieval.md) | `index`, `ask`, `replay`, embedding profiles, ranking, and context packing |
| [MCP server](docs/mcp.md) | Server setup, multi-workspace querying, and tool specifications (`context_pack`, `search_code`, `interfaces`) |
| [Interface graph](docs/interface-graph.md) | `graph`, `flows`, `diff`, input sources, portable graph files, presets, rules, and report formats |
| [Repository conventions](docs/conventions.md) | `.sightline.toml` schema reference and complete example |
| [Extraction rules](docs/extraction.md) | Detailed behavior for gateways, guards, egress calls, and module imports |
| [Repository checks](docs/checks.md) | `.sightline-checks.toml` selectors, rules, zones, accepts, and threat-model checks |
| [Project onboarding](docs/init.md) | Create and review a first model |
| [Model review](docs/model.md) | Check risk decisions, ownership, deadlines and standards references |
| [Threat model diagrams](docs/diagram.md) | Inspect trust zones, selected flows, coverage gaps and PR changes |
| [Threat model impact](docs/impact.md) | Map pull request changes to model sections and pass evidence to a reviewer |
| [Accept evidence](docs/evidence.md) | `file:` and `callers:` evidence digests, reachability rules, and `sightline evidence` |
| [CI pipelines](docs/ci.md) | GitHub Actions workflows for PR checks, graph publishing, format upgrades, and cached indexing |

## License

Apache-2.0. See [LICENSE](LICENSE).
