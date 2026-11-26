//! Themes of one's own: text files in the `themes` folder next to the settings
//! (`xd_art_ui::usertheme` reads them). The folder is only listed when the theme
//! choice is pressed; at startup only the file chosen last is read, if any.

use std::path::PathBuf;

use xd_art_ui::theme::{Theme, set_ui_family};
use xd_art_ui::usertheme::{UserTheme, parse};

/// The folder of theme files.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().map(|p| p.with_file_name("themes"))
}

/// The theme files there, by file name without `.txt`, sorted.
#[must_use]
pub fn list() -> Vec<String> {
    let Some(d) = dir() else {
        return Vec::new();
    };
    let mut names: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")))
                .then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .flatten()
        })
        .collect();
    names.sort();
    names
}

/// Puts `t` in use: its colors, and its font when it names one, loading its font file
/// first. Returns a warning when the font could not be used; the colors are in use
/// either way.
pub fn apply(t: &UserTheme, cx: &mut gpui::App) -> Option<String> {
    Theme::set_custom(t.from, t.colors, cx);
    let mut warning = None;
    if let Some(file) = &t.font_file {
        match std::fs::read(file) {
            Ok(bytes) => {
                if let Err(e) = cx.text_system().add_fonts(vec![bytes.into()]) {
                    warning = Some(format!("{file}: {e}"));
                }
            }
            Err(e) => warning = Some(format!("{file}: {e}")),
        }
    }
    if let Some(f) = &t.font
        && !cx.text_system().all_font_names().iter().any(|n| n == f)
    {
        warning.get_or_insert_with(|| format!("no font called {f}; the interface keeps its own"));
        set_ui_family(None);
    } else {
        set_ui_family(t.font.as_deref());
    }
    warning
}

/// The theme in file `name`.
///
/// # Errors
///
/// The file cannot be read, is not a theme, or is too light or hard to read; the
/// message says why.
pub fn load(name: &str) -> Result<UserTheme, String> {
    let path = dir()
        .ok_or("no settings folder")?
        .join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let t = parse(&text).map_err(|e| format!("{name}: {e}"))?;
    xd_art_ui::usertheme::check(&t).map_err(|e| format!("{name}: {e}"))?;
    Ok(t)
}
