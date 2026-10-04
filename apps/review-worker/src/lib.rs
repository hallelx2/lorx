//! The review core in a Cloudflare Worker (HAL-2092). POST a change's files, get back their
//! fact diff, with how much WebAssembly memory reading them took.
//!
//! ```text
//! POST /diff   {"files": [{"path": "...", "before": "...", "after": "..."}], "full": false}
//! ```
//!
//! `before` or `after` is left out for an added or deleted file. Timing is measured by the
//! caller (and by Workers' own CPU-time metrics): inside a Worker the clock only moves on I/O,
//! so a Worker cannot time its own computation.

use lorx_review::{FactDiff, FactKind, FileFacts, facts};
use serde::{Deserialize, Serialize};
use worker::{Context, Env, Method, Request, Response, Result, event};

#[derive(Deserialize)]
struct DiffRequest {
    files: Vec<FileVersions>,
    #[serde(default)]
    full: bool,
}

#[derive(Deserialize)]
struct FileVersions {
    path: String,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Serialize)]
struct DiffResponse {
    files: usize,
    bytes: usize,
    facts: usize,
    partial: Vec<String>,
    changed_files: usize,
    public_api_changes: Vec<ApiChange>,
    /// WebAssembly linear memory before and after, in bytes. It only grows, so `after` is the
    /// most this isolate has used.
    memory_before: usize,
    memory_after: usize,
    diff: Option<FactDiff>,
}

#[derive(Serialize)]
struct ApiChange {
    key: String,
    before: String,
    after: String,
}

fn memory_bytes() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::memory_size(0) * 65_536
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// Compares in time independent of where the inputs differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: Context) -> Result<Response> {
    // Fails closed: every request costs CPU on the account, so without a token nothing runs.
    let Ok(token) = env.secret("REVIEW_TOKEN") else {
        return Response::error("REVIEW_TOKEN is not set", 503);
    };
    let expected = format!("Bearer {token}");
    let given = req.headers().get("authorization")?.unwrap_or_default();
    if !same(given.as_bytes(), expected.as_bytes()) {
        return Response::error("unauthorized", 401);
    }
    if req.method() != Method::Post || req.path() != "/diff" {
        return Response::error("POST /diff", 404);
    }
    let body: DiffRequest = match req.json().await {
        Ok(b) => b,
        Err(e) => return Response::error(format!("bad request: {e}"), 400),
    };

    let memory_before = memory_bytes();
    let mut bytes = 0;
    let read = |path: &str, text: &Option<String>, bytes: &mut usize| -> Option<FileFacts> {
        text.as_ref().map(|t| {
            *bytes += t.len();
            facts(path, t.as_bytes())
        })
    };
    let pairs: Vec<(Option<FileFacts>, Option<FileFacts>)> = body
        .files
        .iter()
        .map(|f| {
            (
                read(&f.path, &f.before, &mut bytes),
                read(&f.path, &f.after, &mut bytes),
            )
        })
        .collect();
    let diff = FactDiff::new(pairs.iter().map(|(b, a)| (b.as_ref(), a.as_ref())));
    let memory_after = memory_bytes();

    let all = || pairs.iter().flat_map(|(b, a)| b.iter().chain(a.iter()));
    let response = DiffResponse {
        files: body.files.len(),
        bytes,
        facts: all().map(|f| f.facts.len()).sum(),
        partial: all()
            .filter(|f| f.partial)
            .map(|f| f.path.clone())
            .collect(),
        changed_files: diff.files.len(),
        public_api_changes: diff
            .changes(FactKind::PublicApi)
            .map(|(_, c)| ApiChange {
                key: c.key.clone(),
                before: c.before.clone(),
                after: c.after.clone(),
            })
            .collect(),
        memory_before,
        memory_after,
        diff: body.full.then_some(diff),
    };
    Response::from_json(&response)
}
