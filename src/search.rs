//! Exact cosine ranking: every chunk is scored, each file takes its best chunk.

use crate::eval::{dot, normalise};
use crate::snapshot::Vectors;
use std::cmp::Ordering;
use std::collections::HashMap;

/// A ranked file with the position (in `Vectors`) of its best chunk.
#[derive(Clone, Copy, Debug)]
pub struct FileHit {
    pub chunk: usize,
    pub score: f32,
}

/// Cosine of every chunk with `query`, in chunk order.
pub fn chunk_scores(v: &Vectors, query: &[f32]) -> Vec<f32> {
    let mut q = query.to_vec();
    normalise(&mut q, v.dims);
    v.data
        .chunks_exact(v.dims)
        .map(|row| dot(&q, row))
        .collect()
}

/// Files by best chunk score, highest first, from the cosine of every chunk. Ties go to the
/// smaller path, and within a file to the chunk that starts on the earlier line, so the order
/// never depends on scan order.
pub fn rank_scores(v: &Vectors, scores: &[f32]) -> Vec<FileHit> {
    let mut best: HashMap<&str, FileHit> = HashMap::new();
    for (i, &score) in scores.iter().enumerate() {
        let hit = FileHit { chunk: i, score };
        best.entry(v.paths[i].as_str())
            .and_modify(|b| {
                let better = hit
                    .score
                    .total_cmp(&b.score)
                    .then_with(|| v.lines[b.chunk].0.cmp(&v.lines[hit.chunk].0));
                if better == Ordering::Greater {
                    *b = hit;
                }
            })
            .or_insert(hit);
    }
    let mut hits: Vec<FileHit> = best.into_values().collect();
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| v.paths[a.chunk].cmp(&v.paths[b.chunk]))
    });
    hits
}

/// Whether `path` is Markdown, whose chunks a question's ranking adjusts.
fn is_markdown(path: &str) -> bool {
    path.ends_with(".md")
}

/// Whether a question's ranking adjusts Markdown chunks: the snapshot holds at least two
/// Markdown chunks and other chunks.
pub fn adjusts_markdown(v: &Vectors) -> bool {
    let markdown = v.paths.iter().filter(|p| is_markdown(p)).count();
    markdown >= 2 && markdown < v.paths.len()
}

/// Sums and counts of the scores of the other chunks (index 0) and the Markdown chunks (1).
fn kind_sums(v: &Vectors, scores: &[f32]) -> ([f64; 2], [usize; 2]) {
    let (mut sums, mut counts) = ([0f64; 2], [0usize; 2]);
    for (path, &score) in v.paths.iter().zip(scores) {
        let k = usize::from(is_markdown(path));
        sums[k] += f64::from(score);
        counts[k] += 1;
    }
    (sums, counts)
}

/// A question's Markdown gap: the mean cosine of the snapshot's Markdown chunks minus the mean
/// cosine of its other chunks; `None` with fewer than two Markdown chunks or no other chunk.
/// Questions pull documentation above code whatever their topic, and this measures by how much
/// for each one. It is the mean of the per-chunk gaps `rank_question` subtracts.
pub fn markdown_gap(v: &Vectors, scores: &[f32]) -> Option<f32> {
    let (sums, counts) = kind_sums(v, scores);
    if counts[1] < 2 || counts[0] == 0 {
        return None;
    }
    Some((sums[1] / counts[1] as f64 - sums[0] / counts[0] as f64) as f32)
}

/// Files for a question, as `rank_scores` orders them, after each Markdown chunk loses its own
/// gap when `gap` is set: the mean cosine of the other Markdown chunks minus the mean cosine of
/// the non-Markdown chunks. Leaving the chunk out of its own gap keeps a chunk that matches the
/// question from raising the gap it pays, which matters most with few Markdown chunks. Each hit
/// keeps its chunk's raw cosine.
pub fn rank_question(v: &Vectors, scores: &[f32], gap: Option<f32>) -> Vec<FileHit> {
    if gap.is_none() {
        return rank_scores(v, scores);
    }
    let (sums, counts) = kind_sums(v, scores);
    let others = sums[0] / counts[0] as f64;
    let rest = (counts[1] - 1) as f64;
    let adjusted: Vec<f32> = v
        .paths
        .iter()
        .zip(scores)
        .map(|(p, &s)| {
            if is_markdown(p) {
                let own = (sums[1] - f64::from(s)) / rest - others;
                (f64::from(s) - own) as f32
            } else {
                s
            }
        })
        .collect();
    let mut hits = rank_scores(v, &adjusted);
    for h in &mut hits {
        h.score = scores[h.chunk];
    }
    hits
}

/// Reciprocal rank fusion constant, as in the benchmark.
pub const RRF_K: f64 = 60.0;

/// A file ranked by reciprocal rank fusion of its dense and lexical file ranks.
#[derive(Clone, Copy, Debug)]
pub struct Fused {
    /// The chunk to excerpt: the file's best window in whichever list ranks the file higher,
    /// the dense list on a tie.
    pub chunk: usize,
    pub score: f64,
    /// 1-based rank among files by best chunk cosine.
    pub dense: usize,
    /// 1-based rank among files with a lexical match by best chunk BM25; `None` without one.
    pub lexical: Option<usize>,
}

/// Files by `1 / (k + dense rank) + 1 / (k + lexical rank)`, highest first; a file no query
/// term matches gets no lexical share. Ties go to the smaller path.
pub fn fuse(v: &Vectors, dense: &[f32], lexical: &[f32]) -> Vec<Fused> {
    let share = |rank: usize| 1.0 / (RRF_K + rank as f64);
    let mut files: HashMap<&str, Fused> = rank_scores(v, dense)
        .into_iter()
        .enumerate()
        .map(|(i, h)| {
            let f = Fused {
                chunk: h.chunk,
                score: share(i + 1),
                dense: i + 1,
                lexical: None,
            };
            (v.paths[h.chunk].as_str(), f)
        })
        .collect();
    let matched = rank_scores(v, lexical)
        .into_iter()
        .filter(|h| h.score > 0.0);
    for (i, h) in matched.enumerate() {
        if let Some(f) = files.get_mut(v.paths[h.chunk].as_str()) {
            f.score += share(i + 1);
            f.lexical = Some(i + 1);
            if i + 1 < f.dense {
                f.chunk = h.chunk;
            }
        }
    }
    let mut out: Vec<Fused> = files.into_values().collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| v.paths[a.chunk].cmp(&v.paths[b.chunk]))
    });
    out
}
