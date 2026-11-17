//! Sprite sheet layout: 200 frames of 32x32, every other one a repeat, laid out without
//! encoding, the work the sheet dialog redoes on every change.

use criterion::{Criterion, criterion_group, criterion_main};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::grid::detect;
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
    // Guessing the grid of a 1024x1024 sheet: 64x64 cells of 16, a 10x10 drawing in each.
    let mut img = xd_art_doc::image::Image::new(1024, 1024, ColorMode::Rgba).unwrap();
    for cy in 0..64 {
        for cx in 0..64 {
            for y in 0..10 {
                for x in 0..10 {
                    img.put(cx * 16 + 3 + x, cy * 16 + 3 + y, 0xff00_80ff);
                }
            }
        }
    }
    c.bench_function("guess the grid of a 1024x1024 sheet", |b| {
        b.iter(|| detect(&img).unwrap());
    });
    // The slow case: one drawing over the whole sheet, nothing to find.
    let mut full = xd_art_doc::image::Image::new(1024, 1024, ColorMode::Rgba).unwrap();
    full.fill(0xff00_80ff);
    c.bench_function("guess the grid of a 1024x1024 drawing", |b| {
        b.iter(|| assert!(detect(&full).is_none()));
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
