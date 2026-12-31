//! Deterministic workflow texts and log buffers for the Criterion benches.
//!
//! Every input is built from a fixed template: no clocks, no randomness, no filesystem.

#![allow(dead_code)]

/// One job, one step: the smallest workflow the parser accepts.
pub fn small_workflow() -> String {
    "fmt: cargo fmt --all --check\n".to_owned()
}

/// Ten jobs in a chain, with needs, a two-value matrix, env, timeout and an `if`.
pub fn medium_dag_workflow() -> String {
    let mut out = String::from("fail_fast: true\n");
    for i in 0..10 {
        out.push_str(&format!("job{i}:\n"));
        if i > 0 {
            out.push_str(&format!("  needs: [job{}]\n", i - 1));
        }
        if i == 3 {
            out.push_str("  matrix:\n    os: [linux, macos]\n");
        }
        if i == 5 {
            out.push_str("  if: branch == 'main' && event == 'push'\n");
        }
        if i == 7 {
            out.push_str("  env:\n    RUST_LOG: info\n  timeout: 10m\n");
        }
        out.push_str(&format!(
            "  steps:\n    - name: build\n      run: echo job{i}\n    - cargo test --offline\n"
        ));
    }
    out
}

/// One job whose matrix expands to `n` instances (`n` must be ≤ 256).
pub fn matrix_workflow(n: usize) -> String {
    assert!(n > 0 && n <= 256, "matrix size {n} is outside 1..=256");
    let values: Vec<String> = (0..n).map(|i| format!("v{i}")).collect();
    format!(
        "scale:\n  matrix:\n    n: [{}]\n  run: echo \"$n\"\n",
        values.join(", ")
    )
}

/// A 10-job DAG as a parsed workflow, for planning benches.
pub fn medium_dag_text() -> String {
    medium_dag_workflow()
}

/// Secrets used by the masking bench. Long enough to be masked, distinct from each other.
pub fn secrets() -> [&'static str; 3] {
    [
        "s3cr3t-token-value-one",
        "another/secret+key",
        "multi-line-secret-body",
    ]
}

/// A log of about `bytes` bytes with a secret on every 32nd line.
pub fn log_buffer(bytes: usize) -> String {
    let secrets = secrets();
    let mut out = String::with_capacity(bytes + 128);
    let mut i = 0usize;
    while out.len() < bytes {
        if i.is_multiple_of(32) {
            out.push_str("token=");
            out.push_str(secrets[i / 32 % secrets.len()]);
            out.push('\n');
        } else {
            out.push_str("2026-12-26T00:00:00Z info job output line ");
            out.push_str(&i.to_string());
            out.push(' ');
            out.push_str(&"x".repeat(48));
            out.push('\n');
        }
        i += 1;
    }
    out
}
