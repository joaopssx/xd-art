//! Palette manifests: a palette listed as text, one row per color with its index, hex
//! value, name and how many pixels of a document use it, in Markdown, CSV or JSON.
//!
//! ```
//! use xd_art_core::manifest::{Format, Row, render, uses};
//!
//! let colors = [[0, 0, 0, 255], [255, 255, 255, 255]];
//! let counts = uses(&colors, [[0, 0, 0, 255], [0, 0, 0, 255]].into_iter());
//! let rows = Row::list(&colors, &[Some("ink".into()), None], &counts);
//! let csv = render(&rows, "two", Format::Csv);
//! assert_eq!(csv.lines().nth(1), Some("0,#000000ff,ink,2"));
//! ```

use std::collections::HashMap;
use std::fmt::Write as _;

/// One color of a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its index in the palette.
    pub index: usize,
    /// The color.
    pub rgba: [u8; 4],
    /// Its name, if it has one.
    pub name: Option<String>,
    /// How many pixels use it.
    pub uses: u64,
}

impl Row {
    /// Rows for `colors`, with `names` and `uses` by index (missing ones read as none
    /// and 0).
    #[must_use]
    pub fn list(colors: &[[u8; 4]], names: &[Option<String>], uses: &[u64]) -> Vec<Self> {
        colors
            .iter()
            .enumerate()
            .map(|(index, &rgba)| Self {
                index,
                rgba,
                name: names.get(index).cloned().flatten(),
                uses: uses.get(index).copied().unwrap_or(0),
            })
            .collect()
    }

    /// `#rrggbbaa`.
    #[must_use]
    pub fn hex(&self) -> String {
        let [r, g, b, a] = self.rgba;
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// How many of `pixels` are each of `colors` exactly; a color listed twice counts on
/// its first place.
#[must_use]
pub fn uses(colors: &[[u8; 4]], pixels: impl Iterator<Item = [u8; 4]>) -> Vec<u64> {
    let mut at: HashMap<[u8; 4], usize> = HashMap::new();
    for (i, &c) in colors.iter().enumerate() {
        at.entry(c).or_insert(i);
    }
    let mut out = vec![0; colors.len()];
    for p in pixels {
        if let Some(&i) = at.get(&p) {
            out[i] += 1;
        }
    }
    out
}

/// A manifest's text format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// A Markdown table under a heading.
    Markdown,
    /// Comma separated, with a header row.
    Csv,
    /// A JSON object with the name and a list of colors.
    Json,
}

impl Format {
    /// The usual file extension.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The manifest of `rows` for a palette called `title`.
#[must_use]
pub fn render(rows: &[Row], title: &str, format: Format) -> String {
    let mut s = String::new();
    match format {
        Format::Markdown => {
            let cell = |v: &str| v.replace('|', "\\|").replace(['\n', '\r'], " ");
            let _ = writeln!(
                s,
                "# {}\n",
                cell(if title.is_empty() { "Palette" } else { title })
            );
            s.push_str("| index | color | name | pixels |\n|---:|---|---|---:|\n");
            for r in rows {
                let _ = writeln!(
                    s,
                    "| {} | `{}` | {} | {} |",
                    r.index,
                    r.hex(),
                    cell(r.name.as_deref().unwrap_or("")),
                    r.uses
                );
            }
        }
        Format::Csv => {
            s.push_str("index,color,name,pixels\n");
            for r in rows {
                let _ = writeln!(
                    s,
                    "{},{},{},{}",
                    r.index,
                    r.hex(),
                    csv_field(r.name.as_deref().unwrap_or("")),
                    r.uses
                );
            }
        }
        Format::Json => {
            let _ = write!(
                s,
                "{{\n  \"name\": {},\n  \"colors\": [",
                json_string(title)
            );
            for (i, r) in rows.iter().enumerate() {
                let name = r
                    .name
                    .as_deref()
                    .map_or_else(|| "null".to_owned(), json_string);
                let _ = write!(
                    s,
                    "{}\n    {{ \"index\": {}, \"color\": \"{}\", \"name\": {name}, \"pixels\": {} }}",
                    if i == 0 { "" } else { "," },
                    r.index,
                    r.hex(),
                    r.uses
                );
            }
            s.push_str(if rows.is_empty() {
                "]\n}\n"
            } else {
                "\n  ]\n}\n"
            });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        let colors = [[255, 0, 0, 255], [0, 0, 0, 0], [255, 0, 0, 255]];
        let px = [
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 0, 0],
            [9, 9, 9, 255],
        ];
        Row::list(
            &colors,
            &[Some("red, \"hot\" | bright".into())],
            &uses(&colors, px.into_iter()),
        )
    }

    #[test]
    fn counts_go_to_the_first_place_of_a_color() {
        let r = rows();
        assert_eq!(r.iter().map(|r| r.uses).collect::<Vec<_>>(), vec![2, 1, 0]);
        assert_eq!(r[0].hex(), "#ff0000ff");
    }

    #[test]
    fn each_format_escapes_names() {
        let r = rows();
        let csv = render(&r, "p", Format::Csv);
        assert_eq!(
            csv.lines().nth(1),
            Some("0,#ff0000ff,\"red, \"\"hot\"\" | bright\",2")
        );
        assert_eq!(csv.lines().count(), 4);
        let md = render(&r, "p", Format::Markdown);
        assert!(md.contains("| 0 | `#ff0000ff` | red, \"hot\" \\| bright | 2 |"));
        let json = render(&r, "p\"q", Format::Json);
        assert!(json.contains("\"name\": \"p\\\"q\""));
        assert!(json.contains("\"name\": \"red, \\\"hot\\\" | bright\""));
        assert!(json.contains("\"name\": null"));
        assert_eq!(
            render(&[], "", Format::Json),
            "{\n  \"name\": \"\",\n  \"colors\": []\n}\n"
        );
    }
}
