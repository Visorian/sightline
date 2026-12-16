//! Exercise the files a project receives on first use, including a later PR.
use super::checks::{CONVENTIONS, HANDLER, calling, service};
use super::*;
use std::fs;

const MODEL: &str = "docs/threat-model";
const INDEX: &str = "docs/threat-model/README.md";
const STORE: &str = "docs/threat-model/TM-02-service-store.md";
const POLICY: &str = ".threatmap-checks.toml";
const CONFIG: &str = ".threatmap.toml";

fn project(repo: &Path) {
    fs::create_dir_all(repo).unwrap();
    git(repo, &["init", "-q", "-b", "main"]);
}

fn draft(repo: &Path) -> Command {
    plain(&["init", "--repo", repo.to_str().unwrap()])
}

#[test]
fn drafts_from_head_and_maps_a_later_code_and_test_change() {
    let tmp = TempDir::new("init-project");
    let shop = tmp.path("shop");
    let repo = shop.to_str().unwrap();
    project(&shop);
    service(&shop, "store");
    service(&shop, "orders");
    let route = "services/store/routes/buy.get.ts";
    let test = "services/store/tests/buy.test.ts";
    write(&shop, route, HANDLER);
    write(&shop, test, "baseline");
    write(&shop, "services/orders/routes/list.get.ts", HANDLER);
    let sha = commit_all(&shop, "two services");
    write(&shop, "services/store/routes/uncommitted.get.ts", HANDLER);

    run(draft(&shop));
    let index = fs::read_to_string(shop.join(INDEX)).unwrap();
    assert!(index.contains(&sha));
    assert!(index.contains("TM-02-service-store.md#visualization"));
    let model = fs::read_to_string(shop.join(STORE)).unwrap();
    assert!(model.contains("Status: draft"));
    assert!(!model.contains("uncommitted"));
    assert!(!model.contains("Status: accepted"));
    let policy = fs::read_to_string(shop.join(POLICY)).unwrap();
    assert!(policy.contains("enforce = \"advisory\""));
    assert!(!policy.contains("[[accept]]"));

    let review = run_code(
        plain(&[
            "model",
            "--repo",
            repo,
            "--threat-model",
            shop.join(MODEL).to_str().unwrap(),
            "--checks",
            shop.join(POLICY).to_str().unwrap(),
            "--json",
        ]),
        1,
    );
    let review: Value = serde_json::from_slice(&review.stdout).unwrap();
    let gaps = review["gaps"].as_array().unwrap();
    assert!(gaps.iter().any(|g| g.as_str().unwrap().contains("draft")));
    for heading in ["Scope", "Assets"] {
        assert!(
            gaps.iter().any(|g| g.as_str().unwrap().contains(heading)),
            "{gaps:?}"
        );
    }
    assert!(
        !gaps
            .iter()
            .any(|g| g.as_str().unwrap().contains("matches no file")
                || g.as_str().unwrap().contains("unknown section")),
        "{gaps:?}"
    );

    let base = commit_all(&shop, "review draft");
    run(plain(&["flows", "--repo", repo, "--check"]));
    write(&shop, route, &format!("{HANDLER}\n// edited"));
    write(&shop, test, "edited");
    commit_all(&shop, "behavior change");
    let report = run(plain(&[
        "impact",
        "--repo",
        repo,
        "--base",
        &base,
        "--threat-model",
        MODEL,
        "--json",
    ]));
    let report: Value = serde_json::from_slice(&report.stdout).unwrap();
    let sections = report["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 1, "{report}");
    assert_eq!(sections[0]["source"], STORE);
    assert!(sections[0]["title"].as_str().unwrap().contains("store"));
    assert_eq!(sections[0]["code"][0], route);
    assert_eq!(sections[0]["tests"][0], test);
    assert!(policy.contains(sections[0]["id"].as_str().unwrap()));
}

#[test]
fn uses_existing_conventions_and_preserves_every_local_edit() {
    let tmp = TempDir::new("init-existing");
    let shop = tmp.path("shop");
    project(&shop);
    service(&shop, "store");
    service(&shop, "orders");
    write(
        &shop,
        "services/store/routes/buy.get.ts",
        &calling("orders", "/list"),
    );
    write(&shop, "services/orders/routes/list.get.ts", HANDLER);
    commit_all(&shop, "two services");
    write(&shop, CONFIG, CONVENTIONS);
    write(&shop, POLICY, "# owned policy\n");
    run(draft(&shop));
    for path in [INDEX, STORE] {
        let text = fs::read_to_string(shop.join(path)).unwrap();
        assert!(text.contains("```mermaid"), "{text}");
    }
    let text = fs::read_to_string(shop.join(STORE)).unwrap();
    assert!(text.contains("| store | orders | TBD | TBD |"), "{text}");
    write(&shop, STORE, "# reviewed model\n");
    run(draft(&shop));
    for (name, expected) in [
        (CONFIG, CONVENTIONS),
        (POLICY, "# owned policy\n"),
        (STORE, "# reviewed model\n"),
    ] {
        assert_eq!(fs::read_to_string(shop.join(name)).unwrap(), expected);
    }
}

#[test]
fn reports_missing_graph_coverage_without_inventing_a_rule() {
    let tmp = TempDir::new("init-empty");
    let shop = tmp.path("shop example");
    project(&shop);
    write(&shop, "src/catalog.rs", "fn catalog() {}");
    write(&shop, "src/stock.rs", "fn stock() {}");
    write(&shop, "src/inventory.test.rs", "fn check() {}");
    write(&shop, "tests/buy.rs", "fn buy() {}");
    write(&shop, "tests/return.rs", "fn refund() {}");
    commit_all(&shop, "no interfaces");
    assert!(fails(draft(&shop.join("src"))).contains("root"));
    let mut command = draft(&shop);
    command.args(["--out", "design/model"]);
    run(command);
    assert!(!shop.join(MODEL).exists());
    let index = fs::read_to_string(shop.join("design/model/README.md")).unwrap();
    assert!(index.contains("no interfaces"));
    let model = fs::read_to_string(shop.join("design/model/TM-01-project-interfaces.md")).unwrap();
    assert!(!model.contains("```mermaid"));
    assert!(model.contains("Code: `src/catalog.rs`, `src/stock.rs`"));
    assert!(model.contains("Tests: `src/inventory.test.rs`, `tests/**`"));
    assert!(
        !fs::read_to_string(shop.join(POLICY))
            .unwrap()
            .contains("[[rules]]")
    );
    commit_all(&shop, "draft");
    run(plain(&[
        "flows",
        "--repo",
        shop.to_str().unwrap(),
        "--check",
    ]));
}

#[test]
fn respects_existing_and_locally_deleted_models() {
    let tmp = TempDir::new("init-no-clobber");
    let shop = tmp.path("shop");
    project(&shop);
    write(&shop, INDEX, "Reviewed");
    commit_all(&shop, "tracked index");
    fs::remove_dir_all(shop.join(MODEL)).unwrap();
    assert!(fails(draft(&shop)).contains("tracked in HEAD"));
    assert!(!shop.join(MODEL).exists());
    let legacy = "docs/threat-model.md";
    write(&shop, legacy, "Original");
    run(draft(&shop));
    assert_eq!(fs::read_to_string(shop.join(legacy)).unwrap(), "Original");
    assert!(!shop.join(MODEL).exists());
    assert!(!shop.join(CONFIG).exists());
    assert!(!shop.join(POLICY).exists());
}

#[cfg(unix)]
#[test]
fn refuses_symlinks_before_writing_draft_files() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new("init-links");
    let shop = tmp.path("shop");
    let outside = tmp.path("outside");
    project(&shop);
    write(&shop, "README.md", "shop");
    commit_all(&shop, "project");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, shop.join("docs")).unwrap();
    assert!(fails(draft(&shop)).contains("refusing"));
    assert!(!shop.join(CONFIG).exists());
    assert!(!outside.join("threat-model").exists());
    fs::remove_file(shop.join("docs")).unwrap();
    for out in ["../outside/model", ".git/model", ".threatmap.toml/model"] {
        let mut command = draft(&shop);
        command.args(["--out", out]);
        fails(command);
    }
    assert!(!outside.join("model").exists());
    assert!(!shop.join(".git/model").exists());
    assert!(!shop.join(CONFIG).exists());
    symlink(outside.join("absent"), shop.join(POLICY)).unwrap();
    assert!(fails(draft(&shop)).contains("refusing"));
    assert!(!shop.join(CONFIG).exists());
    assert!(!outside.join("absent").exists());
}
