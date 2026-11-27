//! Tools from scripts, in Studio.
//!
//! A tool script (one whose header names its `tools`) is started like a listener and
//! its tools get buttons after Studio's own in the tool bar, with their options in the
//! options bar. While one is active, a press on the canvas opens a stroke on the
//! active layer, as Studio's tools do, and every pointer event goes to the script; the
//! marks it answers are drawn into that stroke through the engine, as they come, and
//! the release closes it: one gesture, one undo step. Choosing any other tool hands the
//! canvas back to Studio's tools.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_lua::studio::tooling::{Answer, Mark, Phase, Pointer, ToolScript};
use xd_art_paint::brush::{Brush, Shape};
use xd_art_paint::stroke::Stroke;
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::theme::Palette;
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::input::{self, Button};
use super::tool::Tool;

/// A gesture of a script tool, press to release.
pub struct Gesture {
    stroke: Stroke,
    script: usize,
    tool: usize,
    /// Events sent whose marks have not come back yet.
    waiting: usize,
    /// The button came up; the stroke ends when every answer is in.
    released: bool,
}

/// The brush a mark asks for.
fn brush(name: &str, size: u32, angle: u16, fallback: u32) -> Brush {
    let shape = match name {
        "square" => Shape::Square,
        "line" => Shape::Line { angle },
        _ => Shape::Circle,
    };
    Brush {
        shape,
        size: if size == 0 {
            fallback
        } else {
            size.min(xd_art_paint::brush::MAX_SIZE)
        },
    }
}

impl Studio {
    /// Starts a tool script and adds its tools.
    pub(crate) fn load_tools(
        &mut self,
        code: String,
        name: String,
        rules: xd_art_lua::studio::Rules,
        cx: &mut Context<Self>,
    ) {
        if self.tool_scripts.iter().any(|t| t.name == name) {
            self.notice = Some(fill(tr("{0} is already loaded"), &[&name]).into());
            cx.notify();
            return;
        }
        match ToolScript::start(code, name.clone(), rules) {
            Ok(t) => {
                let names: Vec<String> = t.tools.iter().map(|x| x.name.clone()).collect();
                self.tool_options.push(
                    t.tools
                        .iter()
                        .map(|x| {
                            x.options
                                .iter()
                                .map(|(id, _, v)| (id.clone(), v.clone()))
                                .collect()
                        })
                        .collect(),
                );
                self.tool_scripts.push(t);
                self.notice = Some(fill(tr("tools added: {0}"), &[&names.join(", ")]).into());
            }
            Err(e) => self.notice = Some(fill(tr("script {0} failed: {1}"), &[&name, &e]).into()),
        }
        cx.notify();
    }

    /// Takes Studio's own tool `t`, leaving any script tool.
    pub(crate) fn select_tool(&mut self, t: Tool) {
        self.script_tool = None;
        self.tools.select(t);
    }

    /// The event for the active script tool at `p`.
    fn script_pointer(
        &self,
        phase: Phase,
        p: &input::Pointer,
        script: usize,
        tool: usize,
    ) -> Pointer {
        let options = self
            .tool_options
            .get(script)
            .and_then(|s| s.get(tool))
            .cloned()
            .unwrap_or_default();
        Pointer {
            phase,
            at: p.at,
            shift: p.shift,
            alt: p.alt,
            size: self.tools.brush.size,
            color: match p.button {
                Button::Primary => self.tools.fg,
                Button::Secondary => self.tools.bg,
            },
            options,
        }
    }

    /// A press while a script tool is active: opens the stroke and asks the script.
    /// Returns whether a script tool took it.
    pub(crate) fn script_press(&mut self, p: &input::Pointer, cx: &mut Context<Self>) -> bool {
        let Some((script, tool)) = self.script_tool else {
            return false;
        };
        let Some(d) = self.docs.get_mut(self.active) else {
            return true;
        };
        let Some(layer) = d.layer else {
            self.notice = Some(tr("pick a layer to draw on").into());
            cx.notify();
            return true;
        };
        let opts = self.tools.options(d, p.button);
        let label = self.tool_scripts[script].tools[tool].name.clone();
        let frame = d.frame;
        match Stroke::begin(&mut d.sprite, layer, frame, &opts, &label) {
            Ok(stroke) => {
                let snapshot = d.sprite.clone();
                let e = self.script_pointer(Phase::Press, p, script, tool);
                self.tool_scripts[script].send(tool, e, Some(&snapshot));
                self.gesture = Some(Gesture {
                    stroke,
                    script,
                    tool,
                    waiting: 1,
                    released: false,
                });
                self.poll_tool_marks(cx);
            }
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        cx.notify();
        true
    }

    /// A move with the button down, during a script tool's gesture.
    pub(crate) fn script_drag(&mut self, p: &input::Pointer) -> bool {
        let Some(g) = &self.gesture else { return false };
        let e = self.script_pointer(Phase::Drag, p, g.script, g.tool);
        self.tool_scripts[g.script].send(g.tool, e, None);
        if let Some(g) = &mut self.gesture {
            g.waiting += 1;
        }
        true
    }

    /// The release that ends a script tool's gesture.
    pub(crate) fn script_release(&mut self, p: &input::Pointer, cx: &mut Context<Self>) -> bool {
        let Some(g) = &self.gesture else { return false };
        let e = self.script_pointer(Phase::Release, p, g.script, g.tool);
        self.tool_scripts[g.script].send(g.tool, e, None);
        if let Some(g) = &mut self.gesture {
            g.waiting += 1;
            g.released = true;
        }
        self.poll_tool_marks(cx);
        true
    }

    /// Draws the marks that came back, and closes the stroke once the release's answer is
    /// in. Keeps polling while answers are still on their way.
    pub(crate) fn poll_tool_marks(&mut self, cx: &mut Context<Self>) {
        let Some(g) = &mut self.gesture else { return };
        let Some(d) = self.docs.get_mut(self.active) else {
            return;
        };
        let script = &self.tool_scripts[g.script];
        let size = self.tools.brush.size;
        let mut drew = false;
        while let Ok(a) = script.answers.try_recv() {
            g.waiting = g.waiting.saturating_sub(1);
            match a {
                Answer::Marks(marks) => {
                    for m in marks {
                        drew = true;
                        match m {
                            Mark::Stamp {
                                at,
                                brush: b,
                                size: n,
                                angle,
                                color,
                            } => {
                                g.stroke.set_brush(&brush(&b, n, angle, size));
                                if let Some(c) = color {
                                    g.stroke.set_color(d.sprite.value(c));
                                }
                                g.stroke.stamp(&mut d.sprite, &[at]);
                            }
                            Mark::Line {
                                a,
                                b: to,
                                brush: b,
                                size: n,
                                color,
                            } => {
                                g.stroke.set_brush(&brush(&b, n, 0, size));
                                if let Some(c) = color {
                                    g.stroke.set_color(d.sprite.value(c));
                                }
                                g.stroke.line(&mut d.sprite, a, to);
                            }
                            Mark::Pixel { at, color } => {
                                if let Some(c) = color {
                                    g.stroke.set_color(d.sprite.value(c));
                                }
                                g.stroke.pixels(&mut d.sprite, &[at]);
                            }
                        }
                    }
                }
                Answer::Disabled(why) => {
                    let name = script.tools[g.tool].name.clone();
                    self.console
                        .push(&script.name, super::console::Level::Error, &why);
                    self.notice =
                        Some(fill(tr("tool {0} was switched off: {1}"), &[&name, &why]).into());
                    self.script_tool = None;
                    self.tools.select(Tool::Pencil);
                }
            }
        }
        if drew {
            d.refresh();
        }
        let done = g.released && g.waiting == 0;
        if done && let Some(g) = self.gesture.take() {
            if let Some(d) = self.docs.get_mut(self.active) {
                g.stroke.end(&mut d.sprite);
                d.refresh();
            }
        } else if self.gesture.is_some() {
            // Answers still on their way: look again shortly.
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                this.update(cx, |s, cx| s.poll_tool_marks(cx)).ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// The script tools' buttons, after Studio's own.
    pub(crate) fn script_tool_buttons(
        &self,
        side: f32,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (si, s) in self.tool_scripts.iter().enumerate() {
            for (ti, tool) in s.tools.iter().enumerate() {
                let on = self.script_tool == Some((si, ti));
                let icon = tool.icon.clone().unwrap_or_else(|| "pencil".into());
                out.push(
                    div()
                        .id(("script-tool", si * 64 + ti))
                        .size(px(side))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .when(on, |d| d.bg(t.elevated))
                        .hover(|d| d.bg(t.elevated))
                        .child(
                            gpui::svg()
                                .path(xd_art_ui::assets::icon(&icon))
                                .size(px((side * 0.54).round()))
                                .text_color(if on { t.accent } else { t.muted }),
                        )
                        .tooltip(Tooltip::text(tool.name.clone(), None, t))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.script_tool = Some((si, ti));
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The active script tool's options, for the options bar.
    pub(crate) fn script_tool_options(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (si, ti) = self.script_tool?;
        let spec = self.tool_scripts.get(si)?.tools.get(ti)?;
        let values = self.tool_options.get(si)?.get(ti)?;
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(form::label(spec.name.clone(), t));
        let row = row.children(spec.options.iter().enumerate().map(|(i, (id, kind, _))| {
            let value = values
                .iter()
                .find(|(k, _)| k == id)
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let n = si * 4096 + ti * 64 + i;
            // The values are kept in the order the tool lists its options.
            let set = move |s: &mut Studio, v: String| {
                if let Some(slot) = s
                    .tool_options
                    .get_mut(si)
                    .and_then(|x| x.get_mut(ti))
                    .and_then(|o| o.get_mut(i))
                {
                    slot.1 = v;
                }
            };
            match kind.as_str() {
                "check" => {
                    let on = value == "true";
                    form::checkbox(("script-tool-opt", n), on, id.clone(), t)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            set(s, (!on).to_string());
                            cx.notify();
                        }))
                        .into_any_element()
                }
                _ => {
                    let v: f64 = value.parse().unwrap_or(0.0);
                    let (minus, num, plus) = form::stepper("script-tool-step", value.clone(), t);
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_color(t.muted).child(id.clone()))
                        .child(minus.id(("script-tool-minus", n)).on_click(cx.listener(
                            move |s, _, _, cx| {
                                set(s, format_number(v - 1.0));
                                cx.notify();
                            },
                        )))
                        .child(num)
                        .child(plus.id(("script-tool-plus", n)).on_click(cx.listener(
                            move |s, _, _, cx| {
                                set(s, format_number(v + 1.0));
                                cx.notify();
                            },
                        )))
                        .into_any_element()
                }
            }
        }));
        Some(row.into_any_element())
    }
}

/// A number as an option value: whole numbers without a point.
fn format_number(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_choose_their_brush() {
        assert_eq!(brush("line", 3, 45, 1).shape, Shape::Line { angle: 45 });
        assert_eq!(
            brush("square", 0, 0, 5).size,
            5,
            "the brush size when none is given"
        );
        assert_eq!(brush("blob", 2, 0, 1).shape, Shape::Circle);
        assert_eq!(format_number(3.0), "3");
        assert_eq!(format_number(0.5), "0.5");
    }
}
