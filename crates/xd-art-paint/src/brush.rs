//! Brush shapes: which pixels one dab covers.

use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;

/// Largest brush side.
pub const MAX_SIZE: u32 = 64;

/// Largest side of a custom brush.
pub const MAX_CUSTOM: u32 = 256;

/// The shape of a brush.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// A disc.
    Circle,
    /// A square.
    Square,
    /// A one pixel thick line through the center, at `angle` degrees (0 is
    /// horizontal, counter-clockwise), like a calligraphy pen.
    Line {
        /// Angle in degrees.
        angle: u16,
    },
    /// Any pattern, from a selection or an image, see [`Mask::custom`].
    Custom(Mask),
}

/// Where a colored brush's picture is anchored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    /// To each dab: every dab paints the brush's picture as it is, centered on the
    /// pointer.
    #[default]
    Dab,
    /// To the canvas: the picture repeats over the sprite from its corner, and a dab only
    /// uncovers the part under it, so dabs and strokes join without seams, like a
    /// pattern.
    Canvas,
}

/// A brush: a shape and a size in pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Brush {
    /// Shape.
    pub shape: Shape,
    /// Width and height of the shape, 1 to [`MAX_SIZE`]. Ignored by custom brushes.
    pub size: u32,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            shape: Shape::Circle,
            size: 1,
        }
    }
}

/// The pixels of one dab, relative to the point being drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mask {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Offset of the drawn point inside the mask, so a dab at `(x, y)` covers the
    /// mask placed at `(x - cx, y - cy)`.
    pub cx: i32,
    /// See `cx`.
    pub cy: i32,
    /// One flag per pixel, row by row.
    pub on: Vec<bool>,
    /// For a brush that paints its own colors: one RGBA color per pixel, row by row.
    /// Empty for a brush that paints the current color.
    pub colors: Vec<[u8; 4]>,
    /// With `colors`: paint each pixel in the current color, as light or dark as the
    /// brush's own pixel is (the brush's lightest pixel is the current color itself).
    pub tinted: bool,
}

impl Mask {
    /// A mask from flags, centered. Rows must hold `w` flags each.
    #[must_use]
    pub fn custom(w: u32, h: u32, on: Vec<bool>) -> Self {
        Self {
            w,
            h,
            cx: (w as i32 - 1) / 2,
            cy: (h as i32 - 1) / 2,
            on,
            colors: Vec::new(),
            tinted: false,
        }
    }

    /// A brush from the pixels of `img`, an RGBA image: its drawn pixels with their own
    /// colors, cropped to the drawn area. `None` for an empty image or one larger than
    /// [`MAX_CUSTOM`].
    #[must_use]
    pub fn from_colors(img: &Image, tinted: bool) -> Option<Self> {
        let b = img.content(0)?;
        if b.w > MAX_CUSTOM || b.h > MAX_CUSTOM {
            return None;
        }
        let cells: Vec<(i32, i32)> = (b.y..b.bottom())
            .flat_map(|y| (b.x..b.right()).map(move |x| (x, y)))
            .collect();
        let colors: Vec<[u8; 4]> = cells
            .iter()
            .map(|&(x, y)| xd_art_doc::color::unpack(img.get(x, y).unwrap_or(0)))
            .collect();
        let on = colors.iter().map(|c| c[3] != 0).collect();
        Some(Self {
            colors,
            tinted,
            ..Self::custom(b.w, b.h, on)
        })
    }

    /// The color of the picture repeated over the canvas at sprite pixel `p`: `None`
    /// where that pixel of the picture is not part of the brush.
    #[must_use]
    pub fn pattern_at(&self, p: (i32, i32)) -> Option<[u8; 4]> {
        let (x, y) = (p.0.rem_euclid(self.w as i32), p.1.rem_euclid(self.h as i32));
        let i = (y as u32 * self.w + x as u32) as usize;
        if !self.on.get(i).copied().unwrap_or(false) {
            return None;
        }
        self.colors.get(i).copied()
    }

    /// The pixels a dab at `(x, y)` covers, each with its own color when the brush has
    /// colors: `None` means the current color.
    pub fn at_colored(
        &self,
        x: i32,
        y: i32,
    ) -> impl Iterator<Item = ((i32, i32), Option<[u8; 4]>)> + '_ {
        let (ox, oy) = (x - self.cx, y - self.cy);
        self.on
            .iter()
            .enumerate()
            .filter(|(_, on)| **on)
            .map(move |(i, _)| {
                (
                    (
                        ox + (i as u32 % self.w) as i32,
                        oy + (i as u32 / self.w) as i32,
                    ),
                    self.colors.get(i).copied(),
                )
            })
    }

    /// The color `own` (a brush pixel) paints with when the current color is `current`.
    #[must_use]
    pub fn paint(&self, own: [u8; 4], current: [u8; 4]) -> [u8; 4] {
        if !self.tinted {
            return own;
        }
        let luma = |c: [u8; 4]| u32::from(xd_art_doc::color::luma([c[0], c[1], c[2]]));
        let top = self
            .colors
            .iter()
            .filter(|c| c[3] != 0)
            .map(|&c| luma(c))
            .max()
            .unwrap_or(255)
            .max(1);
        let k = luma(own).min(top);
        let ch = |c: u8| ((u32::from(c) * k + top / 2) / top) as u8;
        [ch(current[0]), ch(current[1]), ch(current[2]), own[3]]
    }

    /// The shape of the current selection, cropped to its bounds. `None` without a
    /// selection, or when it is larger than [`MAX_CUSTOM`] a side.
    #[must_use]
    pub fn from_selection(s: &Sprite) -> Option<Self> {
        let m = s.selection()?;
        let b = m.bounds()?;
        if b.w > MAX_CUSTOM || b.h > MAX_CUSTOM {
            return None;
        }
        let on = (b.y..b.bottom())
            .flat_map(|y| (b.x..b.right()).map(move |x| (x, y)))
            .map(|(x, y)| m.contains(x, y))
            .collect();
        Some(Self::custom(b.w, b.h, on))
    }

    /// The shape of what is drawn in `img`: every pixel that is not `clear`, cropped
    /// to the drawn area. `None` for an empty image or one larger than [`MAX_CUSTOM`].
    #[must_use]
    pub fn from_image(img: &Image, clear: u32) -> Option<Self> {
        let b = img.content(clear)?;
        if b.w > MAX_CUSTOM || b.h > MAX_CUSTOM {
            return None;
        }
        let on = (b.y..b.bottom())
            .flat_map(|y| (b.x..b.right()).map(move |x| (x, y)))
            .map(|(x, y)| img.get(x, y).is_some_and(|v| v != clear))
            .collect();
        Some(Self::custom(b.w, b.h, on))
    }

    /// The pixels a dab at `(x, y)` covers.
    pub fn at(&self, x: i32, y: i32) -> impl Iterator<Item = (i32, i32)> + '_ {
        let (ox, oy) = (x - self.cx, y - self.cy);
        self.on
            .iter()
            .enumerate()
            .filter(|(_, on)| **on)
            .map(move |(i, _)| {
                (
                    ox + (i as u32 % self.w) as i32,
                    oy + (i as u32 / self.w) as i32,
                )
            })
    }

    /// The area a dab at `(x, y)` can touch.
    #[must_use]
    pub fn rect(&self, x: i32, y: i32) -> Rect {
        Rect::new(x - self.cx, y - self.cy, self.w, self.h)
    }

    /// Number of pixels covered.
    #[must_use]
    pub fn count(&self) -> usize {
        self.on.iter().filter(|&&b| b).count()
    }
}

impl Brush {
    /// The pixels of one dab.
    ///
    /// ```
    /// use xd_art_paint::brush::{Brush, Shape};
    ///
    /// let b = Brush { shape: Shape::Circle, size: 3 };
    /// assert_eq!(b.mask().count(), 5);
    /// assert_eq!(Brush { shape: Shape::Square, size: 3 }.mask().count(), 9);
    /// ```
    #[must_use]
    pub fn mask(&self) -> Mask {
        let n = self.size.clamp(1, MAX_SIZE);
        let r = f64::from(n) / 2.0;
        let flags = |f: &dyn Fn(f64, f64) -> bool| -> Vec<bool> {
            (0..n * n)
                .map(|i| {
                    // Pixel centers relative to the brush center.
                    let x = f64::from(i % n) + 0.5 - r;
                    let y = f64::from(i / n) + 0.5 - r;
                    f(x, y)
                })
                .collect()
        };
        match &self.shape {
            Shape::Custom(m) => m.clone(),
            Shape::Square => Mask::custom(n, n, vec![true; (n * n) as usize]),
            Shape::Circle => {
                // r^2 - r/2 instead of r^2 keeps small circles from turning into
                // squares: size 3 is a plus, size 4 a square with its corners cut.
                let limit = r * r - r * 0.5;
                Mask::custom(n, n, flags(&|x, y| x * x + y * y <= limit))
            }
            Shape::Line { angle } => {
                let a = f64::from(*angle).to_radians();
                let (dx, dy) = (a.cos(), -a.sin());
                // A pixel is on the line when its center is within half a pixel of it,
                // measured across the line's main axis. The interval is half open so an
                // even sized brush gets one row, not two.
                let thin = 0.5 * dx.abs().max(dy.abs());
                let mut m = Mask::custom(
                    n,
                    n,
                    flags(&|x, y| {
                        let d = x * dy - y * dx;
                        d >= -thin - 1e-9 && d < thin - 1e-9
                    }),
                );
                // An even pen's middle falls between pixels, and the cell under the
                // pointer can be off the line: anchor on the nearest pixel that is on, so
                // a dab always covers the pixel clicked.
                if !m.on[(m.cy * m.w as i32 + m.cx) as usize] {
                    let (cx, cy) = (m.cx, m.cy);
                    if let Some(i) = (0..m.on.len()).filter(|&i| m.on[i]).min_by_key(|&i| {
                        let (x, y) = ((i as u32 % n) as i32, (i as u32 / n) as i32);
                        ((x - cx).abs() + (y - cy).abs(), i)
                    }) {
                        (m.cx, m.cy) = ((i as u32 % n) as i32, (i as u32 / n) as i32);
                    }
                }
                m
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(m: &Mask) -> Vec<String> {
        (0..m.h)
            .map(|y| {
                (0..m.w)
                    .map(|x| {
                        if m.on[(y * m.w + x) as usize] {
                            '#'
                        } else {
                            '.'
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn circles_are_round_and_symmetric() {
        let b = |n| {
            Brush {
                shape: Shape::Circle,
                size: n,
            }
            .mask()
        };
        assert_eq!(draw(&b(1)), ["#"]);
        assert_eq!(draw(&b(2)), ["##", "##"]);
        assert_eq!(draw(&b(3)), [".#.", "###", ".#."]);
        assert_eq!(draw(&b(4)), [".##.", "####", "####", ".##."]);
        assert_eq!(draw(&b(5)), [".###.", "#####", "#####", "#####", ".###."]);
        for n in 1..=MAX_SIZE {
            let m = b(n);
            for y in 0..n {
                for x in 0..n {
                    let at = |x: u32, y: u32| m.on[(y * n + x) as usize];
                    assert_eq!(at(x, y), at(n - 1 - x, y), "size {n}");
                    assert_eq!(at(x, y), at(y, x), "size {n}");
                }
            }
        }
    }

    #[test]
    fn circles_grow_fill_their_box_and_have_no_notches() {
        let mut last = 0;
        for n in 1..=MAX_SIZE {
            let m = Brush {
                shape: Shape::Circle,
                size: n,
            }
            .mask();
            let at = |x: u32, y: u32| m.on[(y * n + x) as usize];
            let count = m.count();
            assert!(count > last, "size {n} is no bigger than size {}", n - 1);
            last = count;
            // Touches all four sides of its box.
            assert!(
                (0..n).any(|x| at(x, 0)) && (0..n).any(|y| at(0, y)),
                "size {n}"
            );
            // Each row is one run, so the edge has no notch and the inside no hole.
            for y in 0..n {
                let row: Vec<bool> = (0..n).map(|x| at(x, y)).collect();
                let runs = row.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(row[0]);
                assert_eq!(runs, 1, "size {n} row {y}");
            }
            // Within 10% of the true circle's area from size 10 up (the worst is size 13,
            // 8.8% under). Smaller circles are trimmed on purpose so they read as round
            // (size 6 is 15% under); from size
            // 6 up none is larger than the true circle.
            let ideal = std::f64::consts::PI * f64::from(n) * f64::from(n) / 4.0;
            assert!(n < 6 || count as f64 <= ideal, "size {n}");
            if n >= 10 {
                let off = (count as f64 - ideal).abs() / ideal;
                assert!(off < 0.10, "size {n}: {count} against {ideal:.1}");
            }
        }
    }

    #[test]
    fn lines_follow_their_angle() {
        let b = |angle| {
            Brush {
                shape: Shape::Line { angle },
                size: 5,
            }
            .mask()
        };
        assert_eq!(draw(&b(0)), [".....", ".....", "#####", ".....", "....."]);
        assert_eq!(draw(&b(90)), ["..#..", "..#..", "..#..", "..#..", "..#.."]);
        assert_eq!(draw(&b(45)), ["....#", "...#.", "..#..", ".#...", "#...."]);
        let even = Brush {
            shape: Shape::Line { angle: 0 },
            size: 4,
        }
        .mask();
        assert_eq!(even.count(), 4);
        // Every pen covers the pixel under the pointer, even sizes too.
        for angle in [0, 30, 45, 60, 90, 135] {
            for size in 1..=16 {
                let m = Brush {
                    shape: Shape::Line { angle },
                    size,
                }
                .mask();
                assert!(
                    m.on[(m.cy * m.w as i32 + m.cx) as usize],
                    "{angle} degrees, size {size}"
                );
            }
        }
    }

    #[test]
    fn custom_brushes_from_selections_and_images() {
        use xd_art_doc::color::ColorMode;
        use xd_art_doc::selection::{Mask as Sel, Op};
        let mut s = Sprite::new(10, 10, ColorMode::Indexed).unwrap();
        assert!(Mask::from_selection(&s).is_none());
        s.select(&Sel::rect(10, 10, Rect::new(2, 3, 3, 1)), Op::Replace)
            .unwrap();
        s.select(&Sel::rect(10, 10, Rect::new(3, 2, 1, 3)), Op::Add)
            .unwrap();
        let plus = Mask::from_selection(&s).unwrap();
        assert_eq!(draw(&plus), [".#.", "###", ".#."]);
        let b = Brush {
            shape: Shape::Custom(plus.clone()),
            size: 1,
        };
        assert_eq!(b.mask(), plus);
        let mut img = Image::new(5, 5, ColorMode::Indexed).unwrap();
        img.set(1, 1, 4);
        img.set(3, 2, 4);
        let m = Mask::from_image(&img, 0).unwrap();
        assert_eq!(draw(&m), ["#..", "..#"]);
        assert!(Mask::from_image(&Image::new(3, 3, ColorMode::Indexed).unwrap(), 0).is_none());
    }

    #[test]
    fn dabs_are_centered() {
        let m = Brush {
            shape: Shape::Square,
            size: 3,
        }
        .mask();
        let mut px: Vec<_> = m.at(10, 10).collect();
        px.sort_unstable();
        assert_eq!(px.first(), Some(&(9, 9)));
        assert_eq!(px.last(), Some(&(11, 11)));
        assert_eq!(m.rect(10, 10), Rect::new(9, 9, 3, 3));
        let even = Brush {
            shape: Shape::Square,
            size: 2,
        }
        .mask();
        assert_eq!(even.rect(0, 0), Rect::new(0, 0, 2, 2));
    }
}
