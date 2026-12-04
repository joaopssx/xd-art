//! Scaling and free rotation for pixel art.
//!
//! - Nearest neighbour: every output pixel takes the source pixel under its center. Any
//!   size, hard edges, no new colors.
//! - Scale2x (also known as AdvMAME2x): each pixel becomes four, and a corner takes the
//!   color of its two neighbours when they agree and the shape is not a straight edge,
//!   which rounds diagonal steps instead of making them blocky.
//! - EPX, the older formulation: a corner takes the color of its two neighbours
//!   whenever they agree, unless three or more neighbours agree, in which case the
//!   pixel stays. Written out, the two rules give the same pixels; both are here as
//!   they are usually described, and a test checks they agree on random images.
//!
//! Both doubling methods only pick colors that are already there, so they work the same
//! on indices, grays and RGBA values; 4x and 8x apply them twice and three times.

use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use crate::transform::Floating;
use crate::{Error, Result};

/// How to resample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Method {
    /// Nearest neighbour, any size.
    #[default]
    Nearest,
    /// Scale2x, for 2x, 4x and 8x.
    Scale2x,
    /// EPX, for 2x, 4x and 8x; the same pixels as Scale2x.
    Epx,
}

/// `img` resized to `w` by `h` with nearest neighbour.
///
/// # Errors
///
/// A zero or too large size.
pub fn nearest(img: &Image, w: u32, h: u32) -> Result<Image> {
    let mut out = Image::new(w, h, img.mode())?;
    for y in 0..h {
        let sy = ((u64::from(y) * 2 + 1) * u64::from(img.height()) / (u64::from(h) * 2)) as u32;
        for x in 0..w {
            let sx = ((u64::from(x) * 2 + 1) * u64::from(img.width()) / (u64::from(w) * 2)) as u32;
            out.set(x as i32, y as i32, img.at(sx, sy));
        }
    }
    Ok(out)
}

/// The four neighbours of `(x, y)`: above, right, left, below, the edge repeated
/// outside the image.
fn around(img: &Image, x: u32, y: u32) -> (u32, u32, u32, u32) {
    let (w, h) = (img.width(), img.height());
    (
        img.at(x, y.saturating_sub(1)),
        img.at((x + 1).min(w - 1), y),
        img.at(x.saturating_sub(1), y),
        img.at(x, (y + 1).min(h - 1)),
    )
}

fn double(img: &Image, rule: impl Fn(u32, u32, u32, u32, u32) -> [u32; 4]) -> Result<Image> {
    let mut out = Image::new(img.width() * 2, img.height() * 2, img.mode())?;
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (a, b, c, d) = around(img, x, y);
            let e = rule(img.at(x, y), a, b, c, d);
            let (ox, oy) = (x as i32 * 2, y as i32 * 2);
            out.set(ox, oy, e[0]);
            out.set(ox + 1, oy, e[1]);
            out.set(ox, oy + 1, e[2]);
            out.set(ox + 1, oy + 1, e[3]);
        }
    }
    Ok(out)
}

/// `img` doubled with Scale2x.
///
/// # Errors
///
/// The doubled size is too large.
pub fn scale2x(img: &Image) -> Result<Image> {
    double(img, |p, a, b, c, d| {
        if b != c && a != d {
            [
                if c == a { a } else { p },
                if a == b { b } else { p },
                if d == c { c } else { p },
                if b == d { d } else { p },
            ]
        } else {
            [p; 4]
        }
    })
}

/// `img` doubled with EPX.
///
/// # Errors
///
/// The doubled size is too large.
pub fn epx(img: &Image) -> Result<Image> {
    double(img, |p, a, b, c, d| {
        let same = [a == b, a == c, a == d, b == c, b == d, c == d]
            .iter()
            .filter(|&&x| x)
            .count();
        // Three equal neighbours make three pairs; a lone pixel in a flat area stays.
        if same >= 3 {
            return [p; 4];
        }
        [
            if c == a { a } else { p },
            if a == b { b } else { p },
            if d == c { c } else { p },
            if b == d { d } else { p },
        ]
    })
}

/// `img` scaled by `factor` with `method`.
///
/// # Errors
///
/// A factor of 0, a doubling method with a factor other than 2, 4 or 8, or a result
/// too large.
pub fn by(img: &Image, factor: u32, method: Method) -> Result<Image> {
    let doubling = match method {
        Method::Nearest => return nearest(img, img.width() * factor, img.height() * factor),
        Method::Scale2x => scale2x,
        Method::Epx => epx,
    };
    let times = match factor {
        2 => 1,
        4 => 2,
        8 => 3,
        _ => {
            return Err(Error::Doc(xd_art_doc::Error::Invalid(
                "scale factor for scale2x or epx",
            )));
        }
    };
    let mut out = img.clone();
    for _ in 0..times {
        out = doubling(&out)?;
    }
    Ok(out)
}

/// `img` turned by `degrees` clockwise around its center with nearest neighbour, on a
/// canvas grown to hold the whole result, `clear` around it.
///
/// # Errors
///
/// The result is too large.
pub fn rotate(img: &Image, degrees: f64, clear: u32) -> Result<Image> {
    let (nw, nh) = turned_size(img.width(), img.height(), degrees);
    turn_into(img, degrees, clear, nw, nh)
}

/// `img` turned by `degrees` clockwise around its center on a canvas of its own size
/// (corners that leave it are cut, uncovered places are `clear`), by the pixel art
/// method of [`rotate_clean`] or by nearest neighbour.
///
/// # Errors
///
/// The turned image is too large.
pub fn rotate_same_size(img: &Image, degrees: f64, clean: bool, clear: u32) -> Result<Image> {
    let big = if clean {
        rotate_clean(img, degrees, clear)?
    } else {
        rotate(img, degrees, clear)?
    };
    let mut out = Image::new(img.width(), img.height(), img.mode())?;
    out.fill(clear);
    let ox = (i64::from(big.width()) - i64::from(img.width())) / 2;
    let oy = (i64::from(big.height()) - i64::from(img.height())) / 2;
    for y in 0..img.height() {
        for x in 0..img.width() {
            if let Some(v) = big.get((i64::from(x) + ox) as i32, (i64::from(y) + oy) as i32) {
                out.set(x as i32, y as i32, v);
            }
        }
    }
    Ok(out)
}

/// The size an image of `w` by `h` takes turned by `degrees`.
fn turned_size(w: u32, h: u32, degrees: f64) -> (u32, u32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (f64::from(w), f64::from(h));
    (
        (w * cos.abs() + h * sin.abs()).round().max(1.0) as u32,
        (w * sin.abs() + h * cos.abs()).round().max(1.0) as u32,
    )
}

/// `img` turned by `degrees` around its center, nearest neighbour, centered on an image
/// of `nw` by `nh` filled with `clear`.
fn turn_into(img: &Image, degrees: f64, clear: u32, nw: u32, nh: u32) -> Result<Image> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let mut out = Image::new(nw, nh, img.mode())?;
    out.fill(clear);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (ncx, ncy) = (f64::from(nw) / 2.0, f64::from(nh) / 2.0);
    for y in 0..nh {
        for x in 0..nw {
            // Each output pixel center, turned back into the source.
            let (dx, dy) = (f64::from(x) + 0.5 - ncx, f64::from(y) + 0.5 - ncy);
            let sx = cos * dx + sin * dy + cx;
            let sy = -sin * dx + cos * dy + cy;
            if let Some(v) = img.get(sx.floor() as i32, sy.floor() as i32) {
                out.set(x as i32, y as i32, v);
            }
        }
    }
    Ok(out)
}

/// `img` turned by `degrees` clockwise with xd-art's pixel art rotation: the image is
/// first enlarged four times with Scale2x done twice, which rounds diagonal edges
/// instead of making blocks, turned there with nearest neighbour, and brought back to
/// size: each output pixel takes the drawn value seen most often in its 4x4 block (the
/// block's center sample on a tie) when it covers at least a quarter of the block, and
/// stays `clear` otherwise. A one pixel line is a four pixel band at that size, so it
/// does not break into pieces. Every value in the result is one
/// of the source's, so an indexed image gets no new colors. The size is that of
/// [`rotate`]. A multiple of 90 degrees is an exact quarter turn, pixel for pixel, so
/// four of them give the image back.
///
/// # Errors
///
/// The result is too large.
pub fn rotate_clean(img: &Image, degrees: f64, clear: u32) -> Result<Image> {
    const K: u32 = 4;
    let quarters = degrees / 90.0;
    if (quarters - quarters.round()).abs() < 1e-9 {
        return Ok(img.rotated(quarters.round().rem_euclid(4.0) as u8));
    }
    let (nw, nh) = turned_size(img.width(), img.height(), degrees);
    let big = scale2x(&scale2x(img)?)?;
    let turned = turn_into(&big, degrees, clear, nw * K, nh * K)?;
    let mut out = Image::new(nw, nh, img.mode())?;
    let mut counts: Vec<(u32, u32)> = Vec::with_capacity((K * K) as usize);
    for y in 0..nh {
        for x in 0..nw {
            counts.clear();
            for by in 0..K {
                for bx in 0..K {
                    let v = turned.at(x * K + bx, y * K + by);
                    match counts.iter_mut().find(|(c, _)| *c == v) {
                        Some((_, n)) => *n += 1,
                        None => counts.push((v, 1)),
                    }
                }
            }
            // The drawn value seen most often, if it covers a quarter of the block, so a
            // one pixel line (a four pixel band up here) never breaks; else clear.
            let center = turned.at(x * K + K / 2, y * K + K / 2);
            let most = counts
                .iter()
                .filter(|&&(c, _)| c != clear)
                .map(|&(_, n)| n)
                .max()
                .unwrap_or(0);
            let v = if most < K {
                clear
            } else if counts.iter().any(|&(c, n)| c == center && n == most) {
                center
            } else {
                counts
                    .iter()
                    .find(|&&(c, n)| c != clear && n == most)
                    .map_or(clear, |&(c, _)| c)
            };
            out.put(x, y, v);
        }
    }
    Ok(out)
}

/// Skews `img`: each row moves right by `kx` pixels for every row below the middle
/// (left above it), then each column moves down by `ky` for every column right of the
/// middle. Rows and columns move by whole pixels, so pixels stay sharp and none are
/// made up. The image grows to hold the result; uncovered pixels are clear (value 0).
///
/// # Errors
///
/// The result is too large.
pub fn skew(img: &Image, kx: f64, ky: f64) -> Result<Image> {
    let rows = skew_rows(img, kx)?;
    let turned = transpose(&rows)?;
    transpose(&skew_rows(&turned, ky)?)
}

/// Each row of `img` moved right by `k` per row below the middle.
fn skew_rows(img: &Image, k: f64) -> Result<Image> {
    let (w, h) = (img.width(), img.height());
    // Measured from the top row so neighbouring rows differ by `k` however it rounds,
    // then moved back so the middle stays about where it was. Rounding each row's
    // distance from the middle instead would spread a skew of 1 over 2 pixels when the
    // middle falls between two rows.
    let mid = ((f64::from(h) - 1.0) / 2.0 * k).round() as i64;
    let shift = |y: u32| (f64::from(y) * k).round() as i64 - mid;
    let (lo, hi) = (0..h).fold((0i64, 0i64), |(lo, hi), y| {
        (lo.min(shift(y)), hi.max(shift(y)))
    });
    let nw = u32::try_from(i64::from(w) + hi - lo)
        .map_err(|_| Error::Doc(xd_art_doc::Error::Invalid("skew size")))?;
    let mut out = Image::new(nw, h, img.mode())?;
    for y in 0..h {
        let d = shift(y) - lo;
        for x in 0..w {
            if let Some(v) = img.get(x as i32, y as i32) {
                out.set((i64::from(x) + d) as i32, y as i32, v);
            }
        }
    }
    Ok(out)
}

/// `img` with rows and columns swapped.
fn transpose(img: &Image) -> Result<Image> {
    let mut out = Image::new(img.height(), img.width(), img.mode())?;
    for y in 0..img.height() as i32 {
        for x in 0..img.width() as i32 {
            if let Some(v) = img.get(x, y) {
                out.set(y, x, v);
            }
        }
    }
    Ok(out)
}

impl Floating {
    /// Skews the floating pixels (see [`skew`]), keeping their center where it was.
    ///
    /// # Errors
    ///
    /// The result is too large.
    pub fn skew_by(&mut self, kx: f64, ky: f64) -> Result<()> {
        let (w, h) = (self.image.width() as i32, self.image.height() as i32);
        let shape = skew(&self.shape_image(), kx, ky)?;
        self.image = skew(&self.image, kx, ky)?;
        self.set_shape(&shape);
        let (nw, nh) = (self.image.width() as i32, self.image.height() as i32);
        self.at = (self.at.0 + (w - nw) / 2, self.at.1 + (h - nh) / 2);
        Ok(())
    }

    /// Resizes the floating pixels to `w` by `h` with nearest neighbour, keeping their
    /// top left corner.
    ///
    /// # Errors
    ///
    /// A zero or too large size.
    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        let shape = nearest(&self.shape_image(), w, h)?;
        self.image = nearest(&self.image, w, h)?;
        self.set_shape(&shape);
        Ok(())
    }

    /// Scales the floating pixels by `factor` with `method`, keeping their top left
    /// corner.
    ///
    /// # Errors
    ///
    /// See [`by`].
    pub fn scale(&mut self, factor: u32, method: Method) -> Result<()> {
        let shape = by(&self.shape_image(), factor, Method::Nearest)?;
        self.image = by(&self.image, factor, method)?;
        self.set_shape(&shape);
        Ok(())
    }

    /// Turns the floating pixels by `degrees` clockwise around their center.
    ///
    /// # Errors
    ///
    /// The result is too large.
    pub fn rotate_by(&mut self, degrees: f64) -> Result<()> {
        self.turn(degrees, false)
    }

    /// Like [`Floating::rotate_by`] with [`rotate_clean`]: the pixel art rotation.
    ///
    /// # Errors
    ///
    /// The result is too large.
    pub fn rotate_clean_by(&mut self, degrees: f64) -> Result<()> {
        self.turn(degrees, true)
    }

    fn turn(&mut self, degrees: f64, clean: bool) -> Result<()> {
        let how = if clean { rotate_clean } else { rotate };
        let (w, h) = (self.image.width() as i32, self.image.height() as i32);
        let shape = how(&self.shape_image(), degrees, 0)?;
        self.image = how(&self.image, degrees, 0)?;
        self.set_shape(&shape);
        let (nw, nh) = (self.image.width() as i32, self.image.height() as i32);
        self.at = (self.at.0 + (w - nw) / 2, self.at.1 + (h - nh) / 2);
        Ok(())
    }
}

/// Scales the whole sprite by `factor` with `method` as one undo step: every cel, every
/// slice, the canvas.
///
/// # Errors
///
/// See [`by`], or the new size is above the sprite's limit. The factor is checked
/// first, so a sprite without cels refuses the same factors as one with them.
pub fn scale_sprite(s: &mut Sprite, factor: u32, method: Method) -> Result<()> {
    let fits = match method {
        Method::Nearest => factor > 0,
        Method::Scale2x | Method::Epx => matches!(factor, 2 | 4 | 8),
    };
    if !fits {
        return Err(Error::Doc(xd_art_doc::Error::Invalid(
            "scale factor for scale2x or epx",
        )));
    }
    let (w, h) = s.size();
    let f = factor as i32;
    let image = |img: &Image| {
        by(img, factor, method).map_err(|e| match e {
            Error::Doc(d) => d,
            _ => xd_art_doc::Error::Invalid("scale"),
        })
    };
    s.remake(w * factor, h * factor, "scale sprite", &image, &|x, y| {
        (x * f, y * f)
    })?;
    Ok(())
}

/// Resizes the whole sprite to `width` by `height` with nearest neighbour, as one undo
/// step: every cel grows or shrinks by the same ratio and moves with it, and slices
/// follow.
///
/// # Errors
///
/// A zero size or one above the sprite's limit.
pub fn resize_sprite(s: &mut Sprite, width: u32, height: u32) -> Result<()> {
    let (w, h) = s.size();
    if width == 0 || height == 0 {
        return Err(Error::Doc(xd_art_doc::Error::Invalid("sprite size")));
    }
    let along = |v: i64, from: u32, to: u32| (v * i64::from(to)).div_euclid(i64::from(from));
    let image = |img: &Image| {
        let iw = along(i64::from(img.width()), w, width).max(1) as u32;
        let ih = along(i64::from(img.height()), h, height).max(1) as u32;
        nearest(img, iw, ih).map_err(|e| match e {
            Error::Doc(d) => d,
            _ => xd_art_doc::Error::Invalid("resize"),
        })
    };
    s.remake(width, height, "resize sprite", &image, &|x, y| {
        (
            along(i64::from(x), w, width) as i32,
            along(i64::from(y), h, height) as i32,
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn resizing_a_sprite_moves_and_resizes_every_cel() {
        let mut s = Sprite::new(8, 4, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let mut img = Image::new(4, 2, ColorMode::Rgba).unwrap();
        img.fill(0xff00_00ff);
        s.put_cel(l, 0, img, (4, 2), 255).unwrap();
        resize_sprite(&mut s, 16, 2).unwrap();
        assert_eq!(s.size(), (16, 2));
        let c = s.cel(l, 0).unwrap();
        assert_eq!((c.x, c.y), (8, 1));
        let i = s.cel_image(l, 0).unwrap();
        assert_eq!((i.width(), i.height()), (8, 1));
        assert_eq!(s.history().done().last(), Some("resize sprite"));
        assert!(resize_sprite(&mut s, 0, 4).is_err());
        assert!(resize_sprite(&mut s, 100_000, 4).is_err());
    }

    #[test]
    fn skewing_moves_whole_rows_and_columns() {
        let mut img = Image::new(3, 3, ColorMode::Indexed).unwrap();
        for y in 0..3 {
            for x in 0..3 {
                img.set(x, y, 1);
            }
        }
        let draw = |i: &Image| -> Vec<String> {
            (0..i.height() as i32)
                .map(|y| {
                    (0..i.width() as i32)
                        .map(|x| if i.get(x, y) == Some(1) { '#' } else { '.' })
                        .collect()
                })
                .collect()
        };
        let s = skew(&img, 1.0, 0.0).unwrap();
        assert_eq!(draw(&s), ["###..", ".###.", "..###"]);
        let s = skew(&img, 0.0, -1.0).unwrap();
        assert_eq!(draw(&s), ["..#", ".##", "###", "##.", "#.."]);
        // Every value is kept: nothing made up, nothing lost.
        let both = skew(&img, 0.5, 0.5).unwrap();
        assert_eq!(both.pixels().filter(|&v| v == 1).count(), 9);
        // Two rows skewed by 1 are one pixel apart, not two.
        let mut two = Image::new(2, 2, ColorMode::Indexed).unwrap();
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            two.set(x, y, 1);
        }
        assert_eq!(draw(&skew(&two, 1.0, 0.0).unwrap()), ["##.", ".##"]);
        assert_eq!(skew(&img, 0.0, 0.0).unwrap(), img);
    }
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn image(rows: &[&str]) -> Image {
        let (w, h) = (rows[0].len() as u32, rows.len() as u32);
        let mut img = Image::new(w, h, ColorMode::Indexed).unwrap();
        for (y, r) in rows.iter().enumerate() {
            for (x, c) in r.chars().enumerate() {
                img.set(x as i32, y as i32, c.to_digit(10).unwrap());
            }
        }
        img
    }

    fn rows(img: &Image) -> Vec<String> {
        (0..img.height())
            .map(|y| {
                (0..img.width())
                    .map(|x| char::from_digit(img.at(x, y), 10).unwrap())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn scale2x_rounds_diagonals() {
        let img = image(&["10", "01"]);
        assert_eq!(
            rows(&scale2x(&img).unwrap()),
            ["1100", "1010", "0101", "0011"]
        );
        let flat = image(&["11", "11"]);
        assert_eq!(rows(&scale2x(&flat).unwrap()), ["1111"; 4]);
    }

    #[test]
    fn epx_and_scale2x_agree() {
        let mut seed = 9u32;
        for _ in 0..50 {
            let mut img = Image::new(7, 5, ColorMode::Indexed).unwrap();
            for y in 0..5 {
                for x in 0..7 {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    img.set(x, y, seed % 3);
                }
            }
            assert_eq!(epx(&img).unwrap(), scale2x(&img).unwrap());
        }
        let line = image(&["000", "111", "000"]);
        assert_eq!(rows(&scale2x(&line).unwrap())[2..4], ["111111", "111111"]);
    }

    #[test]
    fn nearest_any_size() {
        let img = image(&["12", "34"]);
        assert_eq!(rows(&nearest(&img, 4, 2).unwrap()), ["1122", "3344"]);
        assert_eq!(rows(&nearest(&img, 1, 1).unwrap()), ["4"]);
        assert_eq!(rows(&by(&img, 4, Method::Scale2x).unwrap()).len(), 8);
        assert!(by(&img, 3, Method::Epx).is_err());
    }

    #[test]
    fn clean_rotation_keeps_the_colors_and_the_size() {
        // A one pixel wide diagonal-ish line of three colors on transparent.
        let mut img = Image::new(12, 12, ColorMode::Indexed).unwrap();
        for i in 0..12 {
            img.set(i, 6, 1 + (i as u32 % 3));
        }
        for degrees in [0.0, 15.0, 30.0, 45.0, 90.0, 200.0] {
            let plain = rotate(&img, degrees, 0).unwrap();
            let clean = rotate_clean(&img, degrees, 0).unwrap();
            assert_eq!(
                (clean.width(), clean.height()),
                (plain.width(), plain.height())
            );
            for v in clean.pixels() {
                assert!(v <= 3, "{degrees}: value {v} is not one of the source's");
            }
            // The line stays in one piece: every drawn pixel hangs together with the
            // others, corners included.
            let on = |x: i32, y: i32| clean.get(x, y).is_some_and(|v| v != 0);
            let drawn: Vec<(i32, i32)> = (0..clean.height() as i32)
                .flat_map(|y| (0..clean.width() as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| on(x, y))
                .collect();
            let mut seen = vec![drawn[0]];
            let mut i = 0;
            while i < seen.len() {
                let (x, y) = seen[i];
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let n = (x + dx, y + dy);
                        if on(n.0, n.1) && !seen.contains(&n) {
                            seen.push(n);
                        }
                    }
                }
                i += 1;
            }
            assert_eq!(seen.len(), drawn.len(), "{degrees}: the line broke");
            assert!(drawn.len() >= 11, "{degrees}: {} pixels", drawn.len());
        }
        // No turn gives the image back.
        assert_eq!(rotate_clean(&img, 0.0, 0).unwrap(), img);
    }

    #[test]
    fn clean_quarter_turns_are_exact_and_a_diagonal_line_stays_whole() {
        let img = image(&["1203", "0450", "6007"]);
        let mut t = img.clone();
        for _ in 0..4 {
            t = rotate_clean(&t, 90.0, 0).unwrap();
        }
        assert_eq!(t, img, "four quarter turns");
        assert_eq!(rotate_clean(&img, -270.0, 0).unwrap(), img.rotated(1));
        // A one pixel line going down to the right, turned 45 degrees clockwise,
        // stands upright in one piece.
        let mut diag = Image::new(10, 10, ColorMode::Indexed).unwrap();
        for i in 0..10 {
            diag.set(i, i, 1);
        }
        let up = rotate_clean(&diag, 45.0, 0).unwrap();
        let on = |x: u32, y: u32| up.at(x, y) != 0;
        let cols: Vec<u32> = (0..up.width())
            .filter(|&x| (0..up.height()).any(|y| on(x, y)))
            .collect();
        assert!(
            !cols.is_empty() && cols.len() <= 2,
            "upright: columns {cols:?}"
        );
        let rows: Vec<u32> = (0..up.height())
            .filter(|&y| (0..up.width()).any(|x| on(x, y)))
            .collect();
        assert!(
            rows.windows(2).all(|w| w[1] == w[0] + 1),
            "no gap along it: {rows:?}"
        );
        assert!(
            rows.len() >= 12,
            "about the diagonal's length: {}",
            rows.len()
        );
    }

    #[test]
    fn same_size_turns_keep_the_canvas() {
        let img = image(&["1200", "3400", "0000", "0000"]);
        let half = rotate_same_size(&img, 180.0, true, 0).unwrap();
        assert_eq!(half, img.rotated(2));
        let tilted = rotate_same_size(&img, 30.0, false, 0).unwrap();
        assert_eq!((tilted.width(), tilted.height()), (4, 4));
    }

    #[test]
    fn quarter_turns_by_angle_match_exact_turns() {
        let img = image(&["123", "456"]);
        assert_eq!(rotate(&img, 90.0, 0).unwrap(), img.rotated(1));
        assert_eq!(rotate(&img, 180.0, 0).unwrap(), img.rotated(2));
        let tilted = rotate(&image(&["1111", "1111", "1111", "1111"]), 45.0, 0).unwrap();
        assert_eq!((tilted.width(), tilted.height()), (6, 6));
        assert_eq!(tilted.at(0, 0), 0);
        assert_eq!(tilted.at(3, 3), 1);
    }

    #[test]
    fn scaling_the_sprite() {
        use crate::stroke::Stroke;
        use crate::stroke::tests::{blank, pencil, text};
        let (mut s, l) = blank(3, 2);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(2), "x").unwrap();
        st.to(&mut s, (1, 0));
        st.end(&mut s);
        scale_sprite(&mut s, 2, Method::Nearest).unwrap();
        assert_eq!(s.size(), (6, 4));
        assert_eq!(text(&s, l), ["..22..", "..22..", "......", "......"]);
        s.undo();
        assert_eq!(s.size(), (3, 2));
    }

    #[test]
    fn empty_sprites_refuse_the_same_factors() {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        assert!(scale_sprite(&mut s, 3, Method::Scale2x).is_err());
        assert!(scale_sprite(&mut s, 0, Method::Nearest).is_err());
        assert_eq!(s.size(), (4, 4));
        scale_sprite(&mut s, 3, Method::Nearest).unwrap();
        assert_eq!(s.size(), (12, 12));
    }
}
