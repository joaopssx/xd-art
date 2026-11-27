//! Extensions: a folder with an `extension.json` manifest and the files it lists.
//!
//! ```json
//! {
//!   "name": "retro-formats",
//!   "version": "1.0.0",
//!   "description": "PPM and C header files",
//!   "author": "someone",
//!   "formats": ["ppm.lua", "c-array.lua"],
//!   "palettes": ["night.gpl"],
//!   "scripts": ["tools/shadow.lua"]
//! }
//! ```
//!
//! `name` and `version` are required; `name` is lower case letters, digits and dashes
//! and is also the folder the extension is installed into. Every listed file is a path
//! inside the extension's folder: no absolute paths, no `..`. Installing copies the
//! manifest and the listed files, nothing else, into `<root>/<name>/`. A file named
//! `disabled` in that folder turns the extension off without removing it.
//!
//! Reading manifests runs no Lua; format scripts only run when a file needs them.

use std::path::{Component, Path, PathBuf};

use serde_json::Value as Json;

/// The manifest's file name.
pub const MANIFEST: &str = "extension.json";

/// The marker file that turns an installed extension off.
const DISABLED: &str = "disabled";

/// A manifest, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Lower case letters, digits and dashes.
    pub name: String,
    /// Free text, shown as is.
    pub version: String,
    /// One line about it, may be empty.
    pub description: String,
    /// Who made it, may be empty.
    pub author: String,
    /// Format scripts, relative to the folder.
    pub formats: Vec<PathBuf>,
    /// Palette files, relative to the folder.
    pub palettes: Vec<PathBuf>,
    /// Document scripts for the Scripts menu, relative to the folder.
    pub scripts: Vec<PathBuf>,
}

/// An extension found in the extensions folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Its manifest.
    pub manifest: Manifest,
    /// The folder it lives in.
    pub dir: PathBuf,
    /// Whether it is on.
    pub enabled: bool,
}

impl Installed {
    /// Its format scripts, as full paths.
    #[must_use]
    pub fn formats(&self) -> Vec<PathBuf> {
        self.manifest
            .formats
            .iter()
            .map(|f| self.dir.join(f))
            .collect()
    }

    /// Its palettes, as full paths.
    #[must_use]
    pub fn palettes(&self) -> Vec<PathBuf> {
        self.manifest
            .palettes
            .iter()
            .map(|f| self.dir.join(f))
            .collect()
    }

    /// Its document scripts, as full paths.
    #[must_use]
    pub fn scripts(&self) -> Vec<PathBuf> {
        self.manifest
            .scripts
            .iter()
            .map(|f| self.dir.join(f))
            .collect()
    }
}

fn text(j: &Json, key: &str, required: bool) -> Result<String, String> {
    match j.get(key) {
        Some(Json::String(s)) => Ok(s.clone()),
        None if !required => Ok(String::new()),
        None => Err(format!("the manifest has no \"{key}\"")),
        Some(_) => Err(format!("\"{key}\" must be text")),
    }
}

/// A listed file, refused when it could point outside the extension's folder.
fn inside(p: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(p);
    let ok = !p.is_empty()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if ok {
        Ok(path)
    } else {
        Err(format!("\"{p}\" is not a path inside the extension"))
    }
}

fn files(j: &Json, key: &str) -> Result<Vec<PathBuf>, String> {
    match j.get(key) {
        None => Ok(Vec::new()),
        Some(Json::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| format!("\"{key}\" must list file names"))
                    .and_then(inside)
            })
            .collect(),
        Some(_) => Err(format!("\"{key}\" must be a list")),
    }
}

/// Parses and checks a manifest.
///
/// # Errors
///
/// Not JSON, a missing name or version, a name with other characters, or a listed file
/// that is not inside the folder.
pub fn parse(json: &str) -> Result<Manifest, String> {
    let j: Json = serde_json::from_str(json).map_err(|e| format!("not a valid manifest: {e}"))?;
    if !j.is_object() {
        return Err("not a valid manifest: expected an object".into());
    }
    let name = text(&j, "name", true)?;
    let good = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !good {
        return Err(format!(
            "the name \"{name}\" may only have lower case letters, digits and dashes"
        ));
    }
    Ok(Manifest {
        name,
        version: text(&j, "version", true)?,
        description: text(&j, "description", false)?,
        author: text(&j, "author", false)?,
        formats: files(&j, "formats")?,
        palettes: files(&j, "palettes")?,
        scripts: files(&j, "scripts")?,
    })
}

/// Reads the manifest in `dir` and checks every listed file exists.
///
/// # Errors
///
/// See [`parse`]; also a missing manifest or listed file.
pub fn read(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let json = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let m = parse(&json).map_err(|e| format!("{}: {e}", path.display()))?;
    for f in m.formats.iter().chain(&m.palettes).chain(&m.scripts) {
        if !dir.join(f).is_file() {
            return Err(format!("{}: {} is missing", path.display(), f.display()));
        }
    }
    Ok(m)
}

/// The extensions installed in `root`, sorted by name, and the messages of folders
/// whose manifest is broken.
#[must_use]
pub fn list(root: &Path) -> (Vec<Installed>, Vec<String>) {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.join(MANIFEST).is_file())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    let (mut found, mut errors) = (Vec::new(), Vec::new());
    for dir in dirs {
        match read(&dir) {
            Ok(manifest) => found.push(Installed {
                enabled: !dir.join(DISABLED).exists(),
                manifest,
                dir,
            }),
            Err(e) => errors.push(e),
        }
    }
    found.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    (found, errors)
}

/// Installs the extension whose manifest is `manifest` (a path to `extension.json`)
/// into `root`, replacing an installed one of the same name. Returns what was
/// installed.
///
/// # Errors
///
/// The manifest or a listed file is bad or missing, or copying fails. A failed install
/// leaves the one already installed as it was.
pub fn install(manifest: &Path, root: &Path) -> Result<Installed, String> {
    let src = manifest
        .parent()
        .ok_or_else(|| "the manifest has no folder".to_string())?;
    let m = read(src)?;
    let dest = root.join(&m.name);
    // Copy into a fresh folder first, then swap it in.
    let part = root.join(format!(".{}.part", m.name));
    let io = |e: std::io::Error| format!("could not install {}: {e}", m.name);
    std::fs::remove_dir_all(&part).ok();
    std::fs::create_dir_all(&part).map_err(io)?;
    let copy = || -> std::io::Result<()> {
        std::fs::copy(src.join(MANIFEST), part.join(MANIFEST))?;
        for f in m.formats.iter().chain(&m.palettes).chain(&m.scripts) {
            let to = part.join(f);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::copy(src.join(f), to)?;
        }
        Ok(())
    };
    if let Err(e) = copy() {
        std::fs::remove_dir_all(&part).ok();
        return Err(io(e));
    }
    let was_off = dest.join(DISABLED).exists();
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(io)?;
    }
    std::fs::rename(&part, &dest).map_err(io)?;
    if was_off {
        set_enabled(&dest, false).map_err(io)?;
    }
    Ok(Installed {
        manifest: m,
        enabled: !was_off,
        dir: dest,
    })
}

/// Turns an installed extension on or off.
///
/// # Errors
///
/// The marker file cannot be written or removed.
pub fn set_enabled(dir: &Path, on: bool) -> std::io::Result<()> {
    let marker = dir.join(DISABLED);
    if on {
        match std::fs::remove_file(marker) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::write(marker, b"")
    }
}

/// Removes an installed extension. Refuses a folder without a manifest, so a wrong
/// path cannot delete something else.
///
/// # Errors
///
/// No manifest in `dir`, or it cannot be deleted.
pub fn remove(dir: &Path) -> std::io::Result<()> {
    if !dir.join(MANIFEST).is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not an extension folder",
        ));
    }
    std::fs::remove_dir_all(dir)
}

/// The document scripts of every enabled extension in `root`, with the extension's
/// name.
#[must_use]
pub fn document_scripts(root: &Path) -> Vec<(String, PathBuf)> {
    list(root)
        .0
        .iter()
        .filter(|e| e.enabled)
        .flat_map(|e| {
            e.scripts()
                .into_iter()
                .map(|p| (e.manifest.name.clone(), p))
        })
        .collect()
}

/// The format scripts of every enabled extension in `root`.
#[must_use]
pub fn format_scripts(root: &Path) -> Vec<PathBuf> {
    list(root)
        .0
        .iter()
        .filter(|e| e.enabled)
        .flat_map(Installed::formats)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xd-art-ext-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn manifests_are_checked() {
        let m = parse(r#"{"name":"a-1","version":"2","formats":["f/x.lua"]}"#).unwrap();
        assert_eq!(m.formats, vec![PathBuf::from("f/x.lua")]);
        assert!(m.description.is_empty());
        for bad in [
            "[]",
            "{",
            r#"{"version":"1"}"#,
            r#"{"name":"A b","version":"1"}"#,
            r#"{"name":"a"}"#,
            r#"{"name":"a","version":"1","formats":["../x.lua"]}"#,
            r#"{"name":"a","version":"1","formats":["/etc/x.lua"]}"#,
            r#"{"name":"a","version":"1","palettes":"x.gpl"}"#,
            r#"{"name":"a","version":1}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn install_toggle_and_remove() {
        let src = temp("src");
        let root = temp("root");
        std::fs::write(
            src.join(MANIFEST),
            r#"{"name":"demo","version":"1","formats":["a.lua"],"palettes":["p/b.gpl"]}"#,
        )
        .unwrap();
        std::fs::write(src.join("a.lua"), "-- a").unwrap();
        std::fs::create_dir_all(src.join("p")).unwrap();
        std::fs::write(src.join("p/b.gpl"), "GIMP Palette").unwrap();
        std::fs::write(src.join("secret.txt"), "not listed").unwrap();
        let e = install(&src.join(MANIFEST), &root).unwrap();
        assert!(e.enabled);
        assert!(e.dir.join("p/b.gpl").is_file());
        assert!(
            !e.dir.join("secret.txt").exists(),
            "only listed files are copied"
        );
        assert_eq!(format_scripts(&root), vec![root.join("demo/a.lua")]);
        set_enabled(&e.dir, false).unwrap();
        assert!(format_scripts(&root).is_empty());
        // Reinstalling keeps it off.
        assert!(!install(&src.join(MANIFEST), &root).unwrap().enabled);
        set_enabled(&e.dir, true).unwrap();
        set_enabled(&e.dir, true).unwrap();
        assert_eq!(list(&root).0.len(), 1);
        assert!(remove(&root).is_err(), "the root is not an extension");
        remove(&e.dir).unwrap();
        assert!(list(&root).0.is_empty());
        std::fs::remove_dir_all(&src).ok();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_missing_file_stops_the_install() {
        let src = temp("missing");
        let root = temp("missing-root");
        std::fs::write(
            src.join(MANIFEST),
            r#"{"name":"m","version":"1","formats":["gone.lua"]}"#,
        )
        .unwrap();
        let e = install(&src.join(MANIFEST), &root).unwrap_err();
        assert!(e.contains("gone.lua is missing"), "{e}");
        assert!(list(&root).0.is_empty());
        std::fs::remove_dir_all(&src).ok();
        std::fs::remove_dir_all(&root).ok();
    }
}
