//! Derived Markdown lives in the same pages as its inputs. Only the delimited
//! suffix is generated. The flow table, never the rendered graph, defines intent.
use super::{Flow, Section, directory::INDEX, supplied};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const START: &str = "<!-- sightline:start -->";
const END: &str = "<!-- sightline:end -->";

pub(super) fn authored(text: &str, overview: bool) -> Result<&str> {
    let Some((body, tail)) = text.split_once(START) else {
        ensure!(!text.contains(END), "unmatched {END}");
        return Ok(text);
    };
    let tail = tail
        .trim_end()
        .strip_suffix(END)
        .ok_or_else(|| anyhow::anyhow!("expected final {END}"))?;
    ensure!(
        body.ends_with('\n') && !body.contains(END) && !tail.contains(START) && !tail.contains(END),
        "expected one final generated visualization between {START} and {END}"
    );
    // Don't erase hand-authored text or hide mappings inside the generated region.
    let mut lines = tail.lines().map(str::trim).filter(|line| !line.is_empty());
    ensure!(
        lines.next() == Some("## Visualization"),
        "missing generated visualization"
    );
    match lines.next() {
        Some("```mermaid") => {
            ensure!(
                lines.next() == Some("flowchart LR"),
                "invalid generated diagram"
            );
            loop {
                let line = lines
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("unclosed generated diagram"))?;
                if line == "```" {
                    break;
                }
                ensure!(
                    line.starts_with('n') && line.as_bytes().get(1).is_some_and(u8::is_ascii_digit),
                    "unexpected text inside generated diagram"
                );
            }
        }
        Some("No declared flows yet.") => {}
        _ => anyhow::bail!("unexpected content inside generated diagram"),
    }
    if let Some(first) = lines.next() {
        ensure!(
            overview
                && first == "## Threat model index"
                && lines.all(|line| line.starts_with("- [TM-") && line.contains("#visualization)")),
            "unexpected text after generated diagram"
        );
    }
    Ok(body)
}

// Restrict labels to text inside quotes, even when a model comes from a PR.
fn label(value: &str) -> String {
    let mut text = String::new();
    for c in value.chars() {
        if c.is_alphanumeric() || " ._-/(),".contains(c) {
            text.push(c);
        } else {
            let _ = write!(text, "#{};", u32::from(c));
        }
    }
    text
}

fn graph<'a>(flows: impl Iterator<Item = &'a Flow>, overview: bool) -> String {
    let mut diagram = String::new();
    let mut nodes = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for flow in flows {
        if !supplied(&flow.from) || !supplied(&flow.to) {
            continue;
        }
        let mut node = |name: &'a str| {
            let next = nodes.len();
            *nodes.entry(name).or_insert_with(|| {
                let _ = writeln!(diagram, "    n{next}[\"{}\"]", label(name));
                next
            })
        };
        let from = node(&flow.from);
        let to = node(&flow.to);
        let channel = if overview || !supplied(&flow.channel) {
            ""
        } else {
            &flow.channel
        };
        if !seen.insert((from, to, channel)) {
            continue;
        }
        if channel.is_empty() {
            let _ = writeln!(diagram, "    n{from} --> n{to}");
        } else {
            let _ = writeln!(diagram, "    n{from} -->|\"{}\"| n{to}", label(channel));
        }
    }
    if diagram.is_empty() {
        "No declared flows yet.\n".into()
    } else {
        format!("```mermaid\nflowchart LR\n{diagram}```\n")
    }
}

fn inline(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

pub(super) fn render(
    files: &BTreeMap<String, String>,
    sections: &[Section],
) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    let mut index = String::from("## Threat model index\n\n");
    let page = |name: &str, diagram: &str| -> Result<String> {
        let body = authored(&files[name], name == INDEX)?.trim_end();
        Ok(format!(
            "{body}\n\n{START}\n\n## Visualization\n\n{diagram}\n{END}\n"
        ))
    };
    for s in sections {
        let name = s.source.rsplit('/').next().unwrap();
        let summary = s.fields.get("Summary").map_or("TBD", String::as_str);
        let _ = writeln!(
            index,
            "- [{} {}]({name}) · [Diagram]({name}#visualization) — {}",
            s.id,
            inline(&s.title),
            inline(summary)
        );
        result.insert(name.to_owned(), page(name, &graph(s.flows.iter(), false))?);
    }
    let flows = sections
        .iter()
        .filter(|s| !s.retired())
        .flat_map(|s| s.flows.iter());
    let overview = format!("{}\n{index}", graph(flows, true));
    result.insert(INDEX.to_string(), page(INDEX, &overview)?);
    Ok(result)
}
