//! The fonts installed on the system, listed when first asked for, and drawn as pixel
//! art.
//!
//! Scanning the system's fonts is slow (it reads every font file's names), so it never
//! happens at startup: [`Fonts::list`] scans on its first call and keeps the result for
//! the rest of the session. Where the platform gives no fonts, the list holds only the
//! built-in bitmap font, [`BUILTIN`].
//!
//! [`draw`] lays a line of text out in a system font and fills each pixel whose center
//! is inside a glyph, so letters come out crisp, one bit deep, as pixel art wants them,
//! with no smoothing to clean up. Glyphs are placed one after the other by their
//! advance: no kerning, no ligatures and no shaping, so scripts that need shaping
//! (Arabic, Devanagari and the like) and right to left text do not come out right
//! (`docs/decisions.md`).

use std::sync::OnceLock;

use crate::text::Laid;

/// The family name of the built-in bitmap font in [`Fonts::list`].
pub const BUILTIN: &str = "xd-art";

/// A font face.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Face {
    /// Its family, like `"Consolas"`.
    pub family: String,
    /// `"regular"`, `"bold"`, `"italic"` or `"bold italic"`.
    pub style: String,
}

impl Face {
    /// The built-in font.
    #[must_use]
    pub fn builtin() -> Self {
        Self {
            family: BUILTIN.to_owned(),
            style: "regular".to_owned(),
        }
    }
}

/// Where fonts come from.
pub trait Source: Send + Sync {
    /// Every face, or `None` when the platform does not say.
    fn scan(&self) -> Option<Vec<Face>>;
    /// The font file of `face` and the face's index in it.
    fn data(&self, face: &Face) -> Option<(Vec<u8>, u32)>;
}

/// The system's fonts, through `fontdb`.
#[derive(Default)]
pub struct System {
    db: OnceLock<fontdb::Database>,
}

impl System {
    fn db(&self) -> &fontdb::Database {
        self.db.get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            db
        })
    }
}

/// The style name of a face.
fn style_of(weight: u16, style: fontdb::Style) -> &'static str {
    let bold = weight >= 600;
    let slanted = !matches!(style, fontdb::Style::Normal);
    match (bold, slanted) {
        (false, false) => "regular",
        (true, false) => "bold",
        (false, true) => "italic",
        (true, true) => "bold italic",
    }
}

impl Source for System {
    fn scan(&self) -> Option<Vec<Face>> {
        let db = self.db();
        let mut v: Vec<Face> = db
            .faces()
            .filter_map(|f| {
                let family = f.families.first()?.0.clone();
                Some(Face {
                    family,
                    style: style_of(f.weight.0, f.style).to_owned(),
                })
            })
            .collect();
        v.sort();
        v.dedup();
        (!v.is_empty()).then_some(v)
    }

    fn data(&self, face: &Face) -> Option<(Vec<u8>, u32)> {
        let db = self.db();
        let id = db
            .faces()
            .find(|f| {
                f.families.first().is_some_and(|(n, _)| *n == face.family)
                    && style_of(f.weight.0, f.style) == face.style
            })?
            .id;
        db.with_face_data(id, |data, index| (data.to_vec(), index))
    }
}

/// The font list of a session: scanned once, on the first call.
pub struct Fonts<S> {
    source: S,
    list: OnceLock<Vec<Face>>,
}

impl<S: Source> Fonts<S> {
    /// A list read from `source` when first asked for.
    pub const fn new(source: S) -> Self {
        Self {
            source,
            list: OnceLock::new(),
        }
    }

    /// Every face: the built-in font first, then the system's, sorted. The first call
    /// scans; the others give the same list.
    pub fn list(&self) -> &[Face] {
        self.list.get_or_init(|| {
            let mut v = vec![Face::builtin()];
            v.extend(self.source.scan().unwrap_or_default());
            v
        })
    }

    /// The face of `family` in `style`, or its regular face, if the list has it.
    pub fn find(&self, family: &str, style: &str) -> Option<&Face> {
        let l = self.list();
        l.iter()
            .find(|f| f.family.eq_ignore_ascii_case(family) && f.style == style)
            .or_else(|| {
                l.iter()
                    .find(|f| f.family.eq_ignore_ascii_case(family) && f.style == "regular")
            })
    }

    /// `text` in `face` at `size` pixels a line. The built-in face draws with the
    /// built-in bitmap font, whatever the size.
    ///
    /// # Errors
    ///
    /// The face's file cannot be read or parsed, or the size is zero.
    pub fn draw(&self, face: &Face, text: &str, size: u32) -> Result<Laid, String> {
        if face.family == BUILTIN {
            return Ok(crate::text::lay_out(&crate::text::builtin(), text));
        }
        let (data, index) = self
            .source
            .data(face)
            .ok_or_else(|| format!("the font {} {} cannot be read", face.family, face.style))?;
        draw(&data, index, text, size)
    }
}

/// The system's fonts for the whole session.
pub fn system() -> &'static Fonts<System> {
    static FONTS: OnceLock<Fonts<System>> = OnceLock::new();
    FONTS.get_or_init(|| Fonts::new(System::default()))
}

/// Outlines as closed polygons, in pixels, y down.
struct Outline {
    scale: f32,
    dx: f32,
    base: f32,
    polys: Vec<Vec<(f32, f32)>>,
    at: (f32, f32),
}

impl Outline {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.dx + x * self.scale, self.base - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.polys.push(vec![p]);
        self.at = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        if let Some(poly) = self.polys.last_mut() {
            poly.push(p);
        }
        self.at = (x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.line_to(
                u * u * x0 + 2.0 * u * t * x1 + t * t * x,
                u * u * y0 + 2.0 * u * t * y1 + t * t * y,
            );
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line_to(
                a * x0 + b * x1 + c * x2 + d * x,
                a * y0 + b * y1 + c * y2 + d * y,
            );
        }
    }

    fn close(&mut self) {}
}

/// Whether the point is inside the polygons, by the nonzero winding rule fonts use.
fn inside(polys: &[Vec<(f32, f32)>], (px, py): (f32, f32)) -> bool {
    let mut winding = 0i32;
    for poly in polys {
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if a.1 <= py {
                if b.1 > py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) > 0.0 {
                    winding += 1;
                }
            } else if b.1 <= py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) < 0.0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

/// `text` in the font face `index` of `data`, `size` pixels a line, one bit deep: a
/// pixel is drawn when its center is inside a glyph. Lines break at `\n`.
///
/// # Errors
///
/// The data is not a font, or the size is zero.
pub fn draw(data: &[u8], index: u32, text: &str, size: u32) -> Result<Laid, String> {
    if size == 0 || size > 512 {
        return Err("a font size runs from 1 to 512 pixels".into());
    }
    let face = ttf_parser::Face::parse(data, index).map_err(|e| format!("not a font: {e}"))?;
    let scale = size as f32 / f32::from(face.units_per_em().max(1));
    let line = size as f32;
    let ascent = f32::from(face.ascender()) * scale;
    let mut polys = Vec::new();
    let mut width = 0f32;
    let lines: Vec<&str> = text.split('\n').collect();
    for (row, l) in lines.iter().enumerate() {
        let mut x = 0f32;
        for c in l.chars() {
            let Some(g) = face.glyph_index(c) else {
                continue;
            };
            let mut o = Outline {
                scale,
                dx: x,
                base: row as f32 * line + ascent,
                polys: Vec::new(),
                at: (0.0, 0.0),
            };
            face.outline_glyph(g, &mut o);
            polys.extend(o.polys.into_iter().filter(|p| p.len() > 2));
            x += f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * scale;
        }
        width = width.max(x);
    }
    let (w, h) = (
        width.ceil() as u32,
        (lines.len() as f32 * line).ceil() as u32,
    );
    let mut bits = vec![false; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            bits[(y * w + x) as usize] = inside(&polys, (x as f32 + 0.5, y as f32 + 0.5));
        }
    }
    Ok(Laid { size: (w, h), bits })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A source that counts its scans and has `faces`, or none.
    struct Fake {
        scans: AtomicUsize,
        faces: Option<Vec<Face>>,
    }

    impl Source for Fake {
        fn scan(&self) -> Option<Vec<Face>> {
            self.scans.fetch_add(1, Ordering::Relaxed);
            self.faces.clone()
        }

        fn data(&self, _: &Face) -> Option<(Vec<u8>, u32)> {
            None
        }
    }

    fn face(family: &str, style: &str) -> Face {
        Face {
            family: family.into(),
            style: style.into(),
        }
    }

    #[test]
    fn the_system_is_scanned_once_on_the_first_call() {
        let f = Fonts::new(Fake {
            scans: AtomicUsize::new(0),
            faces: Some(vec![face("Mono", "regular"), face("Mono", "bold")]),
        });
        assert_eq!(
            f.source.scans.load(Ordering::Relaxed),
            0,
            "nothing at creation"
        );
        assert_eq!(f.list().len(), 3);
        assert_eq!(f.list()[0], Face::builtin());
        let _ = f.list();
        assert_eq!(f.source.scans.load(Ordering::Relaxed), 1);
        assert_eq!(f.find("mono", "italic"), Some(&face("Mono", "regular")));
        assert_eq!(f.find("mono", "bold"), Some(&face("Mono", "bold")));
        assert!(f.find("Serif", "regular").is_none());
    }

    #[test]
    fn without_system_fonts_only_the_builtin_one_is_listed() {
        let f = Fonts::new(Fake {
            scans: AtomicUsize::new(0),
            faces: None,
        });
        assert_eq!(f.list(), [Face::builtin()]);
        let laid = f.draw(&Face::builtin(), "A", 12).unwrap();
        assert!(laid.bits.iter().any(|&b| b));
        assert!(
            f.draw(&face("Mono", "regular"), "A", 12)
                .unwrap_err()
                .contains("cannot be read")
        );
    }

    #[test]
    fn a_square_outline_fills_the_pixels_inside_it() {
        let polys = vec![vec![(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)]];
        assert!(inside(&polys, (1.5, 1.5)) && inside(&polys, (2.5, 2.5)));
        assert!(!inside(&polys, (0.5, 1.5)) && !inside(&polys, (3.5, 2.5)));
        // A hole wound the other way stays empty.
        let ring = vec![
            vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)],
            vec![(1.0, 1.0), (1.0, 3.0), (3.0, 3.0), (3.0, 1.0)],
        ];
        assert!(inside(&ring, (0.5, 0.5)) && !inside(&ring, (2.0, 2.0)));
    }

    #[test]
    fn bad_data_and_sizes_are_errors() {
        assert!(
            draw(b"not a font", 0, "A", 12)
                .unwrap_err()
                .contains("not a font")
        );
        assert!(draw(b"", 0, "A", 0).unwrap_err().contains("1 to 512"));
    }

    /// Draws with a real system font when the machine has one; skipped otherwise, so
    /// it never fails for lack of fonts.
    #[test]
    fn a_system_font_draws_when_there_is_one() {
        let f = system();
        let Some(face) = f.list().iter().find(|x| x.family != BUILTIN).cloned() else {
            return;
        };
        let laid = f.draw(&face, "Hi", 16).unwrap();
        assert_eq!(laid.size.1, 16);
        assert!(laid.bits.iter().any(|&b| b), "{} drew nothing", face.family);
    }
}
