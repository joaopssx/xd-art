//! Brush slots: nine places to keep brushes at hand.
//!
//! The digits 1 to 9 put the brush of that slot in hand; Shift with a digit keeps the
//! brush in hand in that slot, unless the slot is locked. In the slot bar a click picks
//! a slot, dragging one slot onto another swaps them, and the lock mark keeps a slot
//! from being written over. Slots last while Studio is open.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_paint::brush::{Brush, Shape};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// How many slots there are.
pub const COUNT: usize = 9;

/// One slot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    /// The brush kept there.
    pub brush: Option<Brush>,
    /// Whether storing into it is refused.
    pub locked: bool,
}

/// The slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Slots {
    /// Slot 1 first.
    pub slots: [Slot; COUNT],
    /// The slot a press in the bar started on, for dragging.
    pub pressed: Option<usize>,
}

impl Default for Slots {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot::default()),
            pressed: None,
        }
    }
}

impl Slots {
    /// The brush in slot `i`.
    #[must_use]
    pub fn get(&self, i: usize) -> Option<&Brush> {
        self.slots.get(i)?.brush.as_ref()
    }

    /// Keeps `b` in slot `i`; returns whether it was kept (not when locked).
    pub fn store(&mut self, i: usize, b: Brush) -> bool {
        match self.slots.get_mut(i) {
            Some(s) if !s.locked => {
                s.brush = Some(b);
                true
            }
            _ => false,
        }
    }

    /// Locks slot `i`, or unlocks it.
    pub fn toggle_lock(&mut self, i: usize) {
        if let Some(s) = self.slots.get_mut(i) {
            s.locked = !s.locked;
        }
    }

    /// Swaps slots `a` and `b`, locks and all.
    pub fn swap(&mut self, a: usize, b: usize) {
        if a < COUNT && b < COUNT {
            self.slots.swap(a, b);
        }
    }
}

/// The slot a digit key names: `"1"` is slot 0.
#[must_use]
pub fn slot_of_key(key: &str) -> Option<usize> {
    key.parse::<usize>()
        .ok()
        .filter(|n| (1..=COUNT).contains(n))
        .map(|n| n - 1)
}

/// A few letters for a brush in the bar.
fn short(b: &Brush) -> String {
    match &b.shape {
        Shape::Circle => format!("o{}", b.size),
        Shape::Square => format!("#{}", b.size),
        Shape::Line { angle } => format!("/{angle}"),
        Shape::Custom(m) => format!("{}x{}", m.w, m.h),
    }
}

impl Studio {
    /// A digit pressed outside any field: picks a slot, or with Shift keeps the brush in
    /// hand there. Returns whether the key was a slot key.
    pub(crate) fn slot_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let Some(i) = slot_of_key(key) else {
            return false;
        };
        if shift {
            let kept = self.slots.store(i, self.tools.brush.clone());
            self.notice = Some(if kept {
                xd_art_text::fill(tr("brush kept in slot {0}"), &[&(i + 1)]).into()
            } else {
                xd_art_text::fill(tr("slot {0} is locked"), &[&(i + 1)]).into()
            });
        } else if let Some(b) = self.slots.get(i) {
            self.tools.brush = b.clone();
        }
        cx.notify();
        true
    }

    /// The slot bar, for tools that draw with the brush.
    pub(crate) fn slot_bar(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = &self.tools.brush;
        div()
            .flex()
            .items_center()
            .gap_1()
            .children(self.slots.slots.iter().enumerate().map(|(i, slot)| {
                let on = slot.brush.as_ref() == Some(current);
                div()
                    .id(("slot", i))
                    .flex()
                    .items_center()
                    .h(px(20.0))
                    .px_1()
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if on { t.accent } else { t.border })
                    .text_size(theme::size::small())
                    .text_color(if slot.brush.is_some() { t.text } else { t.muted })
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |s, _, _, _| s.slots.pressed = Some(i)),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            match s.slots.pressed.take() {
                                Some(from) if from != i => s.slots.swap(from, i),
                                _ => {
                                    if let Some(b) = s.slots.get(i) {
                                        s.tools.brush = b.clone();
                                    }
                                }
                            }
                            cx.notify();
                        }),
                    )
                    .child(div().font(theme::number_font()).child(format!("{}", i + 1)))
                    .children(slot.brush.as_ref().map(|b| div().ml_1().child(short(b))))
                    .child(
                        div()
                            .id(("slot-lock", i))
                            .ml_1()
                            .text_color(if slot.locked { t.accent } else { t.muted })
                            .on_mouse_up(
                                gpui::MouseButton::Left,
                                cx.listener(move |s, _, _, cx| {
                                    s.slots.pressed = None;
                                    s.slots.toggle_lock(i);
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .child(if slot.locked { "*" } else { "." }),
                    )
                    .tooltip(xd_art_ui::widgets::Tooltip::text(
                        tr(mark("click to use, drag onto another slot to swap, Shift and the number keeps the brush in hand")).to_owned(),
                        None,
                        t,
                    ))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush(size: u32) -> Brush {
        Brush {
            shape: Shape::Circle,
            size,
        }
    }

    #[test]
    fn slots_keep_lock_and_swap() {
        let mut s = Slots::default();
        assert!(s.store(0, brush(3)));
        assert!(s.store(4, brush(8)));
        assert_eq!(s.get(0), Some(&brush(3)));
        s.toggle_lock(0);
        assert!(!s.store(0, brush(5)), "locked");
        assert_eq!(s.get(0), Some(&brush(3)));
        s.swap(0, 4);
        assert_eq!((s.get(0), s.get(4)), (Some(&brush(8)), Some(&brush(3))));
        assert!(s.slots[4].locked, "the lock moves with the slot");
        assert!(s.store(0, brush(1)));
        assert!(!s.store(COUNT, brush(1)), "no such slot");
        s.swap(0, COUNT);
        assert_eq!(s.get(0), Some(&brush(1)), "a bad swap changes nothing");
    }

    #[test]
    fn digit_keys_name_slots() {
        assert_eq!(slot_of_key("1"), Some(0));
        assert_eq!(slot_of_key("9"), Some(8));
        assert_eq!(slot_of_key("0"), None);
        assert_eq!(slot_of_key("a"), None);
        assert_eq!(slot_of_key("10"), None);
    }
}
