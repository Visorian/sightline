//! Call sites whose target the rules cannot pin to one route: each gets the edges its values
//! allow and is otherwise recorded as unresolved, never linked to a guess.

use super::graph::Lines;
use super::*;

const HANDLER: &str = "export default defineEventHandler(async () => ({ ok: true }))\n";

fn service(repo: &Path, dir: &str, routes: &[&str]) {
    write(repo, &format!("{dir}/package.json"), r#"{ "name": "svc" }"#);
    write(
        repo,
        &format!("{dir}/nitro.config.ts"),
        "export default {}\n",
    );
    for r in routes {
        write(repo, &format!("{dir}/routes/{r}"), HANDLER);
    }
}

/// Services `ledger`, `shipping`, `storefront`, `jobs` and `catalog` with call sites at the edges
/// of the matching rules, an OpenAPI document, an ACL artifact and two Go packages.
fn review(repo: &Path) -> String {
    std::fs::create_dir_all(repo).unwrap();
    git(repo, &["init", "-q", "-b", "main"]);
    write(
        repo,
        ".threatmap.toml",
        &format!(
            "{CLIENT_CONVENTIONS}
[[operations]]
function = \"defineEndpoint\"
name = \"name\"
method = \"method\"
path = \"path\"

[[allow_lists]]
files = [\".ops/*.json\"]
app = \"runtime.appId\"
callers = \"access.callers\"

[go.operations]
type = \"Endpoint\"
name = \"ID\"
method = \"Verb\"
path = \"Route\"
"
        ),
    );
    service(
        repo,
        "services/ledger",
        &[
            "entries/[kind].get.ts",
            "entries/debit.get.ts",
            "entries/credit.get.ts",
            "v1/index.get.ts",
            "transfers.get.ts",
            "transfers.post.ts",
        ],
    );
    service(
        repo,
        "services/shipping",
        &[
            "parcel/[step].post.ts",
            "parcel/hold.post.ts",
            "parcel/release.post.ts",
            "status.get.ts",
        ],
    );
    service(repo, "services/storefront", &[]);
    service(repo, "services/jobs", &[]);
    service(repo, "services/catalog", &["[...].ts"]);
    write(
        repo,
        "services/storefront/routes/parcel/[step].post.ts",
        "export default defineEventHandler(async (event) => {
  const step = getRouterParam(event, 'step')
  return await callService('shipping', `/parcel/${step}`, { method: 'POST' })
})
",
    );
    write(
        repo,
        "services/storefront/lib/entries.ts",
        "export async function readEntries(kind: string) {
  return await callService('ledger', `/entries/${kind}`)
}

export async function debits() {
  return await readEntries('debit')
}
",
    );
    write(
        repo,
        "services/storefront/lib/kinds.ts",
        "export async function readKinds(q: boolean) {
  const kind = q ? 'debit' : 'credit'
  return await callService('ledger', `/entries/${kind}`)
}
",
    );
    write(
        repo,
        "services/storefront/lib/optional.ts",
        "async function readEntry(kind: string, init?: { method?: string }) {
  const method = init === undefined ? 'GET' : 'POST'
  return await callService('ledger', `/entries/${kind}`, { method })
}

export async function maybe(opts: unknown) {
  return await readEntry('debit', entryInit(opts))
}
",
    );
    write(
        repo,
        "services/storefront/lib/transfers.ts",
        "async function sendTransfers(body?: unknown) {
  return await callService('ledger', '/transfers', { method: body === undefined ? 'GET' : 'POST' })
}

export async function transfer(event: unknown) {
  return await sendTransfers(await readBody(event))
}
",
    );
    write(
        repo,
        "services/storefront/lib/sub.ts",
        "export async function sub(event: unknown) {
  return await callService('ledger', `/entries/${buildSubPath(event)}`)
}
",
    );
    write(
        repo,
        "services/storefront/lib/proxy.ts",
        "import { joinURL } from 'ufo'

export async function proxied(rest: string) {
  return await ofetch(joinURL('/v1', rest), { headers: { 'dapr-app-id': 'ledger' } })
}
",
    );
    write(
        repo,
        "services/storefront/lib/local.ts",
        "export async function status() {
  return await ofetch(`http://localhost:${process.env.DAPR_HTTP_PORT}/status`, {
    headers: { 'dapr-app-id': 'shipping' },
  })
}
",
    );
    write(
        repo,
        "services/jobs/lib/run.ts",
        "export async function run(path: string, app: string) {
  await callService('shipping', path)
  await callService(app, '/transfers')
}
",
    );
    write(
        repo,
        "services/catalog/lib/upstream.ts",
        "export class Upstream {
  constructor(private readonly baseUrl: string) {}

  private async send(path: string) {
    return await fetch(`${this.baseUrl}/api${path}`)
  }

  async thing() {
    return await this.send('/things/x')
  }
}
",
    );
    write(
        repo,
        "services/ledger/openapi.json",
        r#"{
  "openapi": "3.1.0",
  "paths": {
    "/accounts": { "get": { "operationId": "listAccounts" } },
    "/accounts/{id}": {
      "get": { "operationId": "getAccount" },
      "delete": { "operationId": "deleteAccount" }
    }
  }
}
"#,
    );
    write(
        repo,
        "apps/quartermaster/package.json",
        r#"{ "name": "quartermaster" }"#,
    );
    write(
        repo,
        "apps/quartermaster/composables/useAccounts.ts",
        "export function useAccounts() {
  return {
    listAccounts: async () => await $fetch('/quartermaster/accounts'),
    getAccount: async (id: string) => await $fetch(`/quartermaster/accounts/${id}`),
    deleteAccount: async (id: string) => await $fetch(`/quartermaster/accounts/${id}`, { method: 'DELETE' }),
  }
}
",
    );
    for svc in ["ledger", "shipping"] {
        write(
            repo,
            &format!("services/{svc}/lib/ops.ts"),
            &format!(
                "export const op = defineEndpoint({{
  name: 'dup_op',
  needs: [],
  method: 'GET', path: '/api/{svc}',
  handler: async () => ({{}}),
}})
"
            ),
        );
    }
    write(repo, "go.mod", "module example.com/review\n\ngo 1.24\n");
    for pkg in ["a", "b"] {
        write(
            repo,
            &format!("internal/{pkg}/ops.go"),
            &format!(
                "package {pkg}

type Endpoint struct {{
	ID    string
	Verb  string
	Route string
}}

var Dup = Endpoint{{ID: \"dup_go\", Verb: \"GET\", Route: \"/{pkg}\"}}
"
            ),
        );
    }
    write(
        repo,
        ".ops/apps.json",
        r#"{
  "apps": [
    {
      "runtime": { "appId": "shipping" },
      "access": { "callers": ["storefront", "jobs"] }
    },
    {
      "runtime": { "appId": "ledger" },
      "access": { "callers": ["storefront", "jobs"] }
    }
  ]
}
"#,
    );
    commit_all(repo, "review")
}

fn review_graph() -> (TempDir, Lines) {
    let tmp = TempDir::new("matching");
    let repo = tmp.path("review");
    review(&repo);
    let lines = Lines::of(&repo);
    (tmp, lines)
}

fn route(file: &str) -> String {
    format!("route:{file}")
}

impl Lines {
    /// Every edge and unresolved site cited in `file`.
    fn at(&self, file: &str) -> (Vec<&Value>, Vec<&Value>) {
        (
            self.edges.iter().filter(|e| e["file"] == file).collect(),
            self.unresolved
                .iter()
                .filter(|u| u["file"] == file)
                .collect(),
        )
    }
}

#[test]
fn a_run_time_segment_beside_literal_sibling_routes_is_unresolved_with_its_candidates() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/routes/parcel/[step].post.ts");
    assert!(
        edges.iter().all(|e| e["rule"] != "invoke.client"),
        "{edges:?}"
    );
    assert_eq!(unresolved.len(), 1, "{unresolved:?}");
    let reason = unresolved[0]["reason"].as_str().unwrap();
    assert!(reason.starts_with("3 routes could serve it"), "{reason}");
    for r in ["[step].post.ts", "hold.post.ts", "release.post.ts"] {
        assert!(
            reason.contains(&format!("services/shipping/routes/parcel/{r}")),
            "{reason}"
        );
    }
}

#[test]
fn a_wrapper_parameter_is_bound_by_its_callers_before_it_counts_as_unknown() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/entries.ts");
    assert!(unresolved.is_empty(), "{unresolved:?}");
    assert_eq!(edges.len(), 1, "{edges:?}");
    // Its one caller passes 'debit', so the call is linked where it is.
    assert_eq!(edges[0]["rule"], "invoke.client");
    assert_eq!(edges[0]["lines"], serde_json::json!([2, 2]));
    assert_eq!(
        edges[0]["dst"],
        route("services/ledger/routes/entries/debit.get.ts")
    );
}

#[test]
fn each_literal_alternative_of_a_conditional_gets_its_own_edge() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/kinds.ts");
    assert!(unresolved.is_empty(), "{unresolved:?}");
    let mut dst: Vec<&str> = edges.iter().map(|e| e["dst"].as_str().unwrap()).collect();
    dst.sort_unstable();
    assert_eq!(
        dst,
        [
            route("services/ledger/routes/entries/credit.get.ts"),
            route("services/ledger/routes/entries/debit.get.ts")
        ]
    );
    // Whether an argument that cannot be read is `undefined` decides the method: one branch is
    // taken, so the call is linked only because the other reaches no route.
    let (edges, unresolved) = g.at("services/storefront/lib/optional.ts");
    assert!(unresolved.is_empty(), "{unresolved:?}");
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(
        edges[0]["dst"],
        route("services/ledger/routes/entries/debit.get.ts")
    );
}

#[test]
fn an_unreadable_argument_that_decides_between_two_routes_leaves_the_call_unresolved() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/transfers.ts");
    assert!(edges.is_empty(), "{edges:?}");
    assert_eq!(unresolved.len(), 1, "{unresolved:?}");
    let reason = unresolved[0]["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("an argument that cannot be read decides between routes")
            && reason.contains("services/ledger/routes/transfers.get.ts")
            && reason.contains("services/ledger/routes/transfers.post.ts"),
        "{reason}"
    );
}

#[test]
fn a_segment_a_call_returns_may_hold_several_segments_and_stays_unresolved() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/sub.ts");
    assert!(edges.is_empty(), "{edges:?}");
    assert_eq!(unresolved.len(), 1, "{unresolved:?}");
    assert!(
        unresolved[0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("3 routes could serve it")
    );
}

#[test]
fn a_url_helper_with_several_arguments_is_unresolved() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/proxy.ts");
    assert!(edges.is_empty(), "{edges:?}");
    assert_eq!(unresolved.len(), 1, "{unresolved:?}");
    assert_eq!(unresolved[0]["callee"], "ledger");
}

#[test]
fn a_dapr_url_with_a_templated_host_is_read_from_its_path() {
    let (_tmp, g) = review_graph();
    let (edges, unresolved) = g.at("services/storefront/lib/local.ts");
    assert!(unresolved.is_empty(), "{unresolved:?}");
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(
        edges[0]["dst"],
        route("services/shipping/routes/status.get.ts")
    );
}

#[test]
fn operation_names_alone_do_not_make_a_client() {
    let (_tmp, g) = review_graph();
    let (edges, _) = g.at("apps/quartermaster/composables/useAccounts.ts");
    assert!(
        edges.iter().all(|e| e["rule"] != "openapi.client"),
        "{edges:?}"
    );
}

#[test]
fn a_request_to_a_configured_base_is_not_taken_for_a_local_catch_all() {
    let (_tmp, g) = review_graph();
    let (edges, _) = g.at("services/catalog/lib/upstream.ts");
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(edges[0]["kind"], "requests");
    assert_eq!(edges[0]["dst"], "endpoint:GET /api/things/x");
}

#[test]
fn same_named_operations_of_different_services_and_packages_stay_apart() {
    let (_tmp, g) = review_graph();
    let keys = |name: &str| -> Vec<&str> {
        let mut k: Vec<&str> = g
            .nodes
            .iter()
            .filter(|n| n["name"] == name && n["kind"] == "operation")
            .map(|n| n["key"].as_str().unwrap())
            .collect();
        k.sort_unstable();
        k
    };
    assert_eq!(
        keys("dup_op"),
        [
            "operation:defined:ledger:dup_op",
            "operation:defined:shipping:dup_op"
        ]
    );
    assert_eq!(
        keys("dup_go"),
        [
            "operation:go:internal/a:dup_go",
            "operation:go:internal/b:dup_go"
        ]
    );
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn a_multibyte_character_after_the_service_id_does_not_break_indexing() {
    let tmp = TempDir::new("multibyte");
    let stub = Stub::start();
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(
        &repo,
        ".threatmap.toml",
        "[services]\nid = { file = \"service.ts\", key = \"SERVICE_NAME\" }\n",
    );
    service(&repo, "services/ledger", &["index.get.ts"]);
    // The service id is read from the rest of its line, which ends in multibyte characters.
    let head = "SERVICE_NAME: named('ledger'), // ";
    let source = format!(
        "export const service = {{\n  {head}{}üü\n}}\n",
        "x".repeat(119 - head.len())
    );
    write(&repo, "services/ledger/service.ts", &source);
    let rev = commit_all(&repo, "multibyte");
    index(&repo, &rev, &db, &stub);
    let g = Lines::of(&repo);
    assert_eq!(
        g.nodes
            .iter()
            .find(|n| n["key"] == "route:services/ledger/routes/index.get.ts")
            .map(|n| &n["service"]),
        Some(&Value::from("ledger"))
    );
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn the_report_counts_unresolved_calls_between_known_services_and_ambiguous_joins() {
    let tmp = TempDir::new("matching-flows");
    let stub = Stub::start();
    let mut dbs: Vec<String> = Vec::new();
    let repo = tmp.path("review");
    let rev = review(&repo);
    let db = tmp.path("review-ws");
    index(&repo, &rev, &db, &stub);
    dbs.extend(["--db".into(), format!("review={}", db.display())]);
    // Two other repositories serve the path the catalog's upstream client requests.
    for name in ["things-a", "things-b"] {
        let repo = tmp.path(name);
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        service(&repo, "services/things", &["api/things/x.get.ts"]);
        let rev = commit_all(&repo, name);
        let db = tmp.path(&format!("{name}-ws"));
        index(&repo, &rev, &db, &stub);
        dbs.extend(["--db".into(), format!("{name}={}", db.display())]);
    }
    let mut args: Vec<&str> = vec!["flows"];
    args.extend(dbs.iter().map(String::as_str));
    args.extend(["--check", "--json"]);
    let r: Value = serde_json::from_slice(&run_code(plain(&args), 1).stdout).unwrap();
    let what = |key: &str| -> Vec<String> {
        r[key]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("no section {key}: {r}"))
            .iter()
            .map(|i| i["what"].as_str().unwrap().to_string())
            .collect()
    };
    let no_call = what("allowances_without_call");
    // jobs calls shipping at a site whose path is unresolved: still a call between them.
    assert!(
        no_call
            .iter()
            .all(|w| !w.contains("lets jobs call shipping")),
        "{no_call:?}"
    );
    let ledger = no_call
        .iter()
        .find(|w| w.contains("lets jobs call ledger"))
        .unwrap_or_else(|| panic!("{no_call:?}"));
    assert!(
        ledger.contains("1 unresolved call site of jobs with an unknown callee may reach ledger"),
        "{ledger}"
    );
    assert_eq!(
        what("paths_ambiguous"),
        ["GET /api/things/x requested in review is served in things-a and things-b"]
    );
    let mut args: Vec<&str> = vec!["flows"];
    args.extend(dbs.iter().map(String::as_str));
    args.extend([
        "--from",
        "review:file:services/catalog/lib/upstream.ts",
        "--json",
    ]);
    let f: Value = serde_json::from_slice(&run(plain(&args)).stdout).unwrap();
    assert!(
        f["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["rule"] != "join.path"),
        "{f}"
    );
}

#[test]
fn source_files_above_the_corpus_size_limit_are_not_parsed_for_the_graph() {
    let tmp = TempDir::new("large-source");
    let repo = tmp.path("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, ".threatmap.toml", CLIENT_CONVENTIONS);
    service(&repo, "services/ledger", &["transfers.get.ts"]);
    service(&repo, "services/storefront", &[]);
    // Larger than the corpus limit (450,000 bytes): only JSON and YAML documents may be.
    let filler = "// padding\n".repeat(41_000);
    write(
        &repo,
        "services/storefront/lib/large.ts",
        &format!(
            "export const read = async () => await callService('ledger', '/transfers')\n{filler}"
        ),
    );
    commit_all(&repo, "large");
    let g = Lines::of(&repo);
    assert!(
        g.edges
            .iter()
            .all(|e| e["file"] != "services/storefront/lib/large.ts"),
        "{:?}",
        g.edges
    );
}
