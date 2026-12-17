#![no_main]

use libfuzzer_sys::fuzz_target;

// Threatmap is a binary crate. Compile its reader directly so both builds use the same code.
#[path = "../../src/graph/json.rs"]
pub mod json;

fuzz_target!(|text: &str| {
    for path in ["input.json", "input.yaml"] {
        // Invalid documents are expected. Every value we accept needs a usable citation.
        if let Ok(documents) = json::documents(path, text) {
            let mut pending: Vec<_> = documents.iter().collect();
            while let Some(value) = pending.pop() {
                assert!(value.start > 0 && value.start <= value.end);
                pending.extend(value.items());
                pending.extend(value.entries().iter().map(|(_, child)| child));
            }
        }
    }
});
