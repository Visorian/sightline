use crate::corpus::Chunk;
use crate::queries::Query;
use crate::util::{Args, Spec, read_f32, read_jsonl, write_f32};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct EmbResponse {
    data: Vec<EmbItem>,
    usage: Option<Usage>,
}
#[derive(Deserialize)]
struct EmbItem {
    index: usize,
    embedding: Vec<f32>,
}
#[derive(Deserialize, Default)]
struct Usage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
}

pub struct Client {
    http: reqwest::blocking::Client,
    endpoint: String,
    model: String,
    key: Option<String>,
    tokens: AtomicUsize,
}

impl Client {
    pub fn new(endpoint: &str, model: &str, key: Option<String>) -> Result<Self> {
        Ok(Self {
            http: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(300))
                .build()?,
            endpoint: endpoint.trim_end_matches('/').to_string(),
            model: model.to_string(),
            key,
            tokens: AtomicUsize::new(0),
        })
    }

    /// Tokens the provider reported as billed by this client so far.
    pub fn billed_tokens(&self) -> usize {
        self.tokens.load(Ordering::Relaxed)
    }

    pub fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        let body =
            serde_json::json!({ "model": self.model, "input": inputs, "encoding_format": "float" });
        let mut delay = Duration::from_secs(2);
        let mut last_err = String::new();
        for _ in 0..7 {
            let mut req = self
                .http
                .post(format!("{}/embeddings", self.endpoint))
                .json(&body);
            if let Some(k) = &self.key {
                req = req.bearer_auth(k);
            }
            match req.send() {
                Ok(resp) if resp.status().is_success() => {
                    let text = resp.text()?;
                    match serde_json::from_str::<EmbResponse>(&text) {
                        Ok(mut r) if r.data.len() == inputs.len() => {
                            let u = r.usage.unwrap_or_default();
                            self.tokens.fetch_add(
                                u.prompt_tokens.max(u.total_tokens) as usize,
                                Ordering::Relaxed,
                            );
                            r.data.sort_by_key(|d| d.index);
                            return Ok(r.data.into_iter().map(|d| d.embedding).collect());
                        }
                        Ok(r) => {
                            last_err = format!(
                                "got {} embeddings for {} inputs",
                                r.data.len(),
                                inputs.len()
                            )
                        }
                        Err(e) => {
                            last_err = format!(
                                "bad response ({e}): {}",
                                text.chars().take(300).collect::<String>()
                            )
                        }
                    }
                }
                Ok(resp) => {
                    let status = resp.status();
                    let text = resp.text().unwrap_or_default();
                    last_err = format!(
                        "HTTP {status}: {}",
                        text.chars().take(300).collect::<String>()
                    );
                    if status.is_client_error() && status.as_u16() != 429 && status.as_u16() != 408
                    {
                        bail!(last_err);
                    }
                }
                Err(e) => last_err = format!("request error: {e}"),
            }
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_secs(60));
        }
        bail!("giving up after retries: {last_err}")
    }
}

/// Embeds `texts` in batches across `threads` workers. With `dir`, each finished batch is cached
/// there so an interrupted run resumes where it stopped; without it, results stay in memory.
pub fn embed_all(
    client: &Client,
    texts: &[String],
    batch: usize,
    threads: usize,
    dir: Option<&Path>,
    dims: Option<usize>,
) -> Result<Vec<Vec<f32>>> {
    if batch == 0 || threads == 0 {
        bail!("batch size and thread count must be positive");
    }
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    let n_batches = texts.len().div_ceil(batch);
    let slots: Mutex<Vec<Option<Vec<Vec<f32>>>>> = Mutex::new(vec![None; n_batches]);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    // Fixed by the caller, or by the first batch to return; every batch must match it.
    let width: Mutex<Option<usize>> = Mutex::new(dims);
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let b = next.fetch_add(1, Ordering::Relaxed);
                    if b >= n_batches || failure.lock().unwrap().is_some() {
                        break;
                    }
                    let slice = &texts[b * batch..((b + 1) * batch).min(texts.len())];
                    let file = dir.map(|d| {
                        let fields = [&client.endpoint, &client.model].into_iter().chain(slice);
                        let digest = crate::util::fields_digest(fields.map(String::as_str));
                        d.join(format!("{b:06}-{digest}.bin"))
                    });
                    let result = match &file {
                        Some(f) if f.exists() => read_f32(f, slice.len()).map(|(dims, data)| {
                            data.chunks_exact(dims).map(<[f32]>::to_vec).collect()
                        }),
                        _ => client.embed(slice).and_then(|v| {
                            if let Some(f) = &file {
                                write_f32(f, &v)?;
                            }
                            Ok(v)
                        }),
                    };
                    let result = result.and_then(|rows| {
                        check_rows(&rows, &width)?;
                        Ok(rows)
                    });
                    match result {
                        Ok(rows) => slots.lock().unwrap()[b] = Some(rows),
                        Err(e) => {
                            *failure.lock().unwrap() = Some(e.context(format!("batch {b}")));
                            break;
                        }
                    }
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if d.is_multiple_of(20) || d == n_batches {
                        eprintln!(
                            "  {d}/{n_batches} batches, {:.0}s, {} tokens billed",
                            started.elapsed().as_secs_f64(),
                            client.billed_tokens()
                        );
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    let rows: Vec<Vec<f32>> = slots
        .into_inner()
        .unwrap()
        .into_iter()
        .flat_map(Option::unwrap_or_default)
        .collect();
    if rows.len() != texts.len() {
        bail!("{} vectors for {} inputs", rows.len(), texts.len());
    }
    Ok(rows)
}

/// Rejects empty, all-zero, non-finite or differently sized vectors in a batch.
fn check_rows(rows: &[Vec<f32>], width: &Mutex<Option<usize>>) -> Result<()> {
    let mut width = width.lock().unwrap();
    for row in rows {
        let want = *width.get_or_insert(row.len());
        if row.is_empty() || row.len() != want {
            bail!("got a {}-dimensional vector, expected {want}", row.len());
        }
        if row.iter().any(|x| !x.is_finite()) {
            bail!("got a vector with a non-finite value");
        }
        // It has no direction, so it would match nothing and poison every later reuse.
        if row.iter().all(|x| *x == 0.0) {
            bail!("got an all-zero vector");
        }
    }
    Ok(())
}

const SPEC: Spec = Spec {
    usage: "usage: sightline embed --corpus <dir> --queries <queries.jsonl> --label <name> --out <dir> --endpoint <url> --model <name> [--key-env VAR] [--batch 32] [--threads 4] [--doc-prefix s] [--doc-suffix s] [--query-prefix s] [--max-chars 8000] [--limit n] [--skip-chunks 1]",
    options: &[
        "corpus",
        "queries",
        "label",
        "out",
        "endpoint",
        "model",
        "key-env",
        "batch",
        "threads",
        "doc-prefix",
        "doc-suffix",
        "query-prefix",
        "max-chars",
        "limit",
        "skip-chunks",
    ],
    switches: &[],
    positional: 0,
};

pub fn run(raw: &[String]) -> Result<()> {
    let Some(a) = Args::parse(raw, &SPEC)? else {
        return Ok(());
    };
    let corpus = Path::new(a.req("corpus")?);
    let label = a.req("label")?;
    let out: PathBuf = Path::new(a.req("out")?).join(label);
    let key = match a.opt("key-env") {
        Some(var) => Some(std::env::var(var).with_context(|| format!("env {var} not set"))?),
        None => None,
    };
    let client = Client::new(a.req("endpoint")?, a.req("model")?, key)?;
    let batch = a.num("batch", 32usize)?;
    let threads = a.num("threads", 4usize)?;
    let doc_prefix = a.opt("doc-prefix").unwrap_or("");
    let doc_suffix = a.opt("doc-suffix").unwrap_or("");
    let max_chars = a.num("max-chars", 8000usize)?;
    let limit = a.num("limit", usize::MAX)?;
    if batch == 0 || threads == 0 {
        bail!("--batch and --threads must be positive");
    }
    std::fs::create_dir_all(&out)?;

    if a.opt("skip-chunks").is_none() {
        let chunks: Vec<Chunk> = read_jsonl(&corpus.join("chunks.jsonl"))?;
        let texts: Vec<String> = chunks
            .iter()
            .take(limit)
            .map(|c| {
                format!(
                    "{doc_prefix}{}{doc_suffix}",
                    c.embed_text().chars().take(max_chars).collect::<String>()
                )
            })
            .collect();
        eprintln!("{label}: embedding {} chunks", texts.len());
        let rows = embed_all(
            &client,
            &texts,
            batch,
            threads,
            Some(&out.join("chunk-batches")),
            None,
        )?;
        write_f32(&out.join("chunks.bin"), &rows)?;
        eprintln!(
            "{label}: chunks done, dims {}",
            rows.first().map_or(0, Vec::len)
        );
    }

    // Query variants: raw, and with the model's recommended instruction prefix if given.
    let queries: Vec<Query> = read_jsonl(Path::new(a.req("queries")?))?;
    let mut variants = vec![("raw".to_string(), String::new())];
    if let Some(p) = a.opt("query-prefix") {
        variants.push(("inst".to_string(), p.replace("\\n", "\n")));
    }
    for (name, prefix) in variants {
        let texts: Vec<String> = queries
            .iter()
            .map(|q| format!("{prefix}{}{doc_suffix}", q.text))
            .collect();
        let rows = embed_all(
            &client,
            &texts,
            batch,
            threads,
            Some(&out.join(format!("query-{name}-batches"))),
            None,
        )?;
        write_f32(&out.join(format!("queries-{name}.bin")), &rows)?;
        eprintln!("{label}: {} {name} queries done", rows.len());
    }
    eprintln!("{label}: {} tokens billed this run", client.billed_tokens());
    Ok(())
}
