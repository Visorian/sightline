use std::collections::HashMap;

/// Lowercased alphanumeric tokens; identifiers also yield their camelCase / digit parts,
/// so `lunarCalendarPrinter` matches a query that says "calendar printer".
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
    {
        out.push(word.to_lowercase());
        let mut parts = Vec::new();
        let mut cur = String::new();
        let mut prev: Option<char> = None;
        for c in word.chars() {
            let boundary = matches!(prev, Some(p) if (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() != c.is_alphabetic()));
            if boundary && !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
            cur.extend(c.to_lowercase());
            prev = Some(c);
        }
        parts.push(cur);
        if parts.len() > 1 {
            out.extend(parts.into_iter().filter(|p| p.len() > 1));
        }
    }
    out
}

pub struct Bm25 {
    postings: HashMap<String, Vec<(u32, u32)>>,
    doc_len: Vec<f32>,
    avg_len: f32,
}

impl Bm25 {
    pub fn new<'a>(docs: impl Iterator<Item = &'a str>) -> Self {
        let mut postings: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
        let mut doc_len = Vec::new();
        for (d, text) in docs.enumerate() {
            let toks = tokens(text);
            doc_len.push(toks.len() as f32);
            let mut tf: HashMap<String, u32> = HashMap::new();
            for t in toks {
                *tf.entry(t).or_default() += 1;
            }
            for (t, n) in tf {
                postings.entry(t).or_default().push((d as u32, n));
            }
        }
        let avg_len = doc_len.iter().sum::<f32>() / doc_len.len().max(1) as f32;
        Self {
            postings,
            doc_len,
            avg_len,
        }
    }

    pub fn scores(&self, query: &str) -> Vec<f32> {
        let n = self.doc_len.len() as f32;
        let mut out = vec![0f32; self.doc_len.len()];
        for t in query_terms(query) {
            let Some(list) = self.postings.get(&t) else {
                continue;
            };
            let idf = idf(n, list.len() as f32);
            for &(d, tf) in list {
                out[d as usize] += weight(idf, tf as f32, self.doc_len[d as usize], self.avg_len);
            }
        }
        out
    }
}

const K1: f32 = 1.2;
const B: f32 = 0.75;

/// The distinct tokens of a query.
fn query_terms(query: &str) -> Vec<String> {
    let mut terms = tokens(query);
    terms.sort();
    terms.dedup();
    terms
}

/// Inverse document frequency of a term in `df` of `n` documents.
fn idf(n: f32, df: f32) -> f32 {
    ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
}

/// A term's share of a document's score: it occurs `tf` times in a document of `len` terms.
fn weight(idf: f32, tf: f32, len: f32, avg_len: f32) -> f32 {
    let norm = K1 * (1.0 - B + B * len / avg_len);
    idf * tf * (K1 + 1.0) / (tf + norm)
}

/// Bits in `Scan::filter`.
const FILTER_BITS: usize = 1 << 16;

/// A term's bit in `Scan::filter`, from its length and its first and last bytes.
fn filter_bit(t: &str) -> usize {
    let b = t.as_bytes();
    let mix = (b.len() as u32).wrapping_mul(0x9e37_79b9)
        ^ u32::from(b[0]).wrapping_mul(0x85eb_ca6b)
        ^ u32::from(b[b.len() - 1]).wrapping_mul(0xc2b2_ae35);
    // The top 16 bits, one of `FILTER_BITS`.
    (mix >> 16) as usize
}

/// BM25 of documents stored as their tokens, space-separated, against a query, in one pass
/// over the documents and without an index: only the query's terms are counted. Scores equal
/// those of [`Bm25`] over the documents the tokens came from.
pub struct Scan {
    /// Slot of each distinct query term.
    slots: HashMap<String, usize>,
    /// The `filter_bit` of every query term: a stored term whose bit is clear is skipped without
    /// hashing it, which is nearly all of them.
    filter: Vec<u64>,
    /// Per slot, the documents seen so far that contain the term.
    df: Vec<u32>,
    /// Per slot, its count in the current document; zero between documents.
    tf: Vec<u32>,
    /// Slots the current document contains.
    seen: Vec<usize>,
    /// Every (document, slot, count) with a nonzero count.
    hits: Vec<(u32, u32, u32)>,
    doc_len: Vec<u32>,
}

impl Scan {
    pub fn new(query: &str) -> Self {
        let slots: HashMap<String, usize> = query_terms(query)
            .into_iter()
            .enumerate()
            .map(|(i, t)| (t, i))
            .collect();
        let mut filter = vec![0u64; FILTER_BITS / 64];
        for t in slots.keys() {
            let i = filter_bit(t);
            filter[i / 64] |= 1 << (i % 64);
        }
        Self {
            df: vec![0; slots.len()],
            tf: vec![0; slots.len()],
            slots,
            filter,
            seen: Vec::new(),
            hits: Vec::new(),
            doc_len: Vec::new(),
        }
    }

    /// Whether the query has no term, so every score is 0.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Counts the next document.
    pub fn add(&mut self, doc: &str) {
        let doc_id = self.doc_len.len() as u32;
        let mut len = 0;
        for t in doc.split(' ').filter(|t| !t.is_empty()) {
            len += 1;
            let i = filter_bit(t);
            if self.filter[i / 64] & 1 << (i % 64) == 0 {
                continue;
            }
            if let Some(&s) = self.slots.get(t) {
                if self.tf[s] == 0 {
                    self.seen.push(s);
                }
                self.tf[s] += 1;
            }
        }
        // In term order, as `Bm25::scores` adds them, so the sums round alike.
        self.seen.sort_unstable();
        for s in self.seen.drain(..) {
            self.df[s] += 1;
            self.hits
                .push((doc_id, s as u32, std::mem::take(&mut self.tf[s])));
        }
        self.doc_len.push(len);
    }

    /// The score of every document added, in order.
    pub fn scores(self) -> Vec<f32> {
        let n = self.doc_len.len();
        let avg_len = self.doc_len.iter().map(|&l| l as f32).sum::<f32>() / n.max(1) as f32;
        let idf: Vec<f32> = self.df.iter().map(|&df| idf(n as f32, df as f32)).collect();
        let mut out = vec![0f32; n];
        for (d, s, tf) in self.hits {
            let len = self.doc_len[d as usize] as f32;
            out[d as usize] += weight(idf[s as usize], tf as f32, len, avg_len);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_of_stored_tokens_scores_like_the_index_of_their_documents() {
        let docs = [
            "src/lunar/print.ts\nexport const lunarCalendarPrinter = createLunarCalendarPrinter()",
            "docs/speed.md\nspeed up the calendar, speed it up",
            "src/v2/cache.ts\nconst http2Cache = new Map() // value0 value1",
            "",
        ];
        let stored: Vec<String> = docs.iter().map(|d| tokens(d).join(" ")).collect();
        let index = Bm25::new(docs.iter().copied());
        for query in [
            "speed up the calendar printer",
            "http2 cache value0",
            "nothing",
            "",
        ] {
            let mut scan = Scan::new(query);
            for d in &stored {
                scan.add(d);
            }
            assert_eq!(scan.scores(), index.scores(query), "{query}");
        }
    }
}
