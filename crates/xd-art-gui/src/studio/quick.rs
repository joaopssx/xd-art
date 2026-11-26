//! The quick actions bar: five Studio actions in the top bar, one click each, in place
//! of a hardware strip of keys (`docs/decisions.md`, no Touch Bar). A right click on
//! one offers others to put there. The choice is kept with the preferences, by the
//! actions' places in the shortcut table, which only grows at its end.

use gpui::{AnyElement, Context, MouseButton, div, prelude::*, px};
use xd_art_text::tr;
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::keys::{SHORTCUTS, command};
use super::menu::Item;

/// How many actions the bar holds.
pub const SLOTS: usize = 5;

/// The actions it starts with, by their labels in the shortcut table.
pub const DEFAULT: [&str; SLOTS] = [
    "undo",
    "redo",
    "fit the sprite in the view",
    "swap foreground and background",
    "command palette",
];

/// Actions offered for a slot, by label.
pub const OFFERED: [&str; 12] = [
    "undo",
    "redo",
    "fit the sprite in the view",
    "show the sprite at 100%",
    "swap foreground and background",
    "command palette",
    "save",
    "export a sprite sheet",
    "select everything",
    "select nothing",
    "show or hide the pixel grid",
    "next tiled mode: across, down, both, off",
];

/// The place of action `label` in the shortcut table.
#[must_use]
pub fn index(label: &str) -> Option<u8> {
    SHORTCUTS
        .iter()
        .position(|s| s.2 == label)
        .and_then(|i| u8::try_from(i).ok())
}

/// The actions the bar starts with.
#[must_use]
pub fn defaults() -> [u8; SLOTS] {
    DEFAULT.map(|l| index(l).unwrap_or(0))
}

/// The bar's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quick {
    /// Whether it is shown.
    pub shown: bool,
    /// The actions, by their places in the shortcut table.
    pub actions: [u8; SLOTS],
}

impl Default for Quick {
    fn default() -> Self {
        Self {
            shown: true,
            actions: defaults(),
        }
    }
}

impl Quick {
    /// Six bytes for the preferences: shown, then the five actions.
    #[must_use]
    pub fn encode(&self) -> [u8; 1 + SLOTS] {
        let mut b = [0; 1 + SLOTS];
        b[0] = u8::from(self.shown);
        b[1..].copy_from_slice(&self.actions);
        b
    }

    /// The bar from [`Quick::encode`]'s bytes; an action past the table's end takes the
    /// default for its slot.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.get(..=SLOTS)?;
        let d = defaults();
        let mut actions = [0; SLOTS];
        for (i, a) in actions.iter_mut().enumerate() {
            let v = b[1 + i];
            *a = if usize::from(v) < SHORTCUTS.len() {
                v
            } else {
                d[i]
            };
        }
        Some(Self {
            shown: b[0] != 0,
            actions,
        })
    }
}

impl Studio {
    /// The bar, for the top bar, when shown.
    pub(crate) fn quick_bar(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let q = self.prefs.quick;
        if !q.shown {
            return None;
        }
        let buttons = q.actions.iter().enumerate().map(|(slot, &a)| {
            let i = usize::from(a);
            let label = SHORTCUTS.get(i).map_or("", |s| s.2);
            div()
                .id(("quick", slot))
                .px_2()
                .h(px(22.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .tooltip(Tooltip::text(tr(label), self.keys_of(label).as_deref(), t))
                .on_click(cx.listener(move |_, _, window, cx| {
                    if let Some(a) = command(i) {
                        window.dispatch_action(a, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                        let items = OFFERED
                            .iter()
                            .filter_map(|&l| index(l).map(|a| (l, Item::Quick(slot, a))))
                            .collect();
                        s.open_menu(e.position, items, cx);
                    }),
                )
                .child(tr(label).to_owned())
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .mr_2()
                .children(buttons)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_action_is_in_the_table() {
        for l in DEFAULT.iter().chain(&OFFERED) {
            assert!(index(l).is_some(), "{l}");
            assert!(command(usize::from(index(l).unwrap())).is_some());
        }
    }

    #[test]
    fn the_bar_round_trips_and_mends_unknown_actions() {
        let q = Quick {
            shown: false,
            actions: [3, 1, 4, 1, 5],
        };
        assert_eq!(Quick::decode(&q.encode()), Some(q));
        let broken = Quick::decode(&[1, 255, 2, 3, 4, 5]).unwrap();
        assert_eq!(broken.actions[0], defaults()[0]);
        assert_eq!(Quick::decode(&[1, 2]), None);
    }
}
