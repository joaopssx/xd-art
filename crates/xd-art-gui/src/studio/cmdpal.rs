//! Studio's command palette (Ctrl+K): every Studio action and every tool, filtered by
//! what is typed, each with its keys. Enter or a click runs the highlighted line.

use gpui::{AnyElement, Context, KeyDownEvent, SharedString, Window, div, prelude::*, px};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::keys::{self, SHORTCUTS, effective};
use super::tool::Tool;
use crate::commands::{filter, pretty};

/// One line of the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Studio action `i` of [`SHORTCUTS`].
    Action(usize),
    /// Take a tool.
    Tool(Tool),
}

/// Every line, actions first.
#[must_use]
pub fn entries() -> Vec<Entry> {
    (0..SHORTCUTS.len())
        .map(Entry::Action)
        .chain(Tool::all().map(Entry::Tool))
        .collect()
}

/// The text searched for an entry. Tools carry the word "tool" and their name in
/// English and in the current language, so a search in either lists them.
#[must_use]
pub fn label(e: Entry) -> String {
    match e {
        Entry::Action(i) => SHORTCUTS[i].2.to_owned(),
        Entry::Tool(t) => format!("tool {} {} {}", tr("tool"), t.name(), tr(t.name())),
    }
}

/// The entries matching `query`.
#[must_use]
pub fn found(query: &str) -> Vec<Entry> {
    let all = entries();
    let labels: Vec<String> = all.iter().map(|&e| label(e)).collect();
    filter(labels.iter().map(String::as_str), query)
        .into_iter()
        .map(|i| all[i])
        .collect()
}

/// The palette's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandPalette {
    /// Typed so far.
    pub query: String,
    /// The highlighted line.
    pub selected: usize,
}

impl Studio {
    /// Opens or closes the palette.
    pub(crate) fn toggle_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = match self.palette {
            Some(_) => None,
            None => Some(CommandPalette::default()),
        };
        cx.notify();
    }

    fn run_entry(&mut self, e: Entry, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        match e {
            Entry::Action(i) => {
                if let Some(a) = keys::command(i) {
                    window.dispatch_action(a, cx);
                }
            }
            Entry::Tool(t) => self.tools.select(t),
        }
        cx.notify();
    }

    /// Keys typed while the palette is open; returns whether it took the key.
    pub(crate) fn palette_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = self.palette.as_mut() else {
            return false;
        };
        let list = found(&p.query);
        match e.keystroke.key.as_str() {
            "escape" => self.palette = None,
            "enter" => {
                if let Some(&entry) = list.get(p.selected) {
                    self.run_entry(entry, window, cx);
                }
            }
            "up" => p.selected = p.selected.saturating_sub(1),
            "down" => p.selected = (p.selected + 1).min(list.len().saturating_sub(1)),
            "backspace" => {
                p.query.pop();
                p.selected = 0;
            }
            _ => match e.keystroke.key_char.as_deref() {
                Some(c) if !e.keystroke.modifiers.control && !e.keystroke.modifiers.platform => {
                    p.query.push_str(c);
                    p.selected = 0;
                }
                // Ctrl+K again, or another shortcut, goes on to the bindings.
                _ => return false,
            },
        }
        cx.notify();
        true
    }

    /// The palette overlay.
    pub(crate) fn palette_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette.as_ref()?;
        let keys = effective(&self.prefs.keys);
        let list = found(&p.query);
        let rows = list.iter().enumerate().take(14).map(|(row, &e)| {
            let sel = row == p.selected;
            let (text, k) = match e {
                Entry::Action(i) => (tr(SHORTCUTS[i].2).to_owned(), pretty(&keys[i])),
                Entry::Tool(tool) => (
                    fill(tr("tool: {0}"), &[&tr(tool.name())]),
                    tool.key().to_uppercase(),
                ),
            };
            div()
                .id(("studio-command", row))
                .flex()
                .justify_between()
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .when(sel, |d| d.bg(t.elevated))
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, window, cx| s.run_entry(e, window, cx)))
                .child(
                    div()
                        .text_color(if sel { t.text } else { t.muted })
                        .child(text),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .font(theme::number_font())
                        .child(k),
                )
        });
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-220.0))
                .w(px(440.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::body())
                .text_color(t.text)
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(t.base)
                        .border_1()
                        .border_color(t.accent)
                        .child(SharedString::from(format!("{}|", p.query))),
                )
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_listed_and_filtered() {
        assert_eq!(found("").len(), SHORTCUTS.len() + Tool::all().count());
        let tools = found("tool");
        assert_eq!(tools.len(), Tool::all().count());
        assert!(found("zoom in").contains(&Entry::Action(
            SHORTCUTS.iter().position(|s| s.2 == "zoom in").unwrap()
        )));
        assert!(found("pencil").contains(&Entry::Tool(Tool::Pencil)));
        assert!(found("nothing matches this").is_empty());
    }
}
