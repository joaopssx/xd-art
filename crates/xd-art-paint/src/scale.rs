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
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let nw = (w * cos.abs() + h * sin.abs()).round().max(1.0) as u32;
    let nh = (w * sin.abs() + h * cos.abs()).round().max(1.0) as u32;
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

impl Floating {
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
        let (w, h) = (self.image.width() as i32, self.image.height() as i32);
        let shape = rotate(&self.shape_image(), degrees, 0)?;
        self.image = rotate(&self.image, degrees, 0)?;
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

#[cfg(test)]
mod tests {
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
