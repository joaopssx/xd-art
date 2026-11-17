//! Sprite sheet layout: 200 frames of 32x32, every other one a repeat, laid out without
//! encoding, the work the sheet dialog redoes on every change.

use criterion::{Criterion, criterion_group, criterion_main};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::sheet::{Layout, Sheet, plan};

fn sprite() -> Sprite {
    let mut s = Sprite::new(32, 32, ColorMode::Rgba).unwrap();
    let l = s.image_layers()[0];
    let mut seed = 1u32;
    for f in 0..200 {
        if f > 0 {
            s.add_frame(f);
        }
        // Frames 2k and 2k+1 get the same drawing, of a size that varies.
        let side = 8 + (f as u32 / 2) % 24;
        let r = Rect::new(0, 0, side, side);
        s.begin("fill");
        let id = s.ensure_cel(l, f, r).unwrap();
        let img = s.edit(id, r).unwrap();
        let mut local = seed;
        for y in 0..side as i32 {
            for x in 0..side as i32 {
                local ^= local << 13;
                local ^= local >> 17;
                local ^= local << 5;
                img.set(x, y, local | 0xff00_0000);
            }
        }
        if f % 2 == 1 {
            seed = local;
        }
        s.commit();
    }
    s.clear_history();
    s
}

fn bench(c: &mut Criterion) {
    let s = sprite();
    let mut g = c.benchmark_group("sheet plan 200 frames");
    for (name, merge) in [("packed", false), ("packed, merged", true)] {
        let sheet = Sheet {
            layout: Layout::MaxRects,
            merge,
            ..Sheet::default()
        };
        g.bench_function(name, |b| b.iter(|| plan(&s, &sheet).unwrap()));
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
