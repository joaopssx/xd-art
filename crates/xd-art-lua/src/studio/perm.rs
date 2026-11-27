//! What a script is allowed to touch outside its document.
//!
//! A script starts with no access at all: reading or writing files, the network and
//! other programs each need a grant, and every function that touches them checks it
//! first. A grant can also hold a root folder; paths outside it are refused even with
//! the grant.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::fail;

/// Something a script may need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Need {
    /// Reading files.
    Read,
    /// Writing, moving and deleting files.
    Write,
    /// Fetching from the network.
    Fetch,
    /// Listening for local network requests.
    Serve,
    /// Starting other programs.
    Run,
}

impl Need {
    /// Every need, in the order dialogs list them.
    pub const ALL: [Self; 5] = [Self::Read, Self::Write, Self::Fetch, Self::Serve, Self::Run];

    /// The name used in script headers.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Fetch => "fetch",
            Self::Serve => "serve",
            Self::Run => "run",
        }
    }

    /// The need called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|n| n.name() == name)
    }

    /// What it lets a script do, for a person reading a permission prompt.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Read => "read files",
            Self::Write => "write, move and delete files",
            Self::Fetch => "fetch from the network",
            Self::Serve => "answer network requests from this computer",
            Self::Run => "start other programs",
        }
    }
}

/// What a script has been allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    /// The needs granted.
    pub needs: BTreeSet<Need>,
    /// The folder file access is kept inside, when there is one.
    pub root: Option<PathBuf>,
}

impl Grants {
    /// Grants for `needs`, with no root folder.
    #[must_use]
    pub fn of(needs: &[Need]) -> Self {
        Self {
            needs: needs.iter().copied().collect(),
            root: None,
        }
    }

    /// Refuses unless `need` was granted.
    ///
    /// # Errors
    ///
    /// A script error saying what is missing.
    pub fn check(&self, need: Need) -> mlua::Result<()> {
        if self.needs.contains(&need) {
            Ok(())
        } else {
            Err(fail(format!(
                "this script has no permission to {}; declare \"{}\" in its header",
                need.describe(),
                need.name()
            )))
        }
    }

    /// `path` made absolute, after checking `need` and the root folder. A path that does
    /// not exist yet is checked through its folder.
    ///
    /// # Errors
    ///
    /// The need is missing, or the path is outside the root.
    pub fn path(&self, need: Need, path: &str) -> mlua::Result<PathBuf> {
        self.check(need)?;
        let p = Path::new(path);
        let full = real(p).ok_or_else(|| fail(format!("{path}: no such folder")))?;
        if let Some(root) = &self.root {
            let root = real(root).unwrap_or_else(|| root.clone());
            if !full.starts_with(&root) {
                return Err(fail(format!(
                    "{path} is outside the folder this script may use ({})",
                    root.display()
                )));
            }
        }
        Ok(full)
    }
}

/// `p` with links and `..` resolved; for a missing file, its folder resolved and the
/// name put back.
fn real(p: &Path) -> Option<PathBuf> {
    if let Ok(r) = p.canonicalize() {
        return Some(r);
    }
    let name = p.file_name()?;
    let parent = match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Some(parent.canonicalize().ok()?.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_need_or_a_path_outside_the_root_is_refused() {
        let dir = std::env::temp_dir().join(format!("xd-art-perm-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let none = Grants::default();
        let e = none.check(Need::Read).unwrap_err().to_string();
        assert!(e.contains("read files") && e.contains("\"read\""), "{e}");
        let g = Grants {
            needs: [Need::Read, Need::Write].into(),
            root: Some(dir.join("in")),
        };
        let inside = dir.join("in").join("new.png");
        assert!(g.path(Need::Write, &inside.to_string_lossy()).is_ok());
        let out = dir.join("in").join("..").join("out.png");
        let e = g
            .path(Need::Write, &out.to_string_lossy())
            .unwrap_err()
            .to_string();
        assert!(e.contains("outside"), "{e}");
        assert!(g.path(Need::Fetch, "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_round_trip() {
        for n in Need::ALL {
            assert_eq!(Need::from_name(n.name()), Some(n));
        }
    }
}
