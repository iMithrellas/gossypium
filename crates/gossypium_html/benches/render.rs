//! Time HTML and search serialization only. Prepare a large, already resolved
//! document once, outside Criterion's measurement loop.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use gossypium_html::{Renderer, Theme};

#[path = "../../../fixtures/large_document.rs"]
mod fixture;

fn benchmark(c: &mut Criterion) {
    let (bundle, bytes) = fixture::large_document();
    let renderer = Renderer::new(Theme::default());
    let mut group = c.benchmark_group("html");
    group.throughput(Throughput::Bytes(bytes));
    group.bench_function("4096_paragraphs", |b| {
        b.iter(|| renderer.render_site(black_box(&bundle), false).unwrap());
    });
    group.finish();
}

criterion_group!(benches, benchmark);
criterion_main!(benches);
