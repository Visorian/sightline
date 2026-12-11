# sightline

sightline returns cited code context for questions about one or more Git repositories, and an
interface graph of what calls what across them: routes, service invocations, operations, allow
lists, trusted keys and contracts. It runs as a CLI and as an MCP server. Every excerpt, node and
edge cites a path, inclusive lines and the full commit SHA.

```nu
sightline index --repo ~/src/shop --db ~/.local/share/sightline/shop
sightline ask "where are refunds authorised?" --db ~/.local/share/sightline/shop
sightline graph --repo ~/src/shop --rev HEAD          # interface graph as JSON lines, writes nothing
sightline flows --db shop=~/.local/share/sightline/shop --db billing=~/.local/share/sightline/billing --check
sightline flows --repo ~/src/shop --repo ~/src/billing@v2 --check   # the same from checkouts, no index
sightline flows --repo ~/src/shop --check --checks shop-checks.toml  # with rules from a file
sightline diff --repo ~/src/shop --base main --head HEAD             # interface changes, as Markdown
sightline evidence --repo ~/src/shop                                 # digests for accept entries' evidence
sightline mcp --db ~/.local/share/sightline/shop      # MCP server on stdio
```

`sightline <command> --help` lists a command's options. Every command exits 2 on an error;
`flows --check` and `diff --fail-on-new` exit 1 when they find something, `evidence` when a
selector names nothing, and 0 otherwise.

`ask` ranks a question's files by the cosine of their best window, after taking each
Markdown window's gap off it: the mean cosine of the other Markdown windows minus that of the
non-Markdown windows. Questions score documentation above code whatever they ask, and this
measures by how much for each question. It needs at least two Markdown windows and one other;
the pack's `Ranking:` line gives the mean adjustment. `ask --change` takes a change
description, such as a commit message, and fuses that ranking by reciprocal rank (k=60) with a
BM25 ranking of the same windows. Words on both sides are split like identifiers, so
`lunarCalendarPrinter` also counts as `lunar`, `calendar` and `printer`. `index` stores each
window's words in the snapshot, and `ask` scores them against the description.

`mcp` serves one or more workspaces, each named by `--db [<name>=]<workspace>`, and
`context_pack` and `search_code` take a `repo` to choose one. A question that spans repositories
retrieves poorly as one query: its vector falls between the repositories' parts and matches none
of them well. Ask each workspace only its part, one call per workspace; the server's instructions
and both tools' descriptions tell clients to.

`replay` scores saved query vectors offline: file nDCG@10 and packed relevant-file coverage per
question set. It takes `--db` more than once and names the workspaces as `mcp` does. A query with
a `scope` ranks in the workspace of that name, and its paths carry the prefix `<scope>/`, as its
labels must; a query without one ranks in the first workspace with plain paths. Queries that share
a `parent` count as one question: their file lists merge round-robin in query order into one pack
per budget, scored against the union of their labels. Only the `score` packer packs them.

## Interface graph

`index` extracts the graph from the indexed revision's tracked files without embedding calls and
stores it in the snapshot; `graph` prints the same graph for any revision. A call site the rules
cannot pin to exactly one callee is recorded as unresolved with the reason, never linked to a
guess. Gateway route tables add the routes each gateway exposes, declared guards the routes each
guard covers, and imports the modules a route may run calls in. `flows` joins the graphs of
several repositories by operation name, path template and contract blob id, and `flows --check`
reports calls without an allowance, allowances nobody uses, trusted keys that disagree with the
allowances, diverged contract copies, unresolved sites and what the repository's own
[checks](#repository-checks) find.

`flows` reads each repository's graph from one of three places, mixed as needed, and prints the
same output for the same revision whichever it is:

| Option | Graph |
| --- | --- |
| `--db [<name>=]<workspace>` | stored in the workspace's current snapshot |
| `--repo [<name>=]<checkout>[@<rev>]` | built in memory from the revision's Git blobs (HEAD by default), with the conventions it carries or `--conventions <name>=<file>`; needs no index, key or network |
| `--graph [<name>=]<file>` | read from a file `graph --out` wrote |

A name defaults to the `name` the repository's conventions give, else the name the snapshot or
graph file records, else the checkout's directory name. An explicit `<name>=` wins.
`graph --repo <checkout>[@<rev>] --out <file>` writes a portable graph file: JSON lines, the first
a header with the format version, the repository name, the full revision SHA, the conventions'
blob id, the extraction rules and how many lines of each kind follow, then the nodes, edges and
unresolved sites `graph` prints. The file is written beside its target and renamed into place.
`flows` refuses an incomplete file and one of another format or other extraction rules;
`graph --format-id` prints the `<format>-<rules hash>` a release reads, which stays the same
across releases that do not change the rules.

Each finding of `flows --check` carries an id built from what it is about (repositories,
services, node keys, files, rules), never from line numbers or the candidate routes its text
lists, so it stays when lines move, unrelated code changes or a route joins the candidates.
Repository names are part of the id: give the repository a `name` in its conventions, or name
it with `<name>=` wherever reports are compared, since without either a default name follows the
checkout's directory. `--baseline <report.json>` takes an earlier `flows --check --json` output,
marks the findings it holds `baselined` and lists them apart from the new ones; a baseline whose
repository names match none of the run's is an error.

Each finding has a `status`, `violation` or `unproven`; an `enforce`, `required` or `advisory`;
and a `state`, `active`, `accepted` (with the reason its accept entry gives) or `baselined`; an
active finding an accept entry names but does not hold, since its [evidence](#evidence) changed,
says why under `not_accepted`. An
ACL allowance with no observed call is `unproven` when an unresolved call site of the caller
with an unknown callee may be that call: the site is a finding of its own, so the allowance does
not fail. A site whose candidate routes are all known (see [checks](#repository-checks)) may be
the call only to a service owning one of them or one no loaded repository knows a route of.
`flows --check` exits 1 when an active required finding is a violation or an unproven rule
finding, or when an accept entry holds no finding or another number than its `count`, and 0
otherwise. `--json` lists each section's active findings under `items` with their `count` and
how many are `unproven`, the accepted ones under `accepted`, with `--baseline` the baselined
ones under `baselined`, stale accept entries under `accepts_stale`, loose ones under
`accepts_loose`, and under `findings` the number that fail.

`diff --repo <checkout> --base <rev> --head <rev>` builds the graph of both revisions, each with
the conventions it carries, and lists, grouped: edits to `.sightline-checks.toml` and
`.sightline.toml`, evidence a conventions edit hides, check findings new at head or resolved
since base (rule findings included), routes and operations added, removed or changed (an
operation's method, path or scopes), edges added or removed (joins to the other repositories and
the routes a gateway exposes included), guards added to or removed from routes or whose
implementing module changed (see [Guards](#guards)), allow-list and trust entries, contract
copies whose content or pairing changed, and unresolved sites that appeared or disappeared. When
base's or head's checks file declares [zones](#zones), the services and gateways of the
repository whose zone differs between the two files are listed as moved, with both zones. Zone
moves are read from the repository's own checks file at each revision, also under `--checks`,
and do not count for `--fail-on-new`. Both revisions are judged by base's checks file (or
`--checks`), so a pull request that edits the rules is still judged by the rules it started
from. A selector of base's checks that named nodes at base and names none at head (a service
renamed in code) is a required finding of its own,
`rule:<rule>:violation:selector:<key>=<selector>`, since the rule no longer checks what it
named, or, when a negated part names none, since the exception no longer narrows the rule; so is
a guard a `guarded` rule lists that base declares and head does not,
`rule:<rule>:violation:guard:<name>`. When `.sightline.toml` changed, head is also read with
base's conventions; the edges, allow-list and trust entries found only that way are listed as
hidden evidence, each a finding with an id `hidden:...` that base's checks may accept, and so
are the failing findings of every section, built-in and rule, that only that reading has. A
`hidden:...` accept entry with no such evidence at head is listed as stale there, without
counting. A rename that changes code and conventions together hides nothing. Other repositories
join through `--db` and `--graph`. Added and changed items cite head, removed ones base; empty
groups are left out. The Markdown fits a pull request comment or a reviewer's context: at most
25 items a group, and cut at a line with a note beyond `--max-chars` (60000; GitHub takes 65536
characters in a comment). `--json` has every item with full citations, and `--fail-on-new` exits
1 when head has a failing finding base lacks or the conventions edit hides evidence base's
checks do not accept. A finding base's accept entry held and no longer holds at head, because
its [evidence](#evidence) changed, is listed as `unaccepted` and counts as new.

### Presets

What public frameworks and specifications define is built in. Without a conventions file every
preset runs and finds what the repository has.

| Preset | What it reads |
| --- | --- |
| `nitro` | Nitro and Nuxt server packages (`nitro.config.*`, `nuxt.config.*`), their file routes under `routes`, `api`, `server/routes` and `server/api`, re-exported handlers and auto-imports, matched as h3 over radix3 matches them |
| `dapr` | Dapr service invocation: requests whose options carry a `dapr-app-id` header, and requests to `/v1.0/invoke/<app id>/method/<path>` |
| `openapi` | OpenAPI documents (`openapi*.json\|yaml`, or JSON and YAML under an `openapi` directory), the routes serving their operations and the client objects calling them |
| `contracts` | Files below contract directories, paired across repositories by Git blob id |
| `gateway-api` | Kubernetes Gateway API `HTTPRoute` documents in YAML files: the routes each gateway exposes (see [Gateways](#gateways)) |

### Rules

| Rule | Edge or node |
| --- | --- |
| `route.nitro`, `route.reexport` | route files and the handlers they re-export |
| `invoke.client` | a call of a client function the conventions name |
| `invoke.dapr-header`, `invoke.dapr-url` | a Dapr invocation by header or by URL |
| `invoke.wrapper` | an invocation whose service, method or path its callers pass, followed up to three calls out |
| `http.client` | a request built as `${base}/prefix${path}` by a helper, linked to the one route serving it or recorded as an endpoint |
| `operation.define`, `operation.route` | an operation a defining function declares, and the route serving it |
| `openapi.operation`, `openapi.serve`, `openapi.names-operation`, `openapi.client` | document operations, the routes serving them, the defined operations they name and the clients calling them |
| `acl.callers` | an allow list letting a caller invoke an app id |
| `keys.trust` | a service holding the keys of a caller |
| `go.operation`, `go.operation-use`, `go.command-map` | a Go operation table, its uses and the commands mapped to it |
| `contract.file` | a contract file with its blob id |
| `gateway.route`, `gateway.httproute` | a gateway and the routes it exposes, from a `[[gateways]]` route table or an `HTTPRoute` |
| `guard.middleware`, `guard.call`, `guard.option` | a guard the conventions declare and the routes it covers (see [Guards](#guards)) |
| `egress.call` | an unresolved site for the network calls outside a declared client at one place (see [Egress](#egress)) |
| `module.import` | a route's link to a module it imports that makes a call, the services a shared module runs in, and an import of a file no tracked file resolves (see [Imports](#imports)) |

## Repository conventions

Whatever is particular to a repository is described in a TOML file it commits as
`.sightline.toml` at its root. `index` and `graph` read it from the indexed revision, so it is
versioned with the code it describes; `--conventions <file>` takes its place for a repository
that does not carry one. The snapshot records the file's Git blob id and where it was read. Any
unknown key, value of the wrong type or unknown preset fails with the file and the key named.

The values name things the rules already evaluate: a function and the positions of its
arguments, a dotted property path, a file below a package, a path glob. Globs match whole
tracked paths: `*` is any text within a segment, `**` any number of segments and `?` one
character. Every key is optional.

| Key | Meaning |
| --- | --- |
| `name` | The repository's canonical name: the default name of a `--repo`, a `--db` workspace indexed from it and a graph file `graph --out` writes, so finding ids stay the same whatever directory it is checked out into. An explicit `<name>=` overrides it; a bare `--conventions <file>` is bound to its `--repo` before the name is read from it. |
| `presets` | The presets that run. Every preset when left out. |
| `services.id` | `{ file, key }`: a server package runs as the first string literal after `key` on its line in `file`, relative to the package. `key` matches only as a whole identifier, and each occurrence is tried until one has a string on its line. |
| `services.extend_dir_name` | A server package without such an id runs as the one app id an allow list declares that extends its directory name with `-`, when the directory name itself is none of them. Otherwise it runs as its directory name. Needs an `[[allow_lists]]` entry. |
| `[[clients]]` | A function whose calls invoke another service: `function`, and the argument positions of the `service`, the `path` and optionally the `options` (counted from 0). The options' `method` property is the HTTP method, GET when there is none. Each function is named once. |
| `[[operations]]` | A function whose calls define an operation: `function`, the `argument` holding the definition (default 0), and dotted property paths to its `name`, `method`, `path` and optionally `scopes`. The operation is linked to the route its service serves for that method and path. |
| `[[allow_lists]]` | JSON files whose objects list allowed callers: `files` (globs, each able to match a `.json` file), and dotted paths to the callee's `app` id and the `callers` array, both within one object. |
| `[[gateways]]` | JSON or YAML route tables of gateways (see [Gateways](#gateways)): `files` (globs, each able to match a `.json`, `.yaml` or `.yml` file), the dotted path from the document's root to the list of entries in `routes`, and dotted paths within an entry to its `gateway`, `path` and `service` strings. `match` is `prefix` (the default) or `exact` for every entry, or the dotted path of an entry's own `prefix` (also `PathPrefix`) or `exact`, in any case; an entry without one is `prefix`. `gateway_pattern` and `service_pattern` turn a reference into the gateway's name or the service id: `{name}` is the name and `*` any text, so `backend/{name}/*` reads `backend/billing/http` as `billing`. A table is read wherever its file is, in a `generated` or `vendor` directory too. |
| `[[guards]]` | A guard routes pass (see [Guards](#guards)): its `name` (letters, digits, `-`, `_` and `.`) and exactly one of `middleware` (globs of middleware files), `call` (a function name) and `option` (`{ function, key }`). A `call` or `option` guard may name in `from` the tracked module exporting its function; a `middleware` guard takes no `from`. Entries may share a name; they are one guard. |
| `trust` | `{ file, prefix, optional_marker }`: in a server package's `file`, each line `<prefix><CALLER>` followed by `:` or `=` makes the service trust `<caller>`, lowercased with `_` as `-`; the name may be in any case. A line holding the optional `optional_marker` text gives the edge the detail `optional`. |
| `contracts.dirs` | Names of contract directories. `["contracts"]` when left out. JSON below them is also retrieval evidence. |
| `openapi.names_operation` | An operation extension whose value names an operation a defining function declares. |
| `go.operations` | A Go struct `type` whose composite literals form an operation table, with the field names of its `name`, `method`, `path` and optionally `scopes`; `command_maps = true` reads `map[string]string` literals keyed by operation names as command maps. |
| `egress` | `{ functions, allow }`: the functions that make network calls, each named as the code writes the callee (`fetch`, `$fetch`, `axios.get`), and globs of files whose calls are not reported (see [Egress](#egress)). Each function is named once. |
| `corpus.include`, `corpus.exclude` | Globs of files the retrieval corpus adds beyond its built-in filter (source, docs, TOML, `Dockerfile*`, and as JSON only `openapi*.json`, `*.schema.json`, `package.json` and JSON below contract directories), or leaves out. The conventions file itself is never indexed. |

### Example

A shop whose services call each other through `callService(service, path, options)`, declare
operations with `defineEndpoint({ name, method, path })` and list their callers in
deployment files:

```toml
name = "shop"
presets = ["nitro", "dapr", "openapi", "contracts"]

[services]
id = { file = "service.ts", key = "SERVICE_NAME" }

[[clients]]
function = "callService"
service = 0
path = 1
options = 2

[[operations]]
function = "defineEndpoint"
name = "name"
method = "method"
path = "path"
scopes = "needs"

[[allow_lists]]
files = ["deploy/**/*.json"]
app = "runtime.appId"
callers = "access.callers"

[trust]
file = "service.ts"
prefix = "TRUSTED_KEY_"
optional_marker = ".optional()"

[contracts]
dirs = ["contracts", "schemas"]

[openapi]
names_operation = "x-endpoint"

[[gateways]]
files = ["deploy/gateways.json"]
routes = "routes"
gateway = "listener"
path = "path"
service = "backend"
gateway_pattern = "listener:{name}"
service_pattern = "backend/{name}/*"

[[guards]]
name = "sidecar-token"
middleware = ["services/*/server/middleware/sidecar.ts"]

[[guards]]
name = "own-assertion"
call = "assertCaller"
from = "packages/auth/src/index.ts"

[[guards]]
name = "region-check"
option = { function = "defineHandler", key = "region" }

[egress]
functions = ["fetch", "$fetch"]
allow = ["packages/http/**"]

[go.operations]
type = "Endpoint"
name = "Name"
method = "Method"
path = "Path"
command_maps = true

[corpus]
include = ["deploy/**/*.json", "**/tunings/**/*.json"]
exclude = ["vendor-docs/**"]
```

With it, ``await callService('orders', `/orders/${encodeURIComponent(id)}`)`` in the `checkout`
service links to the route file of `orders` serving `GET /orders/:id`, and a `deploy/prod.json`
holding `{ "runtime": { "appId": "orders" }, "access": { "callers": ["checkout"] } }` allows that
call. An entry
`{ "listener": "listener:public", "path": "/orders", "backend": "backend/orders/http" }` in
`deploy/gateways.json` makes the gateway `public` expose that route. A route of a service with
`server/middleware/sidecar.ts` passes `sidecar-token`, one whose module calls
`assertCaller(event)` passes `own-assertion`, and one whose module calls
`defineHandler({ region: 'eu', ... })` passes `region-check`. A
`$fetch('http://orders:3000/orders')` in a route of `checkout` is reported as a network call
outside a declared client. Renaming `callService` means changing the code and this file, nothing
in sightline.

### Gateways

A gateway route table sends a gateway's requests by path to services. The `[[gateways]]`
conventions read such tables from JSON or YAML (every document of a YAML stream, with aliases
and merge keys), and the `gateway-api` preset reads the Kubernetes Gateway API `HTTPRoute`
documents of any YAML file with a line `kind: HTTPRoute`. Each gateway becomes a node `gateway:<name>`, with an `exposes` edge to
each route it can send a request to, cited at the entry that sends it.

- An entry matches a path by whole segments: `/v1` matches `/v1` and `/v1/items`, not `/v10`. An
  `exact` entry matches only its own path. A route's parameter (`{x}`) stands for any segment and
  its catch-all for one or more.
- A request goes to the gateway's exact entry for its path, else to the entry with the longest
  matching prefix. A route is exposed by an entry that targets its service and can receive one
  of the paths the route serves, unless a longer entry of the same gateway receives all of them.
  With entries `/v1` to `api` and `/v1/courier` to `courier`, the `api` route `/v1/{id}` is exposed
  by `/v1`, and an `api` route `/v1/courier/status` by neither.
- The method is not matched: an entry receives every method.
- A longer `HTTPRoute` entry takes paths from another only when both have the same hostnames
  and namespaces and neither matches on a method, header or query parameter or names a
  listener (`sectionName`, `port`). Otherwise a request the longer entry does not receive can
  still reach the shorter one, so the shorter one still exposes the routes its path reaches:
  with `/v1` to `api` and a `/v1/courier` that matches only `POST` or another hostname, `api`'s
  `/v1/courier/status` is exposed. A `forbid` rule may so report more than the gateway lets
  through, never less.
- A gateway exposes only routes of its own repository's graph. The service an entry names must
  be the service id the graph uses, and a service with no route there gets no edge.
- An entry whose reference its pattern does not match, that lacks one of its strings or whose
  match is neither `prefix` nor `exact`, a route table file that does not parse (a YAML file
  whose aliases expand to more than 100,000 nodes included), and a `[[gateways]]` entry whose
  files hold no entry at its `routes` key are unresolved sites: `flows --check` reports them
  with the file and line.
- From an `HTTPRoute`, the gateways are the `spec.parentRefs[].name` (a parent of another `kind`
  than `Gateway` is skipped), the paths the `type` and `value` of `spec.rules[].matches[].path`
  (`PathPrefix` when no type is given; `PathPrefix /` for a match without a path and a rule
  without matches), and the services the `spec.rules[].backendRefs[].name`, which must equal the
  service ids the graph uses. A `RegularExpression` match and a path whose value is no string
  are reported. Header, query and method matches decide only whether an entry takes paths from
  another; `URLRewrite` and other filters are not modeled. A YAML file that does not parse,
  such as a Helm template, is skipped, since presets run by default.
- Route tables are read even when they are larger than the corpus size limit, as OpenAPI
  documents are; of the YAML files the preset alone would read, only those with a line
  `kind: HTTPRoute`.

### Guards

A guard is a check a route runs before its handler: a token from the sidecar, an
assertion of the caller's identity, a region check. The `[[guards]]` conventions declare where a
repository's guards are, in one of three forms, and each guard becomes a node `guard:<name>` with
a `guards` edge to each route it covers:

- `middleware`: a file the globs match covers every route of the service package it belongs to,
  cited at the whole file; a file in no service package covers nothing. Middleware that skips
  some paths in its own code (`if (path.startsWith('/health')) return`) still covers them: the
  skip is not read. A glob that matches no file, after the middleware was deleted, covers no
  route, and a `guarded` rule then reports those routes rather than failing.
- `call`: a route is covered when its route module calls the function by its name
  (`await assertCaller(event)`), anywhere in the module, or when the route re-exports a handler
  (`export { default } from '../profile.get'`) from a module that calls it. The call cites the
  edge. A call in another module the route imports or calls does not count: the guard counts
  only where the route module, or the module it re-exports, makes the call.
- `option`: a route is covered when its route module calls `function` with an object argument
  that holds `key` with a value other than `undefined`, read as call arguments are (literals,
  constants, spreads of known objects). `key: undefined`, a value that may be `undefined`
  (`scoped ? 'member' : undefined`, or a constant set to `undefined`) and a key only a
  conditional spread adds do not count. A value that cannot be read, such as the result of a
  call, counts as present. The same module and re-export rules apply.

Without `from`, `call` and `option` match a call by the bare local name of the function it
calls. A call through an alias (`import { assertCaller as check }`) or a member
(`auth.assertCaller(event)`) is not recognized, and a local function that happens to carry the
guard's name counts, even one called only in a dead branch. This is the same presence check as
for the guard itself: the name is matched, not what it resolves to.

`from` names the tracked module that exports the guard function, such as
`packages/auth/src/index.ts`. The guard is then the declaration that export leads to: the
module declaring the function, past the modules re-exporting it, and its name there. A module
that exports no value of the function's name but exactly one declared under it names that one,
so `export default function assertCaller` and `export { assertCaller as check }` work too.

A call counts for a guard with `from` only when its callee resolves to that declaration, and
the check fails closed: the calling module must bind the callee's name exactly once, in one of
these ways, and that binding must lead to the declaration.

- One import of the name (`import { assertCaller }`, `import { assertCaller as check }` or a
  default import), followed through aliases and re-exports
  (`export { assertCaller } from './assert'`) as [imports](#imports) are.
- No binding at all, or one import of the name from `#imports`, and the package auto-imports
  the name from a utils module that declares or re-exports it by name, with every utils module
  exporting the name leading to the same declaration. A name a utils module passes on only
  through `export *` does not count.
- The declaration itself, at the top of the module, when the module declaring the guard
  function calls it, as a handler module that declares and calls its own guard does. A
  namespace of the same name merged into that function is no second binding.

Any other binding of the name anywhere in the module, besides or instead of these, means none of
its calls of that name count: a local function, class or variable, a destructured or renamed one
(`const [assertCaller] = x`, `const { allow: assertCaller } = x`), a `var` in a nested block, a
binding in a `switch` case, a `for ... of` or `catch` binding, `using` and `await using`, a
parameter (array and object patterns included), the name of a function or class expression,
`import x = ns.y`, `import x = require('...')` and an assignment to the name. This holds when
the other binding has nothing to do with the call: a module that imports `assertCaller`, calls
it in its handler and has an unrelated function with a parameter named `assertCaller` is not
covered. Types, `declare` forms and signatures bind no value and do not count, so neither does a
parameter in a function or constructor type (`x as new (assertCaller: number) => object`). The
callee must be a plain identifier: a call through a namespace import
(`auth.assertCaller(event)`) or through a constant holding the function
(`const check = assertCaller`) does not count either. A `from` that names no module the graph
reads, or one that exports no value of the function's name, is an unresolved site of the guard's
rule cited at `.sightline.toml`, which `flows --check` reports, and that entry covers no route.
It is not a load error, because `diff` reads head with base's conventions, and a head that moves
or deletes the module must still be diffed. When utils modules of a package export the guard
function as an auto-import while another of them exports the same name from another declaration,
a call relying on that auto-import resolves to neither, and the guard's rule gets an unresolved
site naming every utils module that exports the name. The entry still covers the routes that
import the function.

Each guard edge records, in its detail, the Git blob id and path of every module that implements
the guard for that route, one `<blob id> <path>` line each in path order. For `middleware` that
is each middleware file the guard's globs match in the route's package, or the module declaring
the default export it re-exports (`export { default } from '../../shared/sidecar'`, or
`export { sidecar as default }` from a package of the repository, or `export default sidecar` of
an imported `sidecar`). For `call` and `option` with `from` it is the module declaring the
function, past the modules re-exporting it. Entries sharing a guard's name add theirs to the
same edge. A guard without `from` records none.

`diff` lists one "changed guard implementation" for each guard and module whose blob id differs
on routes the guard covers at both revisions, a module a route gains or loses included, so
emptying a middleware, or the function a `from` guard names, shows even though every route is
still covered. The entry names the module, both blob ids and the number of routes, with the first
three; `--json` lists every route's key in the item's `routes`. The blob id covers that one
module, not what it imports: a change to a helper the guard module imports and calls is not
listed. A changed guard implementation is a signal for review, not a finding: it never fails
`diff --fail-on-new`, and accepting it takes no entry in the checks file.

A guard edge records that the guard is present, not that it is correct: that the middleware
checks what it should, that the asserted caller is the right one, or that the handler cannot be
reached some other way. Review still owns those claims. Guard edges are not interface links:
they change no `flows` output, no `reach`, `acyclic` or built-in finding, and the context
packer does not follow them.

### Egress

A call that goes through no declared client gives no edge, so a `forbid` rule cannot see it.
The `[egress]` conventions name the functions that make network calls in a repository, and
every call of one of them in a TypeScript or JavaScript module the graph reads must be one of:

- a call the invocation rules read as a site, wherever they cite it: a Dapr request is a site
  even inside a wrapper whose invocation is cited at its callers;
- a call inside a `[[clients]]` function, or inside a function the `http.client` rule reads as a
  helper;
- a call in a file that matches an `allow` glob, such as the clients' own modules.

Any other call is an unresolved site of the rule `egress.call`, cited at the call, with the
reason "network call outside a declared client". Calls cited at the same lines are one site,
whose detail names each function in source order, with its count when above one:
``calls `fetch` ×2, `axios.get` ``. `flows --check` reports it with the other unresolved sites,
so it fails the check unless an `[[accept]]` entry or a `--baseline` holds it, and `diff` lists
it when it appears or disappears. It makes no rule `unproven`, since its callee is not known.

The finding's identity is name-based: its file, service and detail, not the call's target or
line. An accepted call whose URL changes in place keeps its accept; a call added on the same
lines changes the detail, so `diff` reports a new finding and the old accept no longer holds it.

The section is opt-in and `functions` lists every name: no preset adds one. A call matches by
the callee's written name, exactly. `fetch` matches `fetch(url)`, `fetch?.(url)` and
`(fetch)!(url)`, `$fetch` matches `$fetch<T>(url)`, and `axios.get` matches `axios.get(url)`,
`axios?.get(url)` and `(axios)!.get(url)`. A member call matches only with the whole name, so an
entry `get` does not match `cache.get(key)`, and `$fetch.raw` or `globalThis.fetch` needs an
entry of its own. A local function that shadows a listed name is reported all the same.

Only calls are seen, not references (`urls.map(fetch)`, `fetch.call(null, url)`), computed
members (`axios['get'](url)`), calls in the chain (`useNuxtApp().$fetch(url)`) or calls through
an alias or a variable (`const http = $fetch; http(url)`, `import { get as load } from 'axios'`).
Only the `.ts`, `.mts`, `.js` and `.mjs` modules the graph parses are covered: not `.tsx`,
`.jsx`, `.cjs`, `.cts`, `.vue` or `.d.ts` files, test and fixture paths, generated or vendored
output (`node_modules`, `dist`, `.min.js`), nor Go files.

### Imports

Most calls start in a module a route imports, not in the route file itself. The graph reads each
module's `import` and `export ... from` statements, and the auto-imports it references by name
(what a Nuxt or Nitro package's `server/utils` and `utils` export) where no local binding of
that name shadows them, resolved as the call rules resolve them: relative paths, the `~/`, `~~/`
and `@/` aliases, and packages of the repository by name. An import from `#imports` takes each
name it imports as the package's auto-import of that name.

A package of the repository is first resolved through the `exports` map of its `package.json`: a
string or the `.` entry for the package itself, subpath keys, and `./*` patterns, of which the
longest prefix wins and whose `*` may stand for several segments. Nested conditions are tried in
a fixed order, `source`, `node`, `import`, `module`, `default`, `require`, then any other by
name; `types` is never read. A fallback array is tried in its order. A subpath the map sets to
`null` resolves to nothing, and so does every subpath of an empty map (`"exports": {}`). A target
with a `..` segment, which would leave the package, is no target. A subpath whose only targets
are `types` resolves to declarations, which import nothing and are no site. Each target is also
tried below `src` in place of the directory it is built into (`./dist/x.mjs` as `src/x.ts`), and
after the map come `src/<subpath>` and `<subpath>` (`src/index` and `index` for the package
itself).

An import of types alone (`import type`, or named imports each marked `type`) counts for
nothing, and so does a named import of a name the module exports as a type alone: an interface,
a type alias, a `declare` form or a name exported with `type`. A named import leads to the
module that defines the name, past modules that only re-export it (`export * from './vault'`),
so importing one function from an index does not import everything the index re-exports. A
namespace import, `export *` and an import for side effects take the whole module.

A default import leads to what the module exports as `default`: its own declaration
(`export default function named` exports `default` and no export named `named`), the module
it re-exports the default from (`export { default } from './x'`, `export { real as default }`
of an import, or `export default real` of an imported `real`), or nothing when the default is a
type (`export default interface Shape`).

A route file gets an `imports` edge (rule `module.import`) to each module it imports, directly
or through other modules, that makes a call the graph records or holds an unresolved site. The
edge cites the route's import that leads there, and its detail names the modules in between. A
module that leads to no call gets no node and no edge, so an import edit changes the graph only
when it changes which calls a route can reach.

A module outside any service package, such as a shared package, runs in each service any module
of whose package imports it, directly or through other modules: a route, a middleware or plugin
file, a task or any other module. When its code or an operation it defines makes a call, the
graph records a `runs-in` edge from the module to each such service, cited at the first import
that leads there. A call in such a module is a call of each of those services, cited at the
call: `flows --check` counts it for their ACL allowances, and the rules judge it as theirs. A
shared module that no service imports stays code outside any service. Only route files get
`imports` edges: the other modules of a service decide where shared code runs, not which flows a
route has.

An import shows that a route may make a call, not that it does. A flow that crosses an `imports`
edge is `unproven`, `reach = "direct"` does not follow one, and the context packer leaves out
`imports` and `runs-in` edges as it leaves out guards. An unresolved site in a shared module is
still code outside any service, and a guard still counts only in the route module or the module
it re-exports.

An import that names a file of the repository (a relative path, an alias, or a path inside a
package of the repository) and that no tracked file resolves is an unresolved `module.import`
site, with the specifier as its detail; the imports at the same lines are one site naming each
specifier. A relative path that leaves the repository is one too. A specifier is relative only
when it is `.` or `..` or starts with `./` or `../`, so `.prisma/client` names an outside
package. An import of a package outside the repository is no site, and neither is an alias the
resolver does not know, such as `#lib/x` or `$lib/x`, which is taken for an outside package. A
target an `exports` map declares that no tracked file resolves is taken for build output, and is
no site, only when the revision tracks no file in the directory directly below its package that
holds it, such as `dist` for `./dist/*.js`. A target in a directory with tracked files, such as
`./src/*.ts`, or at the top of the package is a site. A package of the repository by its bare
name is never one. `paths` mappings, `import()` and `require` are not read, and an import chain
ends at a file the graph does not parse, such as a `.tsx`, `.vue` or `.cjs` file.

## Repository checks

A repository states its own boundary invariants in `.sightline-checks.toml` at its root, and
accepts findings there with a written reason. `flows --check` reads the file from each revision
it checks (`index` stores it in the snapshot, so a `--db` workspace does not need the checkout
any more); `--checks <file>` replaces them all, which suits checks kept outside the repository or
covering several. The file is separate
from `.sightline.toml`, so code owners can guard it on its own, it applies across repositories
whose graph files carry no conventions, and `diff` pins it to base.

```toml
[[zones]]
name = "public"
members = ["gateway:**", "service:storefront"]

[[zones]]
name = "private"
members = ["service:**"]

[[rules]]
id = "no-storefront-to-vault"
ref = "§3"                       # free text, optional
enforce = "required"             # "required" (default) or "advisory"
kind = "forbid"
from = ["service:storefront"]
to = ["service:vault"]
reach = "direct"                 # "direct" (default) or "flows"

[[rules]]
id = "refund-callers"
kind = "only"
allow = ["service:payments"]
to = ["path:POST /internal/refunds/issue"]

[[rules]]
id = "no-service-cycles"
enforce = "advisory"
kind = "acyclic"
scope = ["service:**"]           # optional; every service when left out

[[rules]]
id = "billing-needs-sidecar-token"
kind = "guarded"
scope = ["service:billing & path:/**"]
guard = ["sidecar-token", "own-assertion"]   # any one of them suffices

[[accept]]
id = "rule:shop/no-storefront-to-vault:unproven:unresolved:5f0c2a9d81b3e047"
reason = "the dynamic call only reaches the health probe"

[[accept]]
id = "unresolved:9e1d04c7b2a3f586"
count = 2                        # alike sites in one function; 1 when left out
reason = "both retry the call above"

[[accept]]
id = "unresolved:2b7e51a09c4d8f36"
reason = "every caller passes an app id from the reviewed routing table"
# optional: holds only while these digests match (see Evidence)
evidence = { "callers:services/plaza/lib/send.ts#send" = "3f9a0c5d7e21b84f6a0d93c1e57b2f48d6a1c09e3b75f2d84a6c1e09b3d7f25a", "file:services/plaza/lib/routing.ts" = "a41d7c09e3b5f2d84a6c1e09b3d7f25a3f9a0c5d" }
```

Selectors are those of `flows --from` and `--to`, and `diff` applies them too:

| Selector | Names |
| --- | --- |
| `service:<id>` | every node of the service; the id may hold `*`, `**` and `?` |
| `path:[<methods> ]<template>` | every node with that method and path template: routes, operations, requested endpoints |
| `op:<name>` | operations and commands of that name |
| `file:<path or directory>` | the nodes declared in the file or below the directory |
| `gateway:<name>` | the gateway of that name; the name may hold `*`, `**` and `?` |
| `zone:<name>` | every node of the services, and the gateways, the file's [zones](#zones) put in that zone; only in a checks file's rules |
| `<word>` | the first of `op`, `service`, `file` and `path` that names a node |

In a service id or gateway name, `?` is one character, `*` any characters within one `/`
segment and a `**` segment any number of segments: `service:*` names `web` but not the Go module
`example.com/cli`, `service:**` names both.

A template takes parameters as `{x}`, `[x]` or `:x` and a catch-all as `{...x}` or `[...x]`. A
segment `*` is any one segment, a parameter included, and `**` any number of segments, none and
a catch-all included: `path:/internal/**` names `/internal` and everything below it,
`path:/store/*/coupons/**` the coupon routes of every store. Any other segment
matches only itself, and a template without `*` or `**` names exactly that template. A requested
endpoint whose path a run-time value continues within a segment, such as `/v1{...}` from
`${base}/v1${path}`, may lie outside `/v1/`: `path:/v1/**` does not name it, `path:/v1{...}`
does. `**` used to be catch-all notation and named only a catch-all route; write `{...x}` for
that now. The methods are one or a set (`POST|PUT|PATCH|DELETE`) of GET, POST, PUT, PATCH,
DELETE, HEAD and OPTIONS in any case, any method when left out; a route for any method is in
every set.

Selectors joined with ` & ` name the nodes every part names:
`service:billing & path:POST|PUT|PATCH|DELETE /**` names the writes of `billing`. A `<repo>:`
prefix keeps the whole expression to one repository. A part written `!<part>` takes the nodes it
names away: `service:** & !service:billing` names every service but `billing`. A selector needs a
part without `!`. An intersection counts as a `service:` selector only when each part is a
`service:` or `zone:` part, negated or not, or a negated `gateway:` part, so a rule whose `to` is
`service:billing & path:POST /**` is no rule between services: it does not cover the ACL's
allowances, and a dynamic call to `billing` whose route is unknown is `unproven` for it, not a
violation.

A rule's id may hold letters, digits, `-`, `_` and `.`. Unknown keys, values of the wrong type,
unknown kinds, a selector that names no node (or one part of an intersection that names none, or
parts with no node in common, or negated parts that leave none), a negated part that names no
node (an exception that no longer narrows the rule), a selector with only negated parts, a zone
the file does not declare, an unknown method and an accept entry without a reason fail with the
file and the key named.

| Kind | Finding |
| --- | --- |
| `forbid` | A node `from` names reaches a node `to` names. |
| `only` | A node `allow` does not name reaches a node `to` names. |
| `acyclic` | Services of `scope` call, may call or are allowed to call each other in a cycle. |
| `guarded` | A route `scope` names is covered by none of the guards `guard` lists. Other nodes of the scope are ignored. |

A `guarded` rule's scope selector that names no route fails as a selector that names no node
does, and so does a guard name no repository's conventions declare: an error in `flows --check`,
a finding of its own in `diff` when base declared it.

A gateway calls the routes it exposes. It runs in no service: it is a rule's start only when
`from` names it, and for an `only` rule whenever `allow` does not, so a rule between services
never holds a gateway's exposure against it.

With `reach = "direct"` a rule takes one logical call: a call, request or exposure and what it
reaches through operation names, OpenAPI documents, operations a route serves, re-exported
handlers and operations joined across repositories, so an OpenAPI client calling a route through its
operation counts. With `reach = "flows"` it follows the modeled interface links transitively;
with `only`, a flow into a node `to` names is reported even when `allow` names that node too,
and otherwise stops at an allowed node's own calls and imports, so what an allowed service calls
on its own behalf is allowed. The links a call looks through still carry a flow on, so an allowed
route that re-exports a target's handler is no way around the rule. An unresolved site is judged
the same way: one that may reach the target only through an allowed node's own calls breaks no
`only` rule. A flow follows a route into the modules it imports that make calls (see
[Imports](#imports)), and such a flow is `unproven`, since an import does not prove the call.
Calls the graph does not model, such as those behind a dynamic import, stay unseen. A rule
between services (every selector `service:`) also covers the ACL's allowances, and `acyclic`
covers calls and allowances between services.

Shared code that services import runs in each of them. Its calls are violations of a `forbid`
rule whose `from` names one of those services by a `service:` selector and of an `only` rule
whose `allow` does not name them all, and they break no rule about another service. Code no
service owns or imports may run in any service of its repository: its calls are `unproven` for a
`forbid` rule whose `from` names a service of that repository, and for any `only` rule. A rule
is also `unproven` for an unresolved `invoke.*` or `http.client` site whose known caller or
callee overlaps its selectors and could make the forbidden edge. A `service:` selector names all
of its service whatever other selectors sit beside it, so a site counts as a caller `from` or
`allow` names when one names its known caller that way, and when the rule bars that caller and a
`service:` selector of `to` names the known callee, the finding is a violation. The graph
records the routes a site may reach where the extractor knows them: the routes its readable
alternatives reach, or for a request with a literal path prefix (`${baseUrl}/v1${path}`), and
for an invocation whose app id is not a literal but whose path starts with a literal segment
(`/store/${id}/search`), the routes of any service that path reaches in every loaded repository.
When that list is complete, only those routes count as its callee, and a site no route can serve
breaks no rule. A site whose callee is unknown may still call a service no loaded repository
knows a route of, so no such service is ruled out, and the list proves a call to the target only
when every such service reaches it too. The finding names the site's id, so accepting one
dynamic call does not hide another added later.

Rule finding ids are readable: `rule:<rule>:<status>:<identity>`, the identity being the
calling and the called node (`<repo>:<node key>-><repo>:<node key>`), an allowance
(`allows:<repo>:<caller>-><callee>`), the members of a cycle, the route a `guarded` rule finds
without a guard (`<repo>:<node key>`), or the id of the unresolved site.
A rule from a repository's own checks file is named `<repo>/<rule id>`, so repositories may
use the same rule id; one from `--checks` keeps its bare id. An accept entry names any finding's
id, built-in or rule; one a repository's file carries holds only findings of that file's rules
and built-in findings citing that repository, so one repository cannot accept for another. An
entry that holds no finding is stale and fails the check, so an accepted finding whose cause is
gone gets noticed. An unresolved site's id includes the functions it sits in; sites still alike
in one function get `.2`, `.3` by order, so an entry names the id without the suffix and their
`count`, and holding another number fails as loose. An entry for hidden evidence
(`hidden:...`) only applies to `diff`. `--baseline` holds rule findings too,
for first adoption.

### Evidence

An accept entry's reason often rests on code that can change without changing the finding's
id: an unresolved site's id covers its file, function, caller and callee, not the values that
flow into it, so "every caller passes a literal path" keeps matching after a new caller passes
something else. `evidence` pins the entry to what its reason rests on: it maps selectors to the
digests recorded for them.

| Selector | Digest |
| --- | --- |
| `file:<path>` | the file's Git blob id |
| `callers:<module path>#<function>` | a SHA-256 over every module that may reach the function, as described below |

A `callers:` selector names a function declaration, or a `const` bound to an arrow or function
expression, that the module exports through an ESM binding (`export function`, `export const`,
`export default`, `export { }`), followed through re-exports, or declares at its top level
without exporting it. A function exported through CommonJS alone (`module.exports`,
`exports.x`) names nothing, and neither does anything else.

The digest covers every module that may reach the function. They are found as a fixpoint:

- the defining module;
- every module that imports, re-exports or loads a module that leaks the function (see below);
- every module with a way to the function the resolver cannot follow that mentions the
  function. Such a way is an import, `export ... from` or load whose specifier names a file of
  the repository that nothing tracked resolves (a relative path, a package alias, a package of
  the repository), or that looks like a project alias the resolver does not know: `#`, `~`, `$`
  or `@/` first, or a `compilerOptions.paths` key of a tracked `tsconfig*.json`. Any other bare
  or scoped specifier that names no package of the repository counts too, unless it is settled
  outside the repository: its package name is declared in the `dependencies`,
  `devDependencies`, `peerDependencies` or `optionalDependencies` of a tracked `package.json`
  the graph reads, or it names a Node builtin (`node:` first, or a module such as `fs` or
  `path`). A bundler alias or a base URL can make `@lib/send` or `lib/send` a module of the
  repository at run time, so an undeclared specifier is no package. A load of anything but a
  string literal, `createRequire`, `require` used as a value, `import.meta.glob`, a syntax error
  and an identifier spelled with an escape count too;
- every tracked file of the JavaScript and TypeScript family that the evidence does not parse
  and that mentions the function: `.vue`, `.svelte`, `.astro`, `.mdx`, `.html` and `.htm`, and
  parsed kinds over the size limit.

A bare or scoped specifier that names a tracked file under the `compilerOptions.baseUrl` of a
tracked `tsconfig*.json` in a directory above the importer is followed to that file: an import
or load of the one module it names there is resolved as any other. One that names more than one
module, or a module and other files, under different base URLs counts as a way the resolver
cannot follow, and so does an `export ... from` through a base URL, since the graph does not read
base URLs.

A module or file mentions the function when it holds a name the function is exported under as a
whole word, identifier escapes read, or names a module of one of the stems by the last path
segment of a module specifier it cannot follow: in an import, `export ... from`, `import()`,
`require()` or `import x = require()`. In a file the evidence does not parse and in the lines of
a syntax error, a stem counts inside a quoted path, after a `/` or an alias sigil, as the last
segment with or without an extension or before `/index`. The stems are those of the defining
module and of every module or file that leaks the function: the file name without its
extension, or the directory's name for `index.*`. A stem in ordinary text, a comment or a URL is
no mention, and neither is a bare quoted word.

What a candidate contributes:

- A candidate whose every way to the function is a binding the resolver proved contributes each
  call's path and argument shape. Such a binding is an import resolved to the function, the
  function's own name in its module or an auto-import, used only in direct calls (through `as`,
  `satisfies`, `!`, parentheses, `await` and comma sequences such as `(0, send)(...)`), or a
  namespace import or `export * as` used only in direct member calls `ns.send(...)`.
- Any other candidate is pinned by its blob id, for the reason `sightline evidence` shows: a
  value use of the function, a load (`import()`, `require()`, `import x = require()`) of a module
  that leaks it, an unresolved import, an import from a module that may hand out the function
  (leaking importer), an unparsed file, or an escaped name.

A module leaks the function, which makes its importers candidates, when it re-exports it in any
form, `export *` and namespace re-exports included. A pinned module also leaks when it passes on
what may be the function:

- a value use of a binding that is, or may be, the function, other than as a direct call's
  callee. That covers a proven binding (`const s = send`, `[x].map(send)`, `{ send }`,
  `export const dispatch = send`, `export default send`, `send.call(...)`), a name imported from
  a module that leaks this way, and a binding of uncertain origin (from an unresolved import or
  a load) whose name, or a property name read from it, is a name the function is exported under:
  `const m = await import(p); export const s = m.send`, or `return m.send`;
- a namespace or loaded value that may hold the function, used other than read as a member or
  called: exported, returned, passed on, or handed to `.then()`;
- a re-export of a specifier it cannot follow that mentions the function.

A module pinned only because it loads uncertainly and calls `m.send(...)` directly stays pinned,
but its importers are not candidates. Test and fixture files follow the same rules: a test that
loads the defining module and calls the function is pinned, and leaks only if it passes the
function on. Files the evidence does not parse, modules whose syntax errors mention the function,
modules that spell an identifier with an escape and pinned modules with a loader always leak.

Test and fixture paths, oversized files, `.tsx`, `.jsx`, `.cts` and `.cjs` files are parsed for
evidence alone, so the graph stays as it was. Declaration files are not read. The search of
files the evidence does not parse runs `git grep` with colour and path quoting off and
NUL-separated output, and fails on any line that is no path.

A call records the shape of its argument list, not its text. Literal values count by value:
`'a'`, `"a"` and `` `a` `` are one, `10` and `0xa` are one, and an array hole counts by its
position. Template strings keep each substitution's shape. Names and member chains (`app`,
`this.base`, `cfg.routes.a`) stay as written, objects keep their keys in order by the property
name each gives, with each value's shape, arrays their elements, and calls their callee and
arguments. A function, arrow function or method becomes `<fn/N>`, N its parameter count, without
its body, except a function called where it is, whose body computes the value: it counts whole.
Any other expression keeps its operators and structure, so `'/a'` becoming `` `/a/${id}` ``,
`base + '/a'` or a variable changes the record. Comments, whitespace, parentheses, trailing
commas, statement-ending semicolons, type arguments and type assertions (`as`, `satisfies`, `!`)
do not count.

So the digest covers literal values, names, structure and function arity. It does not cover
function bodies or what names hold: `send(app, path)` records `(app,path)`, not where `app`
comes from, and `register({ path: '/a', handle: async (e) => { ... } })` records
`({path:"/a",handle:<fn/1>})`, not what the handler does, so editing inside a callback keeps the
digest. A reason that rests on what a name holds or what a callback does needs `file:` evidence
on the calling module as well.

Each call is recorded as its module's path, `call` and its shape, and each pinned module or file
as its path, `blob` and its blob id, every field preceded by its length, and the records are
sorted. A call moved to another module or service changes the digest, while lines moving within
a file do not.

The digest does not see:

- code outside the repository: a package a tracked `package.json` declares as a dependency, or
  a Node builtin, whatever it mentions;
- computed member access on a namespace or loaded value (`m[k]`), or a property name built at
  run time (`api["se" + "nd"]`);
- `eval`, `new Function` and other code built from strings;
- a project alias whose specifier names its module by neither the last path segment nor an
  exported name (a `paths` key `#h` for the defining file);
- what a module that receives the function as an argument does with it: the module passing it
  is pinned, the receiver is not;
- where a function stored in shared state goes (`globalThis.send = send`, `window`, a registry
  or a dependency container): it is followed no further than the storing module, which is
  pinned by blob as a value use, and a module that reads it from there is not a candidate for
  that;
- the callers of a wrapper that calls the function with arguments it receives
  (`export const relay = (...a) => send(...a)`): the call is recorded with that argument shape,
  `(...a)`, and the wrapper's own callers are not followed;
- whether a syntax error's lines that mention the function hide a way to it: the module is
  pinned whole and leaks, even when it holds types alone.

Pin such a caller with `file:` too.

A selector names a file or function of the repository whose checks file carries the entry, or
for a `--checks` file the first repository of the run (in `diff`, the diffed one);
`<repo>:file:<path>` names another. A selector starting `file:` or `callers:` has no prefix, so
a repository named `file` or `callers` cannot be named by one. When a digest differs at the
revision checked, or a selector names nothing there, the entry holds no finding: each finding
it names stays active, says under `not_accepted` (in text, `not accepted (...)`) which evidence
changed, and fails as it would without the entry. The entry still counts the findings it names,
so it is not stale for that. A `--baseline` never holds a finding it lists as accepted, so
neither a lapsed entry nor a deleted one leaves such a finding baselined.

Digests come from the blobs and syntax trees a graph is built from, so only a `--repo` source
has them: extraction computes them for the selectors the checks in force name in that
repository. A `--db` workspace or a `--graph` file holds neither, so an entry with evidence about
such a repository fails closed: it holds nothing, and the finding says the evidence cannot be
checked there. Graph files and snapshots stay as they were. `diff` computes the digests at base
and at head; a finding base's entry held that it no longer holds at head is listed as
`unaccepted` and counts as new for `--fail-on-new`. When the conventions changed, head is also
read with base's, which may find references head's conventions do not (auto-imports depend on
the Nitro preset): a finding accepted at head whose entry's evidence does not hold that way is
listed as `unaccepted` evidence the edit hides.

`sightline evidence` prints the digests to record. It reads `--repo`, `--conventions` and
`--checks` as `flows --check` does, and prints for each entry with evidence, or the one
`--accept <id>` names, its id and an `evidence = { ... }` line to put in the entry, with a
comment for each `callers:` selector: how many modules it pins by shape and files by blob, each
module by shape with its calls' lines and each file by blob with why it is pinned (the first 20
of each, then how many more). Pinning nothing is a valid digest too. Write the selectors with
empty digests, run it, and copy the line:

```nu
sightline evidence --repo ~/src/shop --accept unresolved:2b7e51a09c4d8f36
```

```toml
# .sightline-checks.toml at 4f1c0b9e2d7a83f56c1e09b3d7f25a3f9a0c5d7e: accept[2]
id = "unresolved:2b7e51a09c4d8f36"
# callers:services/plaza/lib/send.ts#send pins 2 modules by shape (2 references) and 1 file by blob
#   services/plaza/routes/orders.post.ts shape: 1 reference at line 4
#   services/plaza/routes/refunds.post.ts shape: 1 reference at line 7
#   services/plaza/tests/send.test.ts pinned by blob: dynamic load
evidence = { "callers:services/plaza/lib/send.ts#send" = "3f9a0c5d7e21b84f6a0d93c1e57b2f48d6a1c09e3b75f2d84a6c1e09b3d7f25a", "file:services/plaza/lib/routing.ts" = "a41d7c09e3b5f2d84a6c1e09b3d7f25a3f9a0c5d" }
```

A selector that names nothing at the revision is printed with an empty digest and a comment
saying why, and the command exits 1.

### Zones

`[[zones]]` entries classify services and gateways, so a rule can name a class instead of
listing its members, and a service added later falls in a class or gets reported:

```toml
[[zones]]
name = "public"
members = ["gateway:**", "service:storefront", "service:api"]

[[zones]]
name = "harbor"
members = ["service:chandler"]

[[zones]]
name = "private"
members = ["service:**"]
```

`members` are `service:<id>` and `gateway:<name>` selectors, which may hold `*`, `**` and `?`.
Zones apply in file order and the first zone a member of which names a service or gateway takes
it, so a last zone of `service:**` takes every service the others leave. Write a catch-all with
`**`: `*` stays within one `/` segment, so `service:*` leaves out a Go module id such as
`example.com/cli`, and `gateway:*` a gateway name such as `ns/inner`. A member may name no node
yet, so a classification can land before its service. Under `diff --fail-on-new` it has to:
base's checks file judges both revisions, so a pull request that adds a service and its zone
member together fails with the new service in no zone. Classify the service one pull request
ahead, or let a catch-all take it. A zone's name may hold letters, digits, `-`, `_` and `.`; two
zones of one file with the same name fail as any invalid entry does. A zone classifies a service
by its id and a gateway by its name, in every loaded repository, and a rule names the zones of
the file that holds it.

`zone:<name>` names the nodes of the zone's services and its gateways. A rule between zones is a
rule between services, also when a zone holds a gateway: `from = ["zone:public"]`,
`to = ["zone:private"]` covers the ACL's allowances between the services of the two zones and
judges an unresolved site by its service. A zone that takes no node is a selector that names no
node, as above.

With `[[zones]]` entries, every service and gateway must fall in a zone: for a repository's own
checks file those of its graph, for a `--checks` file those of every loaded repository. Each one
outside every zone is a required finding of the section `zones_uncovered` ("services and
gateways in no zone"), which accept entries and `--baseline` hold like any other, so a new
service fails the check until it is classified. Without zones the section is left out and the
report is what it was before zones. `zone:` does not go in `flows --from` and `--to`.

### Writing checks for a threat model

A threat model says which components may talk to which, through what, and past which checks.
Turn a claim into a rule only when the graph can show it: calls between services, operations,
routes and modules, the routes gateways expose, the guards routes pass, the ACL's allowances,
and cycles between services. That a route passes a declared guard is a rule; whether the guard
authenticates correctly, which data a call may touch and what happens inside a service stay
with review.

1. Take a claim and name its parties with selectors. "Only the payments service issues refunds"
   becomes `kind = "only"`, `allow = ["service:payments"]` and `to` the issuing route or
   operation. "The storefront never talks to the vault" becomes a `forbid` between the two
   services, which also catches an ACL entry that would allow the call.
2. Put the claim's identifier in `ref`, so a finding leads back to the model.
3. Use `reach = "flows"` for a claim about everything downstream ("nothing public reaches the
   vault"), and `direct` for one about who calls whom. A claim about an entry point names its
   gateway: "the public gateway exposes no route of the chandler" is a `forbid` from
   `gateway:public` to `service:chandler`, and "nothing the public gateway exposes reaches
   refund issuing" a `forbid` with `reach = "flows"` from `gateway:public` to the issuing route:

   ```toml
   [[rules]]
   id = "public-no-chandler"
   ref = "§7"
   kind = "forbid"
   from = ["gateway:public"]
   to = ["service:chandler"]

   [[rules]]
   id = "public-no-refunds"
   ref = "§8"
   kind = "forbid"
   from = ["gateway:public"]
   to = ["path:POST /internal/refunds/issue"]
   reach = "flows"
   ```
4. A claim about the checks a route passes names its guards. Declare them in `[[guards]]`, then
   "billing and ledger run the sidecar middleware" becomes a `guarded` rule over the routes of
   those two services, and "requests to EU paths need the region check" one over those
   paths. List several guards when any one of them is enough:

   ```toml
   [[rules]]
   id = "billing-and-ledger-need-sidecar-token"
   ref = "§11"
   kind = "guarded"
   scope = ["service:billing", "service:ledger"]
   guard = ["sidecar-token"]

   [[rules]]
   id = "eu-paths-need-region-check"
   ref = "§12"
   kind = "guarded"
   scope = ["service:plaza & path:/eu/**"]
   guard = ["region-check", "own-assertion"]
   ```

   Each route the scope names that no listed guard covers is a violation; accept a public one
   with its reason.
5. Run `flows --check --checks <file>` against the current revision. A violation means the model
   or the code is wrong: fix one of them, or accept the finding with the reason the model allows
   it. An unproven finding names the dynamic call site that keeps the graph from ruling it out.
6. Classify services by trust when the model speaks of classes ("nothing public reaches a
   private service", "only the wharf reaches harbor services"). Declare
   [zones](#zones) in the model's terms, with a last catch-all, and write the claims between
   zones; `service:** & !service:<id>` states an exception. A service added later is either in
   the catch-all, so the rules cover it, or reported as in no zone until someone classifies it:

   ```toml
   [[zones]]
   name = "public"
   members = ["gateway:**", "service:storefront"]

   [[zones]]
   name = "harbor"
   members = ["service:chandler"]

   [[zones]]
   name = "private"
   members = ["service:**"]

   [[rules]]
   id = "public-private"
   ref = "§2"
   kind = "forbid"
   from = ["zone:public"]
   to = ["zone:private"]
   reach = "flows"
   ```
7. Start a claim that is not settled yet as `enforce = "advisory"`, and make it required once it
   holds.

## In CI pipelines

Releases attach two Linux x86_64 binaries, each with its SHA-256. Both are built on Ubuntu 22.04
and need glibc 2.34 or newer (Ubuntu 22.04, Debian 12, RHEL 9 and later). Interface checks need
nothing else: no index, no embedding key, no network beyond downloading the binary and the graphs
other repositories publish.

- `sightline-ci-x86_64-linux` is the slim build for pipelines, about a fifth of the size. It runs
  `graph`, `flows` and `diff` with `--repo` and `--graph`, and their output is byte for byte the
  full build's. `index`, `ask`, `mcp`, `replay`, the benchmark commands and `--db` exit 2 with a
  message that names the full build. Releases from v0.2.0 on attach it; v0.1.0 has only the
  full build.
- `sightline-x86_64-linux` is the full build, with every command.

From source, `cargo build --release` builds the full binary and
`cargo build --release --no-default-features` the slim one; the slim build leaves out the
default `full` feature and the crates only indexing, asking and the MCP server use.

### Checks and an interface diff on pull requests

A job for a consumer repository, here `shop`, which joins the graph a `billing` repository
publishes. `SIGHTLINE_TOKEN` is a token that can read the sightline repository's releases, and
`BILLING_TOKEN` one that can read the billing repository's workflow artifacts.

The job compares the merge commit GitHub prepares for a `pull_request` event (`github.sha`)
with its first parent, the base branch's tip. Both sides contain everything that landed on the
base branch, so none of it is shown as removed or counted against the pull request, and a
finding that appears only when the pull request meets newer base-branch changes shows right
away. The baseline is the base tip's own report, so the check fails only on findings merging
the pull request would introduce. `fetch-depth: 2` is all the history this needs, which keeps
the clone small.

The job runs once per push to the pull request; `concurrency` cancels a run that a newer push
has superseded, and the timeout caps a stuck one.

Pull requests from forks get no secrets and a read-only token, so the job could neither
download sightline nor comment; the `if:` skips it for them. Run the checks on the base branch
after merging such a pull request. `pull_request_target` would hand the secrets to a job working
on the fork's code; it is not needed here.

```yaml
name: Interfaces
on: pull_request
permissions:
  contents: read
  pull-requests: write
concurrency:
  group: interfaces-${{ github.event.pull_request.number }}
  cancel-in-progress: true
jobs:
  interfaces:
    if: github.event.pull_request.head.repo.full_name == github.repository
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    env:
      SIGHTLINE_VERSION: v0.5.0
      HEAD: ${{ github.sha }}
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - name: Take the base branch tip the merge commit sits on
        run: echo "BASE=$(git rev-parse HEAD^1)" >> "$GITHUB_ENV"
      - name: Install sightline
        env:
          GH_TOKEN: ${{ secrets.SIGHTLINE_TOKEN }}
        run: |
          mkdir -p "$RUNNER_TEMP/bin"
          gh release download "$SIGHTLINE_VERSION" --repo Visorian/sightline --dir "$RUNNER_TEMP" \
            --pattern 'sightline-ci-x86_64-linux*'
          (cd "$RUNNER_TEMP" && sha256sum -c sightline-ci-x86_64-linux.sha256)
          install -m 755 "$RUNNER_TEMP/sightline-ci-x86_64-linux" "$RUNNER_TEMP/bin/sightline"
          echo "$RUNNER_TEMP/bin" >> "$GITHUB_PATH"
      - name: Fetch the billing graph this release reads
        env:
          GH_TOKEN: ${{ secrets.BILLING_TOKEN }}
        run: |
          name="sightline-graph-$(sightline graph --format-id)"
          id=$(gh api "repos/example/billing/actions/artifacts?name=$name&per_page=100" --jq \
            '[.artifacts[] | select((.expired | not) and .workflow_run.head_branch == "main")]
             | max_by(.created_at) | .id // empty')
          if [ -z "$id" ]; then
            echo "example/billing publishes no $name; see the upgrade order in sightline's README" >&2
            exit 1
          fi
          gh api "repos/example/billing/actions/artifacts/$id/zip" > "$RUNNER_TEMP/graph.zip"
          unzip -q "$RUNNER_TEMP/graph.zip" -d "$RUNNER_TEMP"
      - name: Check
        run: |
          sightline flows --repo "shop=.@$BASE" --graph "billing=$RUNNER_TEMP/billing.graph" \
            --check --json > "$RUNNER_TEMP/base.json" || [ $? -eq 1 ]
          sightline flows --repo "shop=.@$HEAD" --graph "billing=$RUNNER_TEMP/billing.graph" \
            --check --baseline "$RUNNER_TEMP/base.json"
      - name: Interface diff
        if: ${{ !cancelled() }}
        env:
          GH_TOKEN: ${{ github.token }}
          PR: ${{ github.event.pull_request.number }}
        run: |
          sightline diff --repo shop=. --base "$BASE" --head "$HEAD" \
            --graph "billing=$RUNNER_TEMP/billing.graph" > interface-diff.md
          cat interface-diff.md >> "$GITHUB_STEP_SUMMARY"
          gh pr comment "$PR" --repo "$GITHUB_REPOSITORY" --body-file interface-diff.md \
            --edit-last --create-if-none
```

Every repository is named explicitly (`shop=`, `billing=`): finding ids include the names, and a
default name would follow the directory the job happens to check out into unless the
conventions give a `name`. The `flows --check` steps apply the `.sightline-checks.toml` of the
revision they check, while `diff` judges head by base's file; guard the file with code owners so
that a change to the rules gets its own review. The
`|| [ $? -eq 1 ]` accepts findings in the base report and still fails on an error (exit 2). To
accept findings once and keep them accepted, commit a report instead and pass it as
`--baseline`. Leave out the comment step to keep the diff in the job summary only, or add
`--fail-on-new` to `diff` to make it the failing step instead of `flows --check`. The Markdown
stays under GitHub's comment limit and also serves as context for an automated reviewer;
`diff --json` gives every item with full citations, for an artifact or a reviewer that takes
JSON.

### Publishing a graph for other repositories

A repository whose interfaces others join publishes its graph on every push to its default
branch, as a workflow artifact named after the graph format id of the release that wrote it. A
newer push cancels a run still in progress, since consumers take only the newest graph:

```yaml
name: Interface graph
on:
  push:
    branches: [main]
permissions:
  contents: read
concurrency:
  group: interface-graph
  cancel-in-progress: true
jobs:
  graph:
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      # Install sightline as in the job above.
      - id: graph
        run: |
          sightline graph --repo billing=. --out billing.graph
          echo "format=$(sightline graph --format-id)" >> "$GITHUB_OUTPUT"
      - uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: sightline-graph-${{ steps.graph.outputs.format }}
          path: billing.graph
```

The file records its revision, so every citation into it names the commit it was built from,
and the diff's header names it too. A consumer that checks out the other repository instead can
pass it as `--repo` directly.

A consumer reads only graphs of its own release's format id and picks the newest artifact of
that name, so publisher and consumers upgrade independently as long as the id stays the same.
When a release changes it, upgrade in this order:

1. The publisher publishes with both releases, for example a matrix over the two versions, so
   both artifact names stay current.
2. Each consumer moves to the new release when it is ready; it then picks the new name.
3. Once no consumer uses the old release, the publisher drops it.

A consumer that upgrades first finds no artifact of its id and fails with that message rather
than joining a graph it cannot read. If the publisher drops the old release too early, consumers
still on it keep joining its last old-format graph, whose revision the diff's header shows.
Artifacts expire after the repository's retention period, so the publisher must run at least that
often.

### Indexing and asking in CI

Indexing and asking need the full build: install `sightline-x86_64-linux` as in the job above,
with that name in place of `sightline-ci-x86_64-linux`.

`index` reuses the vectors of every input that a retained snapshot of the same workspace already
embedded, so a cached workspace makes a run embed only what changed. Keep the workspace outside
the checkout, save it under a key per commit and restore the latest, and pass the embedding key
as a secret through `--key-env`; `ask` reads the variable the snapshot recorded. Snapshots
written by v0.1.0 hold a full-text index that later releases cannot read: every command that reads
the workspace asks to index again, and the first `index` embeds every input once.

```yaml
      - uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ${{ runner.temp }}/sightline-ws
          key: sightline-ws-${{ github.sha }}
          restore-keys: sightline-ws-
      - name: Index and ask
        env:
          EMBEDDING_KEY: ${{ secrets.EMBEDDING_KEY }}
        run: |
          sightline index --repo . --db "$RUNNER_TEMP/sightline-ws" --key-env EMBEDDING_KEY
          sightline ask --change "$(git log -1 --format=%B)" --db "$RUNNER_TEMP/sightline-ws" --json \
            > context.json
```

## License

Apache-2.0. See [LICENSE](LICENSE).
