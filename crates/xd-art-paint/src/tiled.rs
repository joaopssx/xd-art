//! Tiled drawing, for textures that repeat without seams.
//!
//! With wrapping on, a pixel drawn past one edge comes back in from the opposite edge,
//! so a stroke across the border continues on the other side, the way it would look
//! with the sprite repeated next to itself. [`mosaic`] builds that repeated view.

use xd_art_doc::image::Image;

use crate::Result;

/// Which edges wrap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wrap {
    /// None.
    #[default]
    Off,
    /// Left and right.
    Horizontal,
    /// Top and bottom.
    Vertical,
    /// All four.
    Both,
}

impl Wrap {
    /// Where `p` lands on a `w` by `h` canvas.
    #[must_use]
    pub fn point(self, p: (i32, i32), w: u32, h: u32) -> (i32, i32) {
        let (w, h) = (w as i32, h as i32);
        match self {
            Self::Off => p,
            Self::Horizontal => (p.0.rem_euclid(w), p.1),
            Self::Vertical => (p.0, p.1.rem_euclid(h)),
            Self::Both => (p.0.rem_euclid(w), p.1.rem_euclid(h)),
        }
    }
}

/// `img` repeated `cols` times across and `rows` times down.
///
/// # Errors
///
/// The result would be too large to hold.
pub fn mosaic(img: &Image, cols: u32, rows: u32) -> Result<Image> {
    let mut out = Image::new(
        img.width() * cols.max(1),
        img.height() * rows.max(1),
        img.mode(),
    )?;
    for r in 0..rows.max(1) {
        for c in 0..cols.max(1) {
            out.blit(img, (c * img.width()) as i32, (r * img.height()) as i32);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::tests::{blank, pencil, text};
    use crate::stroke::{Options, Stroke};
    use xd_art_doc::color::ColorMode;

    #[test]
    fn strokes_wrap_around_the_edges() {
        let (mut s, l) = blank(5, 3);
        let opts = Options {
            wrap: Wrap::Both,
            ..pencil(6)
        };
        let mut st = Stroke::begin(&mut s, l, 0, &opts, "pencil").unwrap();
        st.to(&mut s, (3, 1));
        st.to(&mut s, (6, 1));
        st.to(&mut s, (6, -1));
        st.end(&mut s);
        assert_eq!(text(&s, l), [".6...", "66.66", ".6..."]);
    }

    #[test]
    fn mosaic_repeats() {
        let mut img = Image::new(2, 1, ColorMode::Indexed).unwrap();
        img.set(0, 0, 1);
        let m = mosaic(&img, 3, 2).unwrap();
        assert_eq!(
            m.pixels().collect::<Vec<_>>(),
            [1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0]
        );
    }
}
