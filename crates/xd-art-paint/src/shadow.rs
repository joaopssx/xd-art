//! Cast shadows from a layer's silhouette (every pixel that is not clear).
//!
//! - Cast: the silhouette moved 1 to `length` steps along the direction, without the
//!   silhouette itself: a shadow thrown on a wall behind the object.
//! - Ground: the shadow lies on the ground the silhouette stands on (its lowest row):
//!   a pixel `h` rows above the ground lands `h * length / height` steps along the
//!   direction from its foot, with the up and down part of the direction halved, so
//!   the shadow lies flat.
//!
//! With two colors the nearer half of the shadow takes the first and the rest the
//! second. Colors can be brought to the nearest palette color.

use xd_art_doc::color::{ColorMode, pack, unpack};
use xd_art_doc::image::Image;

use crate::Result;

/// How the shadow falls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fall {
    /// Thrown along the direction.
    #[default]
    Cast,
    /// Lying flat on the ground.
    Ground,
}

/// A shadow's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shadow {
    /// The direction, each part -1, 0 or 1.
    pub dir: (i32, i32),
    /// How far, 1 to 64 steps.
    pub length: u32,
    /// How it falls.
    pub fall: Fall,
    /// The near color, and the far one when there are two.
    pub colors: ([u8; 4], Option<[u8; 4]>),
}

/// The shadow of `img`'s silhouette as a picture of its size, clear elsewhere.
///
/// # Errors
///
/// The size is refused.
pub fn shadow(img: &Image, o: &Shadow) -> Result<Image> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let solid = |x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && unpack(img.at(x as u32, y as u32))[3] > 0
    };
    let mut out = Image::new(img.width(), img.height(), ColorMode::Rgba)?;
    let (dx, dy) = (o.dir.0.signum(), o.dir.1.signum());
    let len = o.length.clamp(1, 64) as i32;
    let color = |k: i32| match o.colors.1 {
        Some(far) if 2 * k > len => far,
        _ => o.colors.0,
    };
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        if x >= 0
            && y >= 0
            && x < w
            && y < h
            && !solid(x, y)
            && unpack(out.at(x as u32, y as u32))[3] == 0
        {
            out.set(x, y, pack(c));
        }
    };
    let pixels: Vec<(i32, i32)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| solid(x, y))
        .collect();
    match o.fall {
        Fall::Cast => {
            for k in 1..=len {
                for &(x, y) in &pixels {
                    put(x + k * dx, y + k * dy, color(k));
                }
            }
        }
        Fall::Ground => {
            let (Some(top), Some(ground)) = (
                pixels.iter().map(|p| p.1).min(),
                pixels.iter().map(|p| p.1).max(),
            ) else {
                return Ok(out);
            };
            let tall = (ground - top + 1).max(1) as f32;
            for &(x, y) in &pixels {
                let up = (ground - y) as f32;
                let k = (up * len as f32 / tall).round() as i32;
                let (sx, sy) = (x + k * dx, ground + ((k * dy) as f32 / 2.0).round() as i32);
                put(sx, sy, color(k.max(1)));
            }
        }
    }
    Ok(out)
}

/// `img` with every visible pixel brought to the nearest of `palette`.
#[must_use]
pub fn snap(img: &Image, palette: &[[u8; 3]]) -> Image {
    let mut out = img.clone();
    if palette.is_empty() {
        return out;
    }
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            if c[3] > 0 {
                let i = crate::reduce::nearest(
                    palette,
                    [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])],
                );
                out.set(
                    x as i32,
                    y as i32,
                    pack([palette[i][0], palette[i][1], palette[i][2], c[3]]),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Image {
        let mut img = Image::new(16, 16, ColorMode::Rgba).unwrap();
        for y in 4..8 {
            for x in 4..8 {
                img.set(x, y, pack([200, 100, 50, 255]));
            }
        }
        img
    }

    fn columns(img: &Image) -> Vec<u32> {
        let mut c: Vec<u32> = (0..16)
            .filter(|&x| (0..16).any(|y| unpack(img.at(x, y))[3] > 0))
            .collect();
        c.dedup();
        c
    }

    #[test]
    fn a_square_cast_right_by_three_makes_three_columns() {
        let o = Shadow {
            dir: (1, 0),
            length: 3,
            fall: Fall::Cast,
            colors: ([0, 0, 0, 255], None),
        };
        let s = shadow(&square(), &o).unwrap();
        assert_eq!(columns(&s), vec![8, 9, 10]);
        assert!(
            (0..16).all(|y| (4..8).contains(&y) || (0..16).all(|x| unpack(s.at(x, y))[3] == 0))
        );
        let two = Shadow {
            length: 4,
            colors: ([1, 1, 1, 255], Some([2, 2, 2, 255])),
            ..o
        };
        let s = shadow(&square(), &two).unwrap();
        assert_eq!(unpack(s.at(8, 5)), [1, 1, 1, 255]);
        assert_eq!(unpack(s.at(11, 5)), [2, 2, 2, 255]);
    }

    #[test]
    fn a_ground_shadow_lies_on_the_lowest_row_and_snaps_to_the_palette() {
        let o = Shadow {
            dir: (1, 0),
            length: 4,
            fall: Fall::Ground,
            colors: ([10, 10, 10, 255], None),
        };
        let s = shadow(&square(), &o).unwrap();
        let rows: Vec<u32> = (0..16)
            .filter(|&y| (0..16).any(|x| unpack(s.at(x, y))[3] > 0))
            .collect();
        assert_eq!(rows, vec![7], "flat on the ground");
        assert_eq!(
            columns(&s),
            vec![8, 9, 10],
            "the top row lands three steps out"
        );
        let snapped = snap(&s, &[[0, 0, 0], [255, 255, 255]]);
        assert_eq!(unpack(snapped.at(10, 7)), [0, 0, 0, 255]);
        assert!(
            shadow(&Image::new(4, 4, ColorMode::Rgba).unwrap(), &o)
                .unwrap()
                .pixels()
                .all(|v| unpack(v)[3] == 0)
        );
    }
}
