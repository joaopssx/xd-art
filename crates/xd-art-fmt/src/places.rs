//! Where xd-art keeps its files on each system.
//!
//! | | settings | backups and crash reports |
//! |---|---|---|
//! | Windows | `%APPDATA%\xd-art` | `%LOCALAPPDATA%\xd-art` (`%APPDATA%` without it) |
//! | macOS | `~/Library/Application Support/xd-art` | the same |
//! | Linux and others | `$XDG_CONFIG_HOME/xd-art`, else `~/.config/xd-art` | `$XDG_STATE_HOME/xd-art`, else `~/.local/state/xd-art` |
//!
//! Settings roam with a Windows profile; backups are large and belong to the machine,
//! so they do not. As the XDG base directory rules say, an `XDG_*` variable that is
//! empty or not an absolute path is ignored. The functions take the system and a way
//! to read the environment, so every system's rules can be tested anywhere.

use std::ffi::OsString;
use std::path::PathBuf;

/// A family of systems with the same rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    /// Windows.
    Windows,
    /// macOS.
    Mac,
    /// Linux and the other Unix systems.
    Unix,
}

impl Os {
    /// The system this was built for.
    #[must_use]
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Unix
        }
    }
}

/// The path in variable `name`, when it is set and not empty.
fn var(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// An XDG variable: only an absolute path counts, as the base directory rules say. A
/// Unix absolute path starts with `/`.
fn xdg(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    var(env, name).filter(|p| p.to_string_lossy().starts_with('/'))
}

/// `$HOME` joined with `rest`.
fn home(env: &dyn Fn(&str) -> Option<OsString>, rest: &str) -> Option<PathBuf> {
    env("HOME")
        .filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(rest))
}

/// The folder of xd-art's settings.
#[must_use]
pub fn config_dir(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = match os {
        Os::Windows => var(env, "APPDATA"),
        Os::Mac => home(env, "Library/Application Support"),
        Os::Unix => xdg(env, "XDG_CONFIG_HOME").or_else(|| home(env, ".config")),
    }?;
    Some(base.join("xd-art"))
}

/// The folder backups and crash reports go under.
#[must_use]
pub fn data_dir(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = match os {
        Os::Windows => var(env, "LOCALAPPDATA").or_else(|| var(env, "APPDATA")),
        Os::Mac => home(env, "Library/Application Support"),
        Os::Unix => xdg(env, "XDG_STATE_HOME").or_else(|| home(env, ".local/state")),
    }?;
    Some(base.join("xd-art"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn each_system_has_its_folders() {
        let win = env(&[
            ("APPDATA", "C:\\Users\\a\\AppData\\Roaming"),
            ("LOCALAPPDATA", "C:\\Users\\a\\AppData\\Local"),
        ]);
        let roaming = PathBuf::from("C:\\Users\\a\\AppData\\Roaming").join("xd-art");
        let local = PathBuf::from("C:\\Users\\a\\AppData\\Local").join("xd-art");
        assert_eq!(config_dir(Os::Windows, &win), Some(roaming.clone()));
        assert_eq!(data_dir(Os::Windows, &win), Some(local));
        let roaming_only = env(&[("APPDATA", "C:\\Users\\a\\AppData\\Roaming")]);
        assert_eq!(
            data_dir(Os::Windows, &roaming_only),
            Some(roaming),
            "no LOCALAPPDATA"
        );
        let mac = env(&[("HOME", "/Users/a")]);
        assert_eq!(
            config_dir(Os::Mac, &mac),
            Some(PathBuf::from("/Users/a/Library/Application Support").join("xd-art"))
        );
        assert_eq!(config_dir(Os::Mac, &mac), data_dir(Os::Mac, &mac));
    }

    #[test]
    fn xdg_variables_must_be_absolute_paths() {
        let set = env(&[
            ("HOME", "/home/a"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_STATE_HOME", "/st"),
        ]);
        assert_eq!(
            config_dir(Os::Unix, &set),
            Some(PathBuf::from("/cfg").join("xd-art"))
        );
        assert_eq!(
            data_dir(Os::Unix, &set),
            Some(PathBuf::from("/st").join("xd-art"))
        );
        let bad = env(&[
            ("HOME", "/home/a"),
            ("XDG_CONFIG_HOME", ""),
            ("XDG_STATE_HOME", "rel/dir"),
        ]);
        assert_eq!(
            config_dir(Os::Unix, &bad),
            Some(PathBuf::from("/home/a/.config").join("xd-art"))
        );
        assert_eq!(
            data_dir(Os::Unix, &bad),
            Some(PathBuf::from("/home/a/.local/state").join("xd-art"))
        );
        assert_eq!(config_dir(Os::Unix, &env(&[])), None, "no home, no folder");
    }
}
