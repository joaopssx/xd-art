//! The options strip above the canvas. It changes with the tool and only shows what
//! applies to it: brush size and shape for the drawing tools, the eraser's reach, where
//! the picker reads from, and so on as more tools take options.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use xd_art_paint::brush::{MAX_SIZE, Shape};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::input::Tools;
use super::tool::Tool;

/// A small labelled on/off switch.
pub(crate) fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    t: Palette,
    cx: &mut Context<Studio>,
    flip: impl Fn(&mut Tools) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px_2()
        .h(px(22.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(if on { t.accent } else { t.border })
        .text_color(if on { t.text } else { t.muted })
        .hover(|d| d.text_color(t.text))
        .on_click(cx.listener(move |s, _, _, cx| {
            flip(&mut s.tools);
            cx.notify();
        }))
        .child(tr(label).to_owned())
        .into_any_element()
}

/// A number with minus and plus buttons.
pub(crate) fn stepper(
    id: &'static str,
    label: &'static str,
    value: u32,
    t: Palette,
    cx: &mut Context<Studio>,
    set: impl Fn(&mut Tools, i32) + 'static,
) -> AnyElement {
    let set = std::rc::Rc::new(set);
    let button = |sign: i32, text: &'static str| {
        let set = set.clone();
        div()
            .id((id, (sign + 1) as usize))
            .w(px(18.0))
            .h(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.0))
            .text_color(t.muted)
            .hover(|d| d.bg(t.elevated).text_color(t.text))
            .on_click(cx.listener(move |s, _, _, cx| {
                set(&mut s.tools, sign);
                cx.notify();
            }))
            .child(text)
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().text_color(t.muted).child(tr(label).to_owned()))
        .child(button(-1, "-"))
        .child(
            div()
                .min_w(px(22.0))
                .flex()
                .justify_center()
                .font(theme::number_font())
                .child(value.to_string()),
        )
        .child(button(1, "+"))
        .into_any_element()
}

/// Brush size up or down by one, within limits.
pub fn resize_brush(t: &mut Tools, by: i32) {
    t.brush.size = (t.brush.size as i32 + by).clamp(1, MAX_SIZE as i32) as u32;
}

/// The next brush shape among circle, square and line.
pub fn next_shape(t: &mut Tools) {
    t.brush.shape = match t.brush.shape {
        Shape::Circle => Shape::Square,
        Shape::Square => Shape::Line { angle: 45 },
        _ => Shape::Circle,
    };
}

fn shape_name(s: &Shape) -> &'static str {
    match s {
        Shape::Circle => mark("circle"),
        Shape::Square => mark("square"),
        Shape::Line { .. } => mark("line brush"),
        Shape::Custom(_) => mark("custom"),
    }
}

impl Studio {
    pub(crate) fn options_bar(
        &self,
        t: Palette,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tools = &self.tools;
        let mut items: Vec<AnyElement> = vec![
            div()
                .text_color(t.text)
                .mr_2()
                .child(tr(tools.tool.name()).to_owned())
                .into_any_element(),
        ];
        if tools.tool.uses_brush() {
            items.push(stepper(
                "brush-size",
                mark("size"),
                tools.brush.size,
                t,
                cx,
                resize_brush,
            ));
            items.push(
                div()
                    .id("brush-shape")
                    .px_2()
                    .text_color(t.muted)
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(|s, _, _, cx| {
                        next_shape(&mut s.tools);
                        cx.notify();
                    }))
                    .child(tr(shape_name(&tools.brush.shape)).to_owned())
                    .into_any_element(),
            );
        }
        match tools.tool {
            Tool::Pencil => items.push(toggle(
                "pixel-perfect",
                mark("pixel perfect"),
                tools.pixel_perfect,
                t,
                cx,
                |t| t.pixel_perfect = !t.pixel_perfect,
            )),
            Tool::Eraser => items.push(toggle(
                "erase-all",
                mark("all visible layers"),
                tools.erase_all,
                t,
                cx,
                |t| t.erase_all = !t.erase_all,
            )),
            Tool::Picker => items.push(toggle(
                "pick-seen",
                mark("what is seen"),
                tools.pick_seen,
                t,
                cx,
                |t| t.pick_seen = !t.pick_seen,
            )),
            _ => {}
        }
        div()
            .h(px(30.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .children(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_steps_stay_in_range() {
        let mut t = Tools::default();
        resize_brush(&mut t, -5);
        assert_eq!(t.brush.size, 1);
        for _ in 0..100 {
            resize_brush(&mut t, 1);
        }
        assert_eq!(t.brush.size, MAX_SIZE);
        next_shape(&mut t);
        assert_eq!(t.brush.shape, Shape::Square);
        next_shape(&mut t);
        next_shape(&mut t);
        assert_eq!(t.brush.shape, Shape::Circle);
    }
}
