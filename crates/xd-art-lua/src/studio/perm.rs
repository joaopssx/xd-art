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

/// A short fingerprint of a script's text: FNV-1a, the same on every machine.
#[must_use]
pub fn digest(code: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in code.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Permissions a user allowed a script for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    /// The script's file.
    pub path: String,
    /// [`digest`] of the text that was allowed.
    pub digest: u64,
    /// What was allowed.
    pub needs: BTreeSet<Need>,
}

/// Every lasting "allow always", kept as a small JSON file by the host. "Allow once" is
/// never put here, so it ends with the run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    /// One entry per script.
    pub entries: Vec<Allowed>,
}

/// What the store says about a script about to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It asks for nothing: run it.
    Nothing,
    /// Everything it asks for was allowed for good: run it with these.
    Allowed(BTreeSet<Need>),
    /// Ask the user. `changed` when it was allowed before but its text changed since,
    /// which took that back.
    Ask {
        /// Whether an earlier allowance was taken back.
        changed: bool,
    },
}

impl Store {
    /// The store written in `text`; empty when it does not read.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let Ok(serde_json::Value::Array(items)) = serde_json::from_str(text) else {
            return Self::default();
        };
        let entries = items
            .iter()
            .filter_map(|v| {
                let path = v.get("path")?.as_str()?.to_owned();
                let digest = u64::from_str_radix(v.get("digest")?.as_str()?, 16).ok()?;
                let needs = v
                    .get("needs")?
                    .as_array()?
                    .iter()
                    .filter_map(|n| n.as_str().and_then(Need::from_name))
                    .collect();
                Some(Allowed {
                    path,
                    digest,
                    needs,
                })
            })
            .collect();
        Self { entries }
    }

    /// The store as JSON text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let items: Vec<serde_json::Value> = self
            .entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "path": e.path,
                    "digest": format!("{:016x}", e.digest),
                    "needs": e.needs.iter().map(|n| n.name()).collect::<Vec<_>>(),
                })
            })
            .collect();
        serde_json::to_string_pretty(&items).unwrap_or_default()
    }

    /// What to do with the script at `path` whose text is `code`, declaring `wants`.
    /// An allowance for an older text is taken back here.
    pub fn verdict(&mut self, path: &str, code: &str, wants: &BTreeSet<Need>) -> Verdict {
        if wants.is_empty() {
            return Verdict::Nothing;
        }
        let d = digest(code);
        let before = self.entries.len();
        self.entries.retain(|e| e.path != path || e.digest == d);
        let changed = self.entries.len() != before;
        match self.entries.iter().find(|e| e.path == path) {
            Some(e) if wants.is_subset(&e.needs) => Verdict::Allowed(wants.clone()),
            _ => Verdict::Ask { changed },
        }
    }

    /// Allows `needs` for good to the script at `path` with text `code`.
    pub fn allow(&mut self, path: &str, code: &str, needs: &BTreeSet<Need>) {
        self.entries.retain(|e| e.path != path);
        self.entries.push(Allowed {
            path: path.to_owned(),
            digest: digest(code),
            needs: needs.clone(),
        });
        self.entries.sort_by(|a, b| a.path.cmp(&b.path));
    }

    /// Whether the script at `path` with text `code` was allowed for good, with at least
    /// `needs`. A listener needs this to start on its own, even when it asks for no
    /// permission.
    #[must_use]
    pub fn approved(&self, path: &str, code: &str, needs: &BTreeSet<Need>) -> bool {
        let d = digest(code);
        self.entries
            .iter()
            .any(|e| e.path == path && e.digest == d && needs.is_subset(&e.needs))
    }

    /// Takes back what the script at `path` was allowed.
    pub fn revoke(&mut self, path: &str) {
        self.entries.retain(|e| e.path != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_always_lasts_until_the_script_changes() {
        let mut st = Store::default();
        let wants: BTreeSet<Need> = [Need::Read].into();
        let code = "-- permissions: read\nprint(fs.read('a'))";
        assert_eq!(
            st.verdict("/s/a.lua", code, &wants),
            Verdict::Ask { changed: false }
        );
        st.allow("/s/a.lua", code, &wants);
        let back = Store::parse(&st.to_text());
        assert_eq!(back, st, "kept as text and read back");
        let mut st = back;
        assert_eq!(
            st.verdict("/s/a.lua", code, &wants),
            Verdict::Allowed(wants.clone())
        );
        // One byte more and the allowance is gone, for good.
        let edited = format!("{code} ");
        assert_eq!(
            st.verdict("/s/a.lua", &edited, &wants),
            Verdict::Ask { changed: true }
        );
        assert!(st.entries.is_empty());
        assert_eq!(
            st.verdict("/s/a.lua", code, &wants),
            Verdict::Ask { changed: false }
        );
    }

    #[test]
    fn allow_once_is_never_kept_and_more_wants_ask_again() {
        let mut st = Store::default();
        let code = "-- permissions: read, write";
        // Allowing once is running with the grants without calling `allow`.
        assert!(matches!(
            st.verdict("/a.lua", code, &[Need::Read].into()),
            Verdict::Ask { .. }
        ));
        assert!(st.entries.is_empty());
        st.allow("/a.lua", code, &[Need::Read].into());
        assert!(matches!(
            st.verdict("/a.lua", code, &[Need::Read, Need::Write].into()),
            Verdict::Ask { changed: false }
        ));
        assert_eq!(
            st.verdict("/a.lua", code, &BTreeSet::new()),
            Verdict::Nothing
        );
        assert!(st.approved("/a.lua", code, &[Need::Read].into()));
        assert!(!st.approved("/a.lua", code, &[Need::Write].into()));
        assert!(!st.approved("/a.lua", "changed", &BTreeSet::new()));
        st.revoke("/a.lua");
        assert!(st.entries.is_empty());
        assert_eq!(Store::parse("not json"), Store::default());
    }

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
