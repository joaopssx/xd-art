//! Keeping derived layers (`xd_art_doc::derived`) up to date: an outline layer is
//! worked out again from its source, either whole or only around a changed rectangle.
//!
//! A pixel of the outline is the link's color when it is clear in the source and a
//! drawn source pixel lies within the width (counting diagonal steps as one, or only
//! steps across and down); every other pixel is clear. A change to the source inside a
//! rectangle can only change the outline within the width around it, so only that
//! larger rectangle is worked out again.
//!
//! The derived pixels are written outside any undo step, so they never become steps of
//! their own. The outline's cels are made with the link ([`link`]); a frame added later
//! has no outline cel and is left out until the link is made again.

use xd_art_doc::color::unpack;
use xd_art_doc::derived::Link;
use xd_art_doc::image::Rect;
use xd_art_doc::sprite::Sprite;

use crate::filter::cel_canvas;

/// The outline value of canvas pixel `(x, y)` for `link`, reading the source picture
/// `src` (the canvas's size).
fn value(src: &xd_art_doc::image::Image, link: &Link, x: i32, y: i32) -> [u8; 4] {
    let solid = |x: i32, y: i32| src.get(x, y).is_some_and(|v| unpack(v)[3] > 0);
    if solid(x, y) {
        return [0; 4];
    }
    let r = i32::from(link.width.clamp(1, 8));
    for dy in -r..=r {
        for dx in -r..=r {
            let near = if link.eight {
                dx.abs().max(dy.abs())
            } else {
                dx.abs() + dy.abs()
            };
            if near >= 1 && near <= r && solid(x + dx, y + dy) {
                return link.color;
            }
        }
    }
    [0; 4]
}

/// Works the outline of `link` in `frame` out again inside `area` (canvas pixels; the
/// whole canvas when `None`) grown by the width. Returns the rectangle worked out,
/// empty when the link's layers or the frame are missing.
pub fn refresh(s: &mut Sprite, link: &Link, frame: usize, area: Option<Rect>) -> Rect {
    if frame >= s.frame_count() || s.layer(link.layer).is_none() || s.layer(link.source).is_none() {
        return Rect::default();
    }
    let (w, h) = s.size();
    let canvas = Rect::new(0, 0, w, h);
    let r = i32::from(link.width.clamp(1, 8));
    let todo = match area {
        Some(a) => {
            Rect::new(a.x - r, a.y - r, a.w + 2 * r as u32, a.h + 2 * r as u32).intersect(canvas)
        }
        None => canvas,
    };
    if todo.is_empty() {
        return todo;
    }
    let src = cel_canvas(s, link.source, frame);
    let values: Vec<(i32, i32, u32)> = (todo.y..todo.bottom())
        .flat_map(|y| (todo.x..todo.right()).map(move |x| (x, y)))
        .map(|(x, y)| (x, y, s.value(value(&src, link, x, y))))
        .collect();
    let Some(cel) = s.cel(link.layer, frame).copied() else {
        return Rect::default();
    };
    let local = Rect::new(todo.x - cel.x, todo.y - cel.y, todo.w, todo.h);
    if let Some(img) = s.edit(cel.image, local) {
        for (x, y, v) in values {
            img.set(x - cel.x, y - cel.y, v);
        }
    }
    todo
}

/// Links a new outline layer called `name` above `source`, with a cel in every frame,
/// as one undo step, and works it out. Returns the link.
///
/// # Errors
///
/// The source cannot be found or the layer or cels cannot be made; nothing changes.
pub fn link(
    s: &mut Sprite,
    source: xd_art_doc::layer::LayerId,
    color: [u8; 4],
    width: u8,
    eight: bool,
) -> crate::Result<Link> {
    let parent = s
        .layer(source)
        .ok_or(crate::Error::Doc(xd_art_doc::Error::NoLayer(source.0)))?
        .parent;
    let at = s
        .children(parent)
        .iter()
        .position(|&c| c == source)
        .map_or(0, |i| i + 1);
    let (w, h) = s.size();
    s.begin("linked outline");
    let made = (|| {
        let layer = s.add_layer("outline", parent, at)?;
        for f in 0..s.frame_count() {
            s.ensure_cel(layer, f, Rect::new(0, 0, w, h))?;
        }
        let l = Link {
            layer,
            source,
            color,
            width: width.clamp(1, 8),
            eight,
        };
        s.set_links(s.links().iter().copied().chain([l]).collect());
        Ok::<_, xd_art_doc::Error>(l)
    })();
    match made {
        Ok(l) => {
            s.commit();
            refresh_all(s);
            Ok(l)
        }
        Err(e) => {
            s.rollback();
            Err(e.into())
        }
    }
}

/// Works out every derived layer whose source is `source` in `frame` inside `area`.
/// Returns the union of what was worked out.
pub fn follow(
    s: &mut Sprite,
    source: xd_art_doc::layer::LayerId,
    frame: usize,
    area: Option<Rect>,
) -> Rect {
    let links: Vec<Link> = s
        .links()
        .iter()
        .copied()
        .filter(|l| l.source == source)
        .collect();
    links.iter().fold(Rect::default(), |acc, l| {
        acc.union(refresh(s, l, frame, area))
    })
}

/// Works out every derived layer in every frame, whole: after an undo, a redo or
/// opening a file.
pub fn refresh_all(s: &mut Sprite) {
    let links: Vec<Link> = s.links().to_vec();
    for l in &links {
        for f in 0..s.frame_count() {
            refresh(s, l, f, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    fn setup() -> (Sprite, Link) {
        let mut s = Sprite::new(20, 20, ColorMode::Rgba).unwrap();
        let src = s.image_layers()[0];
        let l = link(&mut s, src, [0, 0, 0, 255], 1, true).unwrap();
        (s, l)
    }

    fn dot(s: &mut Sprite, layer: xd_art_doc::layer::LayerId, at: (i32, i32)) {
        s.begin("dot");
        let id = s.ensure_cel(layer, 0, Rect::new(0, 0, 20, 20)).unwrap();
        s.edit(id, Rect::new(at.0, at.1, 1, 1))
            .unwrap()
            .set(at.0, at.1, pack([255, 0, 0, 255]));
        s.commit();
    }

    fn ring(s: &Sprite, link: &Link) -> Vec<(u32, u32)> {
        let img = cel_canvas(s, link.layer, 0);
        (0..20)
            .flat_map(|y| (0..20).map(move |x| (x, y)))
            .filter(|&(x, y)| unpack(img.at(x, y))[3] > 0)
            .collect()
    }

    #[test]
    fn painting_one_pixel_updates_only_the_ring_around_it() {
        let (mut s, link) = setup();
        dot(&mut s, link.source, (5, 5));
        refresh(&mut s, &link, 0, None);
        let first = ring(&s, &link);
        assert_eq!(first.len(), 8);
        let steps = s.history().done().count();
        dot(&mut s, link.source, (14, 12));
        let done = follow(&mut s, link.source, 0, Some(Rect::new(14, 12, 1, 1)));
        assert_eq!(done, Rect::new(13, 11, 3, 3), "only around the new pixel");
        let both = ring(&s, &link);
        assert_eq!(both.len(), 16);
        assert!(first.iter().all(|p| both.contains(p)), "the old ring stays");
        assert_eq!(
            s.history().done().count(),
            steps + 1,
            "only the dot is a step"
        );
    }

    #[test]
    fn undo_and_redo_are_followed_by_working_it_out_again() {
        let (mut s, link) = setup();
        dot(&mut s, link.source, (3, 3));
        refresh_all(&mut s);
        s.undo();
        refresh_all(&mut s);
        assert!(ring(&s, &link).is_empty());
        let four = Link {
            eight: false,
            width: 2,
            ..link
        };
        s.set_links(vec![four]);
        dot(&mut s, four.source, (10, 10));
        refresh_all(&mut s);
        assert_eq!(ring(&s, &four).len(), 12, "a diamond of reach two");
    }
}
