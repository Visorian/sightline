//! Calls matched against the routes Nitro's router reaches (h3 over radix3): a call is linked
//! only when exactly one route serves some value of its path. The fixtures are the cases the
//! second review of the matching rules named.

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

fn routing(repo: &Path) -> String {
    std::fs::create_dir_all(repo).unwrap();
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, ".sightline.toml", CLIENT_CONVENTIONS);
    service(
        repo,
        "services/files",
        &[
            "files/index.get.ts",
            "files/[...path].get.ts",
            "blobs/[...path].get.ts",
        ],
    );
    service(repo, "services/site", &["[...].ts", "index.get.ts"]);
    service(repo, "services/tree", &["a/b/c.get.ts", "a/[x]/d.get.ts"]);
    service(repo, "services/keys", &["k/x.get.ts", "k/[name].get.ts"]);
    service(repo, "services/w", &["w/[id].get.ts", "w/[id]/sub.get.ts"]);
    service(
        repo,
        "services/things",
        &[
            "api/things/x.get.ts",
            "things/[id].get.ts",
            "things/[id]/history.get.ts",
        ],
    );
    service(repo, "services/e", &["e/[id].get.ts"]);
    service(repo, "services/plaza", &[]);
    for (file, call) in [
        ("files.ts", "callService('files', '/files')"),
        ("root.ts", "callService('site', '/')"),
        ("blobs.ts", "callService('files', '/blobs')"),
        ("backtrack.ts", "callService('tree', '/a/b/d')"),
        ("tree.ts", "callService('tree', '/a/z/d')"),
    ] {
        write(
            repo,
            &format!("services/plaza/lib/{file}"),
            &format!("export const read = async () => await {call}\n"),
        );
    }
    write(
        repo,
        "services/plaza/lib/keys.ts",
        "async function readKey(init?: { path?: string }) {
  return await callService('keys', init === undefined ? '/k/x' : `/k/${pick()}`)
}

export async function viaCall() {
  return await readKey(loadInit())
}
",
    );
    write(
        repo,
        "services/plaza/lib/keypath.ts",
        "async function readKey(init?: { path?: string }) {
  return await callService('keys', init === undefined ? '/k/x' : init.path)
}

export async function viaCall() {
  return await readKey(loadInit())
}
",
    );
    write(
        repo,
        "services/plaza/lib/thingsClient.ts",
        "export class ThingsClient {
  constructor(private baseUrl: string) {}

  private async request(path: string) {
    return await fetch(`${this.baseUrl}/api${path}`)
  }

  async get(t: { id: string }) {
    return await this.request(`/things/${t.id}`)
  }
}
",
    );
    write(
        repo,
        "services/plaza/lib/w.ts",
        "export async function getW(id: string) {
  return await callService('w', `/w/${id}`)
}

export async function one(x: string) {
  return await getW(`${x}/sub`)
}

export async function two() {
  return await getW('a/sub')
}
",
    );
    write(
        repo,
        "services/plaza/lib/made.ts",
        "export async function read(e: string) {
  const p = mk(e)
  return await callService('things', `/things/${p}`)
}
",
    );
    write(
        repo,
        "services/plaza/lib/encoded.ts",
        "export const viaEncodeUri = async (p: string) =>
  await callService('things', `/things/${encodeURI(p)}`)
export const viaString = async (p: string) => await callService('things', `/things/${String(p)}`)
export const viaComponent = async (p: string) =>
  await callService('things', `/things/${encodeURIComponent(p)}`)
",
    );
    write(
        repo,
        "services/plaza/lib/concat.ts",
        "export const read = async (o: { id: string }) => await callService('e', '/e/' + o.id)\n",
    );
    write(
        repo,
        "services/plaza/lib/pages.ts",
        "async function page(job: { id: string }, cursor?: string) {
  const next = await callService('things', `/things/${job.id}`)
  return next === null ? undefined : await page(job, cursor)
}

export async function deliver(job: { id: string }) {
  return await page(job)
}
",
    );
    write(
        repo,
        "services/plaza/lib/walk.ts",
        "async function walk(p: string, cursor?: string) {
  const next = await callService('things', `/things/${p}`)
  return next === null ? undefined : await walk(p, cursor)
}

export async function start(p: string) {
  return await walk(p)
}
",
    );
    write(
        repo,
        "services/plaza/lib/optional.ts",
        "export const operation = {
  handler: async ({ id, version }: { id: string; version?: string }) =>
    await callService('things', `/things/${id}${version === undefined ? '' : `/${version}`}`),
}
",
    );
    commit_all(repo, "routing")
}

fn routing_graph() -> (TempDir, Lines) {
    let tmp = TempDir::new("routing");
    let repo = tmp.path("routing");
    routing(&repo);
    let lines = Lines::of(&repo);
    (tmp, lines)
}

fn route(file: &str) -> String {
    format!("route:{file}")
}

impl Lines {
    /// Destinations of the edges and reasons of the unresolved sites cited in `file`.
    fn outcome(&self, file: &str) -> (Vec<String>, Vec<String>) {
        let mut dst: Vec<String> = self
            .edges
            .iter()
            .filter(|e| e["file"] == file)
            .map(|e| e["dst"].as_str().unwrap().to_string())
            .collect();
        dst.sort();
        let why = self
            .unresolved
            .iter()
            .filter(|u| u["file"] == file)
            .map(|u| u["reason"].as_str().unwrap().to_string())
            .collect();
        (dst, why)
    }
}

#[test]
fn an_index_route_serves_its_directory_beside_a_catch_all() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/files.ts");
    assert_eq!(
        dst,
        [route("services/files/routes/files/index.get.ts")],
        "{why:?}"
    );
    let (dst, why) = g.outcome("services/plaza/lib/root.ts");
    assert_eq!(dst, [route("services/site/routes/index.get.ts")], "{why:?}");
}

#[test]
fn a_catch_all_below_a_literal_does_not_serve_zero_segments() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/blobs.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(why, ["no route of files serves GET /blobs"]);
}

#[test]
fn the_router_does_not_backtrack_out_of_a_literal_branch() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/backtrack.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(why, ["no route of tree serves GET /a/b/d"]);
    let (dst, _) = g.outcome("services/plaza/lib/tree.ts");
    assert_eq!(dst, [route("services/tree/routes/a/[x]/d.get.ts")]);
}

#[test]
fn a_competing_branch_that_cannot_be_read_leaves_the_call_unresolved() {
    let (_tmp, g) = routing_graph();
    // `/k/${pick()}` may be `/k/x` or any other key.
    let (dst, why) = g.outcome("services/plaza/lib/keys.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(
        why[0].starts_with("an argument that cannot be read decides between routes; 2 routes"),
        "{why:?}"
    );
    // `init.path` cannot be read at all.
    let (dst, why) = g.outcome("services/plaza/lib/keypath.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(
        why,
        [
            "an argument that cannot be read decides the request, which may reach \
          services/keys/routes/k/x.get.ts"
        ]
    );
}

#[test]
fn an_http_client_request_a_catch_all_may_also_serve_is_unresolved() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/thingsClient.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(
        why,
        ["2 routes could serve it: services/site/routes/[...].ts, \
          services/things/routes/api/things/x.get.ts"]
    );
}

#[test]
fn a_wrapper_is_linked_where_it_is_only_when_all_callers_reach_one_route() {
    let (_tmp, g) = routing_graph();
    // Both callers pass text with a slash: `/w/<x>/sub` and `/w/a/sub`.
    let (dst, why) = g.outcome("services/plaza/lib/w.ts");
    assert!(why.is_empty(), "{why:?}");
    assert_eq!(dst, [route("services/w/routes/w/[id]/sub.get.ts")]);
    let e: Vec<&Value> = g
        .edges
        .iter()
        .filter(|e| e["file"] == "services/plaza/lib/w.ts")
        .collect();
    assert_eq!(e[0]["rule"], "invoke.client");
    assert_eq!(e[0]["lines"], serde_json::json!([2, 2]));
}

#[test]
fn a_call_result_bound_to_a_constant_may_hold_several_segments() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/made.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(
        why,
        [
            "2 routes could serve it: services/things/routes/things/[id].get.ts, \
          services/things/routes/things/[id]/history.get.ts"
        ]
    );
}

#[test]
fn only_encode_uri_component_makes_one_segment_and_concatenation_reads_like_a_template() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/encoded.ts");
    assert_eq!(dst, [route("services/things/routes/things/[id].get.ts")]);
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(why.iter().all(|w| w.starts_with("2 routes could serve it")));
    let (dst, why) = g.outcome("services/plaza/lib/concat.ts");
    assert!(why.is_empty(), "{why:?}");
    assert_eq!(dst, [route("services/e/routes/e/[id].get.ts")]);
}

#[test]
fn a_recursive_call_binds_its_parameters_to_values_that_cannot_be_read() {
    let (_tmp, g) = routing_graph();
    // A property of such a value is one segment: every caller reaches `things/[id]`.
    let (dst, why) = g.outcome("services/plaza/lib/pages.ts");
    assert!(why.is_empty(), "{why:?}");
    assert_eq!(dst, [route("services/things/routes/things/[id].get.ts")]);
    let e: Vec<&Value> = g
        .edges
        .iter()
        .filter(|e| e["file"] == "services/plaza/lib/pages.ts")
        .collect();
    assert_eq!(e[0]["lines"], serde_json::json!([2, 2]));
    // The value itself may hold several segments.
    let (_, why) = g.outcome("services/plaza/lib/walk.ts");
    assert_eq!(
        why,
        [
            "2 routes could serve it: services/things/routes/things/[id].get.ts, \
          services/things/routes/things/[id]/history.get.ts"
        ]
    );
}

#[test]
fn a_test_on_a_parameter_no_call_binds_may_go_both_ways() {
    let (_tmp, g) = routing_graph();
    let (dst, why) = g.outcome("services/plaza/lib/optional.ts");
    assert!(dst.is_empty(), "{dst:?}");
    assert_eq!(
        why,
        [
            "an argument that cannot be read decides between routes; 2 routes could serve it: \
          services/things/routes/things/[id].get.ts, services/things/routes/things/[id]/history.get.ts"
        ]
    );
}

/// A repository whose HTTP client requests paths no route of its own serves.
fn shop(repo: &Path) -> String {
    std::fs::create_dir_all(repo).unwrap();
    git(repo, &["init", "-q", "-b", "main"]);
    service(repo, "services/shop", &[]);
    write(
        repo,
        "services/shop/lib/upstream.ts",
        "const upstreamUrl = process.env.UPSTREAM_URL

async function request(path: string) {
  return await fetch(`${upstreamUrl}${path}`)
}

export const thing = async (id: string) => await request(`/things/${id}`)
export const other = async (id: string) => await request(`/other/${id}`)
",
    );
    write(
        repo,
        "services/shop/contracts/schema/big.ts",
        &format!("export const big = 1\n{}", "// padding\n".repeat(46_000)),
    );
    commit_all(repo, "shop")
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn a_request_more_than_one_route_or_only_a_catch_all_serves_joins_nothing() {
    let tmp = TempDir::new("routing-flows");
    let stub = Stub::start();
    let mut dbs: Vec<String> = Vec::new();
    let repo = tmp.path("shop");
    let rev = shop(&repo);
    let db = tmp.path("shop-ws");
    index(&repo, &rev, &db, &stub);
    dbs.extend(["--db".into(), format!("shop={}", db.display())]);
    let repo = tmp.path("things");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    service(
        &repo,
        "services/things",
        &["things/[id].get.ts", "things/special.get.ts", "[...].ts"],
    );
    // The same contract file, above the corpus size limit.
    write(
        &repo,
        "services/things/contracts/schema/big.ts",
        &format!("export const big = 1\n{}", "// padding\n".repeat(46_000)),
    );
    let rev = commit_all(&repo, "things");
    let db = tmp.path("things-ws");
    index(&repo, &rev, &db, &stub);
    dbs.extend(["--db".into(), format!("things={}", db.display())]);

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
    assert_eq!(
        what("paths_ambiguous"),
        ["GET /things/{} requested in shop is served in things \
          (services/things/routes/things/[id].get.ts, services/things/routes/things/special.get.ts)"]
    );
    assert_eq!(
        what("paths_catch_all"),
        [
            "GET /other/{} requested in shop is served only by the catch-all route \
          services/things/routes/[...].ts in things"
        ]
    );
    assert_eq!(r["contracts_paired"], 1, "{r}");
    assert!(
        r["path_convention"]
            .as_str()
            .unwrap()
            .contains("by convention")
    );

    let mut args: Vec<&str> = vec!["flows"];
    args.extend(dbs.iter().map(String::as_str));
    args.push("--json");
    let r: Value = serde_json::from_slice(&run(plain(&args)).stdout).unwrap();
    let joins: Vec<&Value> = r["links"]
        .as_array()
        .unwrap_or_else(|| panic!("{r}"))
        .iter()
        .filter(|l| l["rule"] == "join.path")
        .collect();
    assert!(joins.is_empty(), "{joins:?}");
}
