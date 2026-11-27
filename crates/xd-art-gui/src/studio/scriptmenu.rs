//! The Scripts menu: the user's scripts folder, and the scripts of installed
//! extensions, as a list grouped by folder.
//!
//! The folder is read the first time the menu opens, never at startup, away from the
//! interface, and the list is kept until "rescan the scripts folder". Each line shows
//! the script's name and description from its header, what it asks for, its shortcut
//! when the header gives one, and whether it listens or adds tools; a click runs it as
//! "run a script" would. "install a script" copies a file into the folder and asks
//! about its permissions there and then.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, PathPromptOptions, Window, div, prelude::*, px};
use xd_art_lua::studio::header::Header;
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::theme::Palette;

use super::Studio;

/// How deep the menu looks into subfolders.
const DEPTH: usize = 4;

/// One script in the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its file.
    pub path: PathBuf,
    /// The subfolder it is in, `""` at the top, or the extension it comes with.
    pub folder: String,
    /// Its header name, or its file name without `.lua`.
    pub name: String,
    /// Its header description.
    pub description: Option<String>,
    /// The permissions it declares.
    pub permissions: Vec<String>,
    /// Its header shortcut.
    pub shortcut: Option<String>,
    /// `"listens"`, `"tools"` or `""`.
    pub runs: &'static str,
}

/// The user's scripts folder.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("scripts")))
}

/// The entry for the script at `path`, in `folder`.
fn entry(path: &Path, folder: String) -> Entry {
    let code = std::fs::read_to_string(path).unwrap_or_default();
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    match Header::parse(&code) {
        Ok(h) => Entry {
            path: path.to_path_buf(),
            folder,
            name: h.name.clone().unwrap_or(stem),
            description: h.description.clone(),
            permissions: h.permissions.iter().map(|n| n.name().to_owned()).collect(),
            shortcut: h.other.get("shortcut").cloned(),
            runs: if h.other.contains_key("tools") {
                "tools"
            } else if h.other.contains_key("events") {
                "listens"
            } else {
                ""
            },
        },
        Err(e) => Entry {
            path: path.to_path_buf(),
            folder,
            name: stem,
            description: Some(e),
            permissions: Vec::new(),
            shortcut: None,
            runs: "",
        },
    }
}

/// Every `.lua` file under `dir`, down to a few subfolders, sorted by folder and then
/// by name; other files and hidden folders are left out.
#[must_use]
pub fn scan(dir: &Path) -> Vec<Entry> {
    fn walk(root: &Path, here: &Path, depth: usize, out: &mut Vec<Entry>) {
        let Ok(rd) = std::fs::read_dir(here) else {
            return;
        };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            if p.is_dir() {
                if !hidden && depth < DEPTH {
                    walk(root, &p, depth + 1, out);
                }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lua")) {
                let folder = p
                    .parent()
                    .and_then(|d| d.strip_prefix(root).ok())
                    .map_or_else(String::new, |r| r.to_string_lossy().replace('\\', "/"));
                out.push(entry(&p, folder));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort_by(|a, b| {
        (a.folder.as_str(), a.name.to_lowercase()).cmp(&(b.folder.as_str(), b.name.to_lowercase()))
    });
    out
}

/// The menu's whole list: the scripts folder, then each extension's scripts.
#[must_use]
pub fn catalog() -> Vec<Entry> {
    let mut v = dir().map(|d| scan(&d)).unwrap_or_default();
    if let Some(root) = super::extdlg::root() {
        for (ext, p) in xd_art_lua::extensions::document_scripts(&root) {
            v.push(entry(&p, format!("extension: {ext}")));
        }
    }
    v
}

impl Studio {
    /// Opens or closes the Scripts menu; the first time, reads the folder.
    pub(crate) fn toggle_scripts_menu(&mut self, cx: &mut Context<Self>) {
        self.scripts_menu = !self.scripts_menu;
        if self.scripts_menu && self.script_catalog.is_none() {
            self.rescan_scripts(cx);
        }
        cx.notify();
    }

    /// Reads the folder again, away from the interface.
    pub(crate) fn rescan_scripts(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { catalog() })
                .await;
            this.update(cx, |s, cx| {
                s.script_catalog = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the scripts folder in the system's file manager, making it first.
    pub(crate) fn open_scripts_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = dir() {
            std::fs::create_dir_all(&d).ok();
            cx.open_with_system(&d);
        }
    }

    /// Asks for a script, copies it into the folder and asks about its permissions.
    pub(crate) fn install_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(src) = paths.into_iter().next() else {
                return;
            };
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| s.install_from(&src, window, cx))
                        .ok();
                })
                .ok();
        })
        .detach();
    }

    fn install_from(&mut self, src: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(d), Some(name)) = (dir(), src.file_name()) else {
            return;
        };
        let to = d.join(name);
        let done = std::fs::create_dir_all(&d)
            .and_then(|()| std::fs::copy(src, &to))
            .and_then(|_| std::fs::read_to_string(&to));
        match done {
            Ok(code) => {
                self.notice = Some(fill(tr("installed {0}"), &[&to.display()]).into());
                self.script_catalog = None;
                if self.scripts_menu {
                    self.rescan_scripts(cx);
                }
                // Ask now, without running it, when it needs anything.
                let header = Header::parse(&code).unwrap_or_default();
                if !header.permissions.is_empty() {
                    self.perm_prompt = Some(super::scripts::Prompt {
                        path: to,
                        code,
                        header,
                        changed: false,
                        run: false,
                    });
                }
            }
            Err(e) => {
                self.notice =
                    Some(fill(tr("could not open {0}: {1}"), &[&src.display(), &e]).into());
            }
        }
        let _ = window;
        cx.notify();
    }

    /// The Scripts menu, when open.
    pub(crate) fn scripts_menu_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.scripts_menu {
            return None;
        }
        let body: AnyElement = match &self.script_catalog {
            None => div()
                .text_color(t.muted)
                .child(tr("reading the scripts folder").to_owned())
                .into_any_element(),
            Some(list) if list.is_empty() => div()
                .text_color(t.muted)
                .child(tr("no scripts yet: put .lua files in the scripts folder").to_owned())
                .into_any_element(),
            Some(list) => {
                let mut rows: Vec<AnyElement> = Vec::new();
                let mut last: Option<&str> = None;
                for (i, e) in list.iter().enumerate() {
                    if last != Some(e.folder.as_str()) {
                        if !e.folder.is_empty() {
                            rows.push(
                                div()
                                    .mt_1()
                                    .text_color(t.accent)
                                    .child(e.folder.clone())
                                    .into_any_element(),
                            );
                        }
                        last = Some(e.folder.as_str());
                    }
                    let mut tags = Vec::new();
                    if !e.permissions.is_empty() {
                        tags.push(e.permissions.join(", "));
                    }
                    if !e.runs.is_empty() {
                        tags.push(tr(e.runs).to_owned());
                    }
                    if let Some(k) = &e.shortcut {
                        tags.push(k.clone());
                    }
                    let path = e.path.clone();
                    rows.push(
                        div()
                            .id(("script-entry", i))
                            .flex()
                            .flex_col()
                            .px_1()
                            .rounded(px(3.0))
                            .hover(|d| d.bg(t.elevated))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().text_color(t.text).child(e.name.clone()))
                                    .child(div().text_color(t.muted).child(tags.join(" · "))),
                            )
                            .children(
                                e.description
                                    .clone()
                                    .map(|d| div().text_color(t.muted).child(d)),
                            )
                            .on_click(cx.listener(move |s, _, window, cx| {
                                s.scripts_menu = false;
                                s.run_script(path.clone(), window, cx);
                            }))
                            .into_any_element(),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows)
                    .into_any_element()
            }
        };
        Some(
            div()
                .id("scripts-menu")
                .absolute()
                .top(px(40.0))
                .left(px(60.0))
                .w(px(380.0))
                .max_h(px(460.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(xd_art_ui::theme::size::small())
                .child(form::label(tr("Scripts").to_owned(), t))
                .child(body)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            form::button("scripts-rescan", tr("rescan").to_owned(), t).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.script_catalog = None;
                                    s.rescan_scripts(cx);
                                }),
                            ),
                        )
                        .child(
                            form::button("scripts-folder", tr("open the folder").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.open_scripts_folder(cx))),
                        )
                        .child(
                            form::button("scripts-install", tr("install a script").to_owned(), t)
                                .on_click(
                                    cx.listener(|s, _, window, cx| s.install_script(window, cx)),
                                ),
                        )
                        .child(
                            form::button("scripts-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_scripts_menu(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_scripts_by_folder_and_name() {
        let d = std::env::temp_dir().join(format!("xd-art-scriptmenu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (p, code) in [
            ("zeta.lua", "-- name: Zeta\n"),
            (
                "alpha.lua",
                "-- name: alpha\n-- description: first\n-- permissions: read\n-- shortcut: ctrl-alt-a\n",
            ),
            ("notes.txt", "not a script"),
            ("fx/shadow.lua", "-- events: save\n"),
            ("fx/deep/stamp.lua", "-- tools: stamp\n"),
            (".hidden/secret.lua", ""),
            ("broken.lua", "-- permissions: fly\n"),
        ] {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, code).unwrap();
        }
        let list = scan(&d);
        let seen: Vec<(&str, &str, &str)> = list
            .iter()
            .map(|e| (e.folder.as_str(), e.name.as_str(), e.runs))
            .collect();
        assert_eq!(
            seen,
            [
                ("", "alpha", ""),
                ("", "broken", ""),
                ("", "Zeta", ""),
                ("fx", "shadow", "listens"),
                ("fx/deep", "stamp", "tools"),
            ]
        );
        assert_eq!(list[0].description.as_deref(), Some("first"));
        assert_eq!(list[0].permissions, ["read"]);
        assert_eq!(list[0].shortcut.as_deref(), Some("ctrl-alt-a"));
        assert!(
            list[1].description.as_deref().unwrap().contains("fly"),
            "a bad header says so"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
