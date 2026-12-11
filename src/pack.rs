//! Context packs: one cited excerpt per file, in the order a picker offers files, fitted to a
//! `cl100k_base` budget counted over the complete rendered output. Every picker renders the same
//! way, so packers differ only in which excerpts they include. A pack can also list further
//! ranked files after its excerpts, each as the path and lines of its best window.

use crate::order::{Basis, Pick, Picker};
use crate::snapshot::{Meta, Vectors};
use anyhow::{Result, bail};
use serde::Serialize;
use std::collections::HashSet;
use tiktoken_rs::CoreBPE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Format {
    Markdown,
    Json,
}

#[derive(Serialize)]
pub struct Excerpt {
    pub rank: usize,
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub commit: String,
    pub score: f64,
    pub reason: String,
    pub text: String,
}

/// A file listed after the excerpts: the path and lines of its best window.
#[derive(Serialize)]
struct Listed<'a> {
    path: &'a str,
    start_line: usize,
    end_line: usize,
}

/// What the caller asked for. A change description is ranked by fusing dense and lexical
/// file ranks, a question by cosine with its Markdown gap (`search::markdown_gap`) taken off
/// Markdown windows; the pack says so. `list` reserves room for up to that many further files.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub format: Format,
    pub question: &'a str,
    pub budget: usize,
    pub change: bool,
    /// A question's Markdown gap, `None` when its ranking adjusts nothing.
    pub gap: Option<f32>,
    pub list: usize,
}

/// A rendered pack, the paths of the excerpts it includes, in pack order, and the paths it
/// lists after them, in rank order.
pub struct Packed {
    pub text: String,
    pub paths: Vec<String>,
    pub listed: Vec<String>,
}

pub struct Packer {
    bpe: CoreBPE,
}

#[derive(Serialize)]
struct JsonHead<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    change: Option<&'a str>,
    revision: &'a str,
    model: &'a str,
    dims: usize,
    ranking: &'a str,
    tokenizer: &'static str,
    budget: usize,
}

/// How a change description's files are ranked.
pub const FUSED_RANKING: &str =
    "reciprocal rank fusion (k=60) of file ranks by best window cosine and best window BM25";

/// How a question's files are ranked when no Markdown gap is taken off.
pub const COSINE_RANKING: &str = "best window cosine";

/// How a question's files are ranked with Markdown gap `gap` taken off Markdown windows. The
/// adjustment always prints as a sign, one digit and four decimals, so the header costs the
/// same tokens whatever the gap.
pub fn question_ranking(gap: Option<f32>) -> String {
    match gap {
        None => COSINE_RANKING.into(),
        Some(g) => format!(
            "{COSINE_RANKING} after adding {:+.4} on average to Markdown windows, each the mean \
             cosine of the non-Markdown windows minus that of the other Markdown windows",
            -g
        ),
    }
}

/// A fence longer than any backtick run inside `text`.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

fn head(req: &Request, meta: &Meta) -> Result<String> {
    let (question, budget) = (req.question, req.budget);
    let (kind, ranking) = if req.change {
        ("Change", FUSED_RANKING.to_string())
    } else {
        ("Question", question_ranking(req.gap))
    };
    Ok(match req.format {
        Format::Markdown => format!(
            "# Context pack\n\n{kind}: {question}\nRevision: {}\nEmbedding: {}, {} dims, exact cosine\nRanking: {ranking}\nBudget: {budget} cl100k_base tokens\n",
            meta.revision, meta.model, meta.dims
        ),
        Format::Json => {
            let mut s = serde_json::to_string(&JsonHead {
                question: (!req.change).then_some(question),
                change: req.change.then_some(question),
                revision: &meta.revision,
                model: &meta.model,
                dims: meta.dims,
                ranking: &ranking,
                tokenizer: "cl100k_base",
                budget,
            })?;
            s.pop(); // reopen the object to append the excerpt list
            s.push_str(",\"excerpts\":[");
            s
        }
    })
}

/// A pick's score as printed: four decimals of a cosine, six of a fused score.
pub fn score_text(pick: &Pick) -> String {
    match pick.basis {
        Basis::Cosine => format!("{:.4}", pick.score),
        Basis::Fused { .. } => format!("{:.6}", pick.score),
    }
}

fn foot(format: Format) -> &'static str {
    match format {
        Format::Markdown => "",
        Format::Json => "]}\n",
    }
}

/// What follows the last excerpt: the listed files, if any, and the foot.
fn tail(format: Format, listed: &[Listed]) -> Result<String> {
    if listed.is_empty() {
        return Ok(foot(format).to_string());
    }
    Ok(match format {
        Format::Markdown => {
            let mut s = "\n## Further ranked files\n\n".to_string();
            for l in listed {
                s.push_str(&format!("- {}:{}-{}\n", l.path, l.start_line, l.end_line));
            }
            s
        }
        Format::Json => format!("],\"listed\":{}}}\n", serde_json::to_string(listed)?),
    })
}

fn entry(format: Format, e: &Excerpt, first: bool) -> Result<String> {
    Ok(match format {
        Format::Markdown => {
            let f = fence(&e.text);
            let lang = e.path.rsplit_once('.').map_or("", |(_, x)| x);
            format!(
                "\n## {}. {}:{}-{} @ {}\n\n{}\n\n{f}{lang}\n{}\n{f}\n",
                e.rank, e.path, e.start_line, e.end_line, e.commit, e.reason, e.text
            )
        }
        Format::Json => {
            let s = serde_json::to_string(e)?;
            if first { s } else { format!(",{s}") }
        }
    })
}

impl Packer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            bpe: tiktoken_rs::cl100k_base()?,
        })
    }

    /// Tokens of `s` as plain text: special-token literals such as `<|endoftext|>` in a question
    /// or excerpt are ordinary text in a pack, and a model reading the pack sees them that way.
    pub fn tokens(&self, s: &str) -> usize {
        self.bpe.encode_ordinary(s).len()
    }

    /// Tokens of the pack without excerpts; an error when the budget cannot hold them. Callers
    /// check this before ranking, so a hopeless request never reaches the embedding provider.
    pub fn check_budget(&self, req: &Request, meta: &Meta) -> Result<usize> {
        let used = self.tokens(&format!("{}{}", head(req, meta)?, foot(req.format)));
        if used > req.budget {
            bail!(
                "budget {} is below the {used} tokens the pack header needs",
                req.budget
            );
        }
        Ok(used)
    }

    /// Renders the excerpt of each file `picker` offers until `budget` is spent, telling the
    /// picker which offers entered the pack. The excerpt that would overflow is cut to its
    /// longest fitting line prefix, and packing stops there. A file whose first line alone does
    /// not fit is skipped in favour of the next offer.
    /// With `list`, the room the first `list` ranked files take as a list is reserved before
    /// any excerpt. After the excerpts, the files not excerpted are listed in rank order, as
    /// many of the first `list` as the budget holds.
    /// `text_of` returns the stored text of a chunk by its snapshot id.
    pub fn pack(
        &self,
        req: &Request,
        meta: &Meta,
        v: &Vectors,
        picker: &mut dyn Picker,
        mut text_of: impl FnMut(i64) -> Result<String>,
    ) -> Result<Packed> {
        let format = req.format;
        let head = head(req, meta)?;
        let foot = foot(format);
        let listed = |c: usize| Listed {
            path: &v.paths[c],
            start_line: v.lines[c].0,
            end_line: v.lines[c].1,
        };
        // How many of `entries` the list after `body` holds within the budget: a binary search
        // over the count, since a longer list never costs fewer tokens. Only a count whose
        // rendered pack was priced within the budget is returned.
        let fit = |body: &str, entries: &[Listed]| -> Result<usize> {
            let (mut lo, mut hi) = (0, entries.len());
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                if self.tokens(&format!("{head}{body}{}", tail(format, &entries[..mid])?))
                    <= req.budget
                {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            Ok(lo)
        };
        let first: Vec<Listed> = (1..)
            .map_while(|r| picker.ranked(r))
            .take(req.list)
            .map(listed)
            .collect();
        let k = fit("", &first)?;
        let reserve = (self.tokens(&format!("{head}{}", tail(format, &first[..k])?)))
            .saturating_sub(self.tokens(&format!("{head}{foot}")));
        let budget = req.budget - reserve;
        // Every decision prices the pack as it would be printed, so a candidate that fits is
        // never refused over token merges at entry boundaries.
        let total = |body: &str, extra: &str| self.tokens(&format!("{head}{body}{extra}{foot}"));
        let mut used = self.check_budget(req, meta)?;
        let files = picker.files();
        let reason = |pick: &Pick, score: &str| {
            let rank = pick.rank;
            match pick.basis {
                Basis::Cosine => format!(
                    "Window cosine {score}; its file ranks {rank} of {files} by best window."
                ),
                Basis::Fused { dense, lexical } => {
                    let (lexical, window) = match lexical {
                        Some(l) if l < dense => (format!("{l} by BM25"), "BM25"),
                        Some(l) => (format!("{l} by BM25"), "cosine"),
                        None => ("no BM25 match".to_string(), "cosine"),
                    };
                    format!(
                        "Fused score {score} from file ranks {dense} by cosine and {lexical}; \
                         its file ranks {rank} of {files} fused. The window is its file's best \
                         by {window}."
                    )
                }
            }
        };
        // What an entry costs without its text; no entry of the same basis costs less than this
        // with an empty path.
        let shell = |path: &str, pick: &Pick, score: &str| {
            entry(
                format,
                &Excerpt {
                    rank: pick.rank,
                    path: path.to_string(),
                    start_line: 1,
                    end_line: 1,
                    commit: meta.revision.clone(),
                    score: 0.0,
                    reason: reason(pick, score),
                    text: String::new(),
                },
                true,
            )
        };
        // Every entry of this request rests on the same basis; the cheapest reasons it can give:
        // no BM25 match, or a BM25 rank with either window.
        let bases: &[Basis] = if req.change {
            &[
                Basis::Fused {
                    dense: 1,
                    lexical: None,
                },
                Basis::Fused {
                    dense: 1,
                    lexical: Some(1),
                },
                Basis::Fused {
                    dense: 2,
                    lexical: Some(1),
                },
            ]
        } else {
            &[Basis::Cosine]
        };
        let mut floor = usize::MAX;
        for &basis in bases {
            let p = Pick {
                chunk: 0,
                score: 0.0,
                rank: 1,
                basis,
            };
            floor = floor.min(self.tokens(&shell("", &p, &score_text(&p))?));
        }
        // Pre-checks price an entry on its own; joined to the pack it can cost up to this many
        // tokens less, because its leading newline or comma merges with what precedes it.
        const BOUNDARY_SLACK: usize = 2;
        let mut body = String::new();
        let mut paths = Vec::new();
        while used + floor <= budget + BOUNDARY_SLACK {
            let Some(pick) = picker.next() else {
                break;
            };
            let Pick { chunk: c, rank, .. } = pick;
            let score = score_text(&pick);
            let linked = picker.linked(&pick);
            // Cheapest test first, before reading the text: does the citation alone fit?
            if used + self.tokens(&shell(&v.paths[c], &pick, &score)?) > budget + BOUNDARY_SLACK {
                continue;
            }
            let text = text_of(v.ids[c])?;
            let lines: Vec<&str> = text.split('\n').collect();
            let first = body.is_empty();
            let make = |k: usize| -> Result<String> {
                let mut reason = match &linked {
                    Some(l) => format!(
                        "Window cosine {score}; {l}. By best window alone its file ranks {rank} \
                         of {files}."
                    ),
                    None => reason(&pick, &score),
                };
                if k < lines.len() {
                    reason.push_str(&format!(
                        " Trimmed to its first {k} of {} lines to fit the budget.",
                        lines.len()
                    ));
                } else if v.truncated[c] {
                    reason.push_str(" The window is cut at its character limit, so the text is a prefix of the cited lines.");
                }
                let start = v.lines[c].0;
                let e = Excerpt {
                    rank,
                    path: v.paths[c].clone(),
                    start_line: start,
                    end_line: if k < lines.len() {
                        start + k - 1
                    } else {
                        v.lines[c].1
                    },
                    commit: meta.revision.clone(),
                    score: score.parse()?,
                    reason,
                    text: lines[..k].join("\n"),
                };
                entry(format, &e, first)
            };
            // The complete excerpt first: a trimmed one carries a longer reason and can cost
            // more than the whole text.
            let full = make(lines.len())?;
            let cost = total(&body, &full);
            if cost <= budget {
                used = cost;
                body.push_str(&full);
                paths.push(v.paths[c].clone());
                picker.accepted(&pick);
                continue;
            }
            if lines.len() == 1 {
                continue;
            }
            let mut best = make(1)?;
            if total(&body, &best) > budget {
                continue;
            }
            // Longest line prefix that still fits; one line does.
            let (mut lo, mut hi) = (1, lines.len() - 1);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let s = make(mid)?;
                if total(&body, &s) <= budget {
                    lo = mid;
                    best = s;
                } else {
                    hi = mid - 1;
                }
            }
            body.push_str(&best);
            paths.push(v.paths[c].clone());
            picker.accepted(&pick);
            break;
        }
        let excerpted: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let rest: Vec<Listed> = (1..)
            .map_while(|r| picker.ranked(r))
            .filter(|&c| !excerpted.contains(v.paths[c].as_str()))
            .take(req.list)
            .map(listed)
            .collect();
        let rest = &rest[..fit(&body, &rest)?];
        Ok(Packed {
            text: format!("{head}{body}{}", tail(format, rest)?),
            listed: rest.iter().map(|l| l.path.to_string()).collect(),
            paths,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Offers `n` fused picks of one-line files and counts the offers taken.
    struct Counting {
        n: usize,
        offered: usize,
    }

    impl Picker for Counting {
        fn files(&self) -> usize {
            self.n
        }
        fn next(&mut self) -> Option<Pick> {
            (self.offered < self.n).then(|| {
                self.offered += 1;
                Pick {
                    chunk: self.offered - 1,
                    score: 0.03,
                    rank: self.offered,
                    basis: Basis::Fused {
                        dense: self.offered,
                        lexical: None,
                    },
                }
            })
        }
        fn accepted(&mut self, _: &Pick) {}
        fn ranked(&self, rank: usize) -> Option<usize> {
            (1..=self.n).contains(&rank).then(|| rank - 1)
        }
    }

    #[test]
    fn a_fused_pack_stops_once_no_fused_citation_fits() {
        const N: usize = 300;
        let meta = Meta {
            repo: "/repo".into(),
            profile: "p".into(),
            revision: "0123456789abcdef0123456789abcdef01234567".into(),
            model: "m".into(),
            endpoint: "e".into(),
            key_env: String::new(),
            dims: 1,
            doc_text: "d".into(),
            chunking: "c".into(),
            query_instruction: String::new(),
            skipped_paths: 0,
            lexical: None,
            space: None,
            graph: None,
            conventions: None,
            name: None,
            checks: None,
        };
        let v = Vectors {
            dims: 1,
            ids: (0..N as i64).collect(),
            paths: (0..N).map(|i| format!("src/f{i}.ts")).collect(),
            lines: vec![(1, 1); N],
            truncated: vec![false; N],
            data: vec![1.0; N],
        };
        let packer = Packer::new().unwrap();
        let req = Request {
            format: Format::Json,
            question: "speed up the calendar printer",
            budget: 0,
            change: true,
            gap: None,
            list: 0,
        };
        // Room for the cheapest cosine citation, which is shorter than any fused one.
        let cosine = Excerpt {
            rank: 1,
            path: String::new(),
            start_line: 1,
            end_line: 1,
            commit: meta.revision.clone(),
            score: 0.0,
            reason: format!("Window cosine 0.0000; its file ranks 1 of {N} by best window."),
            text: String::new(),
        };
        let budget = packer.tokens(&format!(
            "{}{}",
            head(&req, &meta).unwrap(),
            foot(req.format)
        )) + packer.tokens(&entry(Format::Json, &cosine, true).unwrap());
        let req = Request { budget, ..req };
        let mut picker = Counting { n: N, offered: 0 };
        let out = packer
            .pack(&req, &meta, &v, &mut picker, |_| Ok("x".into()))
            .unwrap();
        assert!(out.paths.is_empty());
        assert_eq!(picker.offered, 0, "every candidate was priced");
    }
}
