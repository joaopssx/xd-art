//! Strokes: drawing on a layer from pointer down to pointer up.
//!
//! A [`Stroke`] opens one transaction on the sprite when it starts and closes it when it
//! ends, so a whole stroke is one undo step. Started inside a transaction that is
//! already open, such as a script's, it joins that one and leaves closing it, or
//! putting it back, to whoever opened it. Pointer positions arrive far apart when the
//! hand moves fast; each new position is joined to the last with a line and the brush
//! is stamped on every pixel of it, so there are no gaps. A pixel is changed at most
//! once per stroke: inks that depend on the pixel's old value (shading, alpha) would
//! otherwise build up where dabs overlap.
//!
//! With pixel perfect on (one pixel brushes only), a freehand line never doubles up at
//! its corners: whenever the last three pixels form an L, the middle one is put back,
//! which turns the L into a diagonal step. That is the line a pixel artist would draw
//! by hand.
//!
//! A stroke usually draws on one layer. The eraser can also work on every visible layer
//! at once; erasing never creates or grows a cel, since there is nothing to erase where
//! a cel does not reach.
//!
//! The stroke keeps its own state between calls and borrows the sprite only
//! for each call, so the interface can keep the sprite where it likes.

use std::collections::{HashMap, HashSet};

use xd_art_doc::image::Rect;
use xd_art_doc::layer::{Kind, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::brush::{Brush, Mask};
use crate::ink::Ink;
use crate::line::line;
use crate::symmetry::Symmetry;
use crate::tiled::Wrap;
use crate::{Error, Result};

/// How far past the drawn area a cel grows when it has to, so a stroke heading outward
/// does not copy the image at every dab.
const GROW: i32 = 64;

/// What a stroke draws with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The brush.
    pub brush: Brush,
    /// The pixel value to draw, in the sprite's mode.
    pub color: u32,
    /// The background color, which the eraser leaves in indexed sprites without a
    /// transparent index.
    pub bg: u32,
    /// How drawn pixels combine with what is there.
    pub ink: Ink,
    /// Remove L shaped corners from freehand lines; only for one pixel brushes.
    pub pixel_perfect: bool,
    /// Mirror everything drawn.
    pub symmetry: Symmetry,
    /// Bring pixels drawn past an edge back in from the opposite one.
    pub wrap: Wrap,
    /// Where a colored brush's picture is anchored.
    pub align: crate::brush::Align,
}

/// A stroke in progress.
#[derive(Debug)]
pub struct Stroke {
    layers: Vec<LayerId>,
    frame: usize,
    mask: Mask,
    color: u32,
    bg: u32,
    ink: Ink,
    symmetry: Symmetry,
    wrap: Wrap,
    align: crate::brush::Align,
    last: Option<(i32, i32)>,
    done: HashSet<(i32, i32)>,
    dirty: Rect,
    /// Pixel perfect: the freehand path so far and what each of its pixels held.
    path: Option<Vec<(i32, i32)>>,
    old: HashMap<(LayerId, i32, i32), u32>,
    /// Whether this stroke opened the transaction, and so closes it.
    own: bool,
}

/// Checks that `layer` can be drawn on: an image layer, not locked.
///
/// # Errors
///
/// No such layer, a group, or locked.
pub fn drawable(s: &Sprite, layer: LayerId) -> Result<()> {
    match s.layer(layer) {
        Some(l) if l.kind == Kind::Image && !l.locked => Ok(()),
        Some(_) => Err(Error::NotDrawable),
        None => Err(Error::Doc(xd_art_doc::Error::NoLayer(layer.0))),
    }
}

impl Stroke {
    /// Starts a stroke on `layer` in `frame`, opening an undo step called `label`.
    ///
    /// # Errors
    ///
    /// The layer cannot be drawn on, or there is no such frame.
    pub fn begin(
        s: &mut Sprite,
        layer: LayerId,
        frame: usize,
        opts: &Options,
        label: &str,
    ) -> Result<Self> {
        Self::begin_on(s, vec![layer], frame, opts, label)
    }

    /// Starts a stroke on every visible, unlocked image layer at once, for erasing
    /// everything under the brush.
    ///
    /// # Errors
    ///
    /// No such frame, or no layer can be drawn on.
    pub fn begin_visible(
        s: &mut Sprite,
        frame: usize,
        opts: &Options,
        label: &str,
    ) -> Result<Self> {
        let layers: Vec<LayerId> = s
            .image_layers()
            .into_iter()
            .filter(|&l| s.is_shown(l) && drawable(s, l).is_ok())
            .collect();
        if layers.is_empty() {
            return Err(Error::NotDrawable);
        }
        Self::begin_on(s, layers, frame, opts, label)
    }

    fn begin_on(
        s: &mut Sprite,
        layers: Vec<LayerId>,
        frame: usize,
        opts: &Options,
        label: &str,
    ) -> Result<Self> {
        for &l in &layers {
            drawable(s, l)?;
        }
        if frame >= s.frame_count() {
            return Err(Error::Doc(xd_art_doc::Error::NoFrame(frame)));
        }
        let own = !s.history().is_open();
        s.begin(label);
        let mask = opts.brush.mask();
        let one = mask.count() == 1;
        Ok(Self {
            layers,
            frame,
            mask,
            color: opts.color,
            bg: opts.bg,
            ink: opts.ink.clone(),
            symmetry: opts.symmetry,
            wrap: opts.wrap,
            align: opts.align,
            last: None,
            done: HashSet::new(),
            dirty: Rect::default(),
            path: (opts.pixel_perfect && one).then(Vec::new),
            old: HashMap::new(),
            own,
        })
    }

    /// Continues the stroke to `p`, filling the way from the last point.
    pub fn to(&mut self, s: &mut Sprite, p: (i32, i32)) {
        let from = self.last.unwrap_or(p);
        if self.path.is_none() {
            self.line(s, from, p);
            return;
        }
        for q in line(from, p) {
            self.perfect(s, q);
        }
        self.last = Some(p);
    }

    /// Adds `p` to a pixel perfect path, taking back the corner of an L.
    fn perfect(&mut self, s: &mut Sprite, p: (i32, i32)) {
        let Some(path) = &self.path else { return };
        if path.last() == Some(&p) {
            return;
        }
        self.plot(s, &[p]);
        let Some(path) = &mut self.path else { return };
        path.push(p);
        let n = path.len();
        if n < 3 {
            return;
        }
        let (a, b, c) = (path[n - 3], path[n - 2], path[n - 1]);
        let diagonal = (a.0 - c.0).abs() == 1 && (a.1 - c.1).abs() == 1;
        let corner = (b.0 == a.0 && b.1 == c.1) || (b.1 == a.1 && b.0 == c.0);
        if diagonal && corner {
            path.remove(n - 2);
            // The stroke may have passed this pixel earlier; then it stays drawn.
            if !path.contains(&b) {
                self.unplot(s, b);
            }
        }
    }

    /// Puts back the pixel at `p` as it was before this stroke.
    fn unplot(&mut self, s: &mut Sprite, p: (i32, i32)) {
        self.done.remove(&p);
        for i in 0..self.layers.len() {
            let layer = self.layers[i];
            let Some(old) = self.old.remove(&(layer, p.0, p.1)) else {
                continue;
            };
            let Some(&cel) = s.cel(layer, self.frame) else {
                continue;
            };
            let local = Rect::new(p.0 - cel.x, p.1 - cel.y, 1, 1);
            if let Some(img) = s.edit(cel.image, local) {
                img.set(local.x, local.y, old);
            }
        }
    }

    /// Draws a straight line from `a` to `b` (for Shift and the line tool) and continues
    /// from `b`.
    pub fn line(&mut self, s: &mut Sprite, a: (i32, i32), b: (i32, i32)) {
        self.stamp(s, &line(a, b));
        self.last = Some(b);
    }

    /// Draws with `brush` from here on, for a brush that changes along the stroke.
    pub fn set_brush(&mut self, brush: &crate::brush::Brush) {
        self.mask = brush.mask();
    }

    /// Draws with pixel value `color` from here on.
    pub fn set_color(&mut self, color: u32) {
        self.color = color;
    }

    /// The last point of the stroke.
    #[must_use]
    pub fn last(&self) -> Option<(i32, i32)> {
        self.last
    }

    /// The sprite area changed since the last call, for recompositing.
    pub fn take_dirty(&mut self) -> Rect {
        std::mem::take(&mut self.dirty)
    }

    /// Stamps the brush on every point of `pts`, for shape outlines.
    pub fn stamp(&mut self, s: &mut Sprite, pts: &[(i32, i32)]) {
        if !self.mask.colors.is_empty() {
            self.stamp_colored(s, pts);
            return;
        }
        let mut px = Vec::new();
        for &(x, y) in pts {
            px.extend(self.mask.at(x, y));
        }
        self.plot(s, &px);
    }

    /// Stamps a brush that paints its own colors: every pixel, and every mirrored and
    /// wrapped copy of it, takes the color of the brush pixel it comes from.
    fn stamp_colored(&mut self, s: &mut Sprite, pts: &[(i32, i32)]) {
        let (w, h) = s.size();
        let current = s.rgba(self.color);
        let mut color: HashMap<(i32, i32), u32> = HashMap::new();
        let mut px = Vec::new();
        let canvas = self.align == crate::brush::Align::Canvas;
        for &(x, y) in pts {
            for (p, own) in self.mask.at_colored(x, y) {
                // On the canvas the color comes from the repeated picture, and a pixel
                // where the picture has a hole stays as it is.
                let own = if canvas {
                    match self.mask.pattern_at(p) {
                        Some(c) => Some(c),
                        None => continue,
                    }
                } else {
                    own
                };
                let v = s.value(self.mask.paint(own.unwrap_or(current), current));
                for q in self.symmetry.points(p) {
                    let q = self.wrap.point(q, w, h);
                    if let std::collections::hash_map::Entry::Vacant(e) = color.entry(q) {
                        e.insert(v);
                        px.push(q);
                    }
                }
            }
        }
        // The copies are worked out above, so plotting must not mirror them again.
        let (sym, wrap) = (
            std::mem::take(&mut self.symmetry),
            std::mem::take(&mut self.wrap),
        );
        let fallback = self.color;
        self.plot_with(s, &px, &|x, y| {
            color.get(&(x, y)).copied().unwrap_or(fallback)
        });
        self.symmetry = sym;
        self.wrap = wrap;
    }

    /// Sets exactly the pixels `px`, without the brush, for filled shapes.
    pub fn pixels(&mut self, s: &mut Sprite, px: &[(i32, i32)]) {
        self.plot(s, px);
    }

    /// Sets the pixels `px`, each to its own color, for gradients and procedural fills.
    pub fn pixels_with(
        &mut self,
        s: &mut Sprite,
        px: &[(i32, i32)],
        color: &dyn Fn(i32, i32) -> u32,
    ) {
        self.plot_with(s, px, color);
    }

    /// Sets the pixels `px` (sprite coordinates) that are on the canvas, in the
    /// selection when there is one, and not yet changed by this stroke.
    fn plot(&mut self, s: &mut Sprite, px: &[(i32, i32)]) {
        let c = self.color;
        self.plot_with(s, px, &move |_, _| c);
    }

    fn plot_with(&mut self, s: &mut Sprite, px: &[(i32, i32)], color: &dyn Fn(i32, i32) -> u32) {
        let (w, h) = s.size();
        let canvas = Rect::new(0, 0, w, h);
        let sel = s.selection();
        let todo: Vec<(i32, i32)> = px
            .iter()
            .flat_map(|&p| self.symmetry.points(p))
            .map(|p| self.wrap.point(p, w, h))
            .filter(|&(x, y)| canvas.contains(x, y) && sel.is_none_or(|m| m.contains(x, y)))
            .filter(|p| self.done.insert(*p))
            .collect();
        let Some(bounds) = todo
            .iter()
            .map(|&(x, y)| Rect::new(x, y, 1, 1))
            .reduce(Rect::union)
        else {
            return;
        };
        for i in 0..self.layers.len() {
            self.plot_layer(s, self.layers[i], &todo, bounds, color);
        }
        self.dirty = self.dirty.union(bounds);
    }

    fn plot_layer(
        &mut self,
        s: &mut Sprite,
        layer: LayerId,
        todo: &[(i32, i32)],
        bounds: Rect,
        color: &dyn Fn(i32, i32) -> u32,
    ) {
        let covered = s
            .cel(layer, self.frame)
            .zip(s.cel_image(layer, self.frame))
            .is_some_and(|(c, img)| c.rect(img).intersect(bounds) == bounds);
        if !covered {
            if self.ink.erases() {
                if s.cel(layer, self.frame).is_none() {
                    return;
                }
            } else {
                let area = Rect::new(
                    bounds.x - GROW,
                    bounds.y - GROW,
                    bounds.w + 2 * GROW as u32,
                    bounds.h + 2 * GROW as u32,
                );
                if s.ensure_cel(layer, self.frame, area).is_err() {
                    return;
                }
            }
        }
        let Some(&cel) = s.cel(layer, self.frame) else {
            return;
        };
        let olds: Vec<Option<u32>> = {
            let Some(img) = s.image(cel.image) else {
                return;
            };
            todo.iter()
                .map(|&(x, y)| img.get(x - cel.x, y - cel.y))
                .collect()
        };
        // Erasing the background layer paints the sprite's background color.
        let background = self.ink.erases() && s.layer(layer).is_some_and(|l| l.background);
        let paper = s.value(s.background());
        let values: Vec<Option<u32>> = todo
            .iter()
            .zip(&olds)
            .map(|(&at, o)| {
                o.map(|old| {
                    let only = self.ink == Ink::EraseOnly && old != color(at.0, at.1);
                    if background && !only {
                        paper
                    } else {
                        self.ink.apply(s, at, old, color(at.0, at.1), self.bg)
                    }
                })
            })
            .collect();
        let keep = self.path.is_some();
        if let Some(img) = s.edit(cel.image, bounds.shift(-cel.x, -cel.y)) {
            for ((&(x, y), old), new) in todo.iter().zip(&olds).zip(values) {
                let (Some(old), Some(new)) = (old, new) else {
                    continue;
                };
                if keep {
                    self.old.insert((layer, x, y), *old);
                }
                img.set(x - cel.x, y - cel.y, new);
            }
        }
    }

    /// Ends the stroke and closes its undo step. Returns the area it changed since the
    /// last [`Stroke::take_dirty`].
    pub fn end(mut self, s: &mut Sprite) -> Rect {
        if self.own {
            s.commit();
        }
        self.take_dirty()
    }

    /// Throws the stroke away, putting every pixel back. Inside a transaction it did
    /// not open, the pixels stay until that one is put back.
    pub fn cancel(self, s: &mut Sprite) {
        if self.own {
            s.rollback();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::brush::Shape;
    use xd_art_doc::color::ColorMode;

    /// A blank indexed sprite and its layer.
    pub fn blank(w: u32, h: u32) -> (Sprite, LayerId) {
        let s = Sprite::new(w, h, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        (s, l)
    }

    /// The layer's frame 0 as text: `.` for 0, the digit otherwise.
    pub fn text(s: &Sprite, l: LayerId) -> Vec<String> {
        let (w, h) = s.size();
        (0..h as i32)
            .map(|y| {
                (0..w as i32)
                    .map(|x| {
                        let v = s
                            .cel(l, 0)
                            .and_then(|c| s.cel_image(l, 0).and_then(|i| i.get(x - c.x, y - c.y)))
                            .unwrap_or(0);
                        if v == 0 {
                            '.'
                        } else {
                            char::from_digit(v % 36, 36).unwrap_or('?')
                        }
                    })
                    .collect()
            })
            .collect()
    }

    pub fn pencil(color: u32) -> Options {
        Options {
            color,
            ..Options::default()
        }
    }

    #[test]
    fn erasing_the_background_paints_its_color() {
        let mut s = Sprite::new(4, 1, ColorMode::Rgba).unwrap();
        let bg = s.image_layers()[0];
        let top = s.add_layer("top", None, 1).unwrap();
        s.set_background_layer(Some(bg)).unwrap();
        s.set_background([1, 2, 3, 255]);
        let red = xd_art_doc::color::pack([255, 0, 0, 255]);
        for l in [bg, top] {
            let mut st = Stroke::begin(&mut s, l, 0, &pencil(red), "x").unwrap();
            st.to(&mut s, (0, 0));
            st.end(&mut s);
        }
        let eraser = Options {
            ink: Ink::Erase,
            ..pencil(red)
        };
        for l in [bg, top] {
            let mut st = Stroke::begin(&mut s, l, 0, &eraser, "x").unwrap();
            st.to(&mut s, (0, 0));
            st.end(&mut s);
        }
        let px = |l| {
            xd_art_doc::color::unpack(
                s.cel_image(l, 0)
                    .unwrap()
                    .get(0 - s.cel(l, 0).unwrap().x, 0)
                    .unwrap(),
            )
        };
        assert_eq!(
            px(bg),
            [1, 2, 3, 255],
            "the background layer gets its color"
        );
        assert_eq!(px(top)[3], 0, "other layers become transparent");
    }

    #[test]
    fn colored_brushes_paint_their_own_colors_or_a_shade() {
        use crate::brush::Mask;
        use xd_art_doc::color::{pack, unpack};
        use xd_art_doc::image::Image;
        let mut s = Sprite::new(8, 4, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        // A two pixel brush: bright red, then the same red at half the light.
        let mut src = Image::new(2, 1, ColorMode::Rgba).unwrap();
        src.set(0, 0, pack([200, 0, 0, 255]));
        src.set(1, 0, pack([100, 0, 0, 255]));
        let at = |s: &Sprite, x: u32| {
            let img = xd_art_paint_compose(s);
            unpack(img.at(x, 0))
        };
        let brush = |tinted| Options {
            brush: Brush {
                shape: Shape::Custom(Mask::from_colors(&src, tinted).unwrap()),
                size: 1,
            },
            color: pack([0, 0, 255, 255]),
            ..Options::default()
        };
        let mut st = Stroke::begin(&mut s, l, 0, &brush(false), "x").unwrap();
        st.to(&mut s, (1, 0));
        st.end(&mut s);
        assert_eq!(at(&s, 1), [200, 0, 0, 255], "its own colors, not the blue");
        assert_eq!(at(&s, 2), [100, 0, 0, 255]);
        let mut st = Stroke::begin(&mut s, l, 0, &brush(true), "x").unwrap();
        st.to(&mut s, (5, 0));
        st.end(&mut s);
        assert_eq!(
            at(&s, 5),
            [0, 0, 255, 255],
            "the lightest pixel is the current color"
        );
        let half = at(&s, 6);
        assert!((120..=135).contains(&half[2]) && half[0] == 0, "{half:?}");
    }

    fn xd_art_paint_compose(s: &Sprite) -> xd_art_doc::image::Image {
        crate::compose::frame_image(s, 0)
    }

    #[test]
    fn fast_moves_leave_no_gaps() {
        let (mut s, l) = blank(8, 3);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "pencil").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (7, 2));
        assert_eq!(st.end(&mut s), Rect::new(0, 0, 8, 3));
        assert_eq!(text(&s, l), ["11......", "..1111..", "......11"]);
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["pencil"]);
        s.undo();
        assert_eq!(text(&s, l), ["........", "........", "........"]);
    }

    /// A 2x2 checker brush painted over a strip in overlapping dabs: anchored to each
    /// dab the dabs disagree where they overlap; anchored to the canvas the strip is the
    /// checker repeated without a seam, whatever the dabs' spacing.
    #[test]
    fn canvas_aligned_patterns_have_no_seams() {
        use crate::brush::{Align, Brush, Mask, Shape};
        let (a, b) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        let mut img =
            xd_art_doc::image::Image::new(2, 2, xd_art_doc::color::ColorMode::Rgba).unwrap();
        for (x, y, c) in [(0, 0, a), (1, 0, b), (0, 1, b), (1, 1, a)] {
            img.set(x, y, xd_art_doc::color::pack(c));
        }
        let mask = Mask::from_colors(&img, false).unwrap();
        let draw = |align: Align, at: &[(i32, i32)]| {
            let mut s = Sprite::new(9, 2, xd_art_doc::color::ColorMode::Rgba).unwrap();
            let l = s.image_layers()[0];
            let opts = Options {
                brush: Brush {
                    shape: Shape::Custom(mask.clone()),
                    size: 2,
                },
                align,
                ..Options::default()
            };
            let mut st = Stroke::begin(&mut s, l, 0, &opts, "p").unwrap();
            st.stamp(&mut s, at);
            st.end(&mut s);
            let img = s.cel_image(l, 0).unwrap();
            let c = *s.cel(l, 0).unwrap();
            (0..2)
                .flat_map(|y| (0..9).map(move |x| (x, y)))
                .map(|(x, y)| img.get(x - c.x, y - c.y).map(xd_art_doc::color::unpack))
                .collect::<Vec<_>>()
        };
        let want = |x: i32, y: i32| if (x + y) % 2 == 0 { a } else { b };
        for spacing in [
            &[(1, 1), (2, 1), (4, 1), (7, 1), (8, 1)][..],
            &[(1, 1), (3, 1), (5, 1), (6, 1), (8, 1)],
        ] {
            let got = draw(Align::Canvas, spacing);
            for (i, c) in got.iter().enumerate() {
                let (x, y) = ((i % 9) as i32, (i / 9) as i32);
                if let Some(c) = c
                    && c[3] != 0
                {
                    assert_eq!(*c, want(x, y), "({x}, {y}) {spacing:?}");
                }
            }
        }
        // Per dab, the dab at 2 starts its picture over and breaks the checker.
        let dab = draw(Align::Dab, &[(1, 1), (2, 1)]);
        assert!(
            dab.iter()
                .enumerate()
                .any(|(i, c)| c
                    .is_some_and(|c| c[3] != 0 && c != want((i % 9) as i32, (i / 9) as i32))),
            "dabs disagree with the canvas checker"
        );
    }

    /// Random pixel perfect scribbles that cross themselves: what is drawn is exactly
    /// the pixels left on the path, so taking back a corner never makes a hole where the
    /// stroke passed earlier.
    #[test]
    fn pixel_perfect_never_cuts_holes_in_its_own_path() {
        let mut seed = 0x1234_5679_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let mut bad = 0;
        for _ in 0..400 {
            let (mut s, l) = blank(12, 12);
            let opts = Options {
                pixel_perfect: true,
                ..pencil(1)
            };
            let mut st = Stroke::begin(&mut s, l, 0, &opts, "pp").unwrap();
            let mut p = (6, 6);
            st.to(&mut s, p);
            for _ in 0..40 {
                let d = [(1, 0), (-1, 0), (0, 1), (0, -1)][(next() % 4) as usize];
                p = ((p.0 + d.0).clamp(0, 11), (p.1 + d.1).clamp(0, 11));
                st.to(&mut s, p);
            }
            let path: std::collections::HashSet<(i32, i32)> =
                st.path.clone().unwrap_or_default().into_iter().collect();
            st.end(&mut s);
            let rows = text(&s, l);
            let drawn: std::collections::HashSet<(i32, i32)> = (0..12)
                .flat_map(|y| (0..12).map(move |x| (x, y)))
                .filter(|&(x, y)| rows[y as usize].as_bytes()[x as usize] != b'.')
                .collect();
            if drawn != path {
                bad += 1;
            }
        }
        assert_eq!(bad, 0, "scribbles whose drawing differs from their path");
    }

    #[test]
    fn erasing_one_color_keeps_the_others() {
        let (mut s, l) = blank(4, 1);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "a").unwrap();
        st.line(&mut s, (0, 0), (1, 0));
        st.end(&mut s);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(2), "b").unwrap();
        st.line(&mut s, (2, 0), (3, 0));
        st.end(&mut s);
        let only = Options {
            ink: Ink::EraseOnly,
            ..pencil(2)
        };
        let mut st = Stroke::begin(&mut s, l, 0, &only, "erase").unwrap();
        st.line(&mut s, (0, 0), (3, 0));
        st.end(&mut s);
        assert_eq!(text(&s, l), ["11.."]);
    }

    #[test]
    fn a_stroke_inside_an_open_transaction_joins_it() {
        let (mut s, l) = blank(4, 1);
        s.begin("script");
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "pencil").unwrap();
        st.to(&mut s, (0, 0));
        st.end(&mut s);
        assert!(s.history().is_open(), "the outer transaction stays open");
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "pencil").unwrap();
        st.to(&mut s, (1, 0));
        st.end(&mut s);
        s.rollback();
        assert_eq!(
            text(&s, l),
            ["...."],
            "putting the outer one back takes both"
        );
        assert_eq!(s.history().done().count(), 0);
    }

    #[test]
    fn erasing_keeps_to_the_selection_and_skips_locked_layers() {
        let (mut s, l) = blank(4, 1);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "a").unwrap();
        st.line(&mut s, (0, 0), (3, 0));
        st.end(&mut s);
        let mask = xd_art_doc::selection::Mask::rect(4, 1, Rect::new(1, 0, 2, 1));
        s.select(&mask, xd_art_doc::selection::Op::Replace).unwrap();
        for ink in [Ink::Erase, Ink::EraseOnly] {
            let eraser = Options { ink, ..pencil(1) };
            let mut st = Stroke::begin(&mut s, l, 0, &eraser, "erase").unwrap();
            st.line(&mut s, (0, 0), (3, 0));
            st.end(&mut s);
            assert_eq!(text(&s, l), ["1..1"]);
            s.undo();
        }
        s.deselect();
        s.set_layer(l, None, Some(true), None, None).unwrap();
        let eraser = Options {
            ink: Ink::Erase,
            ..pencil(1)
        };
        assert!(Stroke::begin(&mut s, l, 0, &eraser, "erase").is_err());
        assert_eq!(text(&s, l), ["1111"]);
    }

    #[test]
    fn brushes_clip_to_canvas_and_selection() {
        let (mut s, l) = blank(5, 5);
        let mask = xd_art_doc::selection::Mask::rect(5, 5, Rect::new(0, 0, 3, 5));
        s.select(&mask, xd_art_doc::selection::Op::Replace).unwrap();
        let opts = Options {
            brush: Brush {
                shape: Shape::Square,
                size: 3,
            },
            color: 2,
            ..Options::default()
        };
        let mut st = Stroke::begin(&mut s, l, 0, &opts, "brush").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (4, 4));
        st.end(&mut s);
        assert_eq!(text(&s, l), ["222..", "222..", "222..", ".22..", "..2.."]);
    }

    #[test]
    fn locked_layers_and_groups_refuse() {
        let (mut s, l) = blank(4, 4);
        s.set_layer(l, None, Some(true), None, None).unwrap();
        assert!(matches!(
            Stroke::begin(&mut s, l, 0, &pencil(1), "x"),
            Err(Error::NotDrawable)
        ));
        let g = s.add_group("g", None, 0).unwrap();
        assert!(Stroke::begin(&mut s, g, 0, &pencil(1), "x").is_err());
    }

    #[test]
    fn pixel_perfect_takes_back_corners() {
        let (mut s, l) = blank(5, 4);
        // An existing pixel under the path must come back, not turn transparent.
        let mut dot = Stroke::begin(&mut s, l, 0, &pencil(7), "dot").unwrap();
        dot.to(&mut s, (1, 0));
        dot.end(&mut s);
        let opts = Options {
            pixel_perfect: true,
            ..pencil(1)
        };
        let mut st = Stroke::begin(&mut s, l, 0, &opts, "pencil").unwrap();
        // A staircase drawn the way a mouse reports it: right, down, right, down.
        for p in [(0, 0), (1, 0), (1, 1), (2, 1), (2, 2), (3, 2), (3, 3)] {
            st.to(&mut s, p);
        }
        st.end(&mut s);
        assert_eq!(text(&s, l), ["17...", ".1...", "..1..", "...1."]);
        let mut plain = Stroke::begin(&mut s, l, 0, &pencil(2), "pencil").unwrap();
        for p in [(0, 0), (1, 0), (1, 1)] {
            plain.to(&mut s, p);
        }
        plain.end(&mut s);
        assert_eq!(text(&s, l)[..2], ["22...", ".2..."]);
    }

    #[test]
    fn erasing_every_visible_layer() {
        let (mut s, a) = blank(4, 1);
        let b = s.add_layer("b", None, 1).unwrap();
        let hidden = s.add_layer("hidden", None, 2).unwrap();
        for (l, c) in [(a, 1), (b, 2), (hidden, 3)] {
            let mut st = Stroke::begin(&mut s, l, 0, &pencil(c), "fill").unwrap();
            st.line(&mut s, (0, 0), (3, 0));
            st.end(&mut s);
        }
        s.set_layer(hidden, Some(false), None, None, None).unwrap();
        let empty = s.add_layer("empty", None, 3).unwrap();
        let opts = Options {
            ink: Ink::Erase,
            ..Options::default()
        };
        let mut st = Stroke::begin_visible(&mut s, 0, &opts, "eraser").unwrap();
        st.line(&mut s, (1, 0), (2, 0));
        st.end(&mut s);
        assert_eq!(text(&s, a), ["1..1"]);
        assert_eq!(text(&s, b), ["2..2"]);
        assert_eq!(text(&s, hidden), ["3333"]);
        assert!(s.cel(empty, 0).is_none(), "erasing makes no cel");
        let mut one = Stroke::begin(&mut s, a, 0, &opts, "eraser").unwrap();
        one.to(&mut s, (0, 0));
        one.end(&mut s);
        assert_eq!(text(&s, a), ["...1"]);
        assert_eq!(text(&s, b), ["2..2"]);
    }

    #[test]
    fn symmetry_applies_to_everything_drawn() {
        use crate::symmetry::{Mode, Symmetry};
        let (mut s, l) = blank(6, 3);
        let opts = Options {
            symmetry: Symmetry::centered(Mode::Horizontal, 6, 3),
            ..pencil(4)
        };
        let mut st = Stroke::begin(&mut s, l, 0, &opts, "pencil").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (1, 2));
        st.end(&mut s);
        // The middle of (0, 0) to (1, 2) falls between columns; it goes toward the start.
        assert_eq!(text(&s, l), ["4....4", "4....4", ".4..4."]);
    }

    #[test]
    fn cancel_puts_pixels_back() {
        let (mut s, l) = blank(4, 1);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(3), "x").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (3, 0));
        st.cancel(&mut s);
        assert_eq!(text(&s, l), ["...."]);
        assert_eq!(s.history().done().count(), 0);
    }
}
