# Threatmap

[![Latest release](https://img.shields.io/github/v/release/Visorian/threatmap?label=version&labelColor=263450&color=4758be)](https://github.com/Visorian/threatmap/releases/latest)
[![GitHub release downloads](https://img.shields.io/github/downloads/Visorian/threatmap/total?label=release%20downloads&labelColor=263450&color=087d71)](https://github.com/Visorian/threatmap/releases)
[![OpenSSF Scorecard](https://img.shields.io/ossf-scorecard/github.com/Visorian/threatmap?label=OpenSSF%20Scorecard&labelColor=263450&color=4758be)](https://scorecard.dev/viewer/?uri=github.com/Visorian/threatmap)

**Find the calls your threat model misses.** Threatmap traces routes and service calls across Git repositories, shows where they cross trust boundaries and identifies the decisions a pull request affects.

**What leaves your workstation during code search?** [Threatmap's own threat model](docs/threat-model/README.md) shows the two embedding profiles. Each index uses one of these paths.

<picture>
  <source media="(max-width: 720px)" srcset="docs/threat-model-mobile.svg">
  <img src="docs/threat-model.svg" alt="Threatmap sends code or a query to a local model over loopback or to OpenRouter over HTTPS. TM-01-C1 keeps the API key off loopback by default. TM-02-C1 calls for reviewing inputs before sharing. The model rates both information disclosure threats as high impact.">
</picture>

- [TM-01-T1 · API key exposure](docs/threat-model/TM-01-local.md#threats-and-controls). The local model receives code and queries over loopback. Threatmap omits the cloud API key by default.
- [TM-02-T1 · Source code and query exposure](docs/threat-model/TM-02-hosted.md#threats-and-controls). The default hosted profile sends file paths, code chunks and uncached queries to OpenRouter. File filters don't cover queries.

[Rebuild the diagram with diagram-canvas](docs/diagram.md#compare-embedding-profiles)

## Try it in a checkout

Install with Cargo or [download a Linux x86_64 binary](https://github.com/Visorian/threatmap/releases/latest).

```nu
cargo install --locked --git https://github.com/Visorian/threatmap.git --tag v0.6.1
```

Run these commands at the root of a Git repository. Both [builds](#builds) read committed files offline, without an index or API key.

```nu
threatmap graph --repo .
threatmap flows --repo . --check
threatmap diff --repo . --base origin/main --head HEAD
```

Threatmap recognises Nitro and Nuxt routes, Dapr calls, OpenAPI documents and Kubernetes Gateway API routes. Describe custom clients, gateways, guards and allow lists in [`.threatmap.toml`](docs/conventions.md). Define trust zones and rules in [`.threatmap-checks.toml`](docs/checks.md).

To check a call across repositories, pass both checkouts. You can pin each to a different revision.

```nu
threatmap flows --repo ~/src/shop --repo ~/src/billing@v2 --check
```

## Put the threat model next to the code

`init` drafts a model in `docs/threat-model/` and creates any missing configuration files. Review each `TM-*.md` decision with the people who own the services. Record the data that crosses the boundary, the controls and the tests that verify them.

```nu
threatmap init --repo .
# Edit the draft, then refresh the index and inline Mermaid diagrams.
threatmap model --repo . --checks .threatmap-checks.toml --sync
```

The review exits with `1` while drafts or other gaps remain. Omit `--sync` to check the model without writing. Once you commit the model, export [editable diagrams](docs/diagram.md). When the target branch contains the model, use [`impact`](docs/impact.md) to find decisions affected by a change.

```nu
threatmap diagram --repo . --out diagrams
threatmap impact --repo . --base origin/main --head HEAD
```

## Ask questions about the code

The full build also works as a CLI and an [MCP server](docs/mcp.md) for code search. Each excerpt cites the file, line range and full commit SHA. Choose an [embedding profile](docs/retrieval.md#embedding-profiles) before indexing. The default sends code to OpenRouter and requires `OPENROUTER_KEY`. A local profile is available for offline use.

```nu
threatmap index --repo ~/src/shop --db ~/.local/share/threatmap/shop
threatmap ask "Where does the shop check who owns an order?" --db ~/.local/share/threatmap/shop
threatmap mcp --db ~/.local/share/threatmap/shop
```

## Builds

Each [release](https://github.com/Visorian/threatmap/releases/latest) includes two Linux x86_64 binaries and their SHA-256 checksums. Both require glibc 2.34 or newer.

| Binary | Build from source | Commands |
| --- | --- | --- |
| `threatmap-x86_64-linux` | `cargo build --release --locked` | All commands |
| `threatmap-ci-x86_64-linux` | `cargo build --release --locked --no-default-features` | `graph`, `flows`, `diff`, `init`, `model`, `diagram`, `impact` and `evidence` |

Run `threatmap <command> --help` for options. Exit code `0` means success and `2` means an error. Exit code `1` signals a failed check, a model review gap or an unmatched evidence selector. For `diff` and `impact`, use `--fail-on-new` to fail on new findings.

## Documentation

| Task | Guides |
| --- | --- |
| Trace calls across repositories | [Interface graph](docs/interface-graph.md) · [Repository conventions](docs/conventions.md) · [Extraction rules](docs/extraction.md) |
| Write and review decisions | [Start a model](docs/init.md) · [Model review](docs/model.md) · [Diagrams](docs/diagram.md) |
| Check a pull request | [Threat model impact](docs/impact.md) · [Repository checks](docs/checks.md) · [Evidence for exceptions](docs/evidence.md) · [CI pipelines](docs/ci.md) |
| Find code | [Code retrieval](docs/retrieval.md) · [MCP server](docs/mcp.md) |

## License

[Apache-2.0](LICENSE)
