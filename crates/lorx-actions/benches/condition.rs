//! `if:` expression evaluation across realistic event and branch contexts.

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use lorx_actions::condition::eval;

const EXPRESSIONS: &[&str] = &[
    "branch == 'main'",
    "branch != 'wip'",
    "event == 'push' && branch == 'main'",
    "event == 'change_request' || branch == 'main'",
    "(event == 'push' || event == 'manual') && !(branch == 'wip')",
    "!(event == 'schedule') && branch != ''",
    "event != 'schedule' || branch == 'main'",
    "branch == \"release\" && event == 'push'",
];

const CONTEXTS: &[(&str, Option<&str>)] = &[
    ("push", Some("main")),
    ("push", Some("feature/login")),
    ("change_request", Some("feature/login")),
    ("manual", Some("main")),
    ("schedule", None),
];

fn bench_condition(c: &mut Criterion) {
    let mut group = c.benchmark_group("condition");
    group.bench_function("realistic_contexts", |b| {
        b.iter(|| {
            let mut hits = 0u32;
            for expr in EXPRESSIONS {
                for (event, branch) in CONTEXTS {
                    if eval(black_box(expr), black_box(event), black_box(*branch)).unwrap_or(false)
                    {
                        hits += 1;
                    }
                }
            }
            hits
        });
    });
    for (i, expr) in EXPRESSIONS.iter().enumerate() {
        group.bench_function(format!("expr_{i}"), |b| {
            b.iter(|| eval(black_box(expr), black_box("push"), black_box(Some("main"))));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_condition);
criterion_main!(benches);
