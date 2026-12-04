//! A palette drawn as a picture: one square swatch per color in a grid, optionally with
//! each color's index written in its corner, for reference or to export with a sprite.

use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;

/// How the swatches are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layout {
    /// Swatches per row, at least 1.
    pub columns: u32,
    /// A swatch's side in pixels, at least 1.
    pub cell: u32,
    /// Pixels between swatches.
    pub gap: u32,
    /// Each swatch shows its index (when the swatch is 6 pixels or more).
    pub labels: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            columns: 8,
            cell: 8,
            gap: 1,
            labels: false,
        }
    }
}

/// The digits 0 to 9, 3 pixels wide and 5 high, a row per entry, bit 2 on the left.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 3, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

impl Layout {
    /// The picture's size for `n` colors.
    #[must_use]
    pub fn size(&self, n: usize) -> (u32, u32) {
        let cols = self.columns.max(1).min(n.max(1) as u32);
        let rows = (n.max(1) as u32).div_ceil(self.columns.max(1));
        let step = self.cell.max(1) + self.gap;
        (cols * step - self.gap, rows * step - self.gap)
    }
}

/// Writes `n` in small digits with its top left at `(x, y)` in `ink`, as far as `w`
/// pixels across allow.
fn label(img: &mut Image, n: usize, (x, y): (u32, u32), w: u32, ink: u32) {
    let text = n.to_string();
    for (k, ch) in text.bytes().enumerate() {
        let dx = k as u32 * 4;
        if dx + 3 > w {
            break;
        }
        let glyph = DIGITS[usize::from(ch - b'0')];
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..3u32 {
                if bits & (4 >> col) != 0 {
                    img.set((x + dx + col) as i32, (y + row as u32) as i32, ink);
                }
            }
        }
    }
}

/// `colors` as a swatch picture laid out as `layout` says, clear between swatches.
///
/// # Errors
///
/// The size is refused.
pub fn render(colors: &[[u8; 4]], layout: &Layout) -> Result<Image> {
    let (w, h) = layout.size(colors.len());
    let mut out = Image::new(w, h, ColorMode::Rgba)?;
    let (cell, step) = (layout.cell.max(1), layout.cell.max(1) + layout.gap);
    let cols = layout.columns.max(1);
    for (i, &c) in colors.iter().enumerate() {
        let (x0, y0) = ((i as u32 % cols) * step, (i as u32 / cols) * step);
        for y in 0..cell {
            for x in 0..cell {
                out.set((x0 + x) as i32, (y0 + y) as i32, pack(c));
            }
        }
        if layout.labels && cell >= 6 {
            // Dark digits on light colors, light ones on dark.
            let light = u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2]) >= 1280;
            let ink = pack(if light {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            });
            label(&mut out, i, (x0 + 1, y0 + 1), cell - 1, ink);
        }
    }
    Ok(out)
}

/// Draws `colors` as swatches on a new layer called "palette" above `above`, from the
/// canvas's top left corner (cut at its edges), in `frame`, as one undo step. Returns
/// the layer.
///
/// # Errors
///
/// A frame past the end, or the size is refused.
pub fn put_swatches(
    s: &mut Sprite,
    colors: &[[u8; 4]],
    layout: &Layout,
    above: Option<LayerId>,
    frame: usize,
) -> Result<LayerId> {
    let pic = render(colors, layout)?;
    let (w, h) = s.size();
    let mut full = Image::new(w, h, ColorMode::Rgba)?;
    for y in 0..pic.height().min(h) {
        for x in 0..pic.width().min(w) {
            full.set(x as i32, y as i32, pic.at(x, y));
        }
    }
    crate::gradfill::put(s, &full, None, above, frame, "palette")
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::unpack;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn the_grid_has_one_swatch_per_color_with_gaps() {
        let l = Layout {
            columns: 2,
            cell: 3,
            gap: 1,
            labels: false,
        };
        assert_eq!(l.size(3), (7, 7));
        assert_eq!(l.size(1), (3, 3));
        let img = render(&[RED, BLUE, RED], &l).unwrap();
        assert_eq!(unpack(img.at(0, 0)), RED);
        assert_eq!(unpack(img.at(3, 0))[3], 0, "the gap is clear");
        assert_eq!(unpack(img.at(4, 2)), BLUE);
        assert_eq!(unpack(img.at(0, 4)), RED, "the second row");
        assert_eq!(unpack(img.at(4, 4))[3], 0, "no fourth color");
    }

    #[test]
    fn labels_write_the_index_in_a_contrasting_ink() {
        let l = Layout {
            columns: 16,
            cell: 10,
            gap: 0,
            labels: true,
        };
        let colors = vec![[250, 250, 250, 255]; 12];
        let img = render(&colors, &l).unwrap();
        // Index 1: the middle column of its glyph is set on every row.
        let x0 = 10 + 1;
        assert!((1..6).all(|y| unpack(img.at(x0 + 1, y)) == [0, 0, 0, 255]));
        // Index 11 has two digits; index 0 its ring with a hole in the middle.
        assert_eq!(
            unpack(img.at(1 + 1, 3)),
            [250, 250, 250, 255],
            "the hole of 0"
        );
        let eleven = render(&colors, &l).unwrap();
        assert_eq!(unpack(eleven.at(110 + 1 + 1, 1)), [0, 0, 0, 255]);
        assert_eq!(unpack(eleven.at(110 + 5 + 1, 1)), [0, 0, 0, 255]);
        let dark = render(&[[0, 0, 0, 255]], &l).unwrap();
        assert_eq!(unpack(dark.at(1, 1)), [255, 255, 255, 255]);
    }

    #[test]
    fn swatches_go_on_a_new_layer() {
        let mut s = Sprite::new(6, 6, ColorMode::Rgba).unwrap();
        let below = s.image_layers()[0];
        let l = put_swatches(
            &mut s,
            &[RED, BLUE],
            &Layout {
                columns: 8,
                cell: 4,
                gap: 0,
                labels: false,
            },
            Some(below),
            0,
        )
        .unwrap();
        assert_eq!(s.layer(l).map(|x| x.name.as_str()), Some("palette"));
        let img = crate::filter::cel_canvas(&s, l, 0);
        assert_eq!(unpack(img.at(5, 0)), BLUE, "cut at the canvas edge");
    }
}
