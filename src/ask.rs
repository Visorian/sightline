//! `sightline ask`: rank the current snapshot against a question or a change description and
//! print a context pack.

use crate::embed::Client;
use crate::index::key_from_env;
use crate::order::{Aux, Order, Picker, fused_picker, picker};
use crate::pack::{Format, Packed, Packer, Request};
use crate::search::{Fused, adjusts_markdown, chunk_scores, fuse, markdown_gap, rank_question};
use crate::snapshot::{Meta, Snapshot, Vectors, Workspace};
use crate::util::{Args, Spec};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// A cached query vector with the full key it was computed for.
#[derive(Serialize, Deserialize, PartialEq)]
struct Key {
    endpoint: String,
    model: String,
    dims: usize,
    /// The snapshot's embedding space; absent for snapshots written before spaces were
    /// recorded, whose entries keep their earlier names and contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space: Option<String>,
    input: String,
}

#[derive(Serialize, Deserialize)]
struct CachedQuery {
    #[serde(flatten)]
    key: Key,
    vector: Vec<f32>,
}

/// 64-bit FNV-1a; names cache files, while the stored key decides a hit.
fn fnv1a(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.bytes().chain([0xff]) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// The cached vector for `key`, `None` if no entry exists. An entry that is unreadable, holds
/// another key or a vector that does not fit the key is an error: it is never replaced.
fn cached(file: &Path, key: &Key) -> Result<Option<Vec<f32>>> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("read {}", file.display())),
    };
    let unusable = |why: &str| -> Result<Option<Vec<f32>>> {
        bail!(
            "query cache entry {} {why}; remove it to embed the question again",
            file.display()
        )
    };
    let Ok(c) = serde_json::from_slice::<CachedQuery>(&bytes) else {
        return unusable("is malformed");
    };
    if c.key != *key {
        return unusable("belongs to another query");
    }
    if c.vector.len() != key.dims || c.vector.iter().any(|x| !x.is_finite()) {
        return unusable("does not hold a valid vector");
    }
    Ok(Some(c.vector))
}

/// The provider's vector for `input`, reused from the workspace cache when the same endpoint,
/// model, dimensions, embedding space and exact input were embedded before. Providers may change behind a model
/// name, so repeating a request must not depend on them. Entries are published without
/// replacing an existing one, and `ask` never deletes one: when identical requests race, every
/// caller uses the first published vector.
fn query_vector(ws: &Workspace, meta: &Meta, input: &str) -> Result<Vec<f32>> {
    let key = Key {
        endpoint: meta.endpoint.clone(),
        model: meta.model.clone(),
        dims: meta.dims,
        space: meta.space.clone(),
        input: input.to_string(),
    };
    let dims = key.dims.to_string();
    let mut parts = vec![key.endpoint.as_str(), &key.model, &dims, input];
    // Another space names another file, so an entry of the old space is never read.
    if let Some(s) = &key.space {
        parts.push(s);
    }
    let name = format!("{:016x}.json", fnv1a(&parts));
    if let Some(v) = cached(&ws.path(&["query-cache", &name])?, &key)? {
        return Ok(v);
    }
    let client = Client::new(&meta.endpoint, &meta.model, key_from_env(&meta.key_env))?;
    let vector = client
        .embed(&[input.to_string()])?
        .pop()
        .context("provider returned no vector")?;
    if vector.len() != meta.dims {
        bail!(
            "provider returned a {}-dimensional query vector; the snapshot has {} dims",
            vector.len(),
            meta.dims
        );
    }
    if vector.iter().any(|x| !x.is_finite()) {
        bail!("provider returned a query vector with a non-finite value");
    }
    if vector.iter().all(|x| *x == 0.0) {
        bail!("provider returned an all-zero query vector");
    }
    ws.ensure_dir("query-cache")?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    // Threads of one `sightline mcp` process share the pid and may read the same nanosecond.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = ws.path(&[
        "query-cache",
        &format!(".tmp-{}-{seq}-{nanos}", std::process::id()),
    ])?;
    let entry = CachedQuery { key, vector };
    let result = (|| {
        {
            let mut f = File::options()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .with_context(|| format!("create {}", tmp.display()))?;
            serde_json::to_writer(&mut f, &entry)?;
            f.sync_all()?;
        }
        let file = ws.path(&["query-cache", &name])?;
        match std::fs::hard_link(&tmp, &file) {
            Ok(()) => Ok(entry.vector.clone()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                cached(&file, &entry.key)?.context("query cache entry vanished")
            }
            Err(e) => Err(e).with_context(|| format!("publish {}", file.display())),
        }
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

const USAGE: &str = "usage: sightline ask \"question\" --db <workspace> [--budget 2000] [--json]
       sightline ask --change \"description\" --db <workspace> [--budget 2000] [--json]
  [--list <n>]     reserve room for up to n (0) further ranked files, listed by path and lines
                   of their best window after the excerpts
  [--packer score|edges|edges:<k>]  file order for a question: cosine (default), or score
                   order with up to k (2) interface-linked files after each packed one
  [--change <description>]  rank files for a change description by reciprocal rank fusion
                   (k=60) of their ranks by best window cosine and best window BM25, with
                   words also split at camelCase and letter-digit boundaries; a question is
                   always ranked by cosine";

const SPEC: Spec = Spec {
    usage: USAGE,
    options: &["db", "budget", "packer", "change", "list"],
    switches: &["json"],
    positional: 1,
};

/// How a question's or change description's files rank against a snapshot: the cosine of every
/// chunk, a question's Markdown gap and, for a change description, the fused file order.
pub struct Ranking {
    pub scores: Vec<f32>,
    pub gap: Option<f32>,
    pub fused: Option<Vec<Fused>>,
}

impl Ranking {
    /// Files in the order `ask` offers them to the packer: fused for a change description,
    /// otherwise by `order`, with what that order needs in `aux`.
    pub fn picker<'a>(
        &self,
        order: Order,
        v: &'a Vectors,
        aux: Aux<'a>,
    ) -> Result<Box<dyn Picker + 'a>> {
        match &self.fused {
            Some(fused) => Ok(fused_picker(fused)),
            None => picker(order, v, rank_question(v, &self.scores, self.gap), aux),
        }
    }
}

/// Ranks `text` against the snapshot: fused dense and lexical ranks for a change description,
/// dense with the question's Markdown gap taken off Markdown chunks otherwise. The lexical index is read before the text is embedded, so a snapshot without
/// one fails without a provider request.
pub fn rank(
    ws: &Workspace,
    snap: &Snapshot,
    v: &Vectors,
    text: &str,
    change: bool,
) -> Result<Ranking> {
    let lexical = if change {
        Some(snap.lexical_scores(text, v.ids.len())?)
    } else {
        None
    };
    let input = format!("{}{text}", snap.meta.query_instruction);
    let q = query_vector(ws, &snap.meta, &input)?;
    let scores = chunk_scores(v, &q);
    let gap = if change {
        None
    } else {
        markdown_gap(v, &scores)
    };
    let fused = lexical.map(|lexical| fuse(v, &scores, &lexical));
    Ok(Ranking { scores, gap, fused })
}

/// The context pack `ask` prints for `req` against an open snapshot, with the gap its ranking
/// takes off in place of `req.gap`. Everything that can fail without the provider (the budget,
/// the interface graph, the lexical index) is checked before the question is embedded.
pub fn pack(
    ws: &Workspace,
    snap: &Snapshot,
    v: &Vectors,
    packer: &Packer,
    req: &Request,
    order: Order,
) -> Result<Packed> {
    // Whether a question's gap is known before it is embedded, and any gap prices the same.
    let gap = (!req.change && adjusts_markdown(v)).then_some(0.0);
    packer.check_budget(&Request { gap, ..*req }, &snap.meta)?;
    let links = match order {
        Order::Edges { .. } => Some(snap.graph()?.file_links()),
        _ => None,
    };
    let ranking = rank(ws, snap, v, req.question, req.change)?;
    let aux = Aux {
        links: links.as_ref(),
    };
    let mut picks = ranking.picker(order, v, aux)?;
    let req = Request {
        gap: ranking.gap,
        ..*req
    };
    packer.pack(&req, &snap.meta, v, picks.as_mut(), |id| {
        snap.chunk_text(id)
    })
}

pub fn run(raw: &[String]) -> Result<()> {
    let Some(a) = Args::parse(raw, &SPEC)? else {
        return Ok(());
    };
    let (question, change) = match (&a.positional[..], a.opt("change")) {
        ([q], None) => (q.as_str(), false),
        ([], Some(c)) => (c, true),
        _ => bail!("give either a question or --change \"description\"\n\n{USAGE}"),
    };
    if change && a.opt("packer").is_some() {
        bail!("--change packs files in fused order; --packer applies to questions");
    }
    let ws = Workspace::open(Path::new(a.req("db")?));
    let budget = a.num("budget", 2000usize)?;
    let list = a.num("list", 0usize)?;
    let order = Order::parse(a.opt("packer").unwrap_or("score"))?;
    let format = if a.switch("json") {
        Format::Json
    } else {
        Format::Markdown
    };

    // Open the snapshot first: the answer comes from this revision even if `index` replaces
    // `current` while the query is being embedded.
    let snap = ws.open_current()?;
    let v = snap.vectors()?;
    let req = Request {
        format,
        question,
        budget,
        change,
        gap: None,
        list,
    };
    let out = pack(&ws, &snap, &v, &Packer::new()?, &req, order)?;
    std::io::stdout().lock().write_all(out.text.as_bytes())?;
    Ok(())
}
