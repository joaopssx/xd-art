//! Crash reports, kept on this computer.
//!
//! When the program panics, a short text file goes into a `crash` folder next to the
//! config file: the version, the system, the message, where in the code it happened,
//! and the stack. Nothing is sent anywhere. The next start mentions the report on the
//! welcome screen, with a way to show it and one to throw it away.
//!
//! Installing the hook only stores a function; the folder is not touched until a crash
//! or until the welcome screen looks for reports.

use std::path::{Path, PathBuf};

/// The folder reports go in.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("crash")))
}

/// The text of a report.
#[must_use]
pub fn report(message: &str, place: &str, stack: &str, secs: u64) -> String {
    format!(
        "xd-art {} crash report\n\
         time: {secs} (seconds since 1970)\n\
         system: {} {}\n\
         where: {place}\n\
         message: {message}\n\
         \n\
         stack:\n{stack}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Writes a report into `dir`, named by its time. Returns the file.
///
/// # Errors
///
/// The folder or the file could not be written.
pub fn write(dir: &Path, text: &str, secs: u64) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("crash-{secs}.txt"));
    std::fs::write(&file, text)?;
    Ok(file)
}

/// The reports in `dir`, newest first.
#[must_use]
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// Adds a hook that writes a report on a panic, then runs the hook that was there
/// before (which prints the message).
pub fn install() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let stack = std::backtrace::Backtrace::force_capture().to_string();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Some(d) = dir() {
            write(&d, &report(&message, &place, &stack, secs), secs).ok();
        }
        before(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_written_and_listed_newest_first() {
        let d = std::env::temp_dir().join(format!("xd-art-crash-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        let text = report("boom", "src/a.rs:3", "frame 0", 1000);
        assert!(text.contains("message: boom") && text.contains("where: src/a.rs:3"));
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        write(&d, &text, 1000).unwrap();
        write(&d, &text, 2000).unwrap();
        std::fs::write(d.join("other.txt"), "").unwrap();
        let found = list(&d);
        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("crash-2000.txt"));
        std::fs::remove_dir_all(&d).ok();
    }
}
