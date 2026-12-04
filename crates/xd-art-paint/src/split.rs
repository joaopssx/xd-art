//! Splitting a layer into one layer per channel or per color, joining split channels
//! back, and interlacing two layers line by line.
//!
//! Every operation writes new layers and is one undo step.
//!
//! - By RGB: a layer each for red, green and blue, as grays or in their own color. In
//!   color the green and blue layers add over the red one, so the group looks like the
//!   original.
//! - By LAB: a layer each for L, a and b as grays (a and b with 128 for zero).
//! - By color: a layer for each distinct color, up to a limit, so nobody makes hundreds
//!   of layers by mistake.

use std::collections::BTreeMap;

use xd_art_core::cielab::{self, Lab};
use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Blend, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::filter::cel_canvas;
use crate::stroke::drawable;
use crate::{Error, Result};

/// How a layer is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Split {
    /// Red, green and blue; in their own colors with `colored`, as grays without.
    Rgb {
        /// Each channel in its color, added together, instead of gray.
        colored: bool,
    },
    /// L, a and b as grays.
    Lab,
    /// One layer per distinct color, at most this many.
    Colors(usize),
}

/// What [`split`] would make from `layer` in `frames`: the layers' names and, for each,
/// one picture per frame.
fn parts(
    s: &Sprite,
    layer: LayerId,
    frames: &[usize],
    how: Split,
) -> Result<Vec<(String, Vec<Image>)>> {
    let pics: Vec<Image> = frames.iter().map(|&f| cel_canvas(s, layer, f)).collect();
    let each = |name: &str, f: &dyn Fn(Rgba) -> Rgba| {
        let imgs = pics
            .iter()
            .map(|p| {
                let mut out = p.clone();
                for y in 0..p.height() {
                    for x in 0..p.width() {
                        let c = unpack(p.at(x, y));
                        out.set(
                            x as i32,
                            y as i32,
                            pack(if c[3] == 0 { [0; 4] } else { f(c) }),
                        );
                    }
                }
                out
            })
            .collect();
        (name.to_owned(), imgs)
    };
    Ok(match how {
        Split::Rgb { colored } => (0..3)
            .map(|k| {
                let name = ["red", "green", "blue"][k];
                each(name, &|c: Rgba| {
                    let v = c[k];
                    if colored {
                        let mut o = [0, 0, 0, c[3]];
                        o[k] = v;
                        o
                    } else {
                        [v, v, v, c[3]]
                    }
                })
            })
            .collect(),
        Split::Lab => (0..3)
            .map(|k| {
                let name = ["L", "a", "b"][k];
                each(name, &|c: Rgba| {
                    let l = cielab::from_srgb(cielab::unit([c[0], c[1], c[2]]));
                    let v = match k {
                        0 => l.l * 2.55,
                        1 => l.a + 128.0,
                        _ => l.b + 128.0,
                    }
                    .round()
                    .clamp(0.0, 255.0) as u8;
                    [v, v, v, c[3]]
                })
            })
            .collect(),
        Split::Colors(most) => {
            let mut seen = BTreeMap::new();
            for p in &pics {
                for v in p.pixels() {
                    let c = unpack(v);
                    if c[3] > 0 {
                        *seen.entry(c).or_insert(0u64) += 1;
                    }
                }
            }
            if seen.len() > most {
                return Err(Error::TooMany(seen.len()));
            }
            seen.keys()
                .map(|&want| {
                    let name = format!("#{:02x}{:02x}{:02x}", want[0], want[1], want[2]);
                    each(&name, &|c: Rgba| if c == want { c } else { [0; 4] })
                })
                .collect()
        }
    })
}

/// Splits `layer` in `frames` as `how` says into new layers in a new group just above
/// it, as one undo step. Returns the group and its layers, top first.
///
/// # Errors
///
/// `layer` is not an image layer, a frame is past the end, splitting by color would
/// make more layers than its limit ([`Error::TooMany`] says how many), or the sprite
/// refused a change; nothing changes then.
pub fn split(
    s: &mut Sprite,
    layer: LayerId,
    frames: &[usize],
    how: Split,
) -> Result<(LayerId, Vec<LayerId>)> {
    drawable(s, layer)?;
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let made = parts(s, layer, frames, how)?;
    let name = s.layer(layer).map_or_else(String::new, |l| l.name.clone());
    let colored = matches!(how, Split::Rgb { colored: true });
    s.begin("split layer");
    let r = (|| {
        let parent = s.layer(layer).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == layer)
            .map_or(0, |i| i + 1);
        let group = s.add_group(&format!("{name} split"), parent, at)?;
        let mut layers = Vec::new();
        for (i, (part, imgs)) in made.iter().enumerate() {
            let l = s.add_layer(part, Some(group), i)?;
            if colored && i > 0 {
                s.set_layer(l, None, None, None, Some(Blend::Addition))?;
            }
            write(s, l, frames, imgs)?;
            layers.push(l);
        }
        layers.reverse();
        Ok((group, layers))
    })();
    finish(s, r)
}

fn write(s: &mut Sprite, l: LayerId, frames: &[usize], imgs: &[Image]) -> Result<()> {
    let (w, h) = s.size();
    let all = Rect::new(0, 0, w, h);
    for (&f, img) in frames.iter().zip(imgs) {
        if img.pixels().all(|v| unpack(v)[3] == 0) {
            continue;
        }
        let values: Vec<u32> = img.pixels().map(|v| s.value(unpack(v))).collect();
        let id = s.ensure_cel(l, f, all)?;
        if let Some(t) = s.edit(id, all) {
            for (i, v) in values.into_iter().enumerate() {
                t.set((i as u32 % w) as i32, (i as u32 / w) as i32, v);
            }
        }
    }
    Ok(())
}

fn finish<T>(s: &mut Sprite, r: Result<T>) -> Result<T> {
    match r {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    r
}

/// What three split layers join into: by RGB, red from the first, green from the
/// second and blue from the third (each layer's brightest channel, so gray and colored
/// splits both work); by LAB, L, a and b from the three grays.
#[must_use]
pub fn join(parts: [Rgba; 3], lab: bool) -> Rgba {
    let a = parts.iter().map(|c| c[3]).max().unwrap_or(0);
    if a == 0 {
        return [0; 4];
    }
    let v = parts.map(|c| c[0].max(c[1]).max(c[2]));
    if lab {
        let l = Lab {
            l: f64::from(v[0]) / 2.55,
            a: f64::from(v[1]) - 128.0,
            b: f64::from(v[2]) - 128.0,
        };
        let [r, g, b] = cielab::bytes(cielab::to_srgb(l).0);
        [r, g, b, a]
    } else {
        [v[0], v[1], v[2], a]
    }
}

/// Joins three split layers (red, green, blue or L, a, b, in that order) back into one
/// new layer above the first, in `frames`, as one undo step.
///
/// # Errors
///
/// A layer is missing, a frame is past the end, or the sprite refused a change.
pub fn merge(s: &mut Sprite, layers: [LayerId; 3], frames: &[usize], lab: bool) -> Result<LayerId> {
    for l in layers {
        if s.layer(l).is_none() {
            return Err(Error::Doc(xd_art_doc::Error::NoLayer(l.0)));
        }
    }
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let imgs: Vec<Image> = frames
        .iter()
        .map(|&f| {
            let p = layers.map(|l| cel_canvas(s, l, f));
            let mut out = p[0].clone();
            for y in 0..out.height() {
                for x in 0..out.width() {
                    let c = join(p.each_ref().map(|i| unpack(i.at(x, y))), lab);
                    out.set(x as i32, y as i32, pack(c));
                }
            }
            out
        })
        .collect();
    s.begin("merge channels");
    let r = (|| {
        let parent = s.layer(layers[0]).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == layers[0])
            .map_or(0, |i| i + 1);
        let l = s.add_layer("merged", parent, at)?;
        write(s, l, frames, &imgs)?;
        Ok(l)
    })();
    finish(s, r)
}

/// Lines of `a` and `b` taken in turn onto a new layer above `b`: even rows from `a`
/// and odd ones from `b`, or columns with `columns`, as one undo step. For a scanline
/// look, or a picture that changes as the viewer moves behind a line screen.
///
/// # Errors
///
/// A layer is missing, a frame is past the end, or the sprite refused a change.
pub fn interlace(
    s: &mut Sprite,
    a: LayerId,
    b: LayerId,
    frames: &[usize],
    columns: bool,
) -> Result<LayerId> {
    for l in [a, b] {
        if s.layer(l).is_none() {
            return Err(Error::Doc(xd_art_doc::Error::NoLayer(l.0)));
        }
    }
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let imgs: Vec<Image> = frames
        .iter()
        .map(|&f| {
            let (pa, pb) = (cel_canvas(s, a, f), cel_canvas(s, b, f));
            let mut out = pa.clone();
            for y in 0..out.height() {
                for x in 0..out.width() {
                    let odd = if columns { x % 2 == 1 } else { y % 2 == 1 };
                    out.set(
                        x as i32,
                        y as i32,
                        if odd { pb.at(x, y) } else { pa.at(x, y) },
                    );
                }
            }
            out
        })
        .collect();
    s.begin("interlace");
    let r = (|| {
        let parent = s.layer(b).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == b)
            .map_or(0, |i| i + 1);
        let l = s.add_layer("interlaced", parent, at)?;
        write(s, l, frames, &imgs)?;
        Ok(l)
    })();
    finish(s, r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn sprite(px: &[Rgba]) -> (Sprite, LayerId) {
        let mut s = Sprite::new(px.len() as u32, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let all = Rect::new(0, 0, px.len() as u32, 1);
        let id = s.ensure_cel(l, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        for (x, c) in px.iter().enumerate() {
            img.set(x as i32, 0, pack(*c));
        }
        s.clear_history();
        (s, l)
    }

    fn at(s: &Sprite, l: LayerId, x: u32) -> Rgba {
        unpack(cel_canvas(s, l, 0).at(x, 0))
    }

    #[test]
    fn rgb_splits_and_joins_back() {
        let px = [[200, 100, 50, 255], [0, 0, 0, 0]];
        let (mut s, l) = sprite(&px);
        let (_, parts) = split(&mut s, l, &[0], Split::Rgb { colored: false }).unwrap();
        assert_eq!(parts.len(), 3);
        let [b, g, r] = [parts[0], parts[1], parts[2]];
        assert_eq!(at(&s, r, 0), [200, 200, 200, 255]);
        assert_eq!(at(&s, b, 0), [50, 50, 50, 255]);
        assert_eq!(at(&s, r, 1)[3], 0, "clear stays clear");
        let m = merge(&mut s, [r, g, b], &[0], false).unwrap();
        assert_eq!(at(&s, m, 0), px[0]);
        assert_eq!(
            s.history().done().collect::<Vec<_>>(),
            ["split layer", "merge channels"]
        );
    }

    #[test]
    fn colored_splits_add_back_to_the_picture() {
        let (mut s, l) = sprite(&[[200, 100, 50, 255]]);
        let (_, parts) = split(&mut s, l, &[0], Split::Rgb { colored: true }).unwrap();
        assert_eq!(at(&s, parts[1], 0), [0, 100, 0, 255]);
        let blends: Vec<Blend> = parts.iter().map(|&p| s.layer(p).unwrap().blend).collect();
        assert_eq!(blends, [Blend::Addition, Blend::Addition, Blend::Normal]);
    }

    #[test]
    fn lab_splits_join_back_close() {
        let c = [180, 60, 90, 255];
        let (mut s, l) = sprite(&[c]);
        let (_, parts) = split(&mut s, l, &[0], Split::Lab).unwrap();
        let m = merge(&mut s, [parts[2], parts[1], parts[0]], &[0], true).unwrap();
        let back = at(&s, m, 0);
        assert!((0..3).all(|k| back[k].abs_diff(c[k]) <= 3), "{back:?}");
    }

    #[test]
    fn splitting_by_color_has_a_limit() {
        let (mut s, l) = sprite(&[[1, 1, 1, 255], [2, 2, 2, 255], [1, 1, 1, 255]]);
        let (_, parts) = split(&mut s, l, &[0], Split::Colors(8)).unwrap();
        assert_eq!(parts.len(), 2);
        let (mut s, l) = sprite(&[[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255]]);
        assert!(matches!(
            split(&mut s, l, &[0], Split::Colors(2)),
            Err(Error::TooMany(3))
        ));
        assert_eq!(s.history().done().count(), 0, "nothing made");
    }

    #[test]
    fn interlacing_takes_lines_in_turn() {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        let a = s.image_layers()[0];
        let b = s.add_layer("b", None, 1).unwrap();
        let all = Rect::new(0, 0, 2, 2);
        for (l, c) in [(a, [255, 0, 0, 255]), (b, [0, 0, 255, 255])] {
            let id = s.ensure_cel(l, 0, all).unwrap();
            s.edit(id, all).unwrap().fill(pack(c));
        }
        let rows = interlace(&mut s, a, b, &[0], false).unwrap();
        let p = cel_canvas(&s, rows, 0);
        assert_eq!(
            (unpack(p.at(1, 0)), unpack(p.at(1, 1))),
            ([255, 0, 0, 255], [0, 0, 255, 255])
        );
        let cols = interlace(&mut s, a, b, &[0], true).unwrap();
        let p = cel_canvas(&s, cols, 0);
        assert_eq!(
            (unpack(p.at(0, 1)), unpack(p.at(1, 1))),
            ([255, 0, 0, 255], [0, 0, 255, 255])
        );
    }
}
