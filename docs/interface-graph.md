# Interface graph

Sightline builds a static interface graph of routes, service calls, operations, allow lists, trusted keys, gateways, guards, module imports, and contracts from tracked Git blobs without embeddings or network access. `sightline index` stores this graph in the snapshot, and `sightline graph` prints the same graph for any revision without writing to the checkout.

When the extraction rules cannot resolve a call site to a single callee, Sightline records an unresolved site with a reason instead of guessing an edge.

## Graph sources and repository naming

`sightline flows` joins graphs across repositories by operation name, path template, and contract Git blob ID. You can mix three graph sources in one command, and Sightline produces the same output for a revision regardless of which source supplies it.

| Option | Source |
| --- | --- |
| `--db [<name>=]<workspace>` | Graph stored in the workspace's current snapshot |
| `--repo [<name>=]<checkout>[@<rev>]` | Graph built in memory from the revision's Git blobs (`HEAD` by default), using its `.sightline.toml` or `--conventions [<name>=]<file>` |
| `--graph [<name>=]<file>` | Portable graph file written by `sightline graph --out` |

Repository names resolve in this order:

1. An explicit `<name>=` prefix on the CLI flag.
2. The `name` field in the repository's conventions file.
3. The name recorded in the snapshot or graph file.
4. The checkout's directory name.

## Portable graph files

`sightline graph --repo <checkout>[@<rev>] --out <file>` writes a portable JSON Lines graph file beside the target path and renames it into place atomically.

The first line is a header (`"type": "graph"`) containing the format version, repository name, full 40-character commit SHA, conventions blob ID, extraction rules identifier, and line counts for `nodes`, `edges`, and `unresolved`. The remaining lines hold the node, edge, and unresolved records that `sightline graph` prints to stdout.

`flows` and `diff` reject truncated files, other format versions, and graphs built with different extraction rules. `sightline graph --format-id` prints `<format>-<rules hash>`, which stays identical across releases that do not change the graph format or extraction rules.

## Built-in presets

Public frameworks and specifications run as built-in presets. Without a `presets` key in [`.sightline.toml`](conventions.md), every preset runs.

| Preset | What it reads |
| --- | --- |
| `nitro` | Nitro and Nuxt server packages (`nitro.config.*`, `nuxt.config.*`), file routes under `routes`, `api`, `server/routes`, and `server/api`, re-exported handlers, and auto-imports, matched with h3 and radix3 semantics |
| `dapr` | Dapr service invocations via `dapr-app-id` headers or `/v1.0/invoke/<app id>/method/<path>` URLs |
| `openapi` | OpenAPI documents (`openapi*.json\|yaml`, or JSON and YAML under an `openapi` directory), routes serving their operations, and client objects calling them |
| `contracts` | Files under contract directories, paired across repositories by Git blob ID |
| `gateway-api` | Kubernetes Gateway API `HTTPRoute` YAML documents (see [Gateways](extraction.md#gateways)) |

## Extraction rules

Each node, edge, and unresolved site records the rule that produced it.

| Rule | What it records |
| --- | --- |
| `route.nitro`, `route.reexport` | Route files and re-exported handlers |
| `invoke.client` | Calls to client functions configured in `[[clients]]` |
| `invoke.dapr-header`, `invoke.dapr-url` | Dapr invocations by header or URL |
| `invoke.wrapper` | Invocations whose service, method, or path comes from callers, followed up to three calls out |
| `http.client` | Requests built as `${base}/prefix${path}` by a helper, linked to the matching route or recorded as an endpoint |
| `operation.define`, `operation.route` | Operations declared by `[[operations]]` functions and the routes serving them |
| `openapi.operation`, `openapi.serve`, `openapi.names-operation`, `openapi.client` | OpenAPI operations, serving routes, linked defined operations, and calling clients |
| `acl.callers` | Allow-list entries granting a caller access to an app ID |
| `keys.trust` | Services holding trusted keys for a caller |
| `go.operation`, `go.operation-use`, `go.command-map` | Go operation tables, their uses, and mapped commands |
| `contract.file` | Contract files with their Git blob IDs |
| `gateway.route`, `gateway.httproute` | Gateways and exposed routes from `[[gateways]]` tables or `HTTPRoute` documents (see [Gateways](extraction.md#gateways)) |
| `guard.middleware`, `guard.call`, `guard.option` | Declared guards and the routes they cover (see [Guards](extraction.md#guards)) |
| `egress.call` | Unresolved sites for network calls outside declared clients (see [Egress](extraction.md#egress)) |
| `module.import` | Route-to-module `imports` edges, shared-module `runs-in` edges, and unresolved local imports (see [Imports](extraction.md#imports)) |

## Consistency checks

`sightline flows --check` audits the joined graphs and evaluates any rules in [`.sightline-checks.toml`](checks.md) (or `--checks <file>`).

```nu
sightline flows --repo ~/src/shop --repo ~/src/billing --check --json
```

### Finding model

Every finding has a stable `id` derived from repositories, services, node keys, files, and rules. Sightline excludes line numbers and listed candidate routes from the ID, so moving lines or adding unrelated routes does not change it. Because repository names are part of the ID, set `name` in `.sightline.toml` or pass `<name>=` consistently wherever reports are compared.

Each finding carries three attributes:

- `status` is `violation` or `unproven`.
- `enforce` is `required` or `advisory`.
- `state` is `active`, `accepted` (with the accept entry's `reason`), or `baselined`.

If an accept entry names a finding but its [evidence](evidence.md) no longer matches, the finding remains `active` and explains why under `not_accepted`.

An ACL allowance with no observed call has status `unproven` when an unresolved call site in the caller with an unknown callee could be that call. Because Sightline reports the unresolved site on its own, the allowance does not fail the check. When a site's candidate routes are all known, it can only satisfy allowances to services owning one of those routes or to services for which no loaded repository defines routes.

The ID of an unused allowance includes its status. If the last possible call disappears, the resulting violation needs a new review even when the baseline included the earlier `unproven` finding.

### Baselines and exit codes

Pass `--baseline <report.json>` with an earlier `flows --check --json` output to mark matching findings `baselined` and separate them from active findings. Sightline returns an error if none of the baseline's repository names match the current run.

`flows --check` exits `1` when any of these conditions hold:

- An active `required` finding has status `violation`.
- An active `required` rule finding has status `unproven`.
- An accept entry is stale (holds no finding) or loose (holds a different count than its `count` field).

Otherwise it exits `0`, or `2` on an error.

### JSON report format

`flows --check --json` outputs a JSON object with these top-level keys:

- `repos`, `path_convention`, `contracts_paired`, and `checks`.
- Built-in report sections (`calls_without_allowance`, `allowances_without_call`, `caller_keys_disagreeing`, `contracts_diverged`, `contracts_unpaired`, `operations_mismatched`, `paths_ambiguous`, `paths_catch_all`, and `unresolved`).
- `zones_uncovered` (present only when checks declare zones).
- `rules` (findings from `[[rules]]`).
- `accepts_stale`, `accepts_loose`, and `findings` (integer count of failing findings).

Each section contains `count`, `unproven`, `items` (active findings), `accepted`, and (with `--baseline`) `baselined`.

## Interface diffs

`sightline diff --repo <checkout> --base <rev> [--head HEAD]` compares two revisions of a repository from their Git blobs and joins other repositories via `--db` and `--graph`.

```nu
sightline diff --repo shop=~/src/shop --base main --head HEAD --graph billing=billing.graph --fail-on-new
```

Sightline parses each revision with the `.sightline.toml` that revision carries, or with `--conventions` for both. It judges both revisions with base's `.sightline-checks.toml` (or `--checks <file>`), so a pull request cannot weaken the rules that check it.

### What diff reports

Sightline omits empty groups and lists changes in this order:

1. Edits to `.sightline-checks.toml` and `.sightline.toml`.
2. Services and gateways whose [zone](checks.md#zones) changed between base's and head's own `.sightline-checks.toml` (shown even under `--checks`; never fails `--fail-on-new`).
3. Evidence hidden by a `.sightline.toml` edit.
4. Check findings new at head, resolved since base, or `unaccepted` because an accept entry's evidence changed at head.
5. Routes and operations added, removed, or changed in method, path, or scopes.
6. Edges added or removed, including cross-repository joins and exposed gateway routes.
7. Guards added to or removed from routes, and [changed guard implementations](extraction.md#implementation-tracking-in-diff).
8. Allow-list and trust entries added or removed.
9. Contract copies whose content or pairing changed.
10. Unresolved sites that appeared or disappeared.

Added and changed items cite head; removed items cite base.

### Base-rule regressions and hidden evidence

Two safeguards catch pull requests that break checks by renaming code or editing conventions:

- **Missing selectors or guards.** If a selector in base's checks matched nodes at base and matches none at head, or a negated selector part matches none at head, Sightline emits a required finding `rule:<rule>:violation:selector:<key>=<selector>`. If a `guarded` rule names a guard declared at base and missing at head, Sightline emits `rule:<rule>:violation:guard:<name>`.
- **Hidden evidence from conventions edits.** Whenever `.sightline.toml` changes, Sightline also parses head using base's conventions. It lists any edges, allow-list entries, trust entries, or failing findings (built-in or rule) visible only under base's conventions as hidden evidence with IDs starting with `hidden:`. Base's checks file may accept these IDs. A `hidden:` accept entry that matches nothing at head appears as stale without failing. Renaming code and updating `.sightline.toml` together hides nothing.

### Output limits and `--fail-on-new`

Markdown output shows at most 25 items per group and truncates at a line boundary beyond `--max-chars` (default `60000`, below GitHub's 65536-character comment limit) with a truncation note. `--json` prints every item with full citations.

`--fail-on-new` exits `1` when head introduces a failing check finding absent from base (including `unaccepted` findings) or when a conventions edit hides evidence that base's checks do not accept.
