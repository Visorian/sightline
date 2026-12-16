# Sightline

[![Latest release](https://img.shields.io/github/v/release/Visorian/sightline?label=version&labelColor=263450&color=4758be)](https://github.com/Visorian/sightline/releases/latest)
[![Total GitHub release downloads](https://img.shields.io/github/downloads/Visorian/sightline/total?label=release%20downloads&labelColor=263450&color=087d71)](https://github.com/Visorian/sightline/releases)

**Find the calls your threat model misses.** Sightline traces routes and service calls across Git repositories, shows where they cross trust boundaries and identifies the decisions a pull request affects.

![The gateway routes GET /shop to the storefront under TM-01. The storefront calls GET /orders across a trust boundary without a matching decision.](docs/threat-model.svg)

In this [example diagram](docs/diagram.md), `TM-01` covers the public route. Sightline marks `GET /orders` **unmapped** because no decision covers that call. Follow the file, line and commit references at both ends to review it.

## Try it in a checkout

[Download a Linux x86_64 binary](https://github.com/Visorian/sightline/releases/latest) and install it as `sightline` on your path, or [build from source](#builds). Run these commands at the root of a Git repository. Both builds read committed files offline, without an index or API key.

```nu
sightline graph --repo .
sightline flows --repo . --check
sightline diff --repo . --base origin/main --head HEAD
```

Sightline recognises Nitro and Nuxt routes, Dapr calls, OpenAPI documents and Kubernetes Gateway API routes. Describe custom clients, gateways, guards and allow lists in [`.sightline.toml`](docs/conventions.md). Define trust zones and rules in [`.sightline-checks.toml`](docs/checks.md).

To check a call across repositories, pass both checkouts. You can pin each to a different revision.

```nu
sightline flows --repo ~/src/shop --repo ~/src/billing@v2 --check
```

## Put the threat model next to the code

`init` drafts a model in `docs/threat-model/` and creates any missing configuration files. Review each `TM-*.md` decision with the people who own the services. Record the data that crosses the boundary, the controls and the tests that verify them.

```nu
sightline init --repo .
# Edit the draft, then refresh the index and inline Mermaid diagrams.
sightline model --repo . --checks .sightline-checks.toml --sync
```

The review exits with `1` while drafts or other gaps remain. Omit `--sync` to check the model without writing. Once you commit the model, export [editable diagrams](docs/diagram.md). When the target branch contains the model, use [`impact`](docs/impact.md) to find decisions affected by a change.

```nu
sightline diagram --repo . --out diagrams
sightline impact --repo . --base origin/main --head HEAD
```

## Ask questions about the code

The full build also works as a CLI and an [MCP server](docs/mcp.md) for code search. Each excerpt cites the file, line range and full commit SHA. Choose an [embedding profile](docs/retrieval.md#embedding-profiles) before indexing. The default sends code to OpenRouter and requires `OPENROUTER_KEY`. A local profile is available for offline use.

```nu
sightline index --repo ~/src/shop --db ~/.local/share/sightline/shop
sightline ask "Where does the shop check who owns an order?" --db ~/.local/share/sightline/shop
sightline mcp --db ~/.local/share/sightline/shop
```

## Builds

Each [release](https://github.com/Visorian/sightline/releases/latest) includes two Linux x86_64 binaries and their SHA-256 checksums. Both require glibc 2.34 or newer.

| Binary | Build from source | Commands |
| --- | --- | --- |
| `sightline-x86_64-linux` | `cargo build --release --locked` | All commands |
| `sightline-ci-x86_64-linux` | `cargo build --release --locked --no-default-features` | `graph`, `flows`, `diff`, `init`, `model`, `diagram`, `impact` and `evidence` |

Run `sightline <command> --help` for options. Exit code `0` means success and `2` means an error. Exit code `1` signals a failed check, a model review gap or an unmatched evidence selector. For `diff` and `impact`, use `--fail-on-new` to fail on new findings.

## Documentation

| Task | Guides |
| --- | --- |
| Trace calls across repositories | [Interface graph](docs/interface-graph.md) · [Repository conventions](docs/conventions.md) · [Extraction rules](docs/extraction.md) |
| Write and review decisions | [Start a model](docs/init.md) · [Model review](docs/model.md) · [Diagrams](docs/diagram.md) |
| Check a pull request | [Threat model impact](docs/impact.md) · [Repository checks](docs/checks.md) · [Evidence for exceptions](docs/evidence.md) · [CI pipelines](docs/ci.md) |
| Find code | [Code retrieval](docs/retrieval.md) · [MCP server](docs/mcp.md) |

## License

[Apache-2.0](LICENSE)
