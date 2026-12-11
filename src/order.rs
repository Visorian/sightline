//! The order in which files are offered to the packer.
//!
//! Every packer draws from the same dense candidates, the files ranked by their best chunk
//! (for a question, after its Markdown gap is subtracted from Markdown chunks):
//!
//! - `score`: files in that rank order (the default).
//! - `edges`: one-hop expansion along the interface graph. Files come in score order; after
//!   the packer accepts one, up to `k` (default 2) files an interface edge links it to that the
//!   ranking also holds, best ranked first and not offered yet, are offered next. Files offered
//!   that way are not expanded in turn.
//!
//! A change description is offered in fused order instead (`fused_picker`): files by reciprocal
//! rank fusion of their dense rank and their lexical rank.

use crate::graph::FileLinks;
use crate::search::{FileHit, Fused};
use crate::snapshot::Vectors;
use anyhow::{Result, bail};
use std::collections::{HashMap, VecDeque};

/// Linked files `edges` offers after each accepted file.
pub const EDGE_NEIGHBOURS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Score,
    Edges { per: usize },
}

impl Order {
    /// `score`, `edges` or `edges:<k>` with k at least 1.
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "score" => Self::Score,
            "edges" => Self::Edges {
                per: EDGE_NEIGHBOURS,
            },
            _ => match s.strip_prefix("edges:").map(str::parse::<usize>) {
                Some(Ok(per)) if per >= 1 => Self::Edges { per },
                _ => bail!("unknown packer {s:?}; use score, edges or edges:<k>"),
            },
        })
    }

    /// Short name, as `parse` accepts it.
    pub fn label(&self) -> String {
        match self {
            Self::Score => "score".into(),
            Self::Edges { per } => format!("edges:{per}"),
        }
    }
}

/// What a file's place in the order rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// The cosine of its best window.
    Cosine,
    /// Reciprocal rank fusion of its 1-based file ranks by best window cosine and, when a word
    /// matches, by best window BM25.
    Fused {
        dense: usize,
        lexical: Option<usize>,
    },
}

/// A file offered to the packer: the chunk to excerpt, its score (the cosine, or the fused
/// score), the file's 1-based rank among `Picker::files`, and what that rank rests on.
#[derive(Clone, Copy, Debug)]
pub struct Pick {
    pub chunk: usize,
    pub score: f32,
    pub rank: usize,
    pub basis: Basis,
}

/// Offers files one at a time and learns which offers entered the pack.
pub trait Picker {
    /// Files ranked by best chunk, which every rank refers to.
    fn files(&self) -> usize;
    /// The next file to try, or `None` when there is none.
    fn next(&mut self) -> Option<Pick>;
    /// The packer included `pick` (whole or trimmed).
    fn accepted(&mut self, pick: &Pick);
    /// The chunk that cites the file at 1-based `rank`, or `None` past the last file.
    fn ranked(&self, rank: usize) -> Option<usize>;
    /// Why `pick` comes where it does when its rank alone does not say: the file it was
    /// offered after and the interface edge between them.
    fn linked(&self, _pick: &Pick) -> Option<String> {
        None
    }
}

/// A fixed order: picks in rank order.
struct Fixed {
    picks: Vec<Pick>,
    /// The next pick to offer.
    cursor: usize,
}

impl Picker for Fixed {
    fn files(&self) -> usize {
        self.picks.len()
    }
    fn next(&mut self) -> Option<Pick> {
        let pick = self.picks.get(self.cursor).copied();
        self.cursor += 1;
        pick
    }
    fn accepted(&mut self, _: &Pick) {}
    fn ranked(&self, rank: usize) -> Option<usize> {
        Some(self.picks.get(rank.checked_sub(1)?)?.chunk)
    }
}

/// Score order with one-hop expansion along interface edges.
struct Edges<'a> {
    v: &'a Vectors,
    hits: Vec<FileHit>,
    links: &'a FileLinks,
    per: usize,
    /// Hit index by path.
    at: HashMap<&'a str, usize>,
    /// Hits offered or queued.
    taken: Vec<bool>,
    /// Linked hits to offer before the next file in score order.
    queue: VecDeque<usize>,
    /// The next hit in score order to look at.
    cursor: usize,
    /// The last hit offered in score order, whose acceptance expands it.
    seed: Option<usize>,
    /// Queued hits: the seed's hit index and the edge linking them.
    via: HashMap<usize, (usize, String)>,
}

impl Picker for Edges<'_> {
    fn files(&self) -> usize {
        self.hits.len()
    }
    fn next(&mut self) -> Option<Pick> {
        let i = match self.queue.pop_front() {
            Some(i) => {
                self.seed = None;
                i
            }
            None => {
                while self.cursor < self.hits.len() && self.taken[self.cursor] {
                    self.cursor += 1;
                }
                let i = self.cursor;
                if i >= self.hits.len() {
                    return None;
                }
                self.taken[i] = true;
                self.seed = Some(i);
                i
            }
        };
        Some(Pick {
            chunk: self.hits[i].chunk,
            score: self.hits[i].score,
            rank: i + 1,
            basis: Basis::Cosine,
        })
    }
    fn accepted(&mut self, pick: &Pick) {
        let i = pick.rank - 1;
        if self.seed != Some(i) {
            return;
        }
        let Some(linked) = self.links.get(&self.v.paths[self.hits[i].chunk]) else {
            return;
        };
        let mut next: Vec<(usize, &String)> = linked
            .iter()
            .filter_map(|(p, edge)| Some((self.at.get(p.as_str()).copied()?, edge)))
            .filter(|&(j, _)| !self.taken[j])
            .collect();
        next.sort_unstable();
        for (j, edge) in next.into_iter().take(self.per) {
            self.taken[j] = true;
            self.queue.push_back(j);
            self.via.insert(j, (i, edge.clone()));
        }
    }
    fn ranked(&self, rank: usize) -> Option<usize> {
        Some(self.hits.get(rank.checked_sub(1)?)?.chunk)
    }
    fn linked(&self, pick: &Pick) -> Option<String> {
        let (seed, edge) = self.via.get(&(pick.rank - 1))?;
        Some(format!(
            "offered right after the file ranked {} along an interface edge ({edge})",
            seed + 1
        ))
    }
}

/// Files in fused order, for change descriptions.
pub fn fused_picker(hits: &[Fused]) -> Box<dyn Picker> {
    let picks: Vec<Pick> = hits
        .iter()
        .enumerate()
        .map(|(i, h)| Pick {
            chunk: h.chunk,
            score: h.score as f32,
            rank: i + 1,
            basis: Basis::Fused {
                dense: h.dense,
                lexical: h.lexical,
            },
        })
        .collect();
    Box::new(Fixed { picks, cursor: 0 })
}

/// Files in the order given, ranked by their place in it.
pub fn listed_picker(picks: Vec<Pick>) -> Box<dyn Picker> {
    Box::new(Fixed { picks, cursor: 0 })
}

/// What some orders need besides the ranking: file links for edge expansion.
#[derive(Clone, Copy, Default)]
pub struct Aux<'a> {
    pub links: Option<&'a FileLinks>,
}

/// The picker for `order` over `hits`, files ranked by their best chunk.
pub fn picker<'a>(
    order: Order,
    v: &'a Vectors,
    hits: Vec<FileHit>,
    aux: Aux<'a>,
) -> Result<Box<dyn Picker + 'a>> {
    let files = hits.len();
    Ok(match order {
        Order::Score => {
            let picks: Vec<Pick> = hits
                .iter()
                .enumerate()
                .map(|(i, h)| Pick {
                    chunk: h.chunk,
                    score: h.score,
                    rank: i + 1,
                    basis: Basis::Cosine,
                })
                .collect();
            Box::new(Fixed { picks, cursor: 0 })
        }
        Order::Edges { per } => {
            let Some(links) = aux.links else {
                bail!("edge expansion needs the snapshot's interface graph");
            };
            let at = hits
                .iter()
                .enumerate()
                .map(|(i, h)| (v.paths[h.chunk].as_str(), i))
                .collect();
            Box::new(Edges {
                v,
                taken: vec![false; files],
                hits,
                links,
                per,
                at,
                queue: VecDeque::new(),
                cursor: 0,
                seed: None,
                via: HashMap::new(),
            })
        }
    })
}
