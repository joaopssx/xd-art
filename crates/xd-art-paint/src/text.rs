//! Pixel text: bitmap fonts and laying text out as pixels.
//!
//! Two font formats are read:
//!
//! - xd-art's own, a text file: `name`, `height`, `spacing` (pixels between glyphs) and
//!   `line` (pixels from one line to the next), then for each glyph a `char <code>` line
//!   followed by `height` rows of `#` (drawn) and `.` (empty). Glyphs may differ in
//!   width. Lines starting with `#` outside a glyph are comments. The built-in
//!   font, Studio 5x7, is one (`assets/fonts/studio-5x7.txt`).
//! - BDF, the Glyph Bitmap Distribution Format (Adobe's public specification, version
//!   2.1), as many free pixel fonts come: `FONT_ASCENT`, `FONT_DESCENT`, and per glyph
//!   `ENCODING`, `DWIDTH`, `BBX` and the `BITMAP` rows in hexadecimal.
//!
//! Text is laid out left to right from the top left corner; `\n` starts a new line and a
//! tab is four spaces. A character the font lacks is drawn as its `?`, or skipped when
//! the font has none.

use std::collections::HashMap;

/// One glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// Width and height of its bitmap.
    pub size: (u32, u32),
    /// Where the bitmap's top left corner goes, from the pen and the line's top.
    pub offset: (i32, i32),
    /// How far the pen moves after it.
    pub advance: u32,
    /// Row by row, true where drawn.
    pub bits: Vec<bool>,
}

/// A bitmap font.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    /// Its name.
    pub name: String,
    /// Pixels from one line's top to the next.
    pub line: u32,
    glyphs: HashMap<char, Glyph>,
}

/// The font Studio comes with.
///
/// # Panics
///
/// Never in a build that passed its tests: the file is part of the program and a test
/// reads it.
#[must_use]
pub fn builtin() -> Font {
    parse(include_str!("../../../assets/fonts/studio-5x7.txt")).expect("the built-in font reads")
}

/// Most glyphs a font file may have, and the largest glyph side.
const MAX_GLYPHS: usize = 65_536;
const MAX_SIDE: u32 = 256;

/// Reads a font in xd-art's own text format.
///
/// # Errors
///
/// A missing or bad header value, a glyph with the wrong number of rows or rows of
/// different widths, or more than the limits.
pub fn parse(text: &str) -> Result<Font, String> {
    let mut name = String::from("font");
    let (mut height, mut spacing, mut line) = (0u32, 1u32, 0u32);
    let mut glyphs = HashMap::new();
    let mut lines = text.lines().map(str::trim_end).enumerate().peekable();
    let num = |v: &str, n: usize| {
        v.trim()
            .parse::<u32>()
            .map_err(|_| format!("line {}: {v} is not a number", n + 1))
    };
    while let Some((n, l)) = lines.next() {
        // Glyph rows are read with their glyph, so a '#' here starts a comment.
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (key, value) = l.split_once(' ').unwrap_or((l, ""));
        match key {
            "name" => value.trim().clone_into(&mut name),
            "height" => height = num(value, n)?.min(MAX_SIDE),
            "spacing" => spacing = num(value, n)?.min(MAX_SIDE),
            "line" => line = num(value, n)?.min(MAX_SIDE * 2),
            "char" => {
                if height == 0 {
                    return Err(format!("line {}: a glyph before the height", n + 1));
                }
                let code = num(value, n)?;
                let ch = char::from_u32(code)
                    .ok_or_else(|| format!("line {}: {code} is not a character", n + 1))?;
                let mut rows = Vec::with_capacity(height as usize);
                for _ in 0..height {
                    let (_, r) = lines
                        .next()
                        .ok_or_else(|| format!("glyph {code} is cut short"))?;
                    rows.push(r.trim().to_owned());
                }
                let w = rows[0].chars().count() as u32;
                if w > MAX_SIDE || rows.iter().any(|r| r.chars().count() as u32 != w) {
                    return Err(format!("glyph {code}: rows of different widths"));
                }
                let bits = rows
                    .iter()
                    .flat_map(|r| r.chars().map(|c| c == '#'))
                    .collect();
                glyphs.insert(
                    ch,
                    Glyph {
                        size: (w, height),
                        offset: (0, 0),
                        advance: w + spacing,
                        bits,
                    },
                );
                if glyphs.len() > MAX_GLYPHS {
                    return Err("too many glyphs".into());
                }
            }
            _ => return Err(format!("line {}: unknown {key}", n + 1)),
        }
    }
    if glyphs.is_empty() {
        return Err("no glyphs".into());
    }
    Ok(Font {
        name,
        line: if line == 0 { height + 1 } else { line },
        glyphs,
    })
}

/// Reads a BDF font.
///
/// # Errors
///
/// Not BDF, a glyph whose bitmap does not match its box, or more than the limits.
pub fn parse_bdf(text: &str) -> Result<Font, String> {
    let mut lines = text.lines().map(str::trim);
    if !lines.next().is_some_and(|l| l.starts_with("STARTFONT")) {
        return Err("not a BDF font".into());
    }
    let (mut name, mut ascent, mut descent) = (String::from("font"), 0i32, 0i32);
    let mut glyphs = HashMap::new();
    let int = |s: Option<&str>| -> Result<i32, String> {
        s.and_then(|v| v.parse().ok())
            .ok_or_else(|| "a number is missing in a BDF line".to_string())
    };
    while let Some(l) = lines.next() {
        let mut w = l.split_whitespace();
        match w.next() {
            Some("FAMILY_NAME") => {
                l["FAMILY_NAME".len()..]
                    .trim()
                    .trim_matches('"')
                    .clone_into(&mut name);
            }
            Some("FONT_ASCENT") => ascent = int(w.next())?,
            Some("FONT_DESCENT") => descent = int(w.next())?,
            Some("STARTCHAR") => {
                let (mut code, mut advance, mut bbx) = (None, None, None);
                let mut bits = Vec::new();
                while let Some(l) = lines.next() {
                    let mut w = l.split_whitespace();
                    match w.next() {
                        Some("ENCODING") => code = Some(int(w.next())?),
                        Some("DWIDTH") => advance = Some(int(w.next())?),
                        Some("BBX") => {
                            bbx = Some((
                                int(w.next())?,
                                int(w.next())?,
                                int(w.next())?,
                                int(w.next())?,
                            ));
                        }
                        Some("BITMAP") => {
                            let (bw, bh, _, _) = bbx.ok_or("BITMAP before BBX")?;
                            if !(0..=MAX_SIDE as i32).contains(&bw)
                                || !(0..=MAX_SIDE as i32).contains(&bh)
                            {
                                return Err("a glyph is too large".into());
                            }
                            for _ in 0..bh {
                                let row = lines.next().ok_or("a bitmap is cut short")?;
                                let bytes: Vec<u8> = (0..row.len() / 2)
                                    .map(|i| u8::from_str_radix(&row[2 * i..2 * i + 2], 16))
                                    .collect::<Result<_, _>>()
                                    .map_err(|_| format!("bad bitmap row {row}"))?;
                                for x in 0..bw as usize {
                                    let byte = bytes.get(x / 8).copied().unwrap_or(0);
                                    bits.push(byte & (0x80 >> (x % 8)) != 0);
                                }
                            }
                        }
                        Some("ENDCHAR") => break,
                        _ => {}
                    }
                }
                let (Some(code), Some((bw, bh, xo, yo))) = (code, bbx) else {
                    continue;
                };
                // ENCODING -1 means a glyph with no standard code.
                let Some(ch) = u32::try_from(code).ok().and_then(char::from_u32) else {
                    continue;
                };
                glyphs.insert(
                    ch,
                    Glyph {
                        size: (bw as u32, bh as u32),
                        // BDF boxes sit on the baseline; lines here start at the top.
                        offset: (xo, ascent - (yo + bh)),
                        advance: advance.unwrap_or(bw + 1).max(0) as u32,
                        bits,
                    },
                );
                if glyphs.len() > MAX_GLYPHS {
                    return Err("too many glyphs".into());
                }
            }
            _ => {}
        }
    }
    if glyphs.is_empty() {
        return Err("no glyphs".into());
    }
    Ok(Font {
        name,
        line: (ascent + descent).max(1) as u32 + 1,
        glyphs,
    })
}

/// Reads a font file by its extension: `.bdf` as BDF, anything else in xd-art's format.
///
/// # Errors
///
/// The file cannot be read, or see [`parse`] and [`parse_bdf`].
pub fn load(path: &std::path::Path) -> Result<Font, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("bdf"))
    {
        parse_bdf(&text)
    } else {
        parse(&text)
    }
}

impl Font {
    /// The glyph drawn for `c`.
    #[must_use]
    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.glyphs.get(&c).or_else(|| self.glyphs.get(&'?'))
    }

    /// How many glyphs it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    /// Whether it has none (never true for a font that was read).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }
}

/// Text laid out: its size and, row by row, which pixels are drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Laid {
    /// Width and height.
    pub size: (u32, u32),
    /// Row by row, true where drawn.
    pub bits: Vec<bool>,
}

impl Laid {
    /// Whether `(x, y)` is drawn.
    #[must_use]
    pub fn at(&self, x: u32, y: u32) -> bool {
        x < self.size.0 && y < self.size.1 && self.bits[(y * self.size.0 + x) as usize]
    }
}

/// Lays `text` out in `font`.
#[must_use]
pub fn lay_out(font: &Font, text: &str) -> Laid {
    let text = text.replace('\t', "    ").replace("\r\n", "\n");
    // Pen positions first, to know the size.
    let mut marks: Vec<(i32, i32, &Glyph)> = Vec::new();
    let (mut w, mut h) = (0i32, 0i32);
    for (row, line) in text.split('\n').enumerate() {
        let top = row as i32 * font.line as i32;
        let mut x = 0i32;
        for c in line.chars() {
            let Some(g) = font.glyph(c) else { continue };
            let (gx, gy) = (x + g.offset.0, top + g.offset.1);
            marks.push((gx, gy, g));
            w = w.max(gx + g.size.0 as i32).max(x + g.advance as i32);
            h = h.max(gy + g.size.1 as i32);
            x += g.advance as i32;
        }
        h = h.max(top + font.line.saturating_sub(1) as i32);
    }
    let (w, h) = (w.max(1) as u32, h.max(1) as u32);
    let mut bits = vec![false; (w * h) as usize];
    for (gx, gy, g) in marks {
        for y in 0..g.size.1 {
            for x in 0..g.size.0 {
                let (px, py) = (gx + x as i32, gy + y as i32);
                if g.bits[(y * g.size.0 + x) as usize] && px >= 0 && py >= 0 {
                    let (px, py) = (px as u32, py as u32);
                    if px < w && py < h {
                        bits[(py * w + px) as usize] = true;
                    }
                }
            }
        }
    }
    Laid { size: (w, h), bits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_font_has_every_printable_character() {
        let f = builtin();
        assert_eq!(f.name, "Studio 5x7");
        assert_eq!(f.len(), 95);
        for c in ' '..='~' {
            let g = f.glyph(c).unwrap();
            assert_eq!(g.size.1, 7, "{c}");
            assert_eq!(g.bits.len() as u32, g.size.0 * 7, "{c}");
        }
        // A character it lacks is drawn as its question mark.
        assert_eq!(f.glyph('é'), f.glyph('?'));
    }

    #[test]
    fn text_lays_out_left_to_right_and_down() {
        let f = builtin();
        let one = lay_out(&f, "H");
        assert_eq!(
            one.size,
            (6, 8),
            "5 wide plus a pixel of spacing; 7 high plus one"
        );
        assert!(one.at(0, 0) && one.at(4, 0) && !one.at(2, 0));
        let two = lay_out(&f, "HI\nH");
        assert_eq!(two.size.0, 6 + 4);
        assert_eq!(two.size.1, 9 + 8);
        assert!(two.at(0, 9), "the second line starts 9 rows down");
        let tab = lay_out(&f, "\tH");
        assert!(tab.at(4 * 4, 0), "a tab is four spaces of 4");
    }

    #[test]
    fn own_format_errors_name_the_line() {
        assert!(
            parse("height 2\nchar 65\n#.\n#")
                .unwrap_err()
                .contains("widths")
        );
        assert!(
            parse("char 65\n#")
                .unwrap_err()
                .contains("before the height")
        );
        assert!(parse("height x").unwrap_err().contains("line 1"));
        assert!(parse("height 1").unwrap_err().contains("no glyphs"));
        assert!(parse("height 1\nwhat 3").unwrap_err().contains("unknown"));
        let f = parse("name Tiny\nheight 2\nspacing 0\nchar 65\n##\n#.\n").unwrap();
        assert_eq!((f.name.as_str(), f.line), ("Tiny", 3));
        assert_eq!(lay_out(&f, "AA").size, (4, 2));
    }

    #[test]
    fn bdf_glyphs_sit_on_the_baseline() {
        // A 4 pixel ascent, 1 descent font with an A (3x4 above the baseline) and a
        // g (3x3, one row below the baseline).
        let bdf = "STARTFONT 2.1\nFONT test\nSIZE 5 75 75\nFONTBOUNDINGBOX 3 5 0 -1\n\
                   STARTPROPERTIES 3\nFAMILY_NAME \"Test\"\nFONT_ASCENT 4\nFONT_DESCENT 1\nENDPROPERTIES\n\
                   CHARS 2\n\
                   STARTCHAR A\nENCODING 65\nSWIDTH 600 0\nDWIDTH 4 0\nBBX 3 4 0 0\nBITMAP\n40\nA0\nE0\nA0\nENDCHAR\n\
                   STARTCHAR g\nENCODING 103\nSWIDTH 600 0\nDWIDTH 4 0\nBBX 3 3 0 -1\nBITMAP\nE0\n20\nE0\nENDCHAR\n\
                   ENDFONT\n";
        let f = parse_bdf(bdf).unwrap();
        assert_eq!((f.name.as_str(), f.len(), f.line), ("Test", 2, 6));
        let a = f.glyph('A').unwrap();
        assert_eq!((a.offset, a.advance), ((0, 0), 4));
        assert_eq!(a.bits[..3], [false, true, false]);
        assert_eq!(
            f.glyph('g').unwrap().offset,
            (0, 2),
            "one row under the baseline"
        );
        let t = lay_out(&f, "Ag");
        assert!(t.at(4, 4), "the g reaches below the A's last row");
        assert!(parse_bdf("not bdf").is_err());
        assert!(
            parse_bdf("STARTFONT 2.1\nENDFONT")
                .unwrap_err()
                .contains("no glyphs")
        );
    }
}
