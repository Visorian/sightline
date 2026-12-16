//! Network calls outside declared clients: calls of the functions `[egress]` names are reported
//! unless an invocation rule reads them, they sit in a client function or an HTTP client
//! helper, or their file is allowed; the finding is accepted and diffed as unresolved sites are.

use super::checks::{CONVENTIONS, HANDLER, calling, init, listed, report, service};
use super::conventions::{edges, graph};
use super::diff_checks::{diff, group};
use super::*;

const EGRESS: &str = r#"
[egress]
functions = ["fetch", "$fetch", "axios.get"]
allow = ["services/*/lib/http/**"]
"#;

/// The `egress.call` sites of a graph, as `file:start`.
fn census(g: &[Value]) -> Vec<String> {
    g.iter()
        .filter(|v| v["type"] == "unresolved" && v["rule"] == "egress.call")
        .map(|u| format!("{}:{}", u["file"].as_str().unwrap(), u["lines"][0]))
        .collect()
}

/// The `egress.call` sites of a graph, as `file:start detail`.
fn details(g: &[Value]) -> Vec<String> {
    g.iter()
        .filter(|v| v["type"] == "unresolved" && v["rule"] == "egress.call")
        .map(|u| {
            format!(
                "{}:{} {}",
                u["file"].as_str().unwrap(),
                u["lines"][0],
                u["detail"].as_str().unwrap()
            )
        })
        .collect()
}

fn p(x: &Path) -> String {
    x.to_str().unwrap().to_string()
}

#[test]
fn a_raw_call_is_reported_and_one_in_a_client_function_or_an_allowed_file_is_not() {
    let tmp = TempDir::new("egress-raw");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    for s in ["plaza", "vault"] {
        service(&repo, s);
    }
    write(&repo, "services/vault/routes/secret.get.ts", HANDLER);
    write(
        &repo,
        "services/plaza/routes/leak.get.ts",
        "export default defineEventHandler(async () => {
  const cached = cache.get('secret')
  return cached ?? await $fetch<{ value: string }>('http://vault:3000/secret')
})
",
    );
    write(
        &repo,
        "services/plaza/routes/mirror.get.ts",
        "import axios from 'axios'

export default defineEventHandler(async () => (await axios.get('http://vault:3000/secret')).data)
",
    );
    write(
        &repo,
        "services/plaza/server/utils/callService.ts",
        "export async function callService(service: string, path: string, options: { method?: string } = {}) {
  return await $fetch(`http://localhost:3500/v1.0/invoke/${service}/method${path}`, options)
}
",
    );
    write(
        &repo,
        "services/plaza/routes/ok.get.ts",
        &calling("vault", "/secret"),
    );
    write(
        &repo,
        "services/plaza/lib/http/raw.ts",
        "export const raw = (url: string) => fetch(url)\n",
    );
    write(
        &repo,
        ".threatmap-checks.toml",
        "[[rules]]\nid = \"no-vault\"\nkind = \"forbid\"\nfrom = [\"service:plaza\"]\nto = [\"service:vault\"]\n\n[[accept]]\nid = \"rule:shop/no-vault:violation:shop:route:services/plaza/routes/ok.get.ts->shop:route:services/vault/routes/secret.get.ts\"\nreason = \"the declared call\"\n",
    );
    let rev = commit_all(&repo, "shop");

    let g = graph(&repo, &[]);
    assert_eq!(
        census(&g),
        [
            "services/plaza/routes/leak.get.ts:3",
            "services/plaza/routes/mirror.get.ts:3",
        ]
    );
    let leak = g
        .iter()
        .find(|v| v["rule"] == "egress.call" && v["file"] == "services/plaza/routes/leak.get.ts")
        .unwrap();
    assert_eq!(leak["reason"], "network call outside a declared client");
    assert_eq!(leak["detail"], "calls `$fetch`");

    let (code, r) = report(&["--repo", &format!("{}@{rev}", p(&repo))]);
    assert_eq!(code, 1, "{r}");
    let what: Vec<&str> = r["unresolved"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["what"].as_str().unwrap())
        .collect();
    assert_eq!(
        what,
        [
            "egress.call: network call outside a declared client (calls `$fetch`)",
            "egress.call: network call outside a declared client (calls `axios.get`)",
        ],
        "{r}"
    );
    // The finding is a site of its own: it makes no rule unproven.
    assert!(listed(&r, "rules", "items").is_empty(), "{r}");
}

#[test]
fn calls_in_a_wrapper_linked_at_its_callers_and_in_an_http_client_helper_are_not_reported() {
    let tmp = TempDir::new("egress-wrapper");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    for s in ["plaza", "vault"] {
        service(&repo, s);
    }
    write(&repo, "services/vault/routes/secret.get.ts", HANDLER);
    write(&repo, "services/vault/routes/audit.get.ts", HANDLER);
    write(
        &repo,
        "services/plaza/server/utils/invoke.ts",
        "export const invoke = (app: string, path: string) =>
  $fetch(path, { headers: { 'dapr-app-id': app } })

export const ping = () => $fetch('http://vault:3000/health')
",
    );
    write(
        &repo,
        "services/plaza/routes/read.get.ts",
        "export default defineEventHandler(async () => await invoke('vault', '/secret'))\n",
    );
    write(
        &repo,
        "services/plaza/lib/vaultClient.ts",
        "const vaultUrl = process.env.VAULT_URL

async function request(path: string, init: { method?: string } = {}) {
  return await fetch(`${vaultUrl}${path}`, init)
}

export const vaultClient = {
  readAudit: async () => await request('/audit'),
}
",
    );
    commit_all(&repo, "shop");

    let g = graph(&repo, &[]);
    assert_eq!(
        edges(&g, "invoke.wrapper"),
        [
            "route:services/plaza/routes/read.get.ts -> route:services/vault/routes/secret.get.ts at services/plaza/routes/read.get.ts:[1,1]"
        ]
    );
    assert_eq!(
        edges(&g, "http.client"),
        [
            "module:services/plaza/lib/vaultClient.ts -> route:services/vault/routes/audit.get.ts at services/plaza/lib/vaultClient.ts:[8,8]"
        ]
    );
    // The wrapper's module still has its other call reported.
    assert_eq!(census(&g), ["services/plaza/server/utils/invoke.ts:4"]);
}

#[test]
fn an_accept_entry_holds_the_finding_and_diff_fails_on_a_new_one() {
    let tmp = TempDir::new("egress-diff");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    for s in ["plaza", "vault"] {
        service(&repo, s);
    }
    write(&repo, "services/vault/routes/secret.get.ts", HANDLER);
    write(&repo, "services/plaza/routes/home.get.ts", HANDLER);
    let base = commit_all(&repo, "base");
    write(
        &repo,
        "services/plaza/routes/home.get.ts",
        "export default defineEventHandler(async () => await $fetch('http://vault:3000/secret'))\n",
    );
    let head = commit_all(&repo, "a raw call");

    let (code, d) = diff(&repo, &base, &head);
    assert_eq!(code, 1, "{d}");
    let added = group(&d, "unresolved");
    let [(change, what, id)] = added.as_slice() else {
        panic!("{d}")
    };
    assert_eq!(change, "appeared");
    assert!(what.contains("egress.call"), "{what}");
    assert_eq!(d["new_findings"], 1, "{d}");

    let at = format!("{}@{head}", p(&repo));
    let checks = tmp.path("checks.toml");
    std::fs::write(
        &checks,
        format!("[[accept]]\nid = \"{id}\"\nreason = \"the vault's public health page\"\n"),
    )
    .unwrap();
    let (code, r) = report(&["--repo", &at, "--checks", &p(&checks)]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(listed(&r, "unresolved", "accepted"), [id.as_str()]);
    assert_eq!(r["findings"], 0, "{r}");

    // Without the call, the finding is gone again.
    write(&repo, "services/plaza/routes/home.get.ts", HANDLER);
    let fixed = commit_all(&repo, "no raw call");
    let (code, d) = diff(&repo, &head, &fixed);
    assert_eq!(code, 0, "{d}");
    assert_eq!(group(&d, "unresolved")[0].0, "disappeared", "{d}");
}

#[test]
fn calls_on_the_same_lines_are_one_site_naming_each_function_in_order() {
    let tmp = TempDir::new("egress-lines");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    service(&repo, "plaza");
    write(
        &repo,
        "services/plaza/routes/many.get.ts",
        "export default defineEventHandler(async () => {
  const [a, b] = await Promise.all([fetch('http://vault:3000/a'), fetch('http://vault:3000/b')])
  const c = await $fetch('http://vault:3000/c'), d = await axios.get('http://vault:3000/d')
  return [a, b, c, d]
})
",
    );
    commit_all(&repo, "shop");

    assert_eq!(
        details(&graph(&repo, &[])),
        [
            "services/plaza/routes/many.get.ts:2 calls `fetch` ×2",
            "services/plaza/routes/many.get.ts:3 calls `$fetch`, `axios.get`",
        ]
    );
}

#[test]
fn a_call_added_beside_an_accepted_one_is_a_new_finding() {
    let tmp = TempDir::new("egress-beside");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    service(&repo, "plaza");
    write(
        &repo,
        "services/plaza/routes/home.get.ts",
        "export default defineEventHandler(async () => [await $fetch('http://vault:3000/a')])
",
    );
    let base = commit_all(&repo, "one call");
    let (code, r) = report(&["--repo", &format!("{}@{base}", p(&repo))]);
    assert_eq!(code, 1, "{r}");
    let [id] = listed(&r, "unresolved", "items").try_into().unwrap();
    let checks = tmp.path("checks.toml");
    std::fs::write(
        &checks,
        format!("[[accept]]\nid = \"{id}\"\ncount = 1\nreason = \"the public page\"\n"),
    )
    .unwrap();
    let held = report(&[
        "--repo",
        &format!("{}@{base}", p(&repo)),
        "--checks",
        &p(&checks),
    ]);
    assert_eq!(held.0, 0, "{}", held.1);

    write(
        &repo,
        "services/plaza/routes/home.get.ts",
        "export default defineEventHandler(async () => [await $fetch('http://vault:3000/a'), await $fetch('http://vault:3000/b')])\n",
    );
    let head = commit_all(&repo, "a second call on the line");
    let (code, d) = diff(&repo, &base, &head);
    assert_eq!(code, 1, "{d}");
    assert_eq!(d["new_findings"], 1, "{d}");
    let changes: Vec<(String, String)> = group(&d, "unresolved")
        .into_iter()
        .map(|(change, what, _)| (change, what))
        .collect();
    assert!(
        changes.contains(&(
            "appeared".into(),
            "egress.call: network call outside a declared client (calls `$fetch` ×2)".into()
        )),
        "{d}"
    );

    let (code, r) = report(&[
        "--repo",
        &format!("{}@{head}", p(&repo)),
        "--checks",
        &p(&checks),
    ]);
    assert_eq!(code, 1, "{r}");
    assert!(listed(&r, "unresolved", "accepted").is_empty(), "{r}");
}

#[test]
fn a_member_callee_matches_through_optional_chaining_assertions_parentheses_and_comments() {
    let tmp = TempDir::new("egress-member");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    service(&repo, "plaza");
    write(
        &repo,
        "services/plaza/routes/spell.get.ts",
        "export default defineEventHandler(async () => [
  await axios?.get('http://vault:3000/a'),
  await axios!.get('http://vault:3000/b'),
  await (axios).get('http://vault:3000/c'),
  await axios /* c */ .get('http://vault:3000/d'),
  await ((axios)!)?.get('http://vault:3000/e'),
  await fetch?.('http://vault:3000/f'),
  await (fetch)!('http://vault:3000/g'),
  await axios['get']('http://vault:3000/h'),
  await api.axios.get('http://vault:3000/i'),
  await client().axios.get('http://vault:3000/j'),
])
",
    );
    commit_all(&repo, "shop");

    let f = "services/plaza/routes/spell.get.ts";
    let want: Vec<String> = (2..=8)
        .map(|l| {
            let name = if l < 7 { "axios.get" } else { "fetch" };
            format!("{f}:{l} calls `{name}`")
        })
        .collect();
    assert_eq!(details(&graph(&repo, &[])), want);
}

#[test]
fn a_call_in_a_callback_inside_a_client_function_is_not_reported() {
    let tmp = TempDir::new("egress-callback");
    let repo = tmp.path("shop");
    init(&repo, &format!("{CONVENTIONS}{EGRESS}"));
    service(&repo, "plaza");
    write(
        &repo,
        "services/plaza/server/utils/callService.ts",
        "const base = process.env.SERVICES_URL

export async function callService(service: string, path: string, options: { method?: string } = {}) {
  return await retry(3, async () => await $fetch(`${base}/${service}${path}`, options))
}

export const probe = () => retry(3, async () => await $fetch(`${base}/health`))
",
    );
    commit_all(&repo, "shop");

    assert_eq!(
        census(&graph(&repo, &[])),
        ["services/plaza/server/utils/callService.ts:7"]
    );
}
