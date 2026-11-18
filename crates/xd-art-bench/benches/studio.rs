//! Studio compositing: a whole frame against the rectangle one brush dab dirties.

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::Blend;
use xd_art_doc::sprite::Sprite;
use xd_art_paint::compose;
use xd_art_paint::dirty::View;

/// A square sprite with four full layers of noise, two of them blended.
fn sprite(side: u32) -> Sprite {
    let mut s = Sprite::new(side, side, ColorMode::Rgba).unwrap();
    for i in 1..4 {
        s.add_layer("l", None, i).unwrap();
    }
    let layers = s.image_layers();
    s.set_layer(layers[2], None, None, Some(180), Some(Blend::Multiply))
        .unwrap();
    s.set_layer(layers[3], None, None, None, Some(Blend::Overlay))
        .unwrap();
    let all = Rect::new(0, 0, side, side);
    let mut seed = 1u32;
    for l in layers {
        s.begin("fill");
        let id = s.ensure_cel(l, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        for y in 0..side as i32 {
            for x in 0..side as i32 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                img.set(x, y, seed | 0xff00_0000);
            }
        }
        s.commit();
    }
    s.clear_history();
    s
}

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("compose 4 layers");
    for side in [256u32, 1024] {
        let s = sprite(side);
        let mut out = compose::canvas(&s);
        g.bench_with_input(BenchmarkId::new("whole frame", side), &side, |b, _| {
            b.iter(|| compose::frame(&s, 0, out.rect(), &mut out));
        });
        let mut view = View::new(&s, 0);
        view.update(&s);
        g.bench_with_input(BenchmarkId::new("one 16x16 dab", side), &side, |b, _| {
            b.iter(|| {
                view.invalidate(Rect::new(100, 100, 16, 16));
                view.update(&s)
            });
        });
    }
    g.finish();
    // Turning and flipping the whole sprite: every cel's image is made again.
    let mut g = c.benchmark_group("whole sprite, 4 layers");
    let mut s = sprite(1024);
    g.bench_function("quarter turn 1024", |b| {
        b.iter(|| {
            s.rotate(1);
            s.undo();
        });
    });
    g.bench_function("scale 2x 1024 (Scale2x)", |b| {
        b.iter(|| {
            xd_art_paint::scale::scale_sprite(&mut s, 2, xd_art_paint::scale::Method::Scale2x)
                .unwrap();
            s.undo();
        });
    });
    g.bench_function("flip 1024", |b| {
        b.iter(|| {
            s.flip(true);
            s.undo();
        });
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
