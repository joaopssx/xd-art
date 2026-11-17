//! Writing files without ever leaving a half written one behind.
//!
//! Every file xd-art writes goes to a temporary file in the same folder first and is
//! renamed over the target only once it is complete and flushed. A crash, a full disk
//! or a missing permission in the middle leaves the old file as it was. Renaming within
//! one folder is atomic on the systems xd-art runs on; across folders it would not be,
//! which is why the temporary file sits next to the target.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The temporary name used while writing `path`.
fn temp_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.{}.part", std::process::id()))
}

/// Writes `bytes` to `path` through a temporary file and a rename.
///
/// ```
/// let dir = std::env::temp_dir().join("xd-art-file-doc");
/// std::fs::create_dir_all(&dir)?;
/// let path = dir.join("a.txt");
/// xd_art_fmt::file::write(&path, b"one")?;
/// xd_art_fmt::file::write(&path, b"two")?;
/// assert_eq!(std::fs::read(&path)?, b"two");
/// # std::fs::remove_dir_all(&dir).ok();
/// # Ok::<(), std::io::Error>(())
/// ```
///
/// # Errors
///
/// The folder does not exist, the file cannot be created or replaced, or the disk is
/// full. The target is untouched and no temporary file is left in any of these cases.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_for(path);
    let done = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if done.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xd-art-file-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn leftovers(d: &Path) -> Vec<String> {
        std::fs::read_dir(d)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("part"))
            })
            .collect()
    }

    #[test]
    fn replaces_the_whole_file() {
        let d = dir("replace");
        let p = d.join("x.bin");
        write(&p, &[1; 100]).unwrap();
        write(&p, &[2; 3]).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), vec![2; 3]);
        assert!(leftovers(&d).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_missing_folder_is_an_error_and_leaves_nothing() {
        let d = dir("missing");
        let p = d.join("no-such-folder").join("x.bin");
        assert!(write(&p, b"x").is_err());
        assert!(!p.exists());
        assert!(leftovers(&d).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_failed_rename_keeps_the_target_and_cleans_up() {
        // A folder where the file should go: the rename fails after the data is written.
        let d = dir("blocked");
        let p = d.join("taken");
        std::fs::create_dir_all(p.join("inside")).unwrap();
        assert!(write(&p, b"data").is_err());
        assert!(p.join("inside").is_dir(), "the folder is untouched");
        assert!(leftovers(&d).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }
}
