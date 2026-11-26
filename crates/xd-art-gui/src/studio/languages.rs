//! Languages from files: text files in the `languages` folder next to the settings,
//! read by `xd_art_text::parse`. The folder is only listed when the language choice is
//! pressed; at startup only the file chosen last is read.

use std::path::PathBuf;

/// The folder of language files.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().map(|p| p.with_file_name("languages"))
}

/// The language files there, by file name without `.txt`, sorted.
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

/// Reads language file `name` and puts it in use.
///
/// # Errors
///
/// The file cannot be read or is not a language file.
pub fn use_file(name: &str) -> Result<(), String> {
    let path = dir()
        .ok_or("no settings folder")?
        .join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let f = xd_art_text::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    xd_art_text::set_file(Some(f));
    Ok(())
}
