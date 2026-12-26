//! DAG planning and topological scheduling: 10-job DAG, 64-way and 256-way matrix expansion.

mod fixtures;

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use lorx_actions::{Trigger, parse, plan};

fn push() -> Trigger {
    Trigger::Push {
        branch: "main".into(),
        changed: None,
    }
}

fn bench_plan(c: &mut Criterion) {
    let dag = parse(&fixtures::medium_dag_text()).workflow;
    let m64 = parse(&fixtures::matrix_workflow(64)).workflow;
    let m256 = parse(&fixtures::matrix_workflow(256)).workflow;
    let trigger = push();

    let mut group = c.benchmark_group("plan");
    group.bench_function("dag_10_jobs", |b| {
        b.iter(|| plan(black_box(&dag), black_box(&trigger)));
    });
    group.bench_function("matrix_64", |b| {
        b.iter(|| plan(black_box(&m64), black_box(&trigger)));
    });
    group.bench_function("matrix_256", |b| {
        b.iter(|| plan(black_box(&m256), black_box(&trigger)));
    });
    group.finish();
}

criterion_group!(benches, bench_plan);
criterion_main!(benches);
