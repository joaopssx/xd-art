//! Every reader against damaged input, and `.xda` round trips of random sprites.
//!
//! The damaged files start from good ones and get cut, have bytes flipped, chunks
//! repeated or random bytes appended; on top of that come plain random bytes. A reader
//! may refuse any of them, but must never panic, and must stay within its limits. The
//! fuzz targets in `fuzz/` run the same readers for as long as one likes; this test is
//! the part that runs on every `cargo test`.

use proptest::prelude::*;
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::Blend;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::Sprite;
use xd_art_doc::tag::{Direction, Tag};
use xd_art_fmt::container::Limits;
use xd_art_fmt::gif::{self, Palettes};
use xd_art_fmt::palette::{self, Format};
use xd_art_fmt::{png, sheet, xda};

/// A small sprite with layers, frames, links, a tag and a few colors.
fn sample(mode: ColorMode) -> Sprite {
    let mut s = Sprite::new(9, 7, mode).unwrap();
    if mode == ColorMode::Indexed {
        let mut p = Palette::new([
            [0; 4],
            [200, 30, 30, 255],
            [30, 200, 30, 255],
            [30, 30, 200, 128],
        ]);
        p.set_transparent(Some(0));
        s.set_palette(p).unwrap();
    }
    let base = s.image_layers()[0];
    let top = s.add_layer("top", None, 1).unwrap();
    s.set_layer(top, None, None, Some(150), Some(Blend::Screen))
        .unwrap();
    s.add_frame(1);
    for (l, f, r, c) in [
        (base, 0, Rect::new(0, 0, 5, 4), [200, 30, 30, 255]),
        (top, 1, Rect::new(3, 2, 6, 5), [30, 30, 200, 128]),
    ] {
        s.begin("x");
        let id = s.ensure_cel(l, f, r).unwrap();
        let v = s.value(c);
        let at = *s.cel(l, f).unwrap();
        s.edit(id, r.shift(-at.x, -at.y)).unwrap().fill(v);
        s.commit();
    }
    s.link_cel(base, 0, 1).unwrap();
    s.add_tag(Tag {
        name: "t".into(),
        from: 0,
        to: 1,
        color: [1, 2, 3],
        direction: Direction::Forward,
        repeat: 0,
    })
    .unwrap();
    s
}

/// Good files of every kind the readers take.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let s = sample(ColorMode::Indexed);
    let rgba = sample(ColorMode::Rgba);
    vec![
        ("xda", xda::save(&s)),
        ("xda", xda::save(&rgba)),
        ("png", png::indexed(&s, 0, 1).unwrap()),
        ("png", png::frame(&rgba, 1, 1).unwrap()),
        ("gif", gif::write_all(&s, Palettes::Global, 1).unwrap()),
        ("gif", gif::write_all(&rgba, Palettes::Local, 1).unwrap()),
        (
            "sheet",
            sheet::export(&rgba, &sheet::Sheet::default(), "a.png")
                .unwrap()
                .png,
        ),
        ("gpl", palette::write(s.palette(), Format::Gpl).unwrap()),
        ("pal", palette::write(s.palette(), Format::Pal).unwrap()),
        ("hex", palette::write(s.palette(), Format::Hex).unwrap()),
    ]
}

/// Small limits, so a file that claims a lot is refused instead of allocated.
fn limits() -> Limits {
    Limits {
        bytes: 1 << 20,
        chunks: 1000,
        side: 256,
    }
}

/// Runs the reader for `kind` on `bytes`; the result does not matter, a panic does.
fn read(kind: &str, bytes: &[u8]) {
    let l = limits();
    match kind {
        "xda" => drop(xda::load(bytes, &l)),
        "png" => drop(png::sprite(bytes, &l)),
        "gif" => drop(gif::read(bytes, &l)),
        "sheet" => drop(sheet::import_grid(bytes, (9, 7), 0, 0, &l)),
        "gpl" => drop(palette::read(bytes, Format::Gpl, &l)),
        "pal" => drop(palette::read(bytes, Format::Pal, &l)),
        _ => drop(palette::read(bytes, Format::Hex, &l)),
    }
}

#[test]
fn every_good_file_reads() {
    let l = limits();
    for (kind, bytes) in files() {
        match kind {
            "xda" => assert!(xda::load(&bytes, &l).is_ok()),
            "png" => assert!(png::sprite(&bytes, &l).is_ok()),
            "gif" => assert!(gif::read(&bytes, &l).is_ok()),
            "sheet" => assert!(sheet::import_grid(&bytes, (9, 7), 0, 0, &l).is_ok()),
            _ => {}
        }
    }
}

#[test]
fn every_cut_of_every_file() {
    for (kind, bytes) in files() {
        for cut in 0..bytes.len() {
            read(kind, &bytes[..cut]);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    #[test]
    fn flipped_bytes(which in 0usize..10, flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8)) {
        let (kind, mut bytes) = files().swap_remove(which);
        for (at, v) in flips {
            let i = at.index(bytes.len());
            bytes[i] ^= v | 1;
        }
        read(kind, &bytes);
    }

    #[test]
    fn spliced_and_padded(which in 0usize..10, from in any::<prop::sample::Index>(), len in 0usize..64, tail in prop::collection::vec(any::<u8>(), 0..64)) {
        let (kind, bytes) = files().swap_remove(which);
        let a = from.index(bytes.len());
        let b = (a + len).min(bytes.len());
        let mut out = bytes[..b].to_vec();
        out.extend_from_slice(&bytes[a..]);
        out.extend_from_slice(&tail);
        read(kind, &out);
    }

    #[test]
    fn random_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512), which in 0usize..10) {
        read(files()[which].0, &bytes);
        // Random bytes behind a valid header reach the chunk and image code.
        let mut xda = xd_art_fmt::container::MAGIC.to_vec();
        xda.extend_from_slice(&[1, 0, 0, 0]);
        xda.extend_from_slice(&bytes);
        read("xda", &xda);
    }

    #[test]
    fn xda_round_trips_random_sprites(w in 1u32..20, h in 1u32..20, frames in 1usize..4, dots in prop::collection::vec((0i32..20, 0i32..20, 0usize..4, any::<u32>()), 0..30), mode in 0usize..3) {
        let mode = ColorMode::ALL[mode];
        let mut s = Sprite::new(w, h, mode).unwrap();
        if mode == ColorMode::Indexed {
            s.set_palette(Palette::new((0..8u8).map(|i| [i * 30, 255 - i * 30, i, 255]))).unwrap();
        }
        let l = s.image_layers()[0];
        for f in 1..frames {
            s.add_frame(f);
        }
        for (x, y, f, v) in dots {
            let f = f % frames;
            let v = match mode {
                ColorMode::Indexed => v % 8,
                ColorMode::Gray => v & 0xffff,
                ColorMode::Rgba => v,
            };
            s.begin("dot");
            if let Ok(id) = s.ensure_cel(l, f, Rect::new(x, y, 1, 1)) {
                let c = *s.cel(l, f).unwrap();
                if let Some(img) = s.edit(id, Rect::new(x - c.x, y - c.y, 1, 1)) {
                    img.set(x - c.x, y - c.y, v);
                }
            }
            s.commit();
        }
        let back = xda::load(&xda::save(&s), &Limits::default()).unwrap();
        prop_assert_eq!(back.size(), s.size());
        prop_assert_eq!(back.frame_count(), s.frame_count());
        let l2 = back.image_layers()[0];
        for f in 0..frames {
            let a = s.cel_image(l, f).map(|i| i.pixels().collect::<Vec<_>>());
            let b = back.cel_image(l2, f).map(|i| i.pixels().collect::<Vec<_>>());
            prop_assert_eq!(a, b);
            prop_assert_eq!(s.cel(l, f).map(|c| (c.x, c.y)), back.cel(l2, f).map(|c| (c.x, c.y)));
        }
    }
}
