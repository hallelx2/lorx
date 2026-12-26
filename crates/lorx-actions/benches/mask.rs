//! Secret masking throughput across multi-megabyte log buffers.

mod fixtures;

use criterion::{Criterion, Throughput, black_box, criterion_group, criterion_main};
use lorx_actions::secrets::Masker;

fn bench_mask(c: &mut Criterion) {
    let masker = Masker::new(fixtures::secrets());
    let two_mib = fixtures::log_buffer(2 * 1024 * 1024);
    let four_mib = fixtures::log_buffer(4 * 1024 * 1024);

    let mut group = c.benchmark_group("mask");
    group.throughput(Throughput::Bytes(two_mib.len() as u64));
    group.bench_function("2_mib", |b| {
        b.iter(|| masker.mask(black_box(&two_mib)));
    });
    group.throughput(Throughput::Bytes(four_mib.len() as u64));
    group.bench_function("4_mib", |b| {
        b.iter(|| masker.mask(black_box(&four_mib)));
    });
    group.finish();
}

criterion_group!(benches, bench_mask);
criterion_main!(benches);
