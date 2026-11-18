//! Copying and pasting pixels, within Studio and with other programs.
//!
//! What is copied is kept as RGBA pixels with the place they came from, so it pastes
//! into a sprite of any color mode, and goes to the system clipboard as a PNG. A paste
//! takes the system clipboard's image when it is not the one Studio put there, so
//! images copied in other programs come in at the top left corner.
//!
//! Pasting into an indexed sprite turns each color into a palette index. Colors the
//! palette lacks take its nearest color, or with [`Colors::Add`] are added at the end of
//! the palette first, as long as it has room (256 entries); the rest take the nearest.

use xd_art_doc::color::{pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_paint::compose;
use xd_art_paint::transform::Floating;

use super::session::Session;

/// What happens to pasted colors an indexed palette does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colors {
    /// They take the palette's nearest color.
    #[default]
    Nearest,
    /// They are added to the palette while it has room.
    Add,
}

/// Copied pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// The pixels, transparent where nothing was selected.
    pub rgba: Image,
    /// Which pixels were selected.
    pub shape: Vec<bool>,
    /// Where they came from.
    pub at: (i32, i32),
    /// The same pixels as a PNG, as they went to the system clipboard.
    pub png: Vec<u8>,
}

impl Clip {
    fn new(rgba: Image, shape: Vec<bool>, at: (i32, i32)) -> Result<Self, String> {
        let png = xd_art_fmt::png::encode(&rgba, 1).map_err(|e| e.to_string())?;
        Ok(Self {
            rgba,
            shape,
            at,
            png,
        })
    }

    /// A clip of `rgba` (an RGBA image), `shape` saying which pixels count, to be
    /// pasted at `at`.
    ///
    /// # Errors
    ///
    /// The PNG for the system clipboard could not be made.
    pub fn from_pixels(rgba: Image, shape: Vec<bool>, at: (i32, i32)) -> Result<Self, String> {
        Self::new(rgba, shape, at)
    }

    /// A clip from an image another program copied, at the top left corner.
    ///
    /// # Errors
    ///
    /// The bytes are not a PNG Studio can read.
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let s = xd_art_fmt::png::sprite(bytes, &Limits::default()).map_err(|e| e.to_string())?;
        let rgba = compose::frame_image(&s, 0);
        let shape = vec![true; (rgba.width() * rgba.height()) as usize];
        Self::new(rgba, shape, (0, 0))
    }

    /// A new sprite holding the clip.
    ///
    /// # Errors
    ///
    /// See [`Clip::from_png`].
    pub fn sprite(&self) -> Result<Sprite, String> {
        xd_art_fmt::png::sprite(&self.png, &Limits::default()).map_err(|e| e.to_string())
    }

    /// The opaque colors of the clip that `s`'s palette does not have exactly, in the
    /// order they first appear. Empty unless `s` is indexed.
    #[must_use]
    pub fn missing_colors(&self, s: &Sprite) -> Vec<[u8; 4]> {
        if s.mode() != xd_art_doc::color::ColorMode::Indexed {
            return Vec::new();
        }
        let have: std::collections::HashSet<[u8; 3]> =
            s.palette().colors().map(|c| [c[0], c[1], c[2]]).collect();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (i, on) in self.shape.iter().enumerate() {
            let w = self.rgba.width();
            let c = unpack(self.rgba.at(i as u32 % w, i as u32 / w));
            if *on
                && c[3] >= xd_art_doc::sprite::ALPHA_CUT
                && !have.contains(&[c[0], c[1], c[2]])
                && seen.insert([c[0], c[1], c[2]])
            {
                out.push([c[0], c[1], c[2], 255]);
            }
        }
        out
    }

    /// The clip as pixels floating over `s`, in its mode, moved back onto the canvas
    /// when its place is outside it.
    fn floating(&self, s: &Sprite) -> Result<Floating, String> {
        let mut img = Image::new(self.rgba.width(), self.rgba.height(), s.mode())
            .map_err(|e| e.to_string())?;
        for y in 0..img.height() {
            for x in 0..img.width() {
                img.set(x as i32, y as i32, s.value(unpack(self.rgba.at(x, y))));
            }
        }
        let (w, h) = s.size();
        let r = Rect::new(self.at.0, self.at.1, img.width(), img.height());
        let at = if r.intersect(Rect::new(0, 0, w, h)).is_empty() {
            (0, 0)
        } else {
            self.at
        };
        Ok(Floating::new(img, self.shape.clone(), at))
    }
}

/// Copies the selected pixels of the active layer, or with `merged` of every visible
/// layer as they are seen. Without a selection, all of the cel, or of the canvas.
///
/// # Errors
///
/// Nothing to copy.
pub fn copy(doc: &mut Session, merged: bool) -> Result<Clip, String> {
    const NOTHING: &str = xd_art_text::mark("nothing to copy");
    if merged {
        let (w, h) = doc.sprite.size();
        let area = doc
            .sprite
            .selection()
            .map_or(
                Some(Rect::new(0, 0, w, h)),
                xd_art_doc::selection::Mask::bounds,
            )
            .ok_or(NOTHING)?;
        let seen = compose::frame_image(&doc.sprite, doc.frame);
        let mut rgba = seen.crop(area).map_err(|e| e.to_string())?;
        let shape = cells(area, |x, y| {
            doc.sprite.selection().is_none_or(|m| m.contains(x, y))
        });
        blank_unselected(&mut rgba, &shape);
        return Clip::new(rgba, shape, (area.x, area.y));
    }
    let layer = doc.layer.ok_or(NOTHING)?;
    let f = Floating::lift(&mut doc.sprite, layer, doc.frame, false).map_err(|_| NOTHING)?;
    let r = f.rect();
    let mut rgba =
        Image::new(r.w, r.h, xd_art_doc::color::ColorMode::Rgba).map_err(|e| e.to_string())?;
    for y in 0..r.h as i32 {
        for x in 0..r.w as i32 {
            let c = f
                .get(r.x + x, r.y + y)
                .map_or([0; 4], |v| doc.sprite.rgba(v));
            rgba.set(x, y, pack(c));
        }
    }
    Clip::new(rgba, f.shape, f.at)
}

/// Copies like [`copy`], then clears what was copied from the layer, in one undo step.
///
/// # Errors
///
/// Nothing to copy, or the layer cannot be drawn on.
pub fn cut(doc: &mut Session) -> Result<Clip, String> {
    let clip = copy(doc, false)?;
    let layer = doc.layer.ok_or(xd_art_text::mark("no layer"))?;
    doc.sprite.begin("cut");
    // Lifting with `cut` clears the pixels inside the step opened above.
    match Floating::lift(&mut doc.sprite, layer, doc.frame, true) {
        Ok(_) => doc.sprite.commit(),
        Err(e) => {
            doc.sprite.rollback();
            return Err(e.to_string());
        }
    }
    doc.refresh();
    Ok(clip)
}

/// Clears the selected pixels of the active layer (the whole cel without a selection)
/// as one undo step. The selection stays, so the same place can be painted again.
///
/// # Errors
///
/// No layer, nothing there, or the layer cannot be drawn on.
pub fn clear(doc: &mut Session) -> Result<(), String> {
    let layer = doc.layer.ok_or(xd_art_text::mark("no layer"))?;
    doc.sprite.begin("clear");
    match Floating::lift(&mut doc.sprite, layer, doc.frame, true) {
        Ok(_) => doc.sprite.commit(),
        Err(e) => {
            doc.sprite.rollback();
            return Err(e.to_string());
        }
    }
    doc.refresh();
    Ok(())
}

/// Pastes `clip` on a new layer above the active one, or with `in_place` onto the
/// active layer, at the place it was copied from. The pasted pixels end up selected.
///
/// # Errors
///
/// The layer cannot be drawn on.
pub fn paste(doc: &mut Session, clip: &Clip, in_place: bool) -> Result<(), String> {
    paste_with(doc, clip, in_place, Colors::Nearest)
}

/// [`paste`], choosing what happens to colors an indexed palette lacks. Adding them and
/// placing the pixels are one undo step.
///
/// # Errors
///
/// See [`paste`].
pub fn paste_with(
    doc: &mut Session,
    clip: &Clip,
    in_place: bool,
    colors: Colors,
) -> Result<(), String> {
    doc.sprite.begin("paste");
    if colors == Colors::Add {
        for c in clip.missing_colors(&doc.sprite) {
            let n = doc.sprite.palette().len();
            if n >= 256 || doc.sprite.palette_insert(n, c).is_err() {
                break;
            }
        }
    }
    let done = paste_now(doc, clip, in_place);
    match done {
        Ok(()) => doc.sprite.commit(),
        Err(_) => doc.sprite.rollback(),
    }
    doc.refresh();
    done
}

fn paste_now(doc: &mut Session, clip: &Clip, in_place: bool) -> Result<(), String> {
    let f = clip.floating(&doc.sprite)?;
    match (in_place, doc.layer) {
        (true, Some(l)) => {
            f.place(&mut doc.sprite, l, doc.frame)
                .map_err(|e| e.to_string())?;
        }
        _ => {
            let l = f
                .place_on_new_layer(&mut doc.sprite, doc.layer, doc.frame)
                .map_err(|e| e.to_string())?;
            doc.layer = Some(l);
        }
    }
    doc.refresh();
    Ok(())
}

fn cells(r: Rect, on: impl Fn(i32, i32) -> bool) -> Vec<bool> {
    (0..r.h as i32)
        .flat_map(|y| (0..r.w as i32).map(move |x| (x, y)))
        .map(|(x, y)| on(r.x + x, r.y + y))
        .collect()
}

fn blank_unselected(rgba: &mut Image, shape: &[bool]) {
    let w = rgba.width();
    for (i, on) in shape.iter().enumerate() {
        if !on {
            rgba.set((i as u32 % w) as i32, (i as u32 / w) as i32, 0);
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn clearing_keeps_the_selection_and_undoes_in_one_step() {
        use xd_art_doc::image::Rect;
        use xd_art_doc::selection::{Mask, Op};
        let mut d = Session::blank(6, 6, xd_art_doc::color::ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 6, 6)).unwrap();
        d.sprite
            .edit(id, Rect::new(0, 0, 6, 6))
            .unwrap()
            .fill(xd_art_doc::color::pack([9, 9, 9, 255]));
        d.sprite.commit();
        let sel = Mask::rect(6, 6, Rect::new(1, 1, 2, 2));
        d.sprite.select(&sel, Op::Replace).unwrap();
        let px = |d: &Session, x, y| {
            xd_art_doc::color::unpack(d.sprite.cel_image(l, 0).unwrap().get(x, y).unwrap())
        };
        clear(&mut d).unwrap();
        assert_eq!(px(&d, 1, 1)[3], 0, "cleared");
        assert_eq!(px(&d, 0, 0)[3], 255, "outside the selection kept");
        assert_eq!(d.sprite.selection(), Some(&sel), "the selection stays");
        assert_eq!(d.sprite.history().done().last(), Some("clear"));
        d.sprite.undo();
        assert_eq!(px(&d, 1, 1)[3], 255, "one undo brings it back");
        assert_eq!(d.sprite.selection(), Some(&sel));
    }
    use super::*;
    use crate::studio::input::tests::{color, doc};
    use xd_art_doc::selection::{Mask, Op};

    fn paint(d: &mut Session, r: Rect, c: [u8; 4]) {
        let l = d.layer.unwrap();
        d.sprite.begin("paint");
        let id = d.sprite.ensure_cel(l, 0, r).unwrap();
        let cel = *d.sprite.cel(l, 0).unwrap();
        let v = d.sprite.value(c);
        d.sprite.edit(id, r.shift(-cel.x, -cel.y)).unwrap().fill(v);
        d.sprite.commit();
    }

    #[test]
    fn copy_and_paste_on_a_new_layer() {
        let mut d = doc();
        paint(&mut d, Rect::new(2, 2, 3, 3), [9, 8, 7, 255]);
        let first = d.layer;
        d.sprite
            .select(&Mask::rect(16, 16, Rect::new(3, 3, 2, 2)), Op::Replace)
            .unwrap();
        let c = copy(&mut d, false).unwrap();
        assert_eq!((c.at, c.rgba.width(), c.rgba.height()), ((3, 3), 2, 2));
        assert!(c.png.starts_with(b"\x89PNG"));
        paste(&mut d, &c, false).unwrap();
        assert_ne!(d.layer, first, "the paste went on a new layer");
        assert_eq!(color(&d, 4, 4), [9, 8, 7, 255]);
        assert_eq!(color(&d, 2, 2), [0, 0, 0, 0], "only the selection");
        d.sprite.undo();
        d.refresh();
        assert_eq!(d.layer, first, "one undo step");
    }

    #[test]
    fn cut_clears_and_pastes_back_in_place() {
        let mut d = doc();
        paint(&mut d, Rect::new(0, 0, 4, 1), [1, 2, 3, 255]);
        d.sprite
            .select(&Mask::rect(16, 16, Rect::new(0, 0, 2, 1)), Op::Replace)
            .unwrap();
        let c = cut(&mut d).unwrap();
        assert_eq!(color(&d, 0, 0), [0, 0, 0, 0]);
        assert_eq!(color(&d, 2, 0), [1, 2, 3, 255]);
        assert_eq!(d.sprite.history().done().last(), Some("cut"));
        paste(&mut d, &c, true).unwrap();
        assert_eq!(color(&d, 1, 0), [1, 2, 3, 255]);
    }

    #[test]
    fn merged_copies_what_is_seen_and_pngs_come_back() {
        let mut d = doc();
        paint(&mut d, Rect::new(1, 1, 1, 1), [200, 0, 0, 255]);
        let c = copy(&mut d, true).unwrap();
        assert_eq!((c.rgba.width(), c.rgba.height()), (16, 16));
        let back = Clip::from_png(&c.png).unwrap();
        assert_eq!(back.rgba, c.rgba);
        assert_eq!(back.at, (0, 0));
        assert_eq!(c.sprite().unwrap().size(), (16, 16));
        assert!(Clip::from_png(b"not a png").is_err());
    }

    #[test]
    fn indexed_pastes_take_the_nearest_or_add_colors() {
        use xd_art_doc::color::ColorMode;
        use xd_art_doc::palette::Palette;
        let mut d = Session::blank(16, 16, ColorMode::Rgba, 1).unwrap();
        // Two reds, then a blue (the paint helper fills the whole cel, so the blue is
        // set on its own).
        paint(&mut d, Rect::new(0, 0, 3, 1), [250, 10, 10, 255]);
        let l = d.layer.unwrap();
        let id = d.sprite.cel(l, 0).unwrap().image;
        d.sprite.begin("blue");
        d.sprite
            .edit(id, Rect::new(2, 0, 1, 1))
            .unwrap()
            .set(2, 0, pack([10, 10, 250, 255]));
        d.sprite.commit();
        let c = copy(&mut d, true).unwrap();
        let mut indexed = Session::blank(16, 16, ColorMode::Indexed, 2).unwrap();
        let mut p = Palette::new([[0, 0, 0, 0], [255, 0, 0, 255]]);
        p.set_transparent(Some(0));
        indexed.sprite.set_palette(p).unwrap();
        indexed.sprite.clear_history();
        assert_eq!(
            c.missing_colors(&indexed.sprite),
            [[250, 10, 10, 255], [10, 10, 250, 255]]
        );
        // Nearest: everything becomes the red entry.
        paste_with(&mut indexed, &c, false, Colors::Nearest).unwrap();
        assert_eq!(indexed.sprite.palette().len(), 2);
        assert_eq!(color(&indexed, 2, 0), [255, 0, 0, 255]);
        indexed.sprite.undo();
        indexed.refresh();
        // Add: the two colors join the palette, exact, in one undo step.
        paste_with(&mut indexed, &c, false, Colors::Add).unwrap();
        assert_eq!(indexed.sprite.palette().len(), 4);
        assert_eq!(color(&indexed, 2, 0), [10, 10, 250, 255]);
        assert_eq!(color(&indexed, 5, 5)[3], 0, "transparent stays transparent");
        indexed.sprite.undo();
        assert_eq!(indexed.sprite.palette().len(), 2, "one step");
        assert!(
            c.missing_colors(&d.sprite).is_empty(),
            "rgba sprites miss nothing"
        );
    }

    #[test]
    fn a_clip_off_the_canvas_comes_back_on_it() {
        let mut d = doc();
        let mut c = Clip::from_png(&copy(&mut d, true).unwrap().png).unwrap();
        c.at = (100, 100);
        assert_eq!(c.floating(&d.sprite).unwrap().at, (0, 0));
    }
}
