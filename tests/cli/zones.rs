//! Zones: `[[zones]]` entries of a checks file classify services and gateways in file order,
//! `zone:` and negated selector parts name them in rules, every service and gateway must fall in
//! a zone, and `diff` lists those an edit of the zones moves.

use super::checks::{CONVENTIONS, HANDLER, acl, calling, init, listed, report, service};
use super::diff_checks::{diff, group};
use super::gateways::GATEWAYS;
use super::*;

fn p(x: &Path) -> String {
    x.to_str().unwrap().to_string()
}

/// `web`, behind the gateway `edge`, calls `billing` and, from a helper module no node cites,
/// `vault` at a path its caller names; `admin` calls nothing. The ACL lets `web` call `vault`.
fn district(repo: &Path) -> String {
    init(repo, &format!("{CONVENTIONS}{GATEWAYS}"));
    for s in ["web", "admin", "billing", "vault"] {
        service(repo, s);
    }
    write(
        repo,
        "services/web/routes/home.get.ts",
        &calling("billing", "/charge"),
    );
    write(
        repo,
        "services/web/lib/vault.ts",
        "export async function read(path: string) {\n  return await callService('vault', path)\n}\n",
    );
    write(repo, "services/admin/routes/users.get.ts", HANDLER);
    write(repo, "services/billing/routes/charge.get.ts", HANDLER);
    write(repo, "services/vault/routes/secret.get.ts", HANDLER);
    write(
        repo,
        "deploy/gateways.json",
        r#"{ "version": 2, "lanes": [
  { "door": "door:edge", "at": "/home", "pool": "web.pool/80" }
] }
"#,
    );
    acl(repo, "vault", &["web"]);
    commit_all(repo, "district")
}

const ZONES: &str = r#"[[zones]]
name = "public"
members = ["gateway:**", "service:web"]

[[zones]]
name = "admin"
members = ["service:admin"]

[[zones]]
name = "private"
members = ["service:**"]
"#;

fn rule_ids(r: &Value) -> Vec<String> {
    let mut ids = listed(r, "rules", "items");
    ids.sort();
    ids
}

/// The id of the unresolved site cited in `file`.
fn site(r: &Value, file: &str) -> String {
    r["unresolved"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["cites"][0]["path"] == file)
        .unwrap_or_else(|| panic!("no site in {file}: {r}"))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a_rule_between_zones_covers_the_catch_all_and_judges_allowances_and_sites_by_service() {
    let tmp = TempDir::new("zones-rules");
    let repo = tmp.path("district");
    district(&repo);
    write(
        &repo,
        ".sightline-checks.toml",
        &format!(
            r#"{ZONES}
[[rules]]
id = "public-private"
kind = "forbid"
from = ["zone:public"]
to = ["zone:private"]
"#
        ),
    );
    commit_all(&repo, "zones");
    let (code, r) = report(&["--repo", &p(&repo)]);
    assert_eq!(code, 1, "{r}");
    let vault_site = site(&r, "services/web/lib/vault.ts");
    let mut want = vec![
        // `billing` falls only in the catch-all entry.
        "rule:district/public-private:violation:district:route:services/web/routes/home.get.ts->district:route:services/billing/routes/charge.get.ts".to_string(),
        // A zone holding a gateway is still a zone of services: the ACL counts.
        "rule:district/public-private:violation:allows:district:web->vault".to_string(),
        // The site's known caller and callee are services of the zones.
        format!("rule:district/public-private:violation:{vault_site}"),
    ];
    want.sort();
    assert_eq!(rule_ids(&r), want, "{r}");
    assert_eq!(r["zones_uncovered"]["count"], 0, "{r}");
}

#[test]
fn every_service_and_gateway_must_fall_in_a_zone_of_the_file_that_declares_zones() {
    let tmp = TempDir::new("zones-coverage");
    let repo = tmp.path("district");
    district(&repo);
    let other = tmp.path("annex");
    init(&other, CONVENTIONS);
    service(&other, "depot");
    write(&other, "services/depot/routes/stock.get.ts", HANDLER);
    commit_all(&other, "annex");
    // Without zones, no coverage section.
    let (code, r) = report(&["--repo", &p(&repo), "--repo", &p(&other)]);
    assert_eq!(code, 1, "{r}");
    assert!(r.get("zones_uncovered").is_none(), "{r}");
    // `service:reports` names no node yet; `admin`, `vault` and the gateway are left out.
    let zones = r#"[[zones]]
name = "public"
members = ["service:web", "service:reports"]

[[zones]]
name = "private"
members = ["service:billing"]
"#;
    write(&repo, ".sightline-checks.toml", zones);
    commit_all(&repo, "zones");
    let uncovered = |r: &Value| -> Vec<String> {
        r["zones_uncovered"]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"))
            .iter()
            .map(|i| i["what"].as_str().unwrap().to_string())
            .collect()
    };
    // The repository's own file covers its own graph only.
    let (code, r) = report(&["--repo", &p(&repo), "--repo", &p(&other)]);
    assert_eq!(code, 1, "{r}");
    assert_eq!(
        uncovered(&r),
        [
            "service admin of district is in no zone",
            "service vault of district is in no zone",
            "gateway edge of district is in no zone",
        ],
        "{r}"
    );
    let edge = r["zones_uncovered"]["items"][2]["cites"][0].clone();
    assert_eq!(edge["path"], "deploy/gateways.json", "{r}");
    // A --checks file covers every loaded repository.
    let file = tmp.path("checks.toml");
    std::fs::write(&file, zones).unwrap();
    let (code, r) = report(&[
        "--repo",
        &p(&repo),
        "--repo",
        &p(&other),
        "--checks",
        &p(&file),
    ]);
    assert_eq!(code, 1, "{r}");
    assert_eq!(
        uncovered(&r),
        [
            "service admin of district is in no zone",
            "service vault of district is in no zone",
            "gateway edge of district is in no zone",
            "service depot of annex is in no zone",
        ],
        "{r}"
    );
}

#[test]
fn an_unzoned_service_is_held_by_an_accept_entry_or_a_baseline() {
    let tmp = TempDir::new("zones-accept");
    let repo = tmp.path("district");
    district(&repo);
    let zones = r#"[[zones]]
name = "public"
members = ["gateway:edge", "service:web"]

[[zones]]
name = "private"
members = ["service:billing", "service:vault"]
"#;
    write(&repo, ".sightline-checks.toml", zones);
    commit_all(&repo, "zones");
    let (code, r) = report(&["--repo", &p(&repo)]);
    assert_eq!(code, 1, "{r}");
    let ids = listed(&r, "zones_uncovered", "items");
    assert_eq!(ids.len(), 1, "{r}");
    assert!(ids[0].starts_with("zones_uncovered:"), "{r}");
    // A baseline holds it.
    let baseline = tmp.path("baseline.json");
    std::fs::write(&baseline, serde_json::to_string(&r).unwrap()).unwrap();
    let (code, b) = report(&["--repo", &p(&repo), "--baseline", &p(&baseline)]);
    assert_eq!(code, 0, "{b}");
    assert_eq!(listed(&b, "zones_uncovered", "baselined"), ids, "{b}");
    // So does an accept entry, with its reason.
    write(
        &repo,
        ".sightline-checks.toml",
        &format!(
            "{zones}\n[[accept]]\nid = \"{}\"\nreason = \"admin is classified once its owners agree\"\n",
            ids[0]
        ),
    );
    commit_all(&repo, "accept");
    let (_, a) = report(&["--repo", &p(&repo)]);
    assert_eq!(listed(&a, "zones_uncovered", "accepted"), ids, "{a}");
    assert_eq!(a["findings"], r["findings"].as_u64().unwrap() - 1, "{a}");
    assert_eq!(a["zones_uncovered"]["count"], 0, "{a}");
}

#[test]
fn a_negated_part_takes_its_nodes_out_of_a_selector() {
    let tmp = TempDir::new("zones-negation");
    let repo = tmp.path("district");
    district(&repo);
    let file = tmp.path("checks.toml");
    std::fs::write(
        &file,
        r#"[[rules]]
id = "web-but-billing"
kind = "forbid"
from = ["service:web"]
to = ["service:** & !service:billing"]
"#,
    )
    .unwrap();
    let (code, r) = report(&["--repo", &p(&repo), "--checks", &p(&file)]);
    assert_eq!(code, 1, "{r}");
    let vault_site = site(&r, "services/web/lib/vault.ts");
    // The call to `billing` is gone; a negated `service:` part keeps a rule between services.
    let mut want = vec![
        "rule:web-but-billing:violation:allows:district:web->vault".to_string(),
        format!("rule:web-but-billing:violation:{vault_site}"),
    ];
    want.sort();
    assert_eq!(rule_ids(&r), want, "{r}");
}

#[test]
fn malformed_zones_and_selectors_fail_naming_the_file_and_the_key() {
    let tmp = TempDir::new("zones-errors");
    let repo = tmp.path("district");
    district(&repo);
    let file = tmp.path("checks.toml");
    let rule = |to: &str| {
        format!(
            "{ZONES}\n[[rules]]\nid = \"x\"\nkind = \"forbid\"\nfrom = [\"service:web\"]\nto = [{to:?}]\n"
        )
    };
    for (text, says) in [
        (
            "[[zones]]\nname = \"a\"\nmembers = [\"service:web\"]\n\n[[zones]]\nname = \"a\"\nmembers = [\"service:*\"]\n".to_string(),
            "zones[1].name: \"a\" is already",
        ),
        (
            "[[zones]]\nname = \"a\"\nmembers = [\"path:/x\"]\n".to_string(),
            "zones[0].members[0]",
        ),
        (
            rule("!service:billing & !service:vault"),
            "rules[0].to[0]: selector \"!service:billing & !service:vault\" needs a part without '!'",
        ),
        (
            rule("zone:internal"),
            "rules[0].to[0]: selector \"zone:internal\" names zone \"internal\"",
        ),
        (
            rule("service:billing & !zone:private"),
            "rules[0].to[0]: selector \"service:billing & !zone:private\" names no node of the interface graph: its negated parts leave none",
        ),
        // A mistyped exception would widen the rule: it fails.
        (
            rule("service:** & !service:biling"),
            "rules[0].to[0]: selector \"service:** & !service:biling\" has a negated part \"service:biling\" that names no node of the interface graph",
        ),
        // A zone whose members an earlier zone takes is empty.
        (
            "[[zones]]\nname = \"all\"\nmembers = [\"service:**\"]\n\n[[zones]]\nname = \"late\"\nmembers = [\"service:web\"]\n\n[[rules]]\nid = \"x\"\nkind = \"forbid\"\nfrom = [\"service:web\"]\nto = [\"zone:late\"]\n".to_string(),
            "rules[0].to[0]: selector \"zone:late\" names no node of the interface graph",
        ),
        (
            "[[zones]]\nname = \"a\"\nmembers = [\"service: web\"]\n".to_string(),
            "zones[0].members[0]: \"service: web\" must not have spaces around",
        ),
        (
            "[[zones]]\nname = \"a\"\nmembers = [\"gateway:edge \"]\n".to_string(),
            "zones[0].members[0]: \"gateway:edge \" must not have spaces around",
        ),
    ] {
        std::fs::write(&file, &text).unwrap();
        let err = fails(plain(&[
            "flows",
            "--repo",
            &p(&repo),
            "--check",
            "--checks",
            &p(&file),
        ]));
        assert!(
            err.contains("checks.toml") && err.contains(says),
            "{says}: {err}"
        );
    }
}

#[test]
fn diff_lists_what_an_edit_of_the_zones_moves() {
    let tmp = TempDir::new("zones-diff");
    let repo = tmp.path("district");
    district(&repo);
    write(&repo, ".sightline-checks.toml", ZONES);
    let base = commit_all(&repo, "zones");
    write(
        &repo,
        ".sightline-checks.toml",
        &ZONES.replace(
            "[\"service:admin\"]",
            "[\"service:admin\", \"service:vault\"]",
        ),
    );
    let head = commit_all(&repo, "vault is administered");
    let (code, d) = diff(&repo, &base, &head);
    assert_eq!(code, 0, "{d}");
    assert_eq!(
        group(&d, "zones"),
        [(
            "moved".to_string(),
            "service `vault` from zone `private` to zone `admin`".to_string(),
            String::new()
        )],
        "{d}"
    );
    let files = group(&d, "files");
    assert!(files[0].1.contains("zone `admin` changed"), "{d}");
    // The group says whose zones it compares, also when --checks judges the revisions.
    let file = tmp.path("checks.toml");
    std::fs::write(&file, "").unwrap();
    let out = run(plain(&[
        "diff",
        "--repo",
        &p(&repo),
        "--base",
        &base,
        "--head",
        &head,
        "--checks",
        &p(&file),
    ]));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("#### Zones of the repository's own checks file (1)"),
        "{text}"
    );
}

#[test]
fn acyclic_scopes_every_service_by_default_and_a_double_star_catch_all_takes_ids_with_a_slash() {
    let tmp = TempDir::new("zones-slash");
    let repo = tmp.path("cli");
    super::graph::cli(&repo);
    let file = tmp.path("checks.toml");
    // A Go module id holds `/`; `acyclic` without a scope still names its service.
    std::fs::write(&file, "[[rules]]\nid = \"no-cycles\"\nkind = \"acyclic\"\n").unwrap();
    let out = plain(&[
        "flows",
        "--check",
        "--json",
        "--repo",
        &p(&repo),
        "--checks",
        &p(&file),
    ])
    .output()
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // `*` stays within one segment of an id, `**` crosses them.
    let zone = |members: &str| {
        std::fs::write(
            &file,
            format!("[[zones]]\nname = \"all\"\nmembers = [{members}]\n"),
        )
        .unwrap();
        let (_, r) = report(&["--repo", &p(&repo), "--checks", &p(&file)]);
        r["zones_uncovered"]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"))
            .iter()
            .map(|i| i["what"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        zone("\"service:*\""),
        ["service example.com/cli of cli is in no zone"]
    );
    assert!(zone("\"service:**\"").is_empty());
}

#[test]
fn a_zone_member_may_name_a_gateway_whose_name_holds_a_colon() {
    let tmp = TempDir::new("zones-colon");
    let repo = tmp.path("district");
    district(&repo);
    write(
        &repo,
        "deploy/gateways.json",
        r#"{ "version": 2, "lanes": [
  { "door": "door:edge", "at": "/home", "pool": "web.pool/80" },
  { "door": "door:mesh:edge", "at": "/home", "pool": "web.pool/80" },
  { "door": "door:ns/inner", "at": "/home", "pool": "web.pool/80" }
] }
"#,
    );
    commit_all(&repo, "more gateways");
    let file = tmp.path("checks.toml");
    std::fs::write(
        &file,
        r#"[[zones]]
name = "mesh"
members = ["gateway:mesh:edge"]

[[zones]]
name = "rest"
members = ["gateway:**", "service:**"]

[[rules]]
id = "mesh-web"
kind = "forbid"
from = ["zone:mesh"]
to = ["service:web"]
"#,
    )
    .unwrap();
    let (code, r) = report(&["--repo", &p(&repo), "--checks", &p(&file)]);
    assert_eq!(code, 1, "{r}");
    let ids = rule_ids(&r);
    assert_eq!(ids.len(), 1, "{r}");
    assert!(
        ids[0].starts_with("rule:mesh-web:violation:district:gateway:mesh:edge->"),
        "{r}"
    );
    // `gateway:**` takes `ns/inner`.
    assert_eq!(r["zones_uncovered"]["count"], 0, "{r}");
}

#[test]
fn a_negated_part_that_names_nothing_at_head_is_a_finding_that_says_so() {
    let tmp = TempDir::new("zones-negated-gone");
    let repo = tmp.path("district");
    district(&repo);
    write(
        &repo,
        ".sightline-checks.toml",
        r#"[[rules]]
id = "vault-callers"
kind = "only"
allow = ["service:** & !service:admin"]
to = ["service:vault"]
"#,
    );
    let base = commit_all(&repo, "rule");
    std::fs::remove_dir_all(repo.join("services/admin")).unwrap();
    let head = commit_all(&repo, "drop admin");
    let (code, d) = diff(&repo, &base, &head);
    assert_eq!(code, 1, "{d}");
    assert_eq!(
        group(&d, "findings"),
        [(
            "new".to_string(),
            "rule `district/vault-callers`: the negated part \"service:admin\" of the allow \
             selector \"service:** & !service:admin\" names no node of the interface graph, so \
             the exception no longer narrows the rule"
                .to_string(),
            "rule:district/vault-callers:violation:selector:allow=service:** & !service:admin"
                .to_string()
        )],
        "{d}"
    );
}

/// The district's zones, without a catch-all: every service and the gateway named.
const NAMED: &str = r#"[[zones]]
name = "public"
members = ["gateway:edge", "service:web"]

[[zones]]
name = "private"
members = ["service:admin", "service:billing", "service:vault"]
"#;

#[test]
fn diff_fails_on_a_new_service_in_no_zone_unless_base_classified_it() {
    let tmp = TempDir::new("zones-diff-new");
    let repo = tmp.path("district");
    district(&repo);
    write(&repo, ".sightline-checks.toml", NAMED);
    let base = commit_all(&repo, "zones");
    // Classifying the service in the pull request that adds it is too late: base's file judges.
    let classified = NAMED.replace(
        "\"service:vault\"]",
        "\"service:vault\", \"service:reports\"]",
    );
    write(&repo, ".sightline-checks.toml", &classified);
    service(&repo, "reports");
    write(&repo, "services/reports/routes/daily.get.ts", HANDLER);
    let head = commit_all(&repo, "reports");
    let (code, d) = diff(&repo, &base, &head);
    assert_eq!(code, 1, "{d}");
    let new: Vec<String> = group(&d, "findings")
        .into_iter()
        .filter(|(c, _, _)| c == "new")
        .map(|(_, what, _)| what)
        .collect();
    assert_eq!(new, ["service reports of district is in no zone"], "{d}");
    // Landed one pull request ahead, the classification holds the new service.
    git(&repo, &["checkout", "-q", &base]);
    write(&repo, ".sightline-checks.toml", &classified);
    let ahead = commit_all(&repo, "classify reports");
    service(&repo, "reports");
    write(&repo, "services/reports/routes/daily.get.ts", HANDLER);
    let head = commit_all(&repo, "reports");
    let (code, d) = diff(&repo, &ahead, &head);
    assert_eq!(code, 0, "{d}");
}

#[test]
fn diff_says_when_base_carries_a_checks_file_that_does_not_parse() {
    let tmp = TempDir::new("zones-diff-broken");
    let repo = tmp.path("district");
    district(&repo);
    write(
        &repo,
        ".sightline-checks.toml",
        "[[zones]]\nname = \"a b\"\nmembers = [\"service:web\"]\n",
    );
    let base = commit_all(&repo, "broken zones");
    write(&repo, ".sightline-checks.toml", ZONES);
    let head = commit_all(&repo, "zones");
    let file = tmp.path("checks.toml");
    std::fs::write(&file, "").unwrap();
    let out = plain(&[
        "diff",
        "--repo",
        &p(&repo),
        "--base",
        &base,
        "--head",
        &head,
        "--checks",
        &p(&file),
        "--json",
    ])
    .output()
    .unwrap();
    let d: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let files = group(&d, "files");
    assert!(
        files[0]
            .1
            .contains("base's file does not parse (.sightline-checks.toml at ")
            && files[0].1.contains("zones[0].name: \"a b\""),
        "{d}"
    );
    // Without both files, no zones to compare.
    assert!(d.get("zones").is_none(), "{d}");
}

/// `flows --check` of the district with a rules-only checks file, as the release before zones
/// printed it, with `<rev>` for the commit and `<checks>` for the file.
const WITHOUT_ZONES: &str = r#"district <rev>
Path values: encodeURIComponent(x), a number, and by convention a plain identifier or property access fill one path segment ({}); any other run-time value (a call's result, directly or through a constant, encodeURI(x), String(x), text built from such a value) may be empty or hold any number of segments ({...}). A function's parameter holds what its callers pass; with no call binding it, one segment; with callers too far out or recursive, any number.
contract files whose copies agree: 0
checks: <checks>

calls without an ACL allowance: 1
  - web calls billing without an ACL allowance (1 call site): district:services/web/routes/home.get.ts:1-1@<rev> [calls_without_allowance:6ed0c2d541f03c8a]

ACL allowances with no observed call: 0

caller-key trust disagreeing with the ACL: 0

diverged contract copies: 0

unpaired contract copies: 0

operations joined by name whose method or path differ: 0

requests whose path more than one route or operation of other repositories can serve: 0

requests whose path only a catch-all route of another repository serves: 0

unresolved sites: 1
  - invoke.client: the path is not a string or template: district:services/web/lib/vault.ts:2-2@<rev> [unresolved:fa51732002171598]

rule findings: 1
  - rule `web-billing`: district:route GET /home (services/web/routes/home.get.ts) calls district:route GET /charge (services/billing/routes/charge.get.ts): district:services/web/routes/home.get.ts:1-1@<rev> [rule:web-billing:violation:district:route:services/web/routes/home.get.ts->district:route:services/billing/routes/charge.get.ts]
"#;

#[test]
fn without_zones_the_report_is_unchanged() {
    let tmp = TempDir::new("zones-none");
    let repo = tmp.path("district");
    let rev = district(&repo);
    let file = tmp.path("checks.toml");
    std::fs::write(
        &file,
        "[[rules]]\nid = \"web-billing\"\nkind = \"forbid\"\nfrom = [\"service:web\"]\nto = [\"service:billing\"]\n\n[[rules]]\nid = \"no-cycles\"\nkind = \"acyclic\"\n",
    )
    .unwrap();
    let out = run_code(
        plain(&[
            "flows",
            "--check",
            "--repo",
            &p(&repo),
            "--checks",
            &p(&file),
        ]),
        1,
    );
    let text = String::from_utf8(out.stdout)
        .unwrap()
        .replace(&rev, "<rev>")
        .replace(&p(&file), "<checks>");
    assert_eq!(text, WITHOUT_ZONES);
}
