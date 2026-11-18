//! Moving and transforming selected pixels.
//!
//! [`Floating`] holds pixels lifted off a layer: the selection's pixels, or the whole
//! cel without a selection. While they float they can be moved, flipped and turned; the
//! layer underneath does not change until [`Floating::place`] puts them down, so the
//! interface can show them on top as a preview. Cutting (moving rather than copying)
//! opens the undo step when the pixels are lifted, and placing closes it, so a move is
//! one step; [`Floating::cancel`] puts everything back.

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::{Mask, Op};
use xd_art_doc::sprite::Sprite;

use crate::stroke::drawable;
use crate::{Error, Result};

/// How floating pixels go down on the layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Paste {
    /// Clear pixels let what is below show.
    #[default]
    Transparent,
    /// Every pixel replaces what is below, clear ones too.
    Opaque,
    /// Clear pixels and pixels of this value let what is below show.
    Key(u32),
}

/// Pixels lifted off a layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Floating {
    /// The pixels, in the sprite's mode; [`Floating::shape`] says which ones count.
    pub image: Image,
    /// Which pixels of `image` were selected.
    pub shape: Vec<bool>,
    /// Where the image's top left corner is on the canvas.
    pub at: (i32, i32),
    cut: bool,
}

impl Floating {
    /// Lifts the selected pixels of `layer` in `frame` (all of the cel without a
    /// selection). With `cut`, they are cleared from the layer inside a new undo step
    /// that stays open until the pixels are placed or the move is cancelled.
    ///
    /// # Errors
    ///
    /// Cutting from a layer that cannot be drawn on, or nothing to lift.
    pub fn lift(s: &mut Sprite, layer: LayerId, frame: usize, cut: bool) -> Result<Self> {
        if cut {
            drawable(s, layer)?;
        }
        let (Some(&cel), Some(img)) = (s.cel(layer, frame), s.cel_image(layer, frame)) else {
            return Err(Error::NotDrawable);
        };
        let cel_rect = cel.rect(img);
        let area = match s.selection() {
            Some(m) => m
                .bounds()
                .map_or(Rect::default(), |b| b.intersect(cel_rect)),
            None => cel_rect,
        };
        if area.is_empty() {
            return Err(Error::NotDrawable);
        }
        let image = img.crop(area.shift(-cel.x, -cel.y))?;
        let shape: Vec<bool> = (0..area.h as i32)
            .flat_map(|y| (0..area.w as i32).map(move |x| (x, y)))
            .map(|(x, y)| {
                s.selection()
                    .is_none_or(|m| m.contains(area.x + x, area.y + y))
            })
            .collect();
        if cut {
            s.begin("move");
            let clear = s.clear();
            let local = area.shift(-cel.x, -cel.y);
            if let Some(img) = s.edit(cel.image, local) {
                for (i, on) in shape.iter().enumerate() {
                    if *on {
                        img.set(
                            local.x + (i as u32 % area.w) as i32,
                            local.y + (i as u32 / area.w) as i32,
                            clear,
                        );
                    }
                }
            }
        }
        Ok(Self {
            image,
            shape,
            at: (area.x, area.y),
            cut,
        })
    }

    /// Pixels that come from elsewhere, such as a paste: `image` in the sprite's mode
    /// with `at` its top left corner, and `shape` saying which pixels count (one entry
    /// per pixel, row by row; missing entries do not count).
    #[must_use]
    pub fn new(image: Image, mut shape: Vec<bool>, at: (i32, i32)) -> Self {
        shape.resize((image.width() * image.height()) as usize, false);
        Self {
            image,
            shape,
            at,
            cut: false,
        }
    }

    /// The canvas area the pixels cover now.
    #[must_use]
    pub fn rect(&self) -> Rect {
        Rect::new(
            self.at.0,
            self.at.1,
            self.image.width(),
            self.image.height(),
        )
    }

    /// The floating pixel at canvas `(x, y)`, for drawing the preview.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> Option<u32> {
        let (lx, ly) = (x - self.at.0, y - self.at.1);
        let v = self.image.get(lx, ly)?;
        self.shape[(ly as u32 * self.image.width() + lx as u32) as usize].then_some(v)
    }

    /// The same pixels with every one past an edge of a `size` canvas brought back in
    /// from the opposite edge, as a floating the size of the canvas. Unchanged when
    /// nothing is past an edge.
    #[must_use]
    pub fn wrapped(&self, size: (u32, u32)) -> Self {
        let (w, h) = size;
        let r = self.rect();
        if r.x >= 0 && r.y >= 0 && r.right() <= w as i32 && r.bottom() <= h as i32 {
            return self.clone();
        }
        let Ok(mut image) = Image::new(w, h, self.image.mode()) else {
            return self.clone();
        };
        let mut shape = vec![false; w as usize * h as usize];
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if let Some(v) = self.get(x, y) {
                    let (wx, wy) = (x.rem_euclid(w as i32), y.rem_euclid(h as i32));
                    image.set(wx, wy, v);
                    shape[(wy as u32 * w + wx as u32) as usize] = true;
                }
            }
        }
        Self {
            image,
            shape,
            at: (0, 0),
            cut: self.cut,
        }
    }

    /// Moves the pixels by `(dx, dy)`.
    pub fn offset(&mut self, dx: i32, dy: i32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
    }

    /// Mirrors the pixels in place, left to right when `horizontal`.
    pub fn flip(&mut self, horizontal: bool) {
        let shape = self.shape_image();
        self.image = self.image.flipped(horizontal);
        self.set_shape(&shape.flipped(horizontal));
    }

    /// Turns the pixels clockwise by `quarters` quarter turns around their center.
    pub fn rotate(&mut self, quarters: u8) {
        let (w, h) = (self.image.width() as i32, self.image.height() as i32);
        let shape = self.shape_image();
        self.image = self.image.rotated(quarters);
        self.set_shape(&shape.rotated(quarters));
        if quarters % 2 == 1 {
            // Keep the center where it was.
            self.at = (self.at.0 + (w - h) / 2, self.at.1 + (h - w) / 2);
        }
    }

    /// The shape as an indexed image (1 where selected), to flip and turn with the
    /// pixels.
    pub(crate) fn shape_image(&self) -> Image {
        let bytes = self.shape.iter().map(|&b| u8::from(b)).collect();
        // Same size as `image`, which already exists, so this cannot fail.
        Image::from_bytes(
            self.image.width(),
            self.image.height(),
            ColorMode::Indexed,
            bytes,
        )
        .unwrap_or_else(|_| unreachable!())
    }

    pub(crate) fn set_shape(&mut self, img: &Image) {
        self.shape = img.bytes().iter().map(|&b| b != 0).collect();
    }

    /// Puts the pixels down on `layer` in `frame` (clear pixels of the floating image
    /// leave what is under them) and selects where they landed. Closes the undo step a
    /// cut opened, or makes one called "paste".
    ///
    /// # Errors
    ///
    /// The layer cannot be drawn on.
    pub fn place(&self, s: &mut Sprite, layer: LayerId, frame: usize) -> Result<Rect> {
        self.place_as(s, layer, frame, Paste::Transparent)
    }

    /// Like [`Floating::place`], going down as `paste` says.
    ///
    /// # Errors
    ///
    /// See [`Floating::place`].
    pub fn place_as(
        &self,
        s: &mut Sprite,
        layer: LayerId,
        frame: usize,
        paste: Paste,
    ) -> Result<Rect> {
        drawable(s, layer)?;
        s.begin("paste");
        let (w, h) = s.size();
        let r = self.rect().intersect(Rect::new(0, 0, w, h));
        if !r.is_empty() {
            let clear = s.clear();
            let id = s.ensure_cel(layer, frame, r)?;
            let cel = *s.cel(layer, frame).ok_or(Error::NotDrawable)?;
            let local = r.shift(-cel.x, -cel.y);
            if let Some(img) = s.edit(id, local) {
                for y in r.y..r.bottom() {
                    for x in r.x..r.right() {
                        let keep = |v: u32| match paste {
                            Paste::Opaque => true,
                            Paste::Transparent => v != clear,
                            Paste::Key(k) => v != clear && v != k,
                        };
                        if let Some(v) = self.get(x, y).filter(|&v| keep(v)) {
                            img.set(x - cel.x, y - cel.y, v);
                        }
                    }
                }
            }
        }
        s.commit();
        let mut m = Mask::new(w, h);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if self.get(x, y).is_some() {
                    m.set(x, y, 255);
                }
            }
        }
        s.select(&m, Op::Replace)?;
        Ok(r)
    }

    /// Puts the pixels down on a new layer above `above` (on top without one) as one
    /// undo step, and returns the layer.
    ///
    /// # Errors
    ///
    /// The document refuses the new layer.
    pub fn place_on_new_layer(
        &self,
        s: &mut Sprite,
        above: Option<LayerId>,
        frame: usize,
    ) -> Result<LayerId> {
        s.begin("paste");
        let (parent, at) = match above.and_then(|l| s.layer(l).map(|x| x.parent)) {
            Some(parent) => {
                let i = s
                    .children(parent)
                    .iter()
                    .position(|&c| Some(c) == above)
                    .map_or(0, |i| i + 1);
                (parent, i)
            }
            None => (None, s.children(None).len()),
        };
        let layer = s.add_layer("Pasted", parent, at)?;
        self.place(s, layer, frame)?;
        Ok(layer)
    }

    /// Puts back what a cut took, as if nothing happened.
    pub fn cancel(self, s: &mut Sprite) {
        if self.cut {
            s.rollback();
        }
    }
}

/// Moves the selection itself by `(dx, dy)`, leaving the pixels where they are.
pub fn move_selection(s: &mut Sprite, dx: i32, dy: i32) {
    let Some(m) = s.selection().cloned() else {
        return;
    };
    let (w, h) = m.size();
    let mut moved = Mask::new(w, h);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            moved.set(x + dx, y + dy, m.get(x, y));
        }
    }
    // Same size as the sprite, so this cannot fail.
    let _ = s.select(&moved, Op::Replace);
    if moved.is_empty() {
        s.deselect();
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn pasting_transparent_opaque_or_by_a_key() {
        // A row 1 0 2 floated over a row of 5s.
        let run = |paste: Paste| {
            let (mut s, l) = blank(3, 1);
            let mut st = Stroke::begin(&mut s, l, 0, &pencil(5), "under").unwrap();
            st.line(&mut s, (0, 0), (2, 0));
            st.end(&mut s);
            let mut img = Image::new(3, 1, ColorMode::Indexed).unwrap();
            img.set(0, 0, 1);
            img.set(2, 0, 2);
            let f = Floating {
                image: img,
                shape: vec![true; 3],
                at: (0, 0),
                cut: false,
            };
            f.place_as(&mut s, l, 0, paste).unwrap();
            text(&s, l)
        };
        assert_eq!(run(Paste::Transparent), ["152"]);
        assert_eq!(run(Paste::Opaque), ["1.2"]);
        assert_eq!(run(Paste::Key(2)), ["155"]);
    }

    #[test]
    fn pixels_past_an_edge_come_back_from_the_other() {
        let mut s = Sprite::new(4, 2, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        s.begin("dots");
        let id = s.ensure_cel(l, 0, Rect::new(2, 0, 2, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
        img.set(0, 0, 1);
        img.set(1, 0, 2);
        s.commit();
        let mut f = Floating::lift(&mut s, l, 0, true).unwrap();
        f.offset(1, 1);
        let w = f.wrapped((4, 2));
        // (3, 1) stays, (4, 1) comes back at (0, 1).
        assert_eq!((w.get(3, 1), w.get(0, 1)), (Some(1), Some(2)));
        assert_eq!(w.get(2, 1), None);
        // Inside the canvas nothing changes.
        f.offset(-2, 0);
        assert_eq!(f.wrapped((4, 2)), f);
        // Far past the edge still lands inside.
        f.offset(-9, 5);
        let far = f.wrapped((4, 2));
        assert_eq!(
            (0..4)
                .flat_map(|x| (0..2).map(move |y| (x, y)))
                .filter(|&(x, y)| far.get(x, y).is_some())
                .count(),
            2
        );
        f.cancel(&mut s);
    }
    use super::*;
    use crate::stroke::Stroke;
    use crate::stroke::tests::{blank, pencil, text};

    /// 1 2 / 3 4 at (1, 1) of a 5x4 sprite.
    fn square() -> (Sprite, LayerId) {
        let (mut s, l) = blank(5, 4);
        for (p, v) in [((1, 1), 1), ((2, 1), 2), ((1, 2), 3), ((2, 2), 4)] {
            let mut st = Stroke::begin(&mut s, l, 0, &pencil(v), "x").unwrap();
            st.to(&mut s, p);
            st.end(&mut s);
        }
        s.select(&Mask::rect(5, 4, Rect::new(1, 1, 2, 2)), Op::Replace)
            .unwrap();
        (s, l)
    }

    #[test]
    fn moving_is_one_step_and_previews_without_changing_the_layer() {
        let (mut s, l) = square();
        let steps = s.history().done().count();
        let mut f = Floating::lift(&mut s, l, 0, true).unwrap();
        f.offset(2, 1);
        assert_eq!(f.get(3, 2), Some(1));
        assert_eq!(text(&s, l), [".....", ".....", ".....", "....."]);
        f.place(&mut s, l, 0).unwrap();
        assert_eq!(text(&s, l), [".....", ".....", "...12", "...34"]);
        assert_eq!(s.history().done().count(), steps + 1);
        assert_eq!(s.selection().unwrap().bounds(), Some(Rect::new(3, 2, 2, 2)));
        s.undo();
        assert_eq!(text(&s, l), [".....", ".12..", ".34..", "....."]);
    }

    #[test]
    fn copies_flip_and_turn() {
        let (mut s, l) = square();
        let mut f = Floating::lift(&mut s, l, 0, false).unwrap();
        f.flip(true);
        f.offset(2, 0);
        f.place(&mut s, l, 0).unwrap();
        assert_eq!(text(&s, l), [".....", ".1221", ".3443", "....."]);
        let mut g = Floating::lift(&mut s, l, 0, false).unwrap();
        g.rotate(1);
        g.offset(-3, 0);
        g.place(&mut s, l, 0).unwrap();
        assert_eq!(text(&s, l), [".....", "42221", "31443", "....."]);
    }

    #[test]
    fn cancel_and_paste_on_a_new_layer() {
        let (mut s, l) = square();
        let f = Floating::lift(&mut s, l, 0, true).unwrap();
        f.cancel(&mut s);
        assert_eq!(text(&s, l), [".....", ".12..", ".34..", "....."]);
        let f = Floating::lift(&mut s, l, 0, false).unwrap();
        let n = f.place_on_new_layer(&mut s, Some(l), 0).unwrap();
        assert_eq!(s.children(None), [l, n]);
        assert_eq!(text(&s, n), [".....", ".12..", ".34..", "....."]);
    }

    #[test]
    fn moving_only_the_selection() {
        let (mut s, l) = square();
        move_selection(&mut s, -1, 0);
        assert_eq!(s.selection().unwrap().bounds(), Some(Rect::new(0, 1, 2, 2)));
        assert_eq!(text(&s, l), [".....", ".12..", ".34..", "....."]);
        move_selection(&mut s, -9, 0);
        assert!(s.selection().is_none());
    }
}
