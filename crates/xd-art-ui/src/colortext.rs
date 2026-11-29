//! Colors written as text: what a color field takes when typed or pasted.
//!
//! - hexadecimal, with or without `#`: `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA`;
//! - `rgb(r, g, b)` and `rgba(r, g, b, a)`, each channel 0 to 255 or a percentage;
//! - `hsl(h, s%, l%)` and `hsla(h, s%, l%, a)`, the hue in degrees.
//!
//! Alpha is 0 to 1 or a percentage. Commas, spaces and a `/` before alpha all
//! separate values, so the forms web pages use paste as they are.
//!
//! ```
//! use xd_art_ui::colortext::parse;
//!
//! assert_eq!(parse("#f80"), Ok([255, 136, 0, 255]));
//! assert_eq!(parse("rgb(10 20 30 / 50%)"), Ok([10, 20, 30, 128]));
//! assert_eq!(parse("hsl(120, 100%, 50%)"), Ok([0, 255, 0, 255]));
//! ```

use xd_art_text::mark;

/// Why some text is not a color, in English and marked for translation.
pub type Error = &'static str;

/// The color in `text`, as RGBA bytes.
///
/// # Errors
///
/// A short reason when the text is none of the forms above.
pub fn parse(text: &str) -> Result<[u8; 4], Error> {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Err(mark("no color given"));
    }
    if let Some((name, rest)) = t.split_once('(') {
        let inner = rest
            .strip_suffix(')')
            .ok_or(mark("a closing parenthesis is missing"))?;
        let parts: Vec<&str> = inner
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        return match name.trim() {
            "rgb" | "rgba" => rgb(&parts),
            "hsl" | "hsla" => hsl(&parts),
            _ => Err(mark("only rgb() and hsl() are understood")),
        };
    }
    hex(t.trim_start_matches('#'))
}

fn hex(t: &str) -> Result<[u8; 4], Error> {
    let digits: Vec<u8> = t
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()
        .ok_or(mark("not a hex digit"))?;
    let pair = |i: usize| digits[i] * 16 + digits[i + 1];
    match digits.len() {
        3 => Ok([digits[0] * 17, digits[1] * 17, digits[2] * 17, 255]),
        4 => Ok([
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
            digits[3] * 17,
        ]),
        6 => Ok([pair(0), pair(2), pair(4), 255]),
        8 => Ok([pair(0), pair(2), pair(4), pair(6)]),
        _ => Err(mark("hex colors have 3, 4, 6 or 8 digits")),
    }
}

/// A number, or a percentage of `full`.
fn number(p: &str, full: f32) -> Result<f32, Error> {
    let (v, percent) = match p.strip_suffix('%') {
        Some(v) => (v, true),
        None => (p, false),
    };
    let v: f32 = v.parse().map_err(|_| mark("not a number"))?;
    if !v.is_finite() {
        return Err(mark("not a number"));
    }
    Ok(if percent { v / 100.0 * full } else { v })
}

fn byte(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn alpha(parts: &[&str]) -> Result<u8, Error> {
    match parts.get(3) {
        None => Ok(255),
        Some(p) => Ok(byte(number(p, 1.0)? * 255.0)),
    }
}

fn rgb(parts: &[&str]) -> Result<[u8; 4], Error> {
    if !(3..=4).contains(&parts.len()) {
        return Err(mark("rgb() takes three values and an optional alpha"));
    }
    let c = |i: usize| number(parts[i], 255.0).map(byte);
    Ok([c(0)?, c(1)?, c(2)?, alpha(parts)?])
}

fn hsl(parts: &[&str]) -> Result<[u8; 4], Error> {
    if !(3..=4).contains(&parts.len()) {
        return Err(mark("hsl() takes three values and an optional alpha"));
    }
    let h = number(parts[0].trim_end_matches("deg"), 360.0)? / 360.0;
    // Bare numbers for saturation and lightness are read as percentages, as most
    // programs write them.
    let pc = |p: &str| -> Result<f32, Error> {
        let v = number(p.trim_end_matches('%'), 1.0)?;
        Ok((v / 100.0).clamp(0.0, 1.0))
    };
    let [r, g, b] = xd_art_core::hsl::from_hsl([h.rem_euclid(1.0), pc(parts[1])?, pc(parts[2])?]);
    Ok([r, g, b, alpha(parts)?])
}

/// `#rrggbb`, or `#rrggbbaa` when not opaque.
#[must_use]
pub fn hex_of(c: [u8; 4]) -> String {
    if c[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_takes_every_length_with_or_without_the_sign() {
        assert_eq!(parse("abc"), Ok([0xaa, 0xbb, 0xcc, 255]));
        assert_eq!(parse("#ABCD"), Ok([0xaa, 0xbb, 0xcc, 0xdd]));
        assert_eq!(parse(" #102030 "), Ok([0x10, 0x20, 0x30, 255]));
        assert_eq!(parse("10203040"), Ok([0x10, 0x20, 0x30, 0x40]));
        assert!(parse("#12345").is_err());
        assert!(parse("#zz0000").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn rgb_takes_numbers_percentages_and_alpha() {
        assert_eq!(parse("rgb(255, 0, 10)"), Ok([255, 0, 10, 255]));
        assert_eq!(parse("rgba(255,0,10,0.5)"), Ok([255, 0, 10, 128]));
        assert_eq!(parse("RGB(100% 50% 0%)"), Ok([255, 128, 0, 255]));
        assert_eq!(
            parse("rgb(300, -4, 0)"),
            Ok([255, 0, 0, 255]),
            "brought into range"
        );
        assert!(parse("rgb(1, 2)").is_err());
        assert!(parse("rgb(1, 2, 3").is_err());
        assert!(parse("cmyk(1, 2, 3, 4)").is_err());
    }

    #[test]
    fn hsl_takes_degrees_and_percentages() {
        assert_eq!(parse("hsl(0, 100%, 50%)"), Ok([255, 0, 0, 255]));
        assert_eq!(parse("hsl(240deg 100% 50% / 0.25)"), Ok([0, 0, 255, 64]));
        assert_eq!(parse("hsla(-120, 100, 50, 1)"), Ok([0, 0, 255, 255]));
        assert_eq!(parse("hsl(0, 0%, 100%)"), Ok([255, 255, 255, 255]));
    }

    #[test]
    fn hex_of_writes_alpha_only_when_needed() {
        assert_eq!(hex_of([1, 2, 3, 255]), "#010203");
        assert_eq!(hex_of([1, 2, 3, 4]), "#01020304");
        assert_eq!(parse(&hex_of([9, 8, 7, 6])), Ok([9, 8, 7, 6]));
    }
}
