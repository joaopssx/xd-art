//! Compositing compared with reference images in `tests/golden/`.
//!
//! The scenes are synthetic (gradients and flat shapes) and small. When a result
//! differs, the test says how many pixels differ, by how much at most and where the
//! first one is, and writes the result next to the target directory for a look. After a
//! deliberate change, `scripts/bless-paint-goldens.sh` rewrites the references; check
//! the new images before committing them.

use std::path::PathBuf;

use xd_art_doc::color::{self, ColorMode, Rgba};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Blend, LayerId};
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::Sprite;
use xd_art_paint::compose;
use xd_art_paint::onion::{self, Onion};

const SIDE: u32 = 24;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Fills layer `l` in frame `f` from a function of the pixel position.
fn paint(s: &mut Sprite, l: LayerId, f: usize, r: Rect, c: impl Fn(i32, i32) -> Option<Rgba>) {
    s.begin("paint");
    let id = s.ensure_cel(l, f, r).unwrap();
    let at = *s.cel(l, f).unwrap();
    let values: Vec<(i32, i32, u32)> = (r.y..r.bottom())
        .flat_map(|y| (r.x..r.right()).map(move |x| (x, y)))
        .filter_map(|(x, y)| c(x, y).map(|c| (x - at.x, y - at.y, s.value(c))))
        .collect();
    let img = s.edit(id, r.shift(-at.x, -at.y)).unwrap();
    for (x, y, v) in values {
        img.set(x, y, v);
    }
    s.commit();
}

/// A horizontal color ramp below and a vertical one with falling alpha on top, so every
/// mode meets many pairs of colors and alphas.
fn ramps(mode: Blend) -> Sprite {
    let mut s = Sprite::new(SIDE, SIDE, ColorMode::Rgba).unwrap();
    let bottom = s.image_layers()[0];
    let all = Rect::new(0, 0, SIDE, SIDE);
    let k = 255 / (SIDE as i32 - 1);
    paint(&mut s, bottom, 0, all, |x, y| {
        Some([(x * k) as u8, 64 + (y * 4) as u8, 200 - (x * 6) as u8, 255])
    });
    let top = s.add_layer("top", None, 1).unwrap();
    paint(&mut s, top, 0, all, |x, y| {
        Some([
            255 - (y * k) as u8,
            (x * 9) as u8,
            (y * k) as u8,
            255 - (x * k) as u8,
        ])
    });
    s.set_layer(top, None, None, Some(220), Some(mode)).unwrap();
    s
}

fn to_rgba(img: &Image) -> Vec<u8> {
    img.pixels().flat_map(color::unpack).collect()
}

fn check(name: &str, img: &Image) {
    let actual = to_rgba(img);
    let path = dir().join(format!("{name}.png"));
    if std::env::var_os("XD_ART_BLESS").is_some() {
        write_png(&path, img.width(), img.height(), &actual);
        return;
    }
    let (w, h, expected) = read_png(&path)
        .unwrap_or_else(|| panic!("{name}: no reference, run scripts/bless-paint-goldens.sh"));
    assert_eq!((w, h), (img.width(), img.height()), "{name}: size differs");
    let mut count = 0;
    let mut worst = 0;
    let mut first = None;
    for (i, (a, b)) in actual.chunks(4).zip(expected.chunks(4)).enumerate() {
        let d = a
            .iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        if d > 0 {
            count += 1;
            worst = worst.max(d);
            first.get_or_insert((i as u32 % w, i as u32 / w, a.to_vec(), b.to_vec()));
        }
    }
    if count > 0 {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.actual.png"));
        write_png(&out, w, h, &actual);
        let (x, y, a, b) = first.unwrap_or_default();
        panic!(
            "{name}: {count} pixels differ, by up to {worst}; first at ({x}, {y}): got {a:?}, want {b:?}. Result written to {}",
            out.display()
        );
    }
}

fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

fn read_png(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut buf = vec![0; dec.output_buffer_size()?];
    let info = dec.next_frame(&mut buf).ok()?;
    (info.color_type == png::ColorType::Rgba)
        .then(|| (info.width, info.height, buf[..info.buffer_size()].to_vec()))
}

#[test]
fn every_blend_mode() {
    for mode in Blend::ALL {
        check(
            &format!("blend-{}", mode.name()),
            &compose::frame_image(&ramps(mode), 0),
        );
    }
}

#[test]
fn nested_groups_with_opacity() {
    let mut s = Sprite::new(SIDE, SIDE, ColorMode::Rgba).unwrap();
    let base = s.image_layers()[0];
    paint(&mut s, base, 0, Rect::new(0, 0, SIDE, SIDE), |x, y| {
        Some(if (x / 4 + y / 4) % 2 == 0 {
            [30, 30, 60, 255]
        } else {
            [220, 220, 200, 255]
        })
    });
    let outer = s.add_group("outer", None, 1).unwrap();
    let inner = s.add_group("inner", Some(outer), 0).unwrap();
    let a = s.add_layer("a", Some(inner), 0).unwrap();
    let b = s.add_layer("b", Some(outer), 1).unwrap();
    paint(&mut s, a, 0, Rect::new(2, 2, 14, 14), |_, _| {
        Some([255, 40, 40, 255])
    });
    paint(&mut s, b, 0, Rect::new(8, 8, 14, 14), |x, _| {
        Some([40, 200, 80, (x * 10) as u8])
    });
    s.set_layer(inner, None, None, Some(170), Some(Blend::Screen))
        .unwrap();
    s.set_layer(outer, None, None, Some(200), Some(Blend::Multiply))
        .unwrap();
    check("groups", &compose::frame_image(&s, 0));
}

#[test]
fn onion_skin() {
    let mut s = Sprite::new(SIDE, SIDE, ColorMode::Rgba).unwrap();
    let l = s.image_layers()[0];
    for f in 0..5 {
        if f > 0 {
            s.add_frame(f);
        }
        let x = 2 + f as i32 * 4;
        paint(&mut s, l, f, Rect::new(x, 6, 6, 12), |_, y| {
            Some([240, 240, 240, 255 - (y * 6) as u8])
        });
    }
    let mut out = compose::canvas(&s);
    let all = out.rect();
    let o = Onion {
        before: 2,
        after: 2,
        opacity: 140,
        ..Onion::default()
    };
    onion::frame(&s, 2, all, &mut out, &o);
    check("onion", &out);
}

#[test]
fn indexed_and_gray() {
    let mut s = Sprite::new(SIDE, SIDE, ColorMode::Indexed).unwrap();
    let mut p = Palette::new([
        [0, 0, 0, 0],
        [20, 12, 28, 255],
        [68, 36, 52, 255],
        [133, 76, 48, 255],
        [210, 125, 44, 255],
        [222, 238, 214, 255],
    ]);
    p.set_transparent(Some(0));
    s.set_palette(p).unwrap();
    let bottom = s.image_layers()[0];
    paint(&mut s, bottom, 0, Rect::new(0, 0, SIDE, SIDE), |x, _| {
        Some(s_color(x))
    });
    let top = s.add_layer("top", None, 1).unwrap();
    paint(&mut s, top, 0, Rect::new(4, 4, 16, 16), |_, _| {
        Some([222, 238, 214, 255])
    });
    s.set_layer(top, None, None, Some(110), None).unwrap();
    check("indexed-shown", &compose::frame_image(&s, 0));
    let native = compose::frame_native(&s, 0);
    let as_rgba = Image::from_bytes(
        SIDE,
        SIDE,
        ColorMode::Rgba,
        native.pixels().flat_map(|v| s.rgba(v)).collect(),
    )
    .unwrap();
    check("indexed-native", &as_rgba);
    s.set_mode(ColorMode::Gray).unwrap();
    check("gray", &compose::frame_image(&s, 0));
}

fn s_color(x: i32) -> Rgba {
    [
        [20, 12, 28, 255],
        [68, 36, 52, 255],
        [133, 76, 48, 255],
        [210, 125, 44, 255],
    ][(x / 6) as usize % 4]
}
