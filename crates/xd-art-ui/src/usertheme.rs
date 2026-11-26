//! Themes of one's own, read from a small text file.
//!
//! One setting per line, `key = value`; blank lines and lines starting with `#` are
//! skipped:
//!
//! ```text
//! # A warm dark theme.
//! name = Ember
//! from = darker
//! base = #141012
//! accent = #e8834a
//! ```
//!
//! `from` names the built-in theme (`dark`, `darker`, `midnight` or `plum`) that gives
//! every color the file leaves out. The colors are `base`, `panel`, `elevated`,
//! `border`, `text`, `muted`, `accent`, `danger`, `success`, `canvas`, `checker-light`,
//! `checker-dark`, `grid`, `selection`, `active-layer` and `guide`, each `#rrggbb`.
//! `font` names a font family for the interface, and `font-file` a font file to load
//! first, for a family that is not installed. Both are optional; a family that cannot
//! be found falls back to the platform's interface font.

use gpui::{Rgba, rgb};

use crate::theme::{Palette, Variant};

/// A theme read from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct UserTheme {
    /// Its name, from `name`, or empty.
    pub name: String,
    /// The built-in theme it starts from.
    pub from: Variant,
    /// Its colors.
    pub colors: Palette,
    /// The interface font family it asks for, if any.
    pub font: Option<String>,
    /// A font file to load before using `font`, if any.
    pub font_file: Option<String>,
}

fn color(v: &str) -> Option<Rgba> {
    let h = v.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(rgb)
}

fn variant(v: &str) -> Option<Variant> {
    Variant::ALL
        .into_iter()
        .find(|x| x.name().eq_ignore_ascii_case(v.trim()))
}

/// The theme in `text`.
///
/// # Errors
///
/// A line that is not `key = value`, a key not listed above, a color that is not
/// `#rrggbb`, or a `from` that names no built-in theme; the message says which line.
pub fn parse(text: &str) -> Result<UserTheme, String> {
    let mut lines = Vec::new();
    let mut from = Variant::Dark;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: not key = value", n + 1))?;
        let (k, v) = (k.trim(), v.trim());
        if k == "from" {
            from = variant(v).ok_or_else(|| format!("line {}: no built-in theme {v}", n + 1))?;
        } else {
            lines.push((n + 1, k.to_owned(), v.to_owned()));
        }
    }
    let mut t = UserTheme {
        name: String::new(),
        from,
        colors: from.palette(),
        font: None,
        font_file: None,
    };
    for (n, k, v) in lines {
        if k == "name" {
            t.name = v;
            continue;
        }
        if k == "font" {
            t.font = (!v.is_empty()).then_some(v);
            continue;
        }
        if k == "font-file" {
            t.font_file = (!v.is_empty()).then_some(v);
            continue;
        }
        let c = color(&v).ok_or_else(|| format!("line {n}: {v} is not #rrggbb"))?;
        let p = &mut t.colors;
        let slot = match k.as_str() {
            "base" => &mut p.base,
            "panel" => &mut p.panel,
            "elevated" => &mut p.elevated,
            "border" => &mut p.border,
            "text" => &mut p.text,
            "muted" => &mut p.muted,
            "accent" => &mut p.accent,
            "danger" => &mut p.danger,
            "success" => &mut p.success,
            "canvas" => &mut p.canvas,
            "checker-light" => &mut p.checker[0],
            "checker-dark" => &mut p.checker[1],
            "grid" => &mut p.grid,
            "selection" => &mut p.selection,
            "active-layer" => &mut p.active_layer,
            "guide" => &mut p.guide,
            _ => return Err(format!("line {n}: no setting called {k}")),
        };
        *slot = c;
    }
    Ok(t)
}

/// Darkest background a theme may have: the relative luminance (WCAG) of `base`,
/// `panel` and `elevated` may not pass this.
pub const MAX_SURFACE: f32 = 0.08;

/// Whether `t` is dark and readable: its surfaces at most [`MAX_SURFACE`], text on the
/// background at least 7:1, text on panels at least 4.5:1, muted text on panels at
/// least 3:1.
///
/// # Errors
///
/// The first thing that fails, in words.
pub fn check(t: &UserTheme) -> Result<(), String> {
    use crate::theme::{contrast, luminance};
    let c = &t.colors;
    for (name, v) in [
        ("base", c.base),
        ("panel", c.panel),
        ("elevated", c.elevated),
    ] {
        if luminance(v) > MAX_SURFACE {
            return Err(format!("{name} is too light: xd-art keeps to dark themes"));
        }
    }
    for (what, a, b, min) in [
        ("text on base", c.text, c.base, 7.0),
        ("text on panel", c.text, c.panel, 4.5),
        ("muted on panel", c.muted, c.panel, 3.0),
    ] {
        let r = contrast(a, b);
        if r < min {
            return Err(format!(
                "{what} has a contrast of {r:.1}, at least {min} is needed"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_takes_what_it_leaves_out_from_its_base() {
        let t =
            parse("# mine\nname = Ember\nfrom = Plum\nbase = #141012\naccent=#E8834A\n").unwrap();
        assert_eq!(t.name, "Ember");
        assert_eq!(t.from, Variant::Plum);
        assert_eq!(t.colors.base, rgb(0x14_1012));
        assert_eq!(t.colors.accent, rgb(0xe8_834a));
        assert_eq!(t.colors.panel, Variant::Plum.palette().panel);
        assert_eq!(t.font, None);
        let f = parse("font = Fira Sans").unwrap();
        assert_eq!(f.font.as_deref(), Some("Fira Sans"));
        assert_eq!(f.colors, Variant::Dark.palette());
    }

    #[test]
    fn mistakes_name_their_line() {
        assert_eq!(
            parse("\nbase #000000").unwrap_err(),
            "line 2: not key = value"
        );
        assert!(parse("base = #00000").unwrap_err().contains("line 1"));
        assert!(parse("base = 000000").is_err());
        assert!(parse("from = sepia").unwrap_err().contains("sepia"));
        assert!(parse("shine = #ffffff").unwrap_err().contains("shine"));
    }

    #[test]
    fn the_example_theme_reads_and_passes() {
        let t = parse(include_str!("../../../examples/themes/ember.txt")).unwrap();
        assert_eq!(t.name, "Ember");
        assert_eq!(check(&t), Ok(()));
    }

    #[test]
    fn light_or_hard_to_read_themes_are_refused() {
        for v in Variant::ALL {
            let t = parse(&format!("from = {}", v.name())).unwrap();
            assert_eq!(check(&t), Ok(()), "{v:?}");
        }
        let light = parse("base = #f4f4f4\npanel = #eeeeee\ntext = #111111").unwrap();
        assert!(check(&light).unwrap_err().contains("too light"));
        let dim = parse("text = #3a3a3a").unwrap();
        assert!(check(&dim).unwrap_err().contains("contrast"));
        let muted = parse("muted = #202020").unwrap();
        assert!(check(&muted).unwrap_err().contains("muted"));
    }
}
