//! Noise speed: filling a buffer with 2D simplex noise, and whole noise pictures of
//! four octaves, on every core.

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use xd_art_core::cancel::Cancel;
use xd_art_gen::noise::field::{Field, Kind};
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
    let mut g = c.benchmark_group("noise picture, 4 octaves");
    g.sample_size(10);
    for kind in [Kind::Simplex, Kind::Perlin] {
        let f = Field {
            kind,
            ..Field::default()
        };
        for side in [256u32, 1024] {
            let mut buf = vec![0f32; (side * side) as usize];
            let id = BenchmarkId::new(format!("{kind:?}").to_lowercase(), side);
            g.bench_function(id, |b| {
                b.iter(|| {
                    f.values_into(&mut buf, (side, side), None, &cancel)
                        .expect("not cancelled");
                });
            });
        }
    }
    g.finish();
}

criterion_group!(benches, noise);
criterion_main!(benches);
