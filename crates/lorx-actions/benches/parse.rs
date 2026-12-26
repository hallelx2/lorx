//! Workflow YAML parsing: `lorx_actions::parse` on small, medium and large inputs.

mod fixtures;

use criterion::{Criterion, Throughput, black_box, criterion_group, criterion_main};
use lorx_actions::parse;

fn bench_parse(c: &mut Criterion) {
    let small = fixtures::small_workflow();
    let medium = fixtures::medium_dag_workflow();
    let large = fixtures::matrix_workflow(256);

    let mut group = c.benchmark_group("parse");
    group.throughput(Throughput::Bytes(small.len() as u64));
    group.bench_function("small", |b| {
        b.iter(|| parse(black_box(&small)));
    });
    group.throughput(Throughput::Bytes(medium.len() as u64));
    group.bench_function("medium_10_job_dag", |b| {
        b.iter(|| parse(black_box(&medium)));
    });
    group.throughput(Throughput::Bytes(large.len() as u64));
    group.bench_function("large_256_matrix", |b| {
        b.iter(|| parse(black_box(&large)));
    });
    group.finish();
}

criterion_group!(benches, bench_parse);
criterion_main!(benches);
