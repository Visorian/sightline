//! Map a PR's interface changes and paths to the target branch's threat model.
//! An affected section calls for review. Only failing findings affect the exit code.
use super::{Diff, Group};
use crate::checkout::git_bytes;
use crate::conventions::{blob_at, glob};
use crate::util::{Args, Spec};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

const SPEC: Spec = Spec {
    usage: "usage: sightline impact --repo [<name>=]<checkout> --base <target> [--head HEAD]
                        --threat-model <path> [--conventions <file>] [--checks <file>]
                        [--db|--graph [<name>=]<value> ...] [--json] [--fail-on-new]
  Compare the merge base to head. Read the repository-relative Markdown model from
  the target revision. Each ### <id> <title> section maps Code: and optional Tests:
  lists of backtick-quoted path globs. Changed rule findings also match IDs by ref.
  Prints review evidence. --json includes every affected section and a bounded
  evidence list for a PR reviewer. --fail-on-new uses the same exit codes as diff.",
    options: &[
        "repo",
        "base",
        "head",
        "threat-model",
        "conventions",
        "checks",
        "db",
        "graph",
    ],
    switches: &["json", "fail-on-new"],
    positional: 0,
};

pub fn run(raw: &[String]) -> Result<ExitCode> {
    let Some(a) = Args::parse(raw, &SPEC)? else {
        return Ok(ExitCode::SUCCESS);
    };
    let path = a.req("threat-model")?;
    ensure!(
        !path.split('/').any(|p| matches!(p, "" | "." | "..")),
        "--threat-model must be a repository-relative path"
    );
    super::compare(&a, Some(path))
}

pub(super) fn merge_base(repo: &str, target: &str, head: &str) -> Result<String> {
    let bases = String::from_utf8(
        git_bytes(repo, &["merge-base", "--all", target, head])
            .context("cannot find the merge base, fetch both histories")?,
    )?;
    ensure!(bases.lines().count() == 1, "expected a single merge base");
    Ok(bases.trim().to_owned())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    repo: String,
    base: String,
    merge_base: String,
    head: String,
    threat_model: String,
    model_changed: bool,
    model_sections: BTreeSet<String>,
    state: &'static str,
    evidence: Vec<String>,
    sections: Vec<Section>,
    changes: BTreeMap<&'static str, usize>,
    new_findings: usize,
}

#[derive(Default, Serialize)]
struct Section {
    id: String,
    title: String,
    line: usize,
    code: Vec<String>,
    tests: Vec<String>,
    rules: BTreeSet<String>,
    #[serde(skip)]
    text: String,
}

impl Report {
    pub(super) fn print(&self) {
        println!(
            "{} ({}) {}..{}",
            self.repo, self.state, self.merge_base, self.head
        );
        println!("Model {} at {}", self.threat_model, self.base);
        for line in &self.evidence {
            println!("- {line}");
        }
    }
}

/// A mapping line has one or more backtick-delimited repository globs.
fn patterns(text: &str, line: usize) -> Result<Vec<String>> {
    text.split(',')
        .map(|part| {
            let path = part
                .trim()
                .strip_prefix('`')
                .and_then(|p| p.strip_suffix('`'))
                .filter(|p| !p.contains('`') && !p.split('/').any(|s| matches!(s, "" | "." | "..")))
                .with_context(|| format!("invalid path mapping on line {line}"))?;
            Ok(path.to_string())
        })
        .collect()
}

/// Only actual headings and mappings count. Fenced examples often include both.
fn sections(text: &str) -> Result<Vec<Section>> {
    let mut sections = Vec::new();
    let mut ids = BTreeSet::new();
    let mut current: Option<&mut Section> = None;
    let mut fence = None;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let s = raw.trim();
        if let Some((marker, width)) = fence {
            if s.len() >= width && s.chars().all(|c| c == marker) {
                fence = None;
            }
        } else if s.starts_with("```") || s.starts_with("~~~") {
            let marker = s.chars().next().unwrap();
            fence = Some((marker, s.chars().take_while(|&c| c == marker).count()));
        } else if let Some(heading) = s.strip_prefix("### ") {
            let (id, title) = heading
                .trim()
                .split_once(char::is_whitespace)
                .with_context(|| format!("expected an ID and title on line {line}"))?;
            ensure!(ids.insert(id), "duplicate section {id} on line {line}");
            sections.push(Section {
                id: id.into(),
                title: title.trim().into(),
                line,
                ..Default::default()
            });
            current = sections.last_mut();
        } else if s.starts_with("# ") || s.starts_with("## ") {
            current = None;
        } else if let Some(section) = current.as_deref_mut() {
            if let Some(value) = s.strip_prefix("Code:") {
                ensure!(
                    section.code.is_empty(),
                    "duplicate Code mapping on line {line}"
                );
                section.code = patterns(value, line)?;
            } else if let Some(value) = s.strip_prefix("Tests:") {
                ensure!(
                    section.tests.is_empty(),
                    "duplicate Tests mapping on line {line}"
                );
                section.tests = patterns(value, line)?;
            }
        }
        if let Some(section) = current.as_deref_mut() {
            section.text.push_str(raw);
            section.text.push('\n');
        }
    }
    ensure!(fence.is_none(), "unclosed code fence");
    ensure!(!sections.is_empty(), "no mapped sections");
    if let Some(s) = sections.iter().find(|s| s.code.is_empty()) {
        bail!("missing Code mapping for {}", s.id);
    }
    Ok(sections)
}

// Compare the PR's document edits independently of the trusted target mappings.
// Inserting prose in one section can move all later headings without editing them.
fn edited_sections(repo: &str, path: &str, base: &str, head: &str) -> Result<BTreeSet<String>> {
    let read = |rev: &str| -> Result<BTreeMap<String, String>> {
        let Some((_, text)) = blob_at(repo, rev, path)? else {
            return Ok(BTreeMap::new());
        };
        Ok(sections(&text)?
            .into_iter()
            .map(|s| (s.id, s.text.trim_end().to_owned()))
            .collect())
    };
    let old = read(base)?;
    let new = read(head)?;
    Ok(old
        .keys()
        .chain(new.keys())
        .filter(|id| old.get(*id) != new.get(*id))
        .cloned()
        .collect())
}

// A reviewer accepts at most six lines of 300 JavaScript string units each.
// Preserve whole Unicode scalars and keep filenames from introducing extra lines.
fn bounded(line: &str) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in line.chars() {
        units += c.len_utf16();
        if units > 299 {
            out.push('…');
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

pub(super) fn report(
    repo: &str,
    path: &str,
    target: &str,
    d: &Diff,
    groups: &[Group],
    new_findings: usize,
) -> Result<Report> {
    let merge_base = &d.base.repos[0].revision;
    let head = &d.head.repos[0].revision;
    // A rename affects both paths, including moves out of a mapped directory.
    let bytes = git_bytes(
        repo,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-relative",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=none",
            merge_base,
            head,
            "--",
        ],
    )?;
    let names = std::str::from_utf8(&bytes).context("a changed path is not UTF-8")?;
    let paths: Vec<_> = names.split_terminator('\0').collect();
    let model_changed = paths.contains(&path);
    let mut evidence = Vec::new();
    let model_sections = if model_changed {
        evidence.push(format!(
            "The PR changes {path}. Review it against the target model."
        ));
        edited_sections(repo, path, merge_base, head).unwrap_or_else(|e| {
            evidence.push(format!("Could not compare model sections ({e})."));
            BTreeSet::new()
        })
    } else {
        BTreeSet::new()
    };
    let model = blob_at(repo, target, path)?;
    let mapped = model
        .as_ref()
        .context("model absent on the target")
        .and_then(|(_, text)| sections(text));
    let unknown = mapped.is_err();
    let mut sections = mapped.unwrap_or_else(|e| {
        evidence.push(format!("Mapping unavailable for {path} ({e})."));
        Vec::new()
    });
    let changes: BTreeMap<_, _> = groups
        .iter()
        .filter(|g| !g.items.is_empty())
        .map(|g| (g.key, g.items.len()))
        .collect();
    let mut refs: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for item in groups.iter().flat_map(|g| &g.items) {
        if let Some((rule, Some(reference))) =
            item.finding.as_ref().and_then(|(_, i)| i.rule.as_ref())
        {
            for id in reference.split(',').map(str::trim) {
                refs.entry(id).or_default().insert(rule.clone());
            }
        }
    }
    let matching = |patterns: &[String]| {
        paths
            .iter()
            .filter(|p| patterns.iter().any(|g| glob(g, p)))
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
    };
    let mut outside_target: BTreeSet<_> = model_sections.iter().map(String::as_str).collect();
    for s in &mut sections {
        outside_target.remove(s.id.as_str());
        s.code = matching(&s.code);
        s.tests = matching(&s.tests);
        s.rules = refs.remove(s.id.as_str()).unwrap_or_default();
    }
    for id in outside_target {
        evidence.push(format!(
            "{id} changed in the PR and is absent from the target model."
        ));
    }
    sections.retain(|s| {
        model_sections.contains(&s.id)
            || !s.code.is_empty()
            || !s.tests.is_empty()
            || !s.rules.is_empty()
    });
    let state = if unknown {
        "unknown"
    } else if changes.keys().any(|&k| k != "files") {
        "surface-changed"
    } else if model_changed || !sections.is_empty() || !changes.is_empty() {
        "boundary-touched"
    } else {
        "none"
    };
    if !changes.is_empty() {
        let counts = changes
            .iter()
            .map(|(key, n)| format!("{key} {n}"))
            .collect::<Vec<_>>();
        evidence.push(format!(
            "{} (new failing findings {new_findings}).",
            counts.join(", ")
        ));
    }
    for s in &sections {
        let mut why = Vec::new();
        if model_sections.contains(&s.id) {
            why.push("model text changed".to_owned());
        }
        for (kind, items) in [("code", &s.code), ("test", &s.tests)] {
            if let Some(first) = items.first() {
                why.push(format!("{kind} {first}"));
                if items.len() > 1 {
                    why.push(format!("+{} more", items.len() - 1));
                }
            }
        }
        for rule in &s.rules {
            why.push(format!("rule {rule}"));
        }
        evidence.push(format!(
            "{} ({}:{}) {}. {}",
            s.id,
            path,
            s.line,
            why.join(", "),
            s.title
        ));
    }
    if let Some(c) = groups
        .iter()
        .filter(|g| g.key != "files")
        .flat_map(|g| &g.items)
        .next()
    {
        evidence.push(format!("{} {}", c.change, c.what));
    }
    if evidence.len() > 6 {
        let omitted = evidence.len() - 5;
        evidence.truncate(5);
        evidence.push(format!(
            "{omitted} more evidence lines. See the full impact report."
        ));
    }
    Ok(Report {
        repo: d.base.repos[0].name.clone(),
        base: target.into(),
        merge_base: merge_base.clone(),
        head: head.clone(),
        threat_model: path.into(),
        model_changed,
        model_sections,
        state,
        evidence: evidence.iter().map(|s| bounded(s)).collect(),
        sections,
        changes,
        new_findings,
    })
}
