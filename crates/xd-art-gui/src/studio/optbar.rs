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
use xd_art_paint::symmetry::Mode as SymMode;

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

/// The entry after `now` in `all`, back to the first after the last.
fn next<T: Copy + PartialEq>(all: &[T], now: T) -> T {
    let i = all.iter().position(|x| *x == now).unwrap_or(0);
    all[(i + 1) % all.len()]
}

/// The picker's source on its button.
fn source_name(s: xd_art_paint::pick::Source) -> &'static str {
    use xd_art_paint::pick::Source;
    match s {
        Source::Layer => mark("from this layer"),
        Source::Seen => mark("from what is seen"),
        Source::Others => mark("from all but this layer"),
    }
}

/// The picker's channel on its button.
fn channel_name(c: xd_art_paint::pick::Channel) -> &'static str {
    use xd_art_paint::pick::Channel;
    match c {
        Channel::Color => mark("color, keep alpha"),
        Channel::Alpha => mark("alpha only"),
        Channel::Both => mark("color and alpha"),
    }
}

/// The picker's square on its button.
fn size_name(n: u8) -> &'static str {
    match n {
        3 => mark("average of 3x3"),
        5 => mark("average of 5x5"),
        _ => mark("one pixel"),
    }
}

/// Brush size up or down by one, within limits.
pub fn resize_brush(t: &mut Tools, by: i32) {
    t.brush.size = (t.brush.size as i32 + by).clamp(1, MAX_SIZE as i32) as u32;
}

fn shape_name(s: &Shape) -> &'static str {
    match s {
        Shape::Circle => mark("circle"),
        Shape::Square => mark("square"),
        Shape::Line { .. } => mark("line brush"),
        Shape::Custom(_) => mark("custom"),
    }
}

/// The next symmetry mode in the cycle off, left-right, top-bottom, both, radial.
pub fn next_symmetry(m: SymMode) -> SymMode {
    match m {
        SymMode::Off => SymMode::Horizontal,
        SymMode::Horizontal => SymMode::Vertical,
        SymMode::Vertical => SymMode::Both,
        SymMode::Both => SymMode::Radial(6),
        SymMode::Radial(_) => SymMode::Off,
    }
}

fn symmetry_name(m: SymMode) -> &'static str {
    match m {
        SymMode::Off => mark("no symmetry"),
        SymMode::Horizontal => mark("mirror left-right"),
        SymMode::Vertical => mark("mirror top-bottom"),
        SymMode::Both => mark("mirror both ways"),
        SymMode::Radial(_) => mark("radial"),
    }
}

impl Studio {
    fn symmetry_options(&self, items: &mut Vec<AnyElement>, t: Palette, cx: &mut Context<Self>) {
        let mode = self.tools.symmetry.mode;
        items.push(
            div()
                .id("symmetry")
                .px_2()
                .text_color(if mode == SymMode::Off {
                    t.muted
                } else {
                    t.text
                })
                .hover(|d| d.text_color(t.text))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tools.symmetry.mode = next_symmetry(s.tools.symmetry.mode);
                    cx.notify();
                }))
                .child(tr(symmetry_name(mode)).to_owned())
                .into_any_element(),
        );
        if let SymMode::Radial(n) = mode {
            items.push(stepper(
                "radial-copies",
                mark("copies"),
                u32::from(n),
                t,
                cx,
                |t, d| {
                    if let SymMode::Radial(n) = t.symmetry.mode {
                        t.symmetry.mode = SymMode::Radial((i32::from(n) + d).clamp(2, 32) as u8);
                    }
                },
            ));
        }
        if mode != SymMode::Off {
            let axis = self
                .doc()
                .map(|d| self.tools.symmetry_for(d).axis)
                .unwrap_or_default();
            let size = self.doc().map_or((0, 0), |d| d.sprite.size());
            // Axes are kept doubled; the steppers move whole pixels and show pixels.
            items.push(stepper(
                "axis-x",
                mark("axis x"),
                (axis.0.max(0) / 2) as u32,
                t,
                cx,
                move |t, d| {
                    let a = t.axis.unwrap_or((size.0 as i32, size.1 as i32));
                    t.axis = Some((a.0 + 2 * d, a.1));
                },
            ));
            items.push(stepper(
                "axis-y",
                mark("axis y"),
                (axis.1.max(0) / 2) as u32,
                t,
                cx,
                move |t, d| {
                    let a = t.axis.unwrap_or((size.0 as i32, size.1 as i32));
                    t.axis = Some((a.0, a.1 + 2 * d));
                },
            ));
            let centers = axis.0 % 2 == 1;
            items.push(toggle(
                "axis-odd",
                mark("through pixel centers"),
                centers,
                t,
                cx,
                move |t| {
                    let a = t.axis.unwrap_or((size.0 as i32, size.1 as i32));
                    let flip = |v: i32| if v % 2 == 1 { v - 1 } else { v + 1 };
                    t.axis = Some((flip(a.0), flip(a.1)));
                },
            ));
            items.push(toggle(
                "axis-center",
                mark("center"),
                self.tools.axis.is_none(),
                t,
                cx,
                |t| t.axis = None,
            ));
            // Through the middle of the view instead, for working on a part of a big
            // sprite.
            let b = self.canvas_bounds.get();
            let mid = (
                f32::from(b.size.width) / 2.0,
                f32::from(b.size.height) / 2.0,
            );
            let at = self.doc().map(|d| d.camera.to_sprite(mid));
            items.push(
                div()
                    .id("axis-view")
                    .px_2()
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(t.border)
                    .text_color(t.muted)
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(p) = at {
                            s.tools.axis =
                                Some(xd_art_paint::symmetry::Symmetry::around(mode, p).axis);
                        }
                        cx.notify();
                    }))
                    .child(tr(mark("center of the view")).to_owned())
                    .into_any_element(),
            );
        }
    }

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
                        s.brush_picker = !s.brush_picker;
                        s.ink_picker = false;
                        cx.notify();
                    }))
                    .child(tr(shape_name(&tools.brush.shape)).to_owned())
                    .into_any_element(),
            );
            if self.prefs.advanced {
                items.push(self.slot_bar(t, cx));
            }
            let colored = matches!(
                &tools.brush.shape,
                xd_art_paint::brush::Shape::Custom(m) if !m.colors.is_empty()
            );
            if colored && self.prefs.advanced {
                use xd_art_paint::brush::Align;
                items.push(toggle(
                    "brush-align",
                    mark("pattern from the canvas"),
                    tools.align == Align::Canvas,
                    t,
                    cx,
                    |t| {
                        t.align = match t.align {
                            Align::Dab => Align::Canvas,
                            Align::Canvas => Align::Dab,
                        };
                    },
                ));
            }
        }
        if self.prefs.advanced
            && (tools.tool.uses_brush() || matches!(tools.tool, Tool::Spray | Tool::Bucket))
        {
            if tools.tool != Tool::Eraser {
                let name = tools.inks.kind.name();
                items.push(
                    div()
                        .id("ink")
                        .px_2()
                        .text_color(t.muted)
                        .hover(|d| d.text_color(t.text))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.ink_picker = !s.ink_picker;
                            s.brush_picker = false;
                            cx.notify();
                        }))
                        .child(format!("{}: {}", tr("ink"), tr(name)))
                        .into_any_element(),
                );
            }
            self.symmetry_options(&mut items, t, cx);
        }
        if self.prefs.advanced && matches!(tools.tool, Tool::Pencil | Tool::Eraser) {
            use xd_art_paint::stabilize::Mode;
            let (lag, rope) = match tools.steady {
                Mode::Smooth(l) => (u32::from(l), 0),
                Mode::Rope(r) => (0, r),
                Mode::Off => (0, 0),
            };
            items.push(stepper(
                "steady-smooth",
                mark("smoothing"),
                lag,
                t,
                cx,
                |t, d| {
                    let now = match t.steady {
                        Mode::Smooth(l) => i32::from(l),
                        _ => 0,
                    };
                    let v = (now + d * 10).clamp(0, 90) as u8;
                    t.steady = if v == 0 { Mode::Off } else { Mode::Smooth(v) };
                },
            ));
            items.push(stepper("steady-rope", mark("rope"), rope, t, cx, |t, d| {
                let now = match t.steady {
                    Mode::Rope(r) => r as i32,
                    _ => 0,
                };
                let v = (now + d).clamp(0, 32) as u32;
                t.steady = if v == 0 { Mode::Off } else { Mode::Rope(v) };
            }));
        }
        match tools.tool {
            Tool::Pencil | Tool::Eraser if tools.brush.size > 1 && self.prefs.advanced => {
                items.push(toggle(
                    "speed-pressure",
                    mark("thinner when fast"),
                    tools.speed_pressure,
                    t,
                    cx,
                    |t| t.speed_pressure = !t.speed_pressure,
                ));
            }
            _ => {}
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
            Tool::Eraser => {
                items.push(toggle(
                    "erase-all",
                    mark("all visible layers"),
                    tools.erase_all,
                    t,
                    cx,
                    |t| t.erase_all = !t.erase_all,
                ));
                items.push(toggle(
                    "erase-only",
                    mark("only this color"),
                    tools.erase_only,
                    t,
                    cx,
                    |t| t.erase_only = !t.erase_only,
                ));
            }
            Tool::Bucket => {
                items.push(stepper(
                    "fill-tolerance",
                    mark("tolerance"),
                    u32::from(tools.fill.tolerance),
                    t,
                    cx,
                    |t, d| {
                        t.fill.tolerance =
                            (i32::from(t.fill.tolerance) + d * 4).clamp(0, 255) as u8;
                    },
                ));
                items.push(stepper(
                    "fill-cell",
                    mark("stop at cells of"),
                    tools.fill.cell.map_or(0, |c| c.0),
                    t,
                    cx,
                    |t, d| {
                        let n = (t.fill.cell.map_or(0, |c| c.0 as i32) + d).clamp(0, 256) as u32;
                        t.fill.cell = (n > 0).then_some((n, n));
                    },
                ));
                items.push(toggle(
                    "fill-contiguous",
                    mark("connected only"),
                    tools.fill.contiguous,
                    t,
                    cx,
                    |t| {
                        t.fill.contiguous = !t.fill.contiguous;
                    },
                ));
                let seen = tools.fill.source == xd_art_paint::fill::Source::Composite;
                items.push(toggle(
                    "fill-seen",
                    mark("what is seen"),
                    seen,
                    t,
                    cx,
                    |t| {
                        t.fill.source = match t.fill.source {
                            xd_art_paint::fill::Source::Layer => {
                                xd_art_paint::fill::Source::Composite
                            }
                            xd_art_paint::fill::Source::Composite => {
                                xd_art_paint::fill::Source::Layer
                            }
                        };
                    },
                ));
            }
            Tool::Rect | Tool::Ellipse | Tool::Polygon => {
                items.push(toggle("filled", mark("filled"), tools.filled, t, cx, |t| {
                    t.filled = !t.filled
                }));
                if tools.tool == Tool::Polygon {
                    let nonzero = tools.fill_rule == xd_art_paint::polygon::Rule::NonZero;
                    items.push(toggle(
                        "fill-rule",
                        mark("fill where it crosses itself"),
                        nonzero,
                        t,
                        cx,
                        |t| {
                            use xd_art_paint::polygon::Rule;
                            t.fill_rule = match t.fill_rule {
                                Rule::EvenOdd => Rule::NonZero,
                                Rule::NonZero => Rule::EvenOdd,
                            };
                        },
                    ));
                }
                if tools.tool == Tool::Rect {
                    items.push(stepper(
                        "radius",
                        mark("corners"),
                        tools.radius,
                        t,
                        cx,
                        |t, d| {
                            t.radius = (t.radius as i32 + d).clamp(0, 64) as u32;
                        },
                    ));
                }
            }
            Tool::Gradient => {
                let radial = tools.gradient == xd_art_paint::gradient::Shape::Radial;
                items.push(toggle(
                    "gradient-radial",
                    mark("radial"),
                    radial,
                    t,
                    cx,
                    |t| {
                        t.gradient = match t.gradient {
                            xd_art_paint::gradient::Shape::Linear => {
                                xd_art_paint::gradient::Shape::Radial
                            }
                            xd_art_paint::gradient::Shape::Radial => {
                                xd_art_paint::gradient::Shape::Linear
                            }
                        };
                    },
                ));
                items.push(stepper(
                    "gradient-steps",
                    mark("bands"),
                    tools.steps,
                    t,
                    cx,
                    |t, d| {
                        t.steps = (t.steps as i32 + d).clamp(2, 32) as u32;
                    },
                ));
                let dithered = tools.dither != xd_art_core::settings::DitherMode::None;
                items.push(toggle(
                    "gradient-dither",
                    mark("dither"),
                    dithered,
                    t,
                    cx,
                    |t| {
                        t.dither = if t.dither == xd_art_core::settings::DitherMode::None {
                            xd_art_core::settings::DitherMode::Bayer4
                        } else {
                            xd_art_core::settings::DitherMode::None
                        };
                    },
                ));
            }
            Tool::Spray => {
                items.push(stepper(
                    "spray-radius",
                    mark("radius"),
                    tools.spray_radius,
                    t,
                    cx,
                    |t, d| {
                        t.spray_radius = (t.spray_radius as i32 + d).clamp(1, 64) as u32;
                    },
                ));
                items.push(stepper(
                    "spray-density",
                    mark("dots"),
                    tools.spray_density,
                    t,
                    cx,
                    |t, d| {
                        t.spray_density = (t.spray_density as i32 + d * 2).clamp(1, 200) as u32;
                    },
                ));
                items.push(stepper(
                    "spray-speed",
                    mark("dabs a second at rest"),
                    tools.spray_speed,
                    t,
                    cx,
                    |t, d| {
                        t.spray_speed = (t.spray_speed as i32 + d * 5).clamp(0, 100) as u32;
                    },
                ));
                items.push(toggle(
                    "spray-seed",
                    mark("same dots every time"),
                    tools.spray_seed.is_some(),
                    t,
                    cx,
                    |t| {
                        t.spray_seed = if t.spray_seed.is_some() {
                            None
                        } else {
                            Some(1)
                        };
                    },
                ));
                if let Some(seed) = tools.spray_seed {
                    items.push(stepper(
                        "spray-seed-n",
                        mark("seed"),
                        u32::try_from(seed).unwrap_or(u32::MAX),
                        t,
                        cx,
                        |t, d| {
                            t.spray_seed = t
                                .spray_seed
                                .map(|v| v.saturating_add_signed(d.into()).max(1));
                        },
                    ));
                }
            }
            Tool::Smudge => {
                use xd_art_paint::retouch::Kind;
                for (id, label, mode) in [
                    ("touch-smudge", mark("smudge"), None),
                    ("touch-blur", mark("blur"), Some(Kind::Blur)),
                    ("touch-jumble", mark("jumble"), Some(Kind::Jumble)),
                ] {
                    items.push(toggle(id, label, tools.retouch == mode, t, cx, move |t| {
                        t.retouch = mode;
                    }));
                }
                if tools.retouch.is_none() {
                    items.push(stepper(
                        "smudge",
                        mark("strength"),
                        u32::from(tools.smudge),
                        t,
                        cx,
                        |t, d| {
                            t.smudge = (i32::from(t.smudge) + d * 16).clamp(0, 255) as u8;
                        },
                    ));
                }
            }
            Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso | Tool::Wand => {
                use xd_art_doc::selection::Op;
                if tools.tool == Tool::SelectRect {
                    items.push(stepper(
                        "select-cells",
                        mark("whole cells of"),
                        tools.select_cells,
                        t,
                        cx,
                        |t, d| {
                            t.select_cells = (t.select_cells as i32 + d).clamp(0, 512) as u32;
                        },
                    ));
                }
                for (id, label, o) in [
                    ("op-replace", mark("replace"), Op::Replace),
                    ("op-add", mark("add"), Op::Add),
                    ("op-subtract", mark("subtract"), Op::Subtract),
                    ("op-intersect", mark("intersect"), Op::Intersect),
                ] {
                    items.push(toggle(id, label, tools.select_op == o, t, cx, move |t| {
                        t.select_op = o
                    }));
                }
                if tools.tool == Tool::Lasso {
                    items.push(toggle(
                        "lasso-clicks",
                        mark("corner by corner"),
                        tools.lasso_clicks,
                        t,
                        cx,
                        |t| {
                            t.lasso_clicks = !t.lasso_clicks;
                        },
                    ));
                }
                if tools.tool == Tool::Wand {
                    items.push(stepper(
                        "wand-tolerance",
                        mark("tolerance"),
                        u32::from(tools.wand.tolerance),
                        t,
                        cx,
                        |t, d| {
                            t.wand.tolerance =
                                (i32::from(t.wand.tolerance) + d * 4).clamp(0, 255) as u8;
                        },
                    ));
                    items.push(toggle(
                        "wand-contiguous",
                        mark("connected only"),
                        tools.wand.contiguous,
                        t,
                        cx,
                        |t| {
                            t.wand.contiguous = !t.wand.contiguous;
                        },
                    ));
                }
            }
            Tool::Move => {
                items.push(toggle(
                    "move-outline",
                    mark("only the selection outline"),
                    tools.move_outline,
                    t,
                    cx,
                    |t| {
                        t.move_outline = !t.move_outline;
                    },
                ));
                use super::input::PasteMode;
                for (id, label, mode) in [
                    (
                        "paste-clear",
                        mark("clear shows through"),
                        PasteMode::Transparent,
                    ),
                    ("paste-opaque", mark("opaque"), PasteMode::Opaque),
                    (
                        "paste-key",
                        mark("background color shows through"),
                        PasteMode::KeyBackground,
                    ),
                ] {
                    items.push(toggle(id, label, tools.paste == mode, t, cx, move |t| {
                        t.paste = mode;
                    }));
                }
                items.push(toggle(
                    "move-pick",
                    mark("pick the layer"),
                    tools.move_pick,
                    t,
                    cx,
                    |t| t.move_pick = !t.move_pick,
                ));
                items.push(toggle(
                    "move-wrap",
                    mark("wrap around the edges"),
                    tools.move_wrap,
                    t,
                    cx,
                    |t| t.move_wrap = !t.move_wrap,
                ));
            }
            Tool::Picker => {
                use xd_art_paint::pick::{Channel, SIZES, Source};
                items.push(toggle(
                    "pick-from",
                    source_name(tools.pick_from),
                    tools.pick_from != Source::Seen,
                    t,
                    cx,
                    move |t| t.pick_from = next(&Source::ALL, t.pick_from),
                ));
                items.push(toggle(
                    "pick-channel",
                    channel_name(tools.pick_channel),
                    tools.pick_channel != Channel::Both,
                    t,
                    cx,
                    move |t| t.pick_channel = next(&Channel::ALL, t.pick_channel),
                ));
                items.push(toggle(
                    "pick-size",
                    size_name(tools.pick_size),
                    tools.pick_size > 1,
                    t,
                    cx,
                    move |t| t.pick_size = next(&SIZES, t.pick_size),
                ));
                let indexed = self
                    .doc()
                    .is_some_and(|d| d.sprite.mode() == xd_art_doc::color::ColorMode::Indexed);
                if indexed && tools.pick_size > 1 {
                    items.push(
                        div()
                            .text_color(t.muted)
                            .child(
                                tr(mark("the average takes the closest palette color")).to_owned(),
                            )
                            .into_any_element(),
                    );
                }
            }
            _ => {}
        }
        // What the right button does here; Shift and a click sets it for every tool.
        if tools.tool.picks_with_alt() {
            let right = tools.right_for(tools.tool);
            let tool = tools.tool;
            items.push(
                div()
                    .id("right-button")
                    .px_2()
                    .text_color(if tools.right.contains_key(&tool) {
                        t.text
                    } else {
                        t.muted
                    })
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                        let next = s.tools.right_for(tool).next();
                        if e.modifiers().shift {
                            s.tools.right_default = next;
                            s.tools.right.clear();
                        } else {
                            s.tools.right.insert(tool, next);
                        }
                        cx.notify();
                    }))
                    .tooltip(xd_art_ui::widgets::Tooltip::text(
                        tr(mark(
                            "click to change for this tool, Shift and click for every tool",
                        ))
                        .to_owned(),
                        None,
                        t,
                    ))
                    .child(tr(right.name()).to_owned())
                    .into_any_element(),
            );
        }
        // Back to this tool's defaults; shown only when something differs from them.
        let mut fresh = tools.clone();
        fresh.reset_tool();
        if fresh != *tools {
            items.push(
                div()
                    .id("tool-reset")
                    .px_2()
                    .text_color(t.muted)
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.tools.reset_tool();
                        cx.notify();
                    }))
                    .child(tr("reset this tool").to_owned())
                    .into_any_element(),
            );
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
    fn symmetry_cycles_and_centers_on_the_sprite() {
        let mut m = SymMode::Off;
        for _ in 0..5 {
            m = next_symmetry(m);
        }
        assert_eq!(m, SymMode::Off);
        let d = crate::studio::input::tests::doc();
        let mut t = Tools::default();
        assert_eq!(t.symmetry_for(&d).axis, (16, 16));
        t.axis = Some((3, 4));
        assert_eq!(t.symmetry_for(&d).axis, (3, 4));
    }

    #[test]
    fn brush_steps_stay_in_range() {
        let mut t = Tools::default();
        resize_brush(&mut t, -5);
        assert_eq!(t.brush.size, 1);
        for _ in 0..100 {
            resize_brush(&mut t, 1);
        }
        assert_eq!(t.brush.size, MAX_SIZE);
    }
}
