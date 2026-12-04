//! How well a palette covers a picture: the distance in CIELAB (CIE76, the same
//! measure the color reduction offers) from every visible pixel to the palette's
//! nearest color, as a mean, a maximum, a heat map and a list of the colors covered
//! worst.

use std::collections::HashMap;
use std::fmt::Write as _;

use xd_art_core::color::{coords, distance};
use xd_art_core::settings::Metric;
use xd_art_doc::color::{ColorMode, pack, unpack};
use xd_art_doc::image::Image;

use crate::Result;

/// A color of the picture and how badly the palette covers it.
#[derive(Clone, Debug, PartialEq)]
pub struct Miss {
    /// The color.
    pub color: [u8; 3],
    /// How many pixels have it.
    pub pixels: u64,
    /// Its distance to the nearest palette color.
    pub error: f32,
    /// That nearest palette color's index.
    pub nearest: usize,
}

/// The result of [`measure`].
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    /// The mean distance over visible pixels.
    pub mean: f32,
    /// The largest distance.
    pub max: f32,
    /// How many pixels were measured (the visible ones).
    pub pixels: u64,
    /// The distance at every pixel, row by row; clear pixels have none.
    pub errors: Vec<Option<f32>>,
    /// The picture's distinct colors, the ones covered worst first (by distance times
    /// pixel count), those with a distance of 0 left out.
    pub misses: Vec<Miss>,
    /// The picture's width.
    pub width: u32,
}

/// Measures `img` (RGBA) against `palette`; an empty palette covers nothing and gives
/// every visible pixel the largest distance found as infinite.
#[must_use]
pub fn measure(img: &Image, palette: &[[u8; 3]]) -> Coverage {
    let pal: Vec<[f32; 3]> = palette.iter().map(|&c| coords(Metric::Cie76, c)).collect();
    let mut seen: HashMap<[u8; 3], (f32, usize)> = HashMap::new();
    let mut counts: HashMap<[u8; 3], u64> = HashMap::new();
    let mut errors = Vec::with_capacity((img.width() * img.height()) as usize);
    let (mut sum, mut max, mut n) = (0.0f64, 0.0f32, 0u64);
    for v in img.pixels() {
        let c = unpack(v);
        if c[3] == 0 {
            errors.push(None);
            continue;
        }
        let rgb = [c[0], c[1], c[2]];
        let (e, _) = *seen.entry(rgb).or_insert_with(|| {
            let at = coords(Metric::Cie76, rgb);
            pal.iter()
                .enumerate()
                .map(|(i, p)| (distance(Metric::Cie76, at, *p).sqrt(), i))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap_or((f32::INFINITY, 0))
        });
        *counts.entry(rgb).or_default() += 1;
        errors.push(Some(e));
        sum += f64::from(e);
        max = max.max(e);
        n += 1;
    }
    let mut misses: Vec<Miss> = seen
        .into_iter()
        .filter(|(_, (e, _))| *e > 0.0)
        .map(|(color, (error, nearest))| Miss {
            color,
            pixels: counts[&color],
            error,
            nearest,
        })
        .collect();
    misses.sort_by(|a, b| {
        (b.error * b.pixels as f32)
            .total_cmp(&(a.error * a.pixels as f32))
            .then(a.color.cmp(&b.color))
    });
    Coverage {
        mean: if n == 0 { 0.0 } else { (sum / n as f64) as f32 },
        max,
        pixels: n,
        errors,
        misses,
        width: img.width(),
    }
}

impl Coverage {
    /// The heat map: clear where nothing was measured or the distance is 0, else from
    /// dark red through orange to pale yellow as the distance reaches `full` (a
    /// distance of about 2.3 is the smallest difference people see; 10 to 20 is an
    /// obvious one).
    ///
    /// # Errors
    ///
    /// The size is refused.
    pub fn heat(&self, full: f32) -> Result<Image> {
        let w = self.width.max(1);
        let h = (self.errors.len() as u32).div_ceil(w);
        let mut out = Image::new(w, h.max(1), ColorMode::Rgba)?;
        for (i, e) in self.errors.iter().enumerate() {
            let Some(e) = e.filter(|e| *e > 0.0) else {
                continue;
            };
            let f = (e / full.max(1e-3)).clamp(0.0, 1.0);
            let c = [
                (120.0 + 135.0 * f.min(0.5) * 2.0) as u8,
                (255.0 * ((f - 0.3) / 0.7).max(0.0)) as u8,
                (200.0 * ((f - 0.75) / 0.25).max(0.0)) as u8,
                (110.0 + 145.0 * f) as u8,
            ];
            out.set((i as u32 % w) as i32, (i as u32 / w) as i32, pack(c));
        }
        Ok(out)
    }

    /// A text report: the numbers, then up to `top` colors covered worst with their
    /// nearest palette color, as suggestions to add.
    #[must_use]
    pub fn report(&self, palette: &[[u8; 3]], top: usize) -> String {
        let mut s = format!(
            "pixels measured: {}\nmean distance (CIE76): {:.2}\nlargest distance: {:.2}\n",
            self.pixels, self.mean, self.max
        );
        if self.misses.is_empty() {
            s.push_str("every color is in the palette\n");
            return s;
        }
        s.push_str("\ncolors covered worst (worth adding):\n");
        for m in self.misses.iter().take(top) {
            let [r, g, b] = m.color;
            let near = palette
                .get(m.nearest)
                .map_or_else(String::new, |[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
            let _ = writeln!(
                s,
                "#{r:02x}{g:02x}{b:02x}  {} pixels  distance {:.2}  nearest {near} (index {})",
                m.pixels, m.error, m.nearest
            );
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(colors: &[[u8; 4]]) -> Image {
        let mut img = Image::new(colors.len() as u32, 1, ColorMode::Rgba).unwrap();
        for (x, c) in colors.iter().enumerate() {
            img.set(x as i32, 0, pack(*c));
        }
        img
    }

    #[test]
    fn colors_in_the_palette_cost_nothing() {
        let img = picture(&[[0, 0, 0, 255], [255, 255, 255, 255], [9, 9, 9, 0]]);
        let c = measure(&img, &[[0, 0, 0], [255, 255, 255]]);
        assert_eq!((c.mean, c.max, c.pixels), (0.0, 0.0, 2));
        assert!(c.misses.is_empty());
        assert_eq!(c.errors[2], None, "clear pixels are not measured");
        assert!(c.heat(10.0).unwrap().pixels().all(|v| unpack(v)[3] == 0));
    }

    #[test]
    fn the_worst_covered_color_comes_first_and_the_heat_shows_it() {
        let red = [255, 0, 0, 255];
        let gray = [128, 128, 128, 255];
        let img = picture(&[red, red, gray, [0, 0, 0, 255]]);
        let pal = [[0, 0, 0], [120, 120, 120]];
        let c = measure(&img, &pal);
        assert_eq!(c.misses[0].color, [255, 0, 0]);
        assert_eq!(c.misses[0].pixels, 2);
        assert!(c.max > 50.0 && c.mean > 0.0 && c.mean < c.max);
        let heat = c.heat(20.0).unwrap();
        assert!(
            unpack(heat.at(0, 0))[3] > unpack(heat.at(2, 0))[3],
            "hotter where worse"
        );
        assert_eq!(unpack(heat.at(3, 0))[3], 0);
        let r = c.report(&pal, 5);
        assert!(r.contains("#ff0000  2 pixels"), "{r}");
        assert!(r.lines().count() >= 5);
    }
}
