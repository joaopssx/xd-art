//! Focus mode (Ctrl+Shift+F): the docks, the options strip and the top bar go away,
//! leaving the canvas, a small floating tool column, the status line and the footer.
//! Moving the pointer to the left, right or bottom edge of the window shows that dock
//! until the pointer leaves it. Escape, or the same keys, comes back.

use gpui::{AnyElement, Context, Pixels, Point, Size, div, prelude::*, px};
use xd_art_text::tr;
use xd_art_ui::theme::Palette;
use xd_art_ui::widgets::{Tooltip, icon_button};

use super::Studio;
use super::dock::Side;
use super::tool::Tool;

/// How close to an edge the pointer must come to show a dock.
pub const EDGE: f32 = 6.0;

/// The tools of the floating column.
pub const TOOLS: [Tool; 6] = [
    Tool::Pencil,
    Tool::Eraser,
    Tool::Bucket,
    Tool::Picker,
    Tool::SelectRect,
    Tool::Move,
];

/// The dock to show with the pointer at `p` in a window of `size`. A shown dock stays
/// while the pointer is over it (`widths` are the docks' sizes: left, right, bottom).
#[must_use]
pub fn reveal(
    p: Point<Pixels>,
    size: Size<Pixels>,
    shown: Option<Side>,
    widths: (f32, f32, f32),
) -> Option<Side> {
    let (x, y) = (f32::from(p.x), f32::from(p.y));
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    // Status line and footer sit below the bottom dock.
    let bottom = h - 44.0;
    let over = |s: Side| match s {
        Side::Left => x <= widths.0 + EDGE,
        Side::Right => x >= w - widths.1 - EDGE,
        Side::Bottom => y >= bottom - widths.2 - EDGE && y <= bottom,
    };
    if let Some(s) = shown
        && over(s)
    {
        return Some(s);
    }
    if x <= EDGE {
        Some(Side::Left)
    } else if x >= w - EDGE {
        Some(Side::Right)
    } else if y >= bottom - EDGE && y <= bottom {
        Some(Side::Bottom)
    } else {
        None
    }
}

/// Whether the dock on `side` of `layout` is drawn: open and holding something, and in
/// focus mode only while revealed. Focus mode never changes the layout itself, so
/// leaving it shows exactly what was there before.
#[must_use]
pub fn dock_shown(
    layout: &super::dock::Layout,
    side: Side,
    focus: bool,
    reveal: Option<Side>,
) -> bool {
    let d = layout.dock(side);
    d.open && !d.stacks.is_empty() && (!focus || reveal == Some(side))
}

impl Studio {
    /// Turns focus mode on or off.
    pub(crate) fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        self.focus_mode = !self.focus_mode;
        self.reveal = None;
        cx.notify();
    }

    /// Follows the pointer to show or hide a dock in focus mode.
    pub(crate) fn track_reveal(
        &mut self,
        p: Point<Pixels>,
        size: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.focus_mode {
            return;
        }
        let l = &self.prefs.layout;
        let widths = (
            l.dock(Side::Left).size,
            l.dock(Side::Right).size,
            l.dock(Side::Bottom).size,
        );
        let now = reveal(p, size, self.reveal, widths);
        if now != self.reveal {
            self.reveal = now;
            cx.notify();
        }
    }

    /// The floating tool column: always in focus mode, and outside it when the tool
    /// bar settings ask for it. Its handle drags it around the canvas.
    pub(crate) fn mini_rail(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focus_mode && !self.prefs.toolbar.floating {
            return None;
        }
        let (x, y) = self.prefs.toolbar.float_at;
        let mut tools: Vec<Tool> = TOOLS.to_vec();
        if !tools.contains(&self.tools.tool) {
            tools.push(self.tools.tool);
        }
        Some(
            div()
                .absolute()
                .top(px(f32::from(y)))
                .left(px(f32::from(x)))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p_1()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .child(
                    div()
                        .id("mini-rail-handle")
                        .h(px(8.0))
                        .mx_1()
                        .rounded(px(2.0))
                        .bg(t.border)
                        .hover(|d| d.bg(t.muted))
                        .tooltip(xd_art_ui::widgets::Tooltip::text(
                            tr("drag to move the tools"),
                            None,
                            t,
                        ))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let at = s.local(e.position);
                                let (x, y) = s.prefs.toolbar.float_at;
                                let grip = (at.0 - f32::from(x), at.1 - f32::from(y));
                                s.drag = Some(super::panels::Drag::Rail(grip));
                            }),
                        ),
                )
                .children(tools.into_iter().map(|tl| {
                    let key = tl.key().to_uppercase();
                    icon_button(
                        ("mini-tool", tl as usize),
                        tl.icon(),
                        self.tools.tool == tl,
                        t,
                    )
                    .tooltip(Tooltip::text(tr(tl.name()), Some(&key), t))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.tools.select(tl);
                        cx.notify();
                    }))
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn focus_mode_restores_the_previous_layout_exactly() {
        let mut l = super::super::dock::Layout::default();
        l.resize(Side::Left, 37.0);
        l.bottom.open = false;
        let before = l.clone();
        let shown = |focus, reveal| Side::ALL.map(|s| dock_shown(&l, s, focus, reveal));
        let normal = shown(false, None);
        assert_eq!(normal, [true, true, false]);
        assert_eq!(shown(true, None), [false; 3], "focus hides every dock");
        assert_eq!(shown(true, Some(Side::Right)), [false, true, false]);
        assert_eq!(
            shown(true, Some(Side::Bottom)),
            [false; 3],
            "a closed dock stays closed"
        );
        assert_eq!(
            shown(false, None),
            normal,
            "leaving focus shows the same docks"
        );
        assert_eq!(l, before, "widths and visibility untouched");
    }

    #[test]
    fn edges_show_docks_that_stay_while_hovered() {
        let win = size(px(1000.0), px(700.0));
        let widths = (200.0, 250.0, 180.0);
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert_eq!(reveal(at(2.0, 300.0), win, None, widths), Some(Side::Left));
        assert_eq!(
            reveal(at(998.0, 300.0), win, None, widths),
            Some(Side::Right)
        );
        assert_eq!(
            reveal(at(500.0, 655.0), win, None, widths),
            Some(Side::Bottom)
        );
        assert_eq!(reveal(at(500.0, 300.0), win, None, widths), None);
        // Once shown, the left dock stays while the pointer is over it.
        assert_eq!(
            reveal(at(150.0, 300.0), win, Some(Side::Left), widths),
            Some(Side::Left)
        );
        assert_eq!(
            reveal(at(400.0, 300.0), win, Some(Side::Left), widths),
            None
        );
    }
}
