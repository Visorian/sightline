//! Lexical ranking for change descriptions: the benchmark's identifier-aware BM25 over a column
//! holding each chunk's words pre-split, so `lunarCalendarPrinter` is found by "calendar
//! printer" and the other way round. A description is scored by one pass over the column.

use crate::bm25::tokens;

/// How a snapshot's lexical column is built and scored, recorded with it.
pub const DESCRIPTION: &str = "BM25 (k1 1.2, b 0.75) scored per query over path, newline, window \
    text pre-split into lowercased alphanumeric words of at least two characters plus their \
    camelCase and letter-digit parts";

/// The indexed words of a chunk, space-separated.
pub fn document(path: &str, text: &str) -> String {
    tokens(&format!("{path}\n{text}")).join(" ")
}
