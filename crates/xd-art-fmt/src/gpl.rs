//! The GPL palette text format, read and written with everything it can hold: the
//! name, the column count, a name per color, and metadata.
//!
//! A file starts with the line `GIMP Palette` (the format's fixed header). Then come
//! optional `Name:` and `Columns:` lines, comments starting with `#`, blank lines, and
//! one color per line: red, green and blue from 0 to 255 separated by spaces or tabs,
//! then optionally the color's name. Metadata is kept in comments of the form
//! `# Author: ...` and `# Source: ...`, which other programs skip as comments and this
//! reader reads back. A line that is none of these is an error naming its number.

use std::fmt::Write as _;

/// The fixed first line.
pub const HEADER: &str = "GIMP Palette";

/// Who made a palette and where it came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// The author.
    pub author: Option<String>,
    /// Where it came from: a link, a book, a game.
    pub source: Option<String>,
}

/// A GPL file's contents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gpl {
    /// The palette's name, empty when not given.
    pub name: String,
    /// How many columns to show it in, 0 when not given.
    pub columns: u32,
    /// The colors and their names.
    pub colors: Vec<([u8; 3], Option<String>)>,
    /// Metadata.
    pub meta: Meta,
}

/// What is wrong with a GPL file, and on which line (from 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The line, from 1; 0 for the file as a whole.
    pub line: usize,
    /// What is wrong.
    pub what: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "palette file: {}", self.what)
        } else {
            write!(f, "palette file, line {}: {}", self.line, self.what)
        }
    }
}

impl std::error::Error for Error {}

impl From<Error> for crate::Error {
    fn from(e: Error) -> Self {
        Self::Format(e.to_string())
    }
}

/// Reads GPL text.
///
/// # Errors
///
/// The header is missing, a line is neither a color nor a comment nor a known field, a
/// channel is past 255, or there are no colors.
pub fn parse(text: &str) -> Result<Gpl, Error> {
    let fail = |line, what: &str| Error {
        line,
        what: what.to_owned(),
    };
    let mut lines = text.trim_start_matches('\u{feff}').lines().enumerate();
    let header = lines.by_ref().find(|(_, l)| !l.trim().is_empty());
    match header {
        Some((_, l)) if l.trim() == HEADER => {}
        Some((i, _)) => return Err(fail(i + 1, "the first line is not the palette header")),
        None => return Err(fail(0, "it is empty")),
    }
    let mut g = Gpl::default();
    for (i, raw) in lines {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(c) = line.strip_prefix('#') {
            let c = c.trim();
            if let Some(v) = c.strip_prefix("Author:") {
                g.meta.author = Some(v.trim().to_owned()).filter(|v| !v.is_empty());
            } else if let Some(v) = c.strip_prefix("Source:") {
                g.meta.source = Some(v.trim().to_owned()).filter(|v| !v.is_empty());
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Name:") {
            v.trim().clone_into(&mut g.name);
            continue;
        }
        if let Some(v) = line.strip_prefix("Columns:") {
            g.columns = v
                .trim()
                .parse()
                .map_err(|_| fail(n, "the column count is not a number"))?;
            continue;
        }
        let mut parts = line.split_whitespace();
        let mut rgb = [0u8; 3];
        for c in &mut rgb {
            let p = parts
                .next()
                .ok_or_else(|| fail(n, "a color needs red, green and blue"))?;
            let v: u32 = p
                .parse()
                .map_err(|_| fail(n, "not a color line, a comment or a field"))?;
            *c = u8::try_from(v).map_err(|_| fail(n, "a channel is past 255"))?;
        }
        let rest: Vec<&str> = parts.collect();
        let name = (!rest.is_empty()).then(|| rest.join(" "));
        g.colors.push((rgb, name));
    }
    if g.colors.is_empty() {
        return Err(fail(0, "it has no colors"));
    }
    Ok(g)
}

/// `g` as GPL text that [`parse`] reads back unchanged.
#[must_use]
pub fn write(g: &Gpl) -> String {
    let mut s = format!("{HEADER}\n");
    let one_line = |v: &str| v.replace(['\n', '\r'], " ");
    if !g.name.is_empty() {
        let _ = writeln!(s, "Name: {}", one_line(&g.name));
    }
    if g.columns > 0 {
        let _ = writeln!(s, "Columns: {}", g.columns);
    }
    if let Some(a) = &g.meta.author {
        let _ = writeln!(s, "# Author: {}", one_line(a));
    }
    if let Some(src) = &g.meta.source {
        let _ = writeln!(s, "# Source: {}", one_line(src));
    }
    s.push_str("#\n");
    for ([r, gr, b], name) in &g.colors {
        let _ = write!(s, "{r:3} {gr:3} {b:3}");
        match name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => {
                let _ = writeln!(s, "\t{}", one_line(n));
            }
            None => s.push('\n'),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Gpl {
        Gpl {
            name: "Dusk".into(),
            columns: 4,
            colors: vec![
                ([0, 0, 0], Some("ink".into())),
                ([255, 128, 7], None),
                ([1, 2, 3], Some("deep sea".into())),
            ],
            meta: Meta {
                author: Some("someone".into()),
                source: Some("a sketchbook".into()),
            },
        }
    }

    #[test]
    fn round_trips_everything() {
        let g = sample();
        assert_eq!(parse(&write(&g)).unwrap(), g);
        let bare = Gpl {
            colors: vec![([9, 9, 9], None)],
            ..Gpl::default()
        };
        assert_eq!(parse(&write(&bare)).unwrap(), bare);
    }

    #[test]
    fn tolerates_comments_blanks_and_tabs() {
        let text = "\u{feff}\nGIMP Palette\r\nName: x\r\n\r\n# just a note\n#Colors: 2\n10\t20\t30\tsky blue\n  1 2 3\n";
        let g = parse(text).unwrap();
        assert_eq!(g.name, "x");
        assert_eq!(
            g.colors,
            vec![([10, 20, 30], Some("sky blue".into())), ([1, 2, 3], None)]
        );
    }

    #[test]
    fn malformed_files_name_the_line() {
        assert_eq!(parse("").unwrap_err().line, 0);
        assert_eq!(parse("hello\n1 2 3").unwrap_err().line, 1);
        let e = parse("GIMP Palette\n1 2 3\n1 2 300\n").unwrap_err();
        assert_eq!((e.line, e.what.as_str()), (3, "a channel is past 255"));
        assert_eq!(parse("GIMP Palette\n1 2\n").unwrap_err().line, 2);
        assert_eq!(parse("GIMP Palette\nnonsense here\n").unwrap_err().line, 2);
        assert_eq!(
            parse("GIMP Palette\nColumns: lots\n1 1 1")
                .unwrap_err()
                .line,
            2
        );
        assert_eq!(
            parse("GIMP Palette\n# only a comment\n").unwrap_err().line,
            0
        );
        assert!(
            parse("GIMP Palette\n1 2 300\n")
                .unwrap_err()
                .to_string()
                .contains("line 2")
        );
    }
}
