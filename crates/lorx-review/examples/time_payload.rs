//! Times reading facts natively for a review Worker payload, per file:
//! `cargo run --release -p lorx-review --example time_payload -- payload.json`
//! (payloads come from apps/review-worker/payload.py).

use std::time::Instant;

use serde_json::Value;

/// This process's user + system CPU time in milliseconds, from /proc (Linux; 10 ms ticks).
fn cpu_ms() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    let fields: Vec<&str> = after.split_whitespace().collect();
    let tick = |i: usize| {
        fields
            .get(i)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    // utime and stime are fields 14 and 15 of the whole line, 12 and 13 after the command name.
    (tick(11) + tick(12)) * 10
}

fn main() {
    let path = std::env::args().nth(1).expect("payload path");
    let body: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("readable")).expect("json");
    let files = body["files"].as_array().expect("files");
    let mut timings: Vec<(f64, String, usize)> = Vec::new();
    let mut facts = 0;
    let cpu_start = cpu_ms();
    let start = Instant::now();
    for f in files {
        let p = f["path"].as_str().unwrap_or_default();
        for side in ["before", "after"] {
            if let Some(src) = f[side].as_str() {
                let t = Instant::now();
                facts += lorx_review::facts(p, src.as_bytes()).facts.len();
                timings.push((t.elapsed().as_secs_f64() * 1000.0, p.to_string(), src.len()));
            }
        }
    }
    let total = start.elapsed().as_secs_f64() * 1000.0;
    let cpu_extract = cpu_ms() - cpu_start;

    // The parser alone, for comparison with the whole extraction.
    let mut parse_ms = 0.0;
    for f in files {
        let p = f["path"].as_str().unwrap_or_default();
        let language: Option<tree_sitter::Language> = if p.ends_with(".rs") {
            Some(tree_sitter_rust::LANGUAGE.into())
        } else if p.ends_with(".ts") || p.ends_with(".mjs") || p.ends_with(".js") {
            Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        } else if p.ends_with(".tsx") || p.ends_with(".jsx") {
            Some(tree_sitter_typescript::LANGUAGE_TSX.into())
        } else {
            None
        };
        let Some(language) = language else { continue };
        for side in ["before", "after"] {
            if let Some(src) = f[side].as_str() {
                let t = Instant::now();
                let mut parser = tree_sitter::Parser::new();
                parser.set_language(&language).expect("grammar");
                let _tree = parser.parse(src, None);
                parse_ms += t.elapsed().as_secs_f64() * 1000.0;
            }
        }
    }
    println!("parsing alone (Rust and TypeScript files): {parse_ms:.1} ms wall");
    println!(
        "CPU time: {cpu_extract} ms for extraction, {} ms for parsing alone (wall times include waiting on a busy machine)",
        cpu_ms() - cpu_start - cpu_extract
    );
    timings.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} versions, {facts} facts, {total:.1} ms", timings.len());
    for (ms, p, len) in timings.iter().take(8) {
        println!("  {ms:8.2} ms  {len:8} B  {p}");
    }
}
