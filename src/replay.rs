//! `threatmap replay`: run saved query vectors through the production ranker and packers of the
//! current snapshot and report file nDCG@10, packed relevant-file coverage with paired intervals
//! against score order, and latency.
//!
//! With several workspaces, a query whose `scope` names one ranks there, and its paths carry the
//! prefix `<scope>/`. The queries that share a `parent` are packed and scored as one question:
//! their file lists merged round-robin in query order.

use crate::eval::boot;
use crate::flows;
use crate::order::{Aux, Basis, Order, Pick, listed_picker, picker};
use crate::pack::{Format, Packer, Request};
use crate::queries::Query;
use crate::search::{chunk_scores, fuse, markdown_gap, rank_question, rank_scores};
use crate::snapshot::{Snapshot, Vectors, Workspace};
use crate::util::{Args, Spec, read_f32, read_jsonl};
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

/// Sets of change descriptions: ranked and reported, never packed as questions.
const CHANGES: [&str; 2] = ["commit", "change-long"];
/// Hand-written question sets that form the `authored` aggregate; every other set is reported on its own.
const AUTHORED: [&str; 3] = ["architecture", "specific", "operational"];
/// Bootstrap resamples for the paired intervals.
const RESAMPLES: usize = 2000;

/// nDCG@10 of files given by path, best first.
fn ndcg10<'a>(files: impl Iterator<Item = &'a str>, relevant: &HashSet<&str>) -> f64 {
    let dcg: f64 = files
        .take(10)
        .enumerate()
        .filter(|(_, p)| relevant.contains(p))
        .map(|(i, _)| 1.0 / (i as f64 + 2.0).log2())
        // From +0.0: an empty float sum is -0.0, which prints as "-0.000".
        .fold(0.0, |a, x| a + x);
    let idcg: f64 = (0..relevant.len().min(10))
        .map(|i| 1.0 / (i as f64 + 2.0).log2())
        .sum();
    dcg / idcg
}

/// The question a query is packed as: its parent, or itself when it has only a scope; `None`
/// for a plain query.
fn group(q: &Query) -> Option<&str> {
    q.parent
        .as_deref()
        .or_else(|| q.scope.as_ref().map(|_| q.id.as_str()))
}

fn percentile(sorted: &[Duration], p: usize) -> f64 {
    sorted[(sorted.len() - 1) * p / 100].as_secs_f64() * 1000.0
}

fn format_name(f: Format) -> &'static str {
    match f {
        Format::Markdown => "Markdown",
        Format::Json => "JSON",
    }
}

const SPEC: Spec = Spec {
    usage:
        "usage: threatmap replay --db [<name>=]<workspace> [--db ...] --queries <queries.jsonl> --vectors <queries.bin>
  [--budget 2000[,8000...]]  pack budgets
  [--packers score[,edges,edges:<k>...]]  orders compared against score order
  [--list <n>]  packs list up to n further ranked files after their excerpts; also reports the
                fraction of labelled files excerpted or listed
  With a lexical index in the snapshot, also compares dense, lexical and fused file rankings.
  Workspaces are named as `mcp` names them. A query ranks in the workspace its `scope` names,
  with paths prefixed `<scope>/`, else in the first with plain paths. Queries that share a
  `parent` form one question: their file lists merge round-robin in query order into one pack,
  which lists the files that continue that order, scored against the union of their labels, in
  score order only.",
    options: &["db", "queries", "vectors", "budget", "packers", "list"],
    switches: &[],
    positional: 0,
};

/// One pack's outcome: labelled files cited, labelled files cited or listed, of how many,
/// files cited, tokens.
struct Outcome {
    found: usize,
    reached: usize,
    relevant: usize,
    cited: usize,
    tokens: usize,
}

pub fn run(raw: &[String]) -> Result<()> {
    let Some(a) = Args::parse(raw, &SPEC)? else {
        return Ok(());
    };
    let dbs = flows::workspaces(&a.all("db"))?;
    let queries: Vec<Query> = read_jsonl(Path::new(a.req("queries")?))?;
    let budgets: Vec<usize> = a
        .opt("budget")
        .unwrap_or("2000")
        .split(',')
        .map(|b| {
            b.parse()
                .with_context(|| format!("--budget: invalid number {b:?}"))
        })
        .collect::<Result<_>>()?;
    for (i, b) in budgets.iter().enumerate() {
        if budgets[..i].contains(b) {
            bail!("--budget lists {b} twice");
        }
    }
    let mut orders = vec![Order::Score];
    for p in a.opt("packers").unwrap_or("score").split(',') {
        let o = Order::parse(p)?;
        if !orders.contains(&o) {
            orders.push(o);
        }
    }
    let list = a.num("list", 0usize)?;
    // The workspace each query ranks in.
    let mut at = Vec::with_capacity(queries.len());
    for q in &queries {
        at.push(match &q.scope {
            None => 0,
            Some(s) => dbs.iter().position(|(n, _)| n == s).with_context(|| {
                let names: Vec<&str> = dbs.iter().map(|(n, _)| n.as_str()).collect();
                format!(
                    "query {}: scope {s:?} names no workspace; replay has {}",
                    q.id,
                    names.join(", ")
                )
            })?,
        });
    }
    if let Some(o) = orders.iter().find(|o| **o != Order::Score)
        && let Some(q) = queries.iter().find(|q| group(q).is_some())
    {
        bail!(
            "packer {} cannot pack query {}: queries with a scope or parent pack in score order only",
            o.label(),
            q.id
        );
    }

    let t = Instant::now();
    let snap = Workspace::open(&dbs[0].1).open_current()?;
    let v = snap.vectors()?;
    let mut others = Vec::new();
    for (_, dir) in &dbs[1..] {
        let s = Workspace::open(dir).open_current()?;
        let sv = s.vectors()?;
        others.push((s, sv));
    }
    let space = |w: usize| -> (&Snapshot, &Vectors) {
        match w {
            0 => (&snap, &v),
            _ => (&others[w - 1].0, &others[w - 1].1),
        }
    };
    let links = if orders.iter().any(|o| matches!(o, Order::Edges { .. })) {
        Some(snap.graph()?.file_links())
    } else {
        None
    };
    let load = t.elapsed();
    let (dims, qdata) = read_f32(Path::new(a.req("vectors")?), queries.len())?;
    for (w, (name, _)) in dbs.iter().enumerate() {
        let d = space(w).1.dims;
        if dims != d {
            bail!("query dims {dims} != snapshot dims {d} of {name}");
        }
    }
    if let Some(i) = qdata.iter().position(|x| !x.is_finite()) {
        let row = i / dims;
        bail!(
            "query vector row {row} ({}) holds a non-finite value",
            queries[row].id
        );
    }
    let indexed: HashSet<&str> = v.paths.iter().map(String::as_str).collect();
    // Every workspace's paths under its name, for the labels of scoped queries.
    let prefixed: HashSet<String> = if queries.iter().any(|q| q.scope.is_some()) {
        dbs.iter()
            .enumerate()
            .flat_map(|(w, (name, _))| space(w).1.paths.iter().map(move |p| format!("{name}/{p}")))
            .collect()
    } else {
        HashSet::new()
    };
    let mut grouped: HashSet<&str> = HashSet::new();
    let packer = Packer::new()?;
    let formats = [Format::Markdown, Format::Json];

    let mut ndcg: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    // Per packed question: id, set, nDCG@10 if any label is indexed; per (budget, format,
    // order), the outcomes in that question order.
    let mut packed: Vec<(String, String, Option<f64>)> = Vec::new();
    let mut outcomes: BTreeMap<(usize, Format, usize), Vec<Outcome>> = BTreeMap::new();
    // Per set: distinct labelled paths, and those absent from the snapshot.
    let mut labelled: BTreeMap<String, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
    let mut scans = Vec::new();
    // Per set, when the snapshot has a lexical index: nDCG@10 of dense, lexical and fused
    // rankings per query.
    let lexical_on = snap.meta.lexical.is_some();
    let mut ranked: BTreeMap<String, Vec<[f64; 3]>> = BTreeMap::new();
    let (mut lexical_times, mut fuse_times) = (Vec::new(), Vec::new());
    let mut pack_times: BTreeMap<usize, Vec<Duration>> = BTreeMap::new();
    for (qi, q) in queries.iter().enumerate() {
        if let Some(key) = group(q) {
            if !grouped.insert(key) {
                continue;
            }
            let members: Vec<usize> = (qi..queries.len())
                .filter(|&i| group(&queries[i]) == Some(key))
                .collect();
            let labels: BTreeSet<&str> = members
                .iter()
                .flat_map(|&i| &queries[i].relevant)
                .map(String::as_str)
                .collect();
            let relevant: HashSet<&str> = labels
                .iter()
                .copied()
                .filter(|p| indexed.contains(p) || prefixed.contains(*p))
                .collect();
            let change = CHANGES.contains(&q.set.as_str());
            if labels.is_empty() || (relevant.is_empty() && change) {
                continue;
            }
            // Each part's files in its workspace, ranked as a plain query is there, merged
            // round-robin in query order; a path already merged is skipped. Per file:
            // workspace, chunk, cosine, path. The pack states the first part's Markdown gap.
            let mut lists = Vec::new();
            let mut gaps = Vec::new();
            for &i in &members {
                let (w, sv) = (at[i], space(at[i]).1);
                let t = Instant::now();
                let scores = chunk_scores(sv, &qdata[i * dims..(i + 1) * dims]);
                let gap = if change {
                    None
                } else {
                    markdown_gap(sv, &scores)
                };
                let hits = rank_question(sv, &scores, gap);
                scans.push(t.elapsed());
                gaps.push(gap);
                let prefix = queries[i]
                    .scope
                    .as_ref()
                    .map_or_else(String::new, |s| format!("{s}/"));
                lists.push((w, prefix, hits));
            }
            let mut merged: Vec<(usize, usize, f32, String)> = Vec::new();
            let mut seen = HashSet::new();
            let longest = lists.iter().map(|(_, _, h)| h.len()).max().unwrap_or(0);
            for r in 0..longest {
                for (w, prefix, hits) in &lists {
                    if let Some(h) = hits.get(r) {
                        let path = format!("{prefix}{}", space(*w).1.paths[h.chunk]);
                        if seen.insert(path.clone()) {
                            merged.push((*w, h.chunk, h.score, path));
                        }
                    }
                }
            }
            let n = (!relevant.is_empty())
                .then(|| ndcg10(merged.iter().map(|m| m.3.as_str()), &relevant));
            if let Some(n) = n {
                ndcg.entry(q.set.clone()).or_default().push(n);
                if AUTHORED.contains(&q.set.as_str()) {
                    ndcg.entry("authored".into()).or_default().push(n);
                }
            }
            if change {
                continue;
            }
            let mut sets = vec![q.set.clone()];
            if AUTHORED.contains(&q.set.as_str()) {
                sets.push("authored".into());
            }
            for set in sets {
                let (all, missing) = labelled.entry(set).or_default();
                all.extend(&labels);
                missing.extend(labels.iter().filter(|p| !relevant.contains(*p)));
            }
            packed.push((key.to_string(), q.set.clone(), n));
            // One pack of the merged files, each excerpt read from its own workspace. The pack
            // cites the revision of the first part's workspace throughout.
            let mv = Vectors {
                dims: v.dims,
                ids: (0..merged.len() as i64).collect(),
                paths: merged.iter().map(|m| m.3.clone()).collect(),
                lines: merged.iter().map(|m| space(m.0).1.lines[m.1]).collect(),
                truncated: merged.iter().map(|m| space(m.0).1.truncated[m.1]).collect(),
                data: Vec::new(),
            };
            let question: Vec<&str> = members.iter().map(|&i| queries[i].text.as_str()).collect();
            let question = question.join(" ");
            let meta = &space(at[members[0]]).0.meta;
            for &budget in &budgets {
                for format in formats {
                    let req = Request {
                        format,
                        question: &question,
                        budget,
                        change: false,
                        gap: gaps[0],
                        list,
                    };
                    let t = Instant::now();
                    let picks = merged
                        .iter()
                        .enumerate()
                        .map(|(i, m)| Pick {
                            chunk: i,
                            score: m.2,
                            rank: i + 1,
                            basis: Basis::Cosine,
                        })
                        .collect();
                    let mut picks = listed_picker(picks);
                    let out = packer.pack(&req, meta, &mv, picks.as_mut(), |id| {
                        let m = &merged[usize::try_from(id)?];
                        let (s, sv) = space(m.0);
                        s.chunk_text(sv.ids[m.1])
                    })?;
                    pack_times.entry(0).or_default().push(t.elapsed());
                    let cited: HashSet<&str> = out.paths.iter().map(String::as_str).collect();
                    let listed: HashSet<&str> = out.listed.iter().map(String::as_str).collect();
                    outcomes
                        .entry((budget, format, 0))
                        .or_default()
                        .push(Outcome {
                            found: labels.iter().filter(|p| cited.contains(*p)).count(),
                            reached: labels
                                .iter()
                                .filter(|p| cited.contains(*p) || listed.contains(*p))
                                .count(),
                            relevant: labels.len(),
                            cited: out.paths.len(),
                            tokens: packer.tokens(&out.text),
                        });
                }
            }
            continue;
        }
        let labels: BTreeSet<&str> = q.relevant.iter().map(String::as_str).collect();
        let relevant: HashSet<&str> = labels
            .iter()
            .copied()
            .filter(|p| indexed.contains(p))
            .collect();
        let change = CHANGES.contains(&q.set.as_str());
        if labels.is_empty() || (relevant.is_empty() && change) {
            continue;
        }
        let t = Instant::now();
        let scores = chunk_scores(&v, &qdata[qi * dims..(qi + 1) * dims]);
        // Questions are ranked as `ask` ranks them; change descriptions by plain cosine.
        let gap = if change {
            None
        } else {
            markdown_gap(&v, &scores)
        };
        let hits = rank_question(&v, &scores, gap);
        scans.push(t.elapsed());
        let path = |c: usize| v.paths[c].as_str();
        let n =
            (!relevant.is_empty()).then(|| ndcg10(hits.iter().map(|h| path(h.chunk)), &relevant));
        if let Some(n) = n
            && lexical_on
        {
            // `ask --change` ranks every set by plain cosine before fusing.
            let dense = match gap {
                Some(_) => ndcg10(
                    rank_scores(&v, &scores).iter().map(|h| path(h.chunk)),
                    &relevant,
                ),
                None => n,
            };
            let t = Instant::now();
            let lexical = snap.lexical_scores(&q.text, v.ids.len())?;
            lexical_times.push(t.elapsed());
            let matched = rank_scores(&v, &lexical);
            let matched = matched
                .iter()
                .filter(|h| h.score > 0.0)
                .map(|h| path(h.chunk));
            let t = Instant::now();
            let fused = fuse(&v, &scores, &lexical);
            fuse_times.push(t.elapsed());
            let row = [
                dense,
                ndcg10(matched, &relevant),
                ndcg10(fused.iter().map(|h| path(h.chunk)), &relevant),
            ];
            let mut sets = vec![q.set.clone()];
            if AUTHORED.contains(&q.set.as_str()) {
                sets.push("authored".into());
            }
            for s in sets {
                ranked.entry(s).or_default().push(row);
            }
        }
        if let Some(n) = n {
            ndcg.entry(q.set.clone()).or_default().push(n);
            if AUTHORED.contains(&q.set.as_str()) {
                ndcg.entry("authored".into()).or_default().push(n);
            }
        }
        if change {
            continue;
        }
        let mut sets = vec![q.set.clone()];
        if AUTHORED.contains(&q.set.as_str()) {
            sets.push("authored".into());
        }
        for set in sets {
            let (all, missing) = labelled.entry(set).or_default();
            all.extend(&labels);
            missing.extend(labels.iter().filter(|p| !relevant.contains(*p)));
        }
        packed.push((q.id.clone(), q.set.clone(), n));
        for (oi, &order) in orders.iter().enumerate() {
            for &budget in &budgets {
                for format in formats {
                    let req = Request {
                        format,
                        question: &q.text,
                        budget,
                        change: false,
                        gap,
                        list,
                    };
                    let t = Instant::now();
                    let aux = Aux {
                        links: links.as_ref(),
                    };
                    let mut picks = picker(order, &v, hits.clone(), aux)?;
                    let out = packer.pack(&req, &snap.meta, &v, picks.as_mut(), |id| {
                        snap.chunk_text(id)
                    })?;
                    pack_times.entry(oi).or_default().push(t.elapsed());
                    // Every labelled path counts, indexed or not.
                    let cited: HashSet<&str> = out.paths.iter().map(String::as_str).collect();
                    let listed: HashSet<&str> = out.listed.iter().map(String::as_str).collect();
                    outcomes
                        .entry((budget, format, oi))
                        .or_default()
                        .push(Outcome {
                            found: labels.iter().filter(|p| cited.contains(*p)).count(),
                            reached: labels
                                .iter()
                                .filter(|p| cited.contains(*p) || listed.contains(*p))
                                .count(),
                            relevant: labels.len(),
                            cited: out.paths.len(),
                            tokens: packer.tokens(&out.text),
                        });
                }
            }
        }
    }
    if scans.is_empty() {
        bail!("no query has a relevant file in this snapshot");
    }
    scans.sort();
    let mean = |xs: &[f64]| xs.iter().sum::<f64>() / xs.len() as f64;

    let mut md = String::new();
    if others.is_empty() {
        write!(
            md,
            "Snapshot {} at {}: {} chunks, {} dims, loaded in {:.0} ms.\n\n",
            snap.name,
            snap.meta.revision,
            v.ids.len(),
            v.dims,
            load.as_secs_f64() * 1000.0
        )?;
    } else {
        for (w, (name, _)) in dbs.iter().enumerate() {
            let (s, sv) = space(w);
            writeln!(
                md,
                "Workspace {name}: snapshot {} at {}, {} chunks, {} dims.",
                s.name,
                s.meta.revision,
                sv.ids.len(),
                sv.dims
            )?;
        }
        writeln!(md, "Loaded in {:.0} ms.\n", load.as_secs_f64() * 1000.0)?;
    }
    md.push_str("| set | queries | file nDCG@10 |\n|---|---:|---:|\n");
    for (set, xs) in &ndcg {
        writeln!(md, "| {set} | {} | {:.3} |", xs.len(), mean(xs))?;
    }
    writeln!(
        md,
        "\nExact scan over {} queries: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms.",
        scans.len(),
        percentile(&scans, 50),
        percentile(&scans, 95),
        percentile(&scans, 100),
    )?;
    // Only queries with an indexed label are ranked; there may be none.
    if !ranked.is_empty() {
        writeln!(
            md,
            "\nChange-description ranking (`ask --change`): file nDCG@10 of the dense ranking, \
             the lexical ranking (files with a matching word) and their reciprocal rank fusion, \
             with the fusion's paired delta against dense and its {RESAMPLES}-resample 95% \
             interval.\n\n| set | queries | dense | lexical | fusion | fusion − dense | 95% interval |\n|---|---:|---:|---:|---:|---:|---|"
        )?;
        for (gi, (set, rows)) in ranked.iter().enumerate() {
            let col = |k: usize| rows.iter().map(|r| r[k]).collect::<Vec<f64>>();
            let d: Vec<f64> = rows.iter().map(|r| r[2] - r[0]).collect();
            let (m, lo, hi) = boot(&d, RESAMPLES, 0x5eed ^ gi as u64);
            writeln!(
                md,
                "| {set} | {} | {:.4} | {:.4} | {:.4} | {m:+.4} | {lo:+.3} to {hi:+.3} |",
                rows.len(),
                mean(&col(0)),
                mean(&col(1)),
                mean(&col(2)),
            )?;
        }
        lexical_times.sort();
        fuse_times.sort();
        writeln!(
            md,
            "\nLexical scoring: p50 {:.1} ms, p95 {:.1} ms. Fusion: p50 {:.1} ms, p95 {:.1} ms.",
            percentile(&lexical_times, 50),
            percentile(&lexical_times, 95),
            percentile(&fuse_times, 50),
            percentile(&fuse_times, 95),
        )?;
    }
    // Packs are built only for questions; a replay of change descriptions alone has none.
    if packed.is_empty() {
        print!("{md}");
        return Ok(());
    }

    // Groups: every question set, and the authored aggregate.
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, (_, set, _)) in packed.iter().enumerate() {
        groups.entry(set.clone()).or_default().push(i);
        if AUTHORED.contains(&set.as_str()) {
            groups.entry("authored".into()).or_default().push(i);
        }
    }
    md.push_str(
        "\nLabelled paths per set, and those absent from this snapshot, which no pack can \
         cite:\n\n| set | labelled paths | absent | absent paths |\n|---|---:|---:|---|\n",
    );
    for (set, (all, missing)) in &labelled {
        let list: Vec<&str> = missing.iter().copied().collect();
        writeln!(
            md,
            "| {set} | {} | {} | {} |",
            all.len(),
            missing.len(),
            list.join(", ")
        )?;
    }
    writeln!(
        md,
        "\nPacked relevant-file coverage: the mean fraction of each question's distinct \
         labelled paths that its pack includes; absent paths count as missed. Deltas are paired against score order with {RESAMPLES}-resample bootstrap \
         95% intervals.\n\n| budget | set | questions | format | packer | coverage | delta vs score | 95% interval |\n|---:|---|---:|---|---|---:|---:|---|"
    )?;
    for &budget in &budgets {
        for (gi, (set, members)) in groups.iter().enumerate() {
            for format in formats {
                let cov = |oi: usize| -> Vec<f64> {
                    let o = &outcomes[&(budget, format, oi)];
                    members
                        .iter()
                        .map(|&i| o[i].found as f64 / o[i].relevant as f64)
                        .collect()
                };
                let base = cov(0);
                for (oi, order) in orders.iter().enumerate() {
                    let c = cov(oi);
                    let (delta, interval) = if oi == 0 {
                        ("".to_string(), "".to_string())
                    } else {
                        let d: Vec<f64> = c.iter().zip(&base).map(|(x, y)| x - y).collect();
                        let seed = (budget as u64) << 16 | (gi as u64) << 8 | oi as u64;
                        let (m, lo, hi) = boot(&d, RESAMPLES, seed);
                        (format!("{m:+.3}"), format!("{lo:+.3} to {hi:+.3}"))
                    };
                    writeln!(
                        md,
                        "| {budget} | {set} | {} | {} | {} | {:.3} | {delta} | {interval} |",
                        members.len(),
                        format_name(format),
                        order.label(),
                        mean(&c)
                    )?;
                }
            }
        }
    }

    if list > 0 {
        writeln!(
            md,
            "\nWith up to {list} further ranked files listed after the excerpts: the mean number \
             of excerpts per pack, and the mean fraction of each question's distinct labelled \
             paths that its pack excerpts or lists.\n\n| budget | set | questions | format | packer | excerpts | excerpted or listed |\n|---:|---|---:|---|---|---:|---:|"
        )?;
        for &budget in &budgets {
            for (set, members) in &groups {
                for format in formats {
                    for (oi, order) in orders.iter().enumerate() {
                        let o = &outcomes[&(budget, format, oi)];
                        let excerpts: Vec<f64> =
                            members.iter().map(|&i| o[i].cited as f64).collect();
                        let reached: Vec<f64> = members
                            .iter()
                            .map(|&i| o[i].reached as f64 / o[i].relevant as f64)
                            .collect();
                        writeln!(
                            md,
                            "| {budget} | {set} | {} | {} | {} | {:.2} | {:.3} |",
                            members.len(),
                            format_name(format),
                            order.label(),
                            mean(&excerpts),
                            mean(&reached)
                        )?;
                    }
                }
            }
        }
    }

    md.push_str(
        "\n| budget | format | largest pack, tokens | packs over budget |\n|---:|---|---:|---:|\n",
    );
    for &budget in &budgets {
        for format in formats {
            let all = (0..orders.len()).flat_map(|oi| &outcomes[&(budget, format, oi)]);
            let largest = all.clone().map(|o| o.tokens).max().unwrap_or(0);
            let over = all.filter(|o| o.tokens > budget).count();
            writeln!(
                md,
                "| {budget} | {} | {largest} | {over} |",
                format_name(format)
            )?;
        }
    }
    md.push('\n');
    for (oi, order) in orders.iter().enumerate() {
        let t = pack_times.get_mut(&oi).context("no packs")?;
        t.sort();
        writeln!(
            md,
            "Ordering and packing with {}: p50 {:.1} ms, p95 {:.1} ms.",
            order.label(),
            percentile(t, 50),
            percentile(t, 95)
        )?;
    }

    // Per question, JSON packs: labelled files cited, of labelled, of files cited, tokens.
    md.push_str("\n| question | nDCG@10 |");
    for &budget in &budgets {
        for order in &orders {
            write!(md, " {} @ {budget} |", order.label())?;
        }
    }
    md.push_str("\n|---|---:|");
    md.push_str(&"---|".repeat(budgets.len() * orders.len()));
    md.push('\n');
    for (i, (id, _, n)) in packed.iter().enumerate() {
        match n {
            Some(n) => write!(md, "| {id} | {n:.3} |")?,
            None => write!(md, "| {id} | n/a |")?,
        }
        for &budget in &budgets {
            for oi in 0..orders.len() {
                let o = &outcomes[&(budget, Format::Json, oi)][i];
                write!(
                    md,
                    " {}/{} of {} files, {} tokens |",
                    o.found, o.relevant, o.cited, o.tokens
                )?;
            }
        }
        md.push('\n');
    }
    print!("{md}");
    Ok(())
}
