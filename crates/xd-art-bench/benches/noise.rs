//! Noise speed: filling a buffer with 2D simplex noise, on every core.

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use xd_art_core::cancel::Cancel;
use xd_art_gen::noise::{fill, simplex::Simplex};

fn noise(c: &mut Criterion) {
    let n = Simplex::new(7);
    let cancel = Cancel::new();
    let mut g = c.benchmark_group("simplex 2d fill");
    g.sample_size(20);
    for side in [256usize, 1024] {
        let mut buf = vec![0f32; side * side];
        g.bench_with_input(BenchmarkId::from_parameter(side), &side, |b, &w| {
            b.iter(|| {
                fill(&mut buf, w, &cancel, |x, y| {
                    n.noise2(x as f64 * 0.03, y as f64 * 0.03) as f32
                })
                .expect("not cancelled");
            });
        });
    }
    g.finish();
}

criterion_group!(benches, noise);
criterion_main!(benches);
