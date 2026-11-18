//! The tool wheel: hold backslash and a ring of choices opens around the pointer.
//!
//! Pointing toward a slot and letting go of the key picks it; so does a click on it.
//! Escape, or letting go with the pointer still in the middle, closes the wheel with
//! nothing picked. The middle swaps the two colors when clicked.

use gpui::{AnyElement, Context, Pixels, Point, div, prelude::*, px, svg};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::input::Tools;
use super::optbar::resize_brush;
use super::tool::Tool;

/// The key that opens the wheel.
pub const KEY: &str = "\\";

/// Radius of the ring of slots, in logical pixels.
const RADIUS: f32 = 74.0;
/// Below this distance from the middle, nothing is pointed at.
const DEAD: f32 = 22.0;

/// What a slot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Pick a tool.
    Tool(Tool),
    /// A larger brush.
    Bigger,
    /// A smaller brush.
    Smaller,
}

/// The slots clockwise from the top.
pub const SLOTS: [Slot; 10] = [
    Slot::Tool(Tool::Pencil),
    Slot::Tool(Tool::Eraser),
    Slot::Tool(Tool::Bucket),
    Slot::Tool(Tool::Picker),
    Slot::Bigger,
    Slot::Tool(Tool::Move),
    Slot::Tool(Tool::SelectRect),
    Slot::Tool(Tool::Rect),
    Slot::Tool(Tool::Line),
    Slot::Smaller,
];

impl Slot {
    fn icon(self) -> &'static str {
        match self {
            Self::Tool(t) => t.icon(),
            Self::Bigger => "plus",
            Self::Smaller => "minus",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Tool(t) => t.name(),
            Self::Bigger => mark("larger brush"),
            Self::Smaller => mark("smaller brush"),
        }
    }

    /// Does what the slot is for.
    pub fn apply(self, t: &mut Tools) {
        match self {
            Self::Tool(tool) => t.select(tool),
            Self::Bigger => resize_brush(t, 1),
            Self::Smaller => resize_brush(t, -1),
        }
    }
}

/// The slot pointed at from the middle by the offset `(dx, dy)`, `y` growing down.
#[must_use]
pub fn slot_at(dx: f32, dy: f32) -> Option<usize> {
    if dx.hypot(dy) < DEAD {
        return None;
    }
    let n = SLOTS.len() as f32;
    // Clockwise from the top, each slot centered on its direction.
    let turn = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    Some(((turn * n + 0.5).floor() as usize) % SLOTS.len())
}

/// Where slot `i` sits, from the middle.
fn place(i: usize) -> (f32, f32) {
    let a = i as f32 / SLOTS.len() as f32 * std::f32::consts::TAU;
    (RADIUS * a.sin(), -RADIUS * a.cos())
}

/// An open wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wheel {
    /// The middle, in window coordinates.
    pub at: Point<Pixels>,
    /// The slot pointed at.
    pub pointed: Option<usize>,
}

impl Studio {
    /// Opens the wheel around the pointer.
    pub(crate) fn open_wheel(&mut self, cx: &mut Context<Self>) {
        if self.wheel.is_none() && !self.input.busy() {
            self.wheel = Some(Wheel {
                at: self.last_pointer,
                pointed: None,
            });
            cx.notify();
        }
    }

    /// Follows the pointer while the wheel is open; returns whether it is.
    pub(crate) fn wheel_moved(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(w) = self.wheel.as_mut() else {
            return false;
        };
        let pointed = slot_at(f32::from(p.x - w.at.x), f32::from(p.y - w.at.y));
        if pointed != w.pointed {
            w.pointed = pointed;
            cx.notify();
        }
        true
    }

    /// Closes the wheel, doing what is pointed at when `pick`.
    pub(crate) fn close_wheel(&mut self, pick: bool, cx: &mut Context<Self>) {
        if let Some(w) = self.wheel.take() {
            if let (true, Some(i)) = (pick, w.pointed) {
                SLOTS[i].apply(&mut self.tools);
            }
            cx.notify();
        }
    }

    pub(crate) fn wheel_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.wheel?;
        let size = 2.0 * RADIUS + 48.0;
        let half = size / 2.0;
        let slots = SLOTS.iter().enumerate().map(|(i, &s)| {
            let (x, y) = place(i);
            let on = w.pointed == Some(i) || s == Slot::Tool(self.tools.tool);
            div()
                .id(("wheel", i))
                .absolute()
                .left(px(half + x - 17.0))
                .top(px(half + y - 17.0))
                .size(px(34.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if w.pointed == Some(i) {
                    t.elevated
                } else {
                    t.panel
                })
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |st, _, _, cx| {
                        s.apply(&mut st.tools);
                        st.wheel = None;
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(
                    svg()
                        .path(xd_art_ui::assets::icon(s.icon()))
                        .size(px(16.0))
                        .text_color(if on { t.text } else { t.muted }),
                )
        });
        let label = w
            .pointed
            .map_or_else(|| tr("swap colors"), |i| tr(SLOTS[i].name()));
        let swatch = |c: [u8; 4]| gpui::Rgba {
            r: f32::from(c[0]) / 255.0,
            g: f32::from(c[1]) / 255.0,
            b: f32::from(c[2]) / 255.0,
            a: 1.0,
        };
        let (fg, bg) = (swatch(self.tools.fg), swatch(self.tools.bg));
        let middle = div()
            .id("wheel-middle")
            .absolute()
            .left(px(half - 18.0))
            .top(px(half - 18.0))
            .size(px(36.0))
            .rounded_full()
            .overflow_hidden()
            .border_1()
            .border_color(t.border)
            .flex()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|st, _, _, cx| {
                    std::mem::swap(&mut st.tools.fg, &mut st.tools.bg);
                    st.wheel = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(div().flex_1().bg(fg))
            .child(div().flex_1().bg(bg));
        Some(
            div()
                .absolute()
                .left(w.at.x - px(half))
                .top(w.at.y - px(half))
                .size(px(size))
                .child(div().absolute().size_full().rounded_full().bg(gpui::Hsla {
                    a: 0.85,
                    ..t.base.into()
                }))
                .children(slots)
                .child(middle)
                .child(
                    div()
                        .absolute()
                        .top(px(size + 4.0))
                        .w(px(size))
                        .flex()
                        .justify_center()
                        .text_size(theme::size::small())
                        .text_color(t.text)
                        .child(label.to_owned()),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_pick_slots() {
        assert_eq!(slot_at(0.0, -50.0), Some(0), "up");
        assert_eq!(slot_at(0.0, 50.0), Some(5), "down");
        assert_eq!(slot_at(-50.0, -20.0), Some(8), "left, a little up");
        assert_eq!(slot_at(3.0, 4.0), None, "in the middle");
        for i in 0..SLOTS.len() {
            let (x, y) = place(i);
            assert_eq!(slot_at(x, y), Some(i));
        }
    }

    #[test]
    fn slots_act() {
        let mut t = Tools::default();
        let size = t.brush.size;
        Slot::Bigger.apply(&mut t);
        assert_eq!(t.brush.size, size + 1);
        Slot::Smaller.apply(&mut t);
        Slot::Tool(Tool::Move).apply(&mut t);
        assert_eq!((t.brush.size, t.tool), (size, Tool::Move));
    }
}
