//! Drawing the docks: stacks with tabs, and the handles that resize them.

use gpui::{
    AnyElement, Context, MouseButton, MouseMoveEvent, Pixels, Point, Window, div, prelude::*, px,
};
use xd_art_text::tr;
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::dock::{Panel, Side};

/// A resize in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// The inner edge of a dock.
    Dock(Side, Point<Pixels>),
    /// The border between stacks `i` and `i + 1` of a dock.
    Stack(Side, usize, Point<Pixels>),
    /// Guide `i`, vertical or not, of the active document.
    Guide(bool, usize),
    /// A part of the color panel.
    Picker(super::picker::Part),
    /// The minimap.
    Minimap,
    /// Point `i` of the curve being edited in the filter dialog.
    CurvePoint(usize),
    /// The floating tool column, held this far from its corner.
    Rail((f32, f32)),
    /// A part of the color window.
    ColorWheel(super::colorwin::Part),
    /// Key `i` of the gradient editor's bar.
    GradientKey(usize),
    /// The rotate dialog's compare divider.
    RotateSplit,
    /// A vanishing point or the horizon of the perspective guides.
    Perspective(super::perspdlg::Grip),
    /// The color window, held this far from its corner.
    ColorWindow((f32, f32)),
    /// The color window's size handle: where the drag started and the size then.
    ColorWindowSize(f32, u16),
}

impl Studio {
    /// Follows a resize drag.
    pub(crate) fn drag_move(
        &mut self,
        e: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_pointer = e.position;
        self.track_hover(cx);
        self.track_reveal(e.position, window.viewport_size(), cx);
        if self.wheel_moved(e.position, cx) || self.pan_move(e, cx) || self.pointer_move(e, cx) {
            return;
        }
        let Some(drag) = self.drag else { return };
        if !e.dragging() {
            self.drag = None;
            return;
        }
        match drag {
            Drag::Dock(side, last) => {
                let d = e.position - last;
                let delta = match side {
                    Side::Left => f32::from(d.x),
                    Side::Right => -f32::from(d.x),
                    Side::Bottom => -f32::from(d.y),
                };
                self.prefs.layout.resize(side, delta);
                self.drag = Some(Drag::Dock(side, e.position));
            }
            Drag::Stack(side, i, last) => {
                let d = e.position - last;
                let size = window.viewport_size();
                let (delta, length) = match side {
                    Side::Bottom => (f32::from(d.x), f32::from(size.width)),
                    _ => (f32::from(d.y), f32::from(size.height) - 120.0),
                };
                self.prefs.layout.resize_stacks(side, i, delta, length);
                self.drag = Some(Drag::Stack(side, i, e.position));
            }
            Drag::Guide(vertical, i) => self.guide_moved(vertical, i, e.position),
            Drag::Picker(part) => self.picker_at(part, e.position, cx),
            Drag::Minimap => self.minimap_at(e.position, cx),
            Drag::CurvePoint(i) => self.curve_drag(i, e.position, cx),
            Drag::ColorWheel(part) => self.color_window_at(part, e.position, cx),
            Drag::GradientKey(i) => self.gradient_drag(i, e.position, cx),
            Drag::RotateSplit => self.rotate_split_to(e.position, cx),
            Drag::Perspective(g) => self.drag_persp(g, e.position, cx),
            d @ (Drag::ColorWindow(_) | Drag::ColorWindowSize(..)) => {
                self.color_window_drag(d, e.position);
            }
            Drag::Rail(grip) => {
                let at = self.local(e.position);
                let b = self.canvas_bounds.get();
                let view = (f32::from(b.size.width), f32::from(b.size.height));
                self.prefs.toolbar.float_at = super::toolbar::place(at, grip, view);
            }
        }
        cx.notify();
    }

    /// The handle on the canvas side of a dock.
    fn dock_handle(&self, side: Side, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = match side {
            Side::Left => "dock-left",
            Side::Right => "dock-right",
            Side::Bottom => "dock-bottom",
        };
        let h = div()
            .id(id)
            .flex_none()
            .hover(|d| d.bg(t.border))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                    s.drag = Some(Drag::Dock(side, e.position));
                    cx.stop_propagation();
                }),
            );
        match side {
            Side::Bottom => h.h(px(5.0)).w_full().cursor_row_resize(),
            _ => h.w(px(5.0)).h_full().cursor_col_resize(),
        }
        .into_any_element()
    }

    /// A dock with its handle, or nothing when it is closed or empty.
    pub(crate) fn dock_view(
        &self,
        side: Side,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !super::focus::dock_shown(&self.prefs.layout, side, self.focus_mode, self.reveal) {
            return None;
        }
        let dock = self.prefs.layout.dock(side);
        let total: f32 = dock.stacks.iter().map(|s| s.weight).sum();
        let mut body = div().flex().bg(t.panel).overflow_hidden();
        body = match side {
            Side::Bottom => body.flex_row().w_full().h(px(dock.size)),
            _ => body.flex_col().h_full().w(px(dock.size)),
        };
        for (i, stack) in dock.stacks.iter().enumerate() {
            if i > 0 {
                let border = div()
                    .id(("stack-border", i + 100 * side as usize))
                    .flex_none()
                    .bg(t.border)
                    .hover(|d| d.bg(t.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                            s.drag = Some(Drag::Stack(side, i - 1, e.position));
                            cx.stop_propagation();
                        }),
                    );
                body = body.child(match side {
                    Side::Bottom => border.w(px(3.0)).h_full().cursor_col_resize(),
                    _ => border.h(px(3.0)).w_full().cursor_row_resize(),
                });
            }
            let share = stack.weight / total;
            let tabs = stack
                .tabs
                .iter()
                .enumerate()
                .map(|(j, p)| {
                    let on = j == stack.active.min(stack.tabs.len() - 1);
                    div()
                        .id(("tab", (side as usize) * 1000 + i * 50 + j))
                        .px_2()
                        .py(px(3.0))
                        .text_size(theme::size::small())
                        .text_color(if on { t.text } else { t.muted })
                        .when(on, |d| d.border_b_1().border_color(t.accent))
                        .hover(|d| d.text_color(t.text))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(st) = s.prefs.layout.dock_mut(side).stacks.get_mut(i) {
                                st.active = j;
                            }
                            s.store(cx);
                        }))
                        .child(tr(p.name()).to_owned())
                })
                .collect::<Vec<_>>();
            let content = stack.shown().map(|p| self.panel_body(p, t, cx));
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex_basis(gpui::relative(share))
                    .flex_grow()
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .px_1()
                            .border_b_1()
                            .border_color(t.border)
                            .children(tabs),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_hidden()
                            .children(content),
                    ),
            );
        }
        let handle = self.dock_handle(side, t, cx);
        let border = |d: gpui::Div| match side {
            Side::Left => d.border_r_1(),
            Side::Right => d.border_l_1(),
            Side::Bottom => d.border_t_1(),
        };
        let wrap = border(div().flex().border_color(t.border));
        Some(
            match side {
                Side::Left => wrap.flex_row().h_full().child(body).child(handle),
                Side::Right => wrap.flex_row().h_full().child(handle).child(body),
                Side::Bottom => wrap.flex_col().w_full().child(handle).child(body),
            }
            .into_any_element(),
        )
    }

    /// What a panel shows.
    pub(crate) fn panel_body(&self, p: Panel, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        match p {
            Panel::Layers => self.layers_panel(t, cx),
            Panel::Color => self.color_panel(t, cx),
            Panel::Palette => self.palette_panel(t, cx),
            Panel::History => self.history_panel(t, cx),
            Panel::Timeline => self.timeline_panel(t, cx),
            Panel::Preview => self.anim_preview(t, true, cx),
            Panel::Minimap => self.minimap_panel(t, cx),
            Panel::Slices => self.slices_panel(t, cx),
            Panel::Generate => self.generate_panel(t, cx),
        }
    }
}
