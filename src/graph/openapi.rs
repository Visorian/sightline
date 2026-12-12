//! OpenAPI documents: their operations, the route files that serve them, and the operations
//! defined in code that they name.

use super::config::Packages;
use super::json::{self, J};
use super::router::Served;
use super::{Cite, Graph, METHODS, Node, Seg, SourceFile, parse_template, render};
use crate::conventions::Conventions;
use std::collections::HashMap;

/// One operation of a document.
struct Op {
    method: String,
    path: String,
    id: Option<String>,
    /// The operation defined in code the conventions' extension names.
    names: Option<String>,
    start: usize,
    end: usize,
}

fn is_spec(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(ext, "json" | "yaml" | "yml")
        && (name.starts_with("openapi") || path.split('/').any(|d| d == "openapi"))
}

fn from_json(text: &str, ext: Option<&str>) -> Option<(Option<String>, Vec<Op>)> {
    let doc = json::parse(text).ok()?;
    doc.get("openapi").or_else(|| doc.get("swagger"))?;
    let prefix = doc
        .get("servers")
        .and_then(|s| s.items().first())
        .and_then(|s| s.get("url"))
        .and_then(J::str)
        .filter(|u| u.starts_with('/'))
        .map(|u| u.trim_end_matches('/').to_string());
    let mut ops = Vec::new();
    for (path, item) in doc.get("paths").map(J::entries).unwrap_or_default() {
        for (method, op) in item.entries() {
            if !METHODS.contains(&method.as_str()) {
                continue;
            }
            ops.push(Op {
                method: method.to_ascii_uppercase(),
                path: path.clone(),
                id: op.get("operationId").and_then(J::str).map(str::to_string),
                names: ext
                    .and_then(|x| op.get(x))
                    .and_then(J::str)
                    .map(str::to_string),
                start: op.start,
                end: op.end,
            });
        }
    }
    Some((prefix, ops))
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

fn scalar(v: &str) -> String {
    v.trim().trim_matches(['\'', '"']).to_string()
}

/// Operations of a YAML document, read by indentation: `paths:` at the top level, path keys
/// one level in, method keys below them, `operationId` and the extension `ext` inside.
fn from_yaml(text: &str, ext: Option<&str>) -> Option<(Option<String>, Vec<Op>)> {
    let lines: Vec<&str> = text.lines().collect();
    if !lines
        .iter()
        .any(|l| l.starts_with("openapi:") || l.starts_with("swagger:"))
    {
        return None;
    }
    let content = |l: &str| !l.trim().is_empty() && !l.trim_start().starts_with('#');
    let mut prefix = None;
    if let Some(s) = lines.iter().position(|l| l.trim_end() == "servers:") {
        for l in &lines[s + 1..] {
            if content(l) && indent(l) == 0 {
                break;
            }
            if let Some(u) = l.trim().trim_start_matches("- ").strip_prefix("url:") {
                let u = scalar(u);
                if u.starts_with('/') {
                    prefix = Some(u.trim_end_matches('/').to_string());
                }
                break;
            }
        }
    }
    let start = lines.iter().position(|l| l.trim_end() == "paths:")?;
    let mut ops = Vec::new();
    let mut path_indent = None;
    let mut current_path: Option<String> = None;
    let mut method_indent = None;
    let mut i = start + 1;
    while i < lines.len() {
        let l = lines[i];
        if !content(l) {
            i += 1;
            continue;
        }
        let ind = indent(l);
        if ind == 0 {
            break;
        }
        let t = l.trim();
        if path_indent.is_none() {
            path_indent = Some(ind);
        }
        if Some(ind) == path_indent {
            let key = t.strip_suffix(':').map(scalar);
            current_path = key.filter(|k| k.starts_with('/'));
            method_indent = None;
            i += 1;
            continue;
        }
        if let Some(path) = &current_path
            && ind > path_indent.unwrap_or(0)
            && method_indent.is_none_or(|m| m == ind)
            && let Some(m) = t.strip_suffix(':').filter(|m| METHODS.contains(m))
        {
            method_indent = Some(ind);
            let mut op = Op {
                method: m.to_ascii_uppercase(),
                path: path.clone(),
                id: None,
                names: None,
                start: i + 1,
                end: i + 1,
            };
            let mut j = i + 1;
            while j < lines.len() {
                let x = lines[j];
                if content(x) {
                    if indent(x) <= ind {
                        break;
                    }
                    let xt = x.trim();
                    if let Some(v) = xt.strip_prefix("operationId:") {
                        op.id = Some(scalar(v));
                    } else if let Some(v) = ext
                        .and_then(|x| xt.strip_prefix(x))
                        .and_then(|r| r.strip_prefix(':'))
                    {
                        op.names = Some(scalar(v));
                    }
                    op.end = j + 1;
                }
                j += 1;
            }
            ops.push(op);
            i = j;
            continue;
        }
        i += 1;
    }
    Some((prefix, ops))
}

/// Rule `openapi.operation`: every operation of an OpenAPI document (`openapi*.json|yaml` or a
/// document under an `openapi` directory). Rule `openapi.serve`: the route file of the
/// document's own server package that serves the operation's method and path (the document's
/// relative server URL prefixes the path). Rule `openapi.names-operation`: the operation
/// extension the conventions give names an operation a defining function declares in the
/// repository. Returns the operation nodes by operation id, for `openapi.client`.
pub fn extract(
    g: &mut Graph,
    packages: &Packages,
    files: &[&SourceFile],
    conv: &Conventions,
) -> HashMap<String, Vec<usize>> {
    let ext = conv.openapi.names_operation.as_deref();
    let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
    let reexport: HashMap<usize, usize> = g
        .edges
        .iter()
        .filter(|e| e.kind == "reexports")
        .map(|e| (e.src, e.dst))
        .collect();
    let routers = super::routers(g);
    for f in files {
        if super::is_test(&f.path) || !is_spec(&f.path) {
            continue;
        }
        let parsed = if f.path.ends_with(".json") {
            from_json(&f.text, ext)
        } else {
            from_yaml(&f.text, ext)
        };
        let Some((prefix, ops)) = parsed else {
            continue;
        };
        let pkg = packages.of(&f.path).filter(|p| !p.route_roots.is_empty());
        let service = pkg.and_then(|p| p.service.clone());
        let routes: Vec<usize> = g
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == "route" && service.is_some() && n.service == service)
            .map(|(i, _)| i)
            .collect();
        let contract = super::config::contract_root(&f.path, conv).map(|(_, k)| k);
        for op in ops {
            let full = format!("{}{}", prefix.as_deref().unwrap_or(""), op.path);
            let segs = parse_template(&full);
            let template = render(&segs);
            let cite = Cite {
                file: f.path.clone(),
                start: op.start,
                end: op.end,
            };
            let id = g.node(Node {
                kind: "operation".into(),
                key: format!("operation:openapi:{}#{} {}", f.path, op.method, full),
                service: service.clone(),
                method: Some(op.method.clone()),
                path: Some(template.clone()),
                name: op.id.clone(),
                blob: None,
                cite: cite.clone(),
                rule: "openapi.operation".into(),
                detail: format!(
                    "{full}{}{}",
                    op.names
                        .as_ref()
                        .map(|p| format!("; names operation {p}"))
                        .unwrap_or_default(),
                    contract
                        .as_ref()
                        .map(|c| format!("; contract {c}"))
                        .unwrap_or_default()
                ),
            });
            if let Some(opid) = &op.id {
                by_id.entry(opid.clone()).or_default().push(id);
            }
            if service.is_some() {
                // A literal path is served by the route Nitro's router gives it; a template by
                // the route with the same template, the method's own, else one for every method.
                let served = if segs.iter().all(|s| matches!(s, Seg::Lit(_))) {
                    match service
                        .as_ref()
                        .and_then(|s| routers.get(s))
                        .map(|r| r.handle(&op.method, &template))
                    {
                        Some(Served::Handler(r)) => vec![r],
                        _ => Vec::new(),
                    }
                } else {
                    let same: Vec<usize> = routes
                        .iter()
                        .copied()
                        .filter(|&r| g.nodes[r].path.as_deref() == Some(&template))
                        .collect();
                    let own: Vec<usize> = same
                        .iter()
                        .copied()
                        .filter(|&r| g.nodes[r].method.as_deref() == Some(op.method.as_str()))
                        .collect();
                    let any: Vec<usize> = same
                        .iter()
                        .copied()
                        .filter(|&r| g.nodes[r].method.as_deref() == Some("*"))
                        .collect();
                    if own.is_empty() { any } else { own }
                };
                match served.as_slice() {
                    [r] => {
                        let mut r = *r;
                        for _ in 0..4 {
                            match reexport.get(&r) {
                                Some(&t) => r = t,
                                None => break,
                            }
                        }
                        g.edge(
                            "documents",
                            id,
                            r,
                            "openapi.serve",
                            cite.clone(),
                            String::new(),
                        );
                    }
                    // A contract copy is often served by another repository; flows joins it there.
                    [] if contract.is_some() => {}
                    [] => g.unresolved(
                        "openapi.serve",
                        cite.clone(),
                        format!(
                            "no route file of {} serves {} {full}",
                            service.as_deref().unwrap_or("?"),
                            op.method
                        ),
                        String::new(),
                    ),
                    many => g.unresolved(
                        "openapi.serve",
                        cite.clone(),
                        format!("{} route files match", many.len()),
                        String::new(),
                    ),
                }
            }
            if let Some(p) = &op.names {
                // Defined operations of the document's service, else of any service, by name.
                let named = |same: bool| -> Vec<usize> {
                    (0..g.nodes.len())
                        .filter(|&i| {
                            let n = &g.nodes[i];
                            n.rule == "operation.define"
                                && n.name.as_deref() == Some(p.as_str())
                                && (!same || n.service == service)
                        })
                        .collect()
                };
                let found = match named(true).as_slice() {
                    [] => named(false),
                    some => some.to_vec(),
                };
                match found.as_slice() {
                    [dst] => g.edge(
                        "names",
                        id,
                        *dst,
                        "openapi.names-operation",
                        cite,
                        String::new(),
                    ),
                    [] => g.unresolved(
                        "openapi.names-operation",
                        cite,
                        format!("no defined operation is named {p:?}"),
                        String::new(),
                    ),
                    many => g.unresolved(
                        "openapi.names-operation",
                        cite,
                        format!("{} defined operations are named {p:?}", many.len()),
                        String::new(),
                    ),
                }
            }
        }
    }
    by_id
}

#[cfg(test)]
mod tests {
    #[test]
    fn yaml_operations_keep_their_lines_and_server_prefix() {
        let doc = "openapi: 3.1.0\nservers:\n  - url: /shop\npaths:\n  /basket:\n    get:\n      operationId: getBasket\n      responses: {}\n    post:\n      operationId: postBasket\ncomponents: {}\n";
        let (prefix, ops) = super::from_yaml(doc, None).unwrap();
        assert_eq!(prefix.as_deref(), Some("/shop"));
        assert_eq!(ops.len(), 2);
        assert_eq!(
            (ops[0].start, ops[0].end, ops[0].id.as_deref()),
            (6, 8, Some("getBasket"))
        );
        assert_eq!((ops[1].method.as_str(), ops[1].start), ("POST", 9));
    }
}
