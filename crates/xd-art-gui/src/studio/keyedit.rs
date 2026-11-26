//! The shortcut editor: every Studio action with its keys. Clicking a line waits for
//! the next key combination and gives it to that action; clearing leaves the action
//! without keys, and resetting goes back to the default. Clashes with another action,
//! or with a key Studio reads itself (tools, the wheel), are shown in red and are not
//! bound until resolved. Changes are kept in Studio's preferences.

use gpui::{AnyElement, Context, KeyDownEvent, div, prelude::*, px};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::keys::{self, SHORTCUTS, conflicts, effective, reserved};

use crate::commands::pretty;

/// What is wrong with action `i`'s keys, if anything.
#[must_use]
pub fn problem(keys: &[String], i: usize) -> Option<String> {
    if keys[i].is_empty() {
        return None;
    }
    if let Some(name) = reserved(&keys[i]) {
        return Some(fill(tr("used by {0}"), &[&tr(name)]));
    }
    conflicts(keys)
        .into_iter()
        .find_map(|(a, b)| match i {
            _ if i == a => Some(b),
            _ if i == b => Some(a),
            _ => None,
        })
        .map(|other| fill(tr("same as {0}"), &[&tr(SHORTCUTS[other].2)]))
}

/// The overrides with action `i` set to `keys` (empty for none). Setting the default
/// removes the override.
#[must_use]
pub fn set(over: &[keys::Override], i: usize, keys: &str) -> Vec<keys::Override> {
    let mut out: Vec<_> = over
        .iter()
        .filter(|(j, _)| usize::from(*j) != i)
        .cloned()
        .collect();
    let default = &effective(&[])[i];
    if keys != default {
        out.push((i as u8, keys.to_owned()));
    }
    out
}

impl Studio {
    /// Opens or closes the editor.
    pub(crate) fn toggle_key_editor(&mut self, cx: &mut Context<Self>) {
        self.key_editor = !self.key_editor;
        self.capturing = None;
        cx.notify();
    }

    /// Takes a key while the editor waits for one; returns whether it did.
    pub(crate) fn capture_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.key_editor {
            return false;
        }
        let Some(i) = self.capturing else {
            if e.keystroke.key == "escape" {
                self.key_editor = false;
                cx.notify();
                return true;
            }
            return false;
        };
        // Modifier keys alone are not a shortcut; wait for the key that comes with them.
        if matches!(
            e.keystroke.key.as_str(),
            "shift" | "control" | "alt" | "platform" | "function"
        ) {
            return true;
        }
        if e.keystroke.key != "escape" {
            let k = e.keystroke.unparse();
            self.prefs.keys = set(&self.prefs.keys, i, &k);
            self.rebind(cx);
        }
        self.capturing = None;
        cx.notify();
        true
    }

    /// Binds the keys again after a change, leaving out the ones that clash.
    pub(crate) fn rebind(&mut self, cx: &mut Context<Self>) {
        let keys = effective(&self.prefs.keys);
        let mut over = self.prefs.keys.clone();
        for i in 0..keys.len() {
            if problem(&keys, i).is_some() {
                over.push((i as u8, String::new()));
            }
        }
        cx.clear_key_bindings();
        crate::actions::bind(cx);
        keys::bind(cx, &over);
        self.store(cx);
    }

    /// The editor overlay.
    /// Asks where to save the shortcuts as a keymap file and writes it there.
    pub(crate) fn export_keymap(&mut self, cx: &mut Context<Self>) {
        let text = super::keymap::write(&self.prefs.keys);
        let pick = cx.prompt_for_new_path(std::path::Path::new("."), Some("keymap.json"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let done = std::fs::write(&path, text).map_err(|e| e.to_string());
            this.update(cx, |s, cx| {
                s.notice = Some(match done {
                    Ok(()) => tr("keymap saved").to_owned().into(),
                    Err(e) => e.into(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a keymap file and takes its shortcuts, replacing every change made so
    /// far.
    pub(crate) fn import_keymap(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Open").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| super::keymap::read(&t));
            this.update(cx, |s, cx| {
                match read {
                    Ok((over, unknown)) => {
                        s.prefs.keys = over;
                        s.notice = Some(if unknown == 0 {
                            tr("keymap loaded").to_owned().into()
                        } else {
                            fill(
                                tr("keymap loaded; {0} unknown actions skipped"),
                                &[&unknown],
                            )
                            .into()
                        });
                        s.rebind(cx);
                    }
                    Err(e) => s.notice = Some(e.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn key_editor_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.key_editor {
            return None;
        }
        let keys = effective(&self.prefs.keys);
        let clashes = (0..SHORTCUTS.len())
            .filter(|&i| problem(&keys, i).is_some())
            .count();
        let rows = (0..SHORTCUTS.len()).map(|i| {
            let waiting = self.capturing == Some(i);
            let bad = problem(&keys, i);
            let shown = if waiting {
                tr("press keys").to_owned()
            } else if keys[i].is_empty() {
                tr("no keys").to_owned()
            } else {
                pretty(&keys[i])
            };
            let small = |id: (&'static str, usize), text: &'static str| {
                div()
                    .id(id)
                    .px_1()
                    .rounded(px(3.0))
                    .text_color(t.muted)
                    .hover(|d| d.bg(t.elevated).text_color(t.text))
                    .child(tr(text).to_owned())
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_color(t.muted)
                        .child(tr(SHORTCUTS[i].2).to_owned()),
                )
                .children(bad.map(|b| div().text_color(t.danger).child(b)))
                .child(
                    div()
                        .id(("key", i))
                        .min_w(px(110.0))
                        .px_2()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(if waiting { t.accent } else { t.border })
                        .font(theme::number_font())
                        .text_color(t.text)
                        .hover(|d| d.bg(t.elevated))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.capturing = Some(i);
                            cx.notify();
                        }))
                        .child(shown),
                )
                .child(small(("key-clear", i), "clear").on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.prefs.keys = set(&s.prefs.keys, i, "");
                        s.rebind(cx);
                    },
                )))
                .child(small(("key-reset", i), "default").on_click(cx.listener(
                    move |s, _, _, cx| {
                        let d = effective(&[])[i].clone();
                        s.prefs.keys = set(&s.prefs.keys, i, &d);
                        s.rebind(cx);
                    },
                )))
        });
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-280.0))
                .w(px(560.0))
                .max_h(px(560.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .text_color(t.text)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr("Shortcuts").to_owned()),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("key-export")
                                .px_2()
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated).text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| s.export_keymap(cx)))
                                .child(tr(mark("export")).to_owned()),
                        )
                        .child(
                            div()
                                .id("key-import")
                                .px_2()
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated).text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| s.import_keymap(cx)))
                                .child(tr(mark("import")).to_owned()),
                        )
                        .child(
                            div()
                                .id("key-reset-all")
                                .px_2()
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated).text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.prefs.keys.clear();
                                    s.rebind(cx);
                                }))
                                .child(tr(mark("every default")).to_owned()),
                        )
                        .child(
                            div()
                                .id("key-editor-close")
                                .px_2()
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated).text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_key_editor(cx)))
                                .child(tr("close").to_owned()),
                        ),
                )
                .child(
                    div()
                        .text_color(if clashes > 0 { t.danger } else { t.muted })
                        .child(if clashes > 0 {
                            fill(
                                tr("{0} shortcuts clash and are not bound until changed"),
                                &[&clashes],
                            )
                        } else {
                            tr("no shortcut clashes").to_owned()
                        }),
                )
                .child(
                    div()
                        .id("key-rows")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_like_people_write_them() {
        assert_eq!(pretty("ctrl-shift-s"), "Ctrl+Shift+S");
        assert_eq!(pretty("ctrl--"), "Ctrl+-");
        assert_eq!(pretty(""), "");
    }

    #[test]
    fn setting_the_default_drops_the_change() {
        let d = effective(&[])[0].clone();
        let over = set(&[], 0, "ctrl-alt-q");
        assert_eq!(over, vec![(0, "ctrl-alt-q".to_owned())]);
        assert!(set(&over, 0, &d).is_empty());
        assert_eq!(set(&over, 0, ""), vec![(0, String::new())]);
    }

    #[test]
    fn problems_name_the_other_side() {
        let mut k = effective(&[]);
        k[0] = k[1].clone();
        assert!(problem(&k, 0).is_some() && problem(&k, 1).is_some());
        assert!(problem(&k, 2).is_none());
        k[3] = "p".into();
        assert!(problem(&k, 3).unwrap().contains("pencil"));
        k[4] = String::new();
        assert!(problem(&k, 4).is_none());
    }
}
