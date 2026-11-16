//! The layers panel: the layer tree top to bottom, with visibility and lock switches.
//! Every change goes through [`apply`], which works on a session alone, so it is tested
//! without a window.

use gpui::{AnyElement, Context, MouseButton, div, prelude::*, px, svg};
use xd_art_doc::layer::LayerId;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::assets::icon;
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::{Tooltip, icon_button};

use super::Studio;
use super::session::Session;

/// A change made from the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Make a layer the one drawn on.
    Select(LayerId),
    /// Show or hide a layer.
    Visible(LayerId),
    /// Lock or unlock a layer.
    Lock(LayerId),
    /// A new image layer above the active one.
    AddLayer,
    /// A new group above the active layer.
    AddGroup,
}

/// Where a new layer goes: in the active layer's parent, right above it.
fn above_active(doc: &Session) -> (Option<LayerId>, usize) {
    let s = &doc.sprite;
    let Some(l) = doc.layer.and_then(|id| s.layer(id)) else {
        return (None, s.children(None).len());
    };
    let at = s
        .children(l.parent)
        .iter()
        .position(|&c| c == l.id)
        .map_or(0, |p| p + 1);
    (l.parent, at)
}

/// Applies `op` to `doc`. Returns whether the picture may have changed.
///
/// # Errors
///
/// The sprite refused the change; the message is short and in English.
pub fn apply(doc: &mut Session, op: Op) -> Result<bool, String> {
    let s = &mut doc.sprite;
    let n = s.tree().len() + 1;
    match op {
        Op::Select(id) => {
            if s.layer(id).is_some_and(|l| !l.is_group()) {
                doc.layer = Some(id);
            }
            Ok(false)
        }
        Op::Visible(id) => {
            let v = s.layer(id).ok_or("no layer")?.visible;
            s.set_layer(id, Some(!v), None, None, None)
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
        Op::Lock(id) => {
            let v = s.layer(id).ok_or("no layer")?.locked;
            s.set_layer(id, None, Some(!v), None, None)
                .map_err(|e| e.to_string())?;
            Ok(false)
        }
        Op::AddLayer | Op::AddGroup => {
            let (parent, at) = above_active(doc);
            let s = &mut doc.sprite;
            let made = if op == Op::AddLayer {
                s.add_layer(&fill(tr("layer {0}"), &[&n]), parent, at)
            } else {
                s.add_group(&fill(tr("group {0}"), &[&n]), parent, at)
            }
            .map_err(|e| e.to_string())?;
            if op == Op::AddLayer {
                doc.layer = Some(made);
            }
            Ok(true)
        }
    }
}

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The layer.
    pub id: LayerId,
    /// How deep inside groups it is.
    pub depth: usize,
    /// Its name.
    pub name: String,
    /// It is a group.
    pub group: bool,
    /// Shown.
    pub visible: bool,
    /// Locked.
    pub locked: bool,
    /// It is the layer drawn on.
    pub active: bool,
}

/// The lines of the panel, top to bottom.
#[must_use]
pub fn rows(doc: &Session) -> Vec<Row> {
    let s = &doc.sprite;
    s.tree()
        .into_iter()
        .filter_map(|(id, depth)| {
            let l = s.layer(id)?;
            Some(Row {
                id,
                depth,
                name: l.name.clone(),
                group: l.is_group(),
                visible: l.visible,
                locked: l.locked,
                active: doc.layer == Some(id),
            })
        })
        .collect()
}

impl Studio {
    /// Applies a layer change to the active document and shows any error.
    pub(crate) fn layer_op(&mut self, op: Op, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        match apply(doc, op) {
            Ok(true) => doc.refresh(),
            Ok(false) => {}
            Err(e) => self.notice = Some(tr(&e).to_owned().into()),
        }
        cx.notify();
    }

    /// The layers panel.
    pub(crate) fn layers_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let lines = rows(doc).into_iter().enumerate().map(|(i, r)| {
            let id = r.id;
            let switch = |key: usize, name: &str, on: bool, op: Op| {
                icon_button(("layer-switch", i * 4 + key), name, false, t)
                    .size(px(20.0))
                    .when(!on, |d| d.opacity(0.5))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.layer_op(op, cx);
                        }),
                    )
            };
            div()
                .id(("layer-row", i))
                .h(px(24.0))
                .flex()
                .items_center()
                .gap_1()
                .pr_2()
                .when(r.active, |d| d.bg(t.elevated))
                .hover(|d| d.bg(t.elevated))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, _, cx| s.layer_op(Op::Select(id), cx)),
                )
                .child(switch(
                    0,
                    if r.visible { "eye" } else { "eye-off" },
                    r.visible,
                    Op::Visible(id),
                ))
                .child(switch(1, "lock", r.locked, Op::Lock(id)))
                .child(div().w(px(12.0 * r.depth as f32)))
                .when(r.group, |d| {
                    d.child(
                        svg()
                            .path(icon("folder"))
                            .size(px(12.0))
                            .text_color(t.muted),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_color(if r.active { t.text } else { t.muted })
                        .child(r.name),
                )
        });
        let tool = |id: &'static str, name: &str, tip: &'static str, op: Op| {
            icon_button(id, name, false, t)
                .tooltip(Tooltip::text(tr(tip), None, t))
                .on_click(cx.listener(move |s, _, _, cx| s.layer_op(op, cx)))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .child(
                div()
                    .id("layer-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .children(lines),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .p_1()
                    .border_t_1()
                    .border_color(t.border)
                    .child(tool("layer-add", "plus", mark("new layer"), Op::AddLayer))
                    .child(tool("group-add", "folder", mark("new group"), Op::AddGroup)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        Session::blank(4, 4, ColorMode::Rgba, 1).unwrap()
    }

    #[test]
    fn new_layers_go_above_the_active_one_and_become_active() {
        let mut d = doc();
        let first = d.layer.unwrap();
        apply(&mut d, Op::AddLayer).unwrap();
        let second = d.layer.unwrap();
        assert_ne!(first, second);
        apply(&mut d, Op::Select(first)).unwrap();
        apply(&mut d, Op::AddLayer).unwrap();
        let r = rows(&d);
        let order: Vec<LayerId> = r.iter().map(|r| r.id).collect();
        // Top to bottom: second, the new one, first.
        assert_eq!(order[0], second);
        assert_eq!(order[2], first);
        assert!(r[1].active);
    }

    #[test]
    fn groups_cannot_be_drawn_on() {
        let mut d = doc();
        let before = d.layer;
        apply(&mut d, Op::AddGroup).unwrap();
        let g = rows(&d).into_iter().find(|r| r.group).unwrap();
        apply(&mut d, Op::Select(g.id)).unwrap();
        assert_eq!(d.layer, before);
    }

    #[test]
    fn switches_flip_and_undo() {
        let mut d = doc();
        let l = d.layer.unwrap();
        assert!(apply(&mut d, Op::Visible(l)).unwrap());
        assert!(!rows(&d)[0].visible);
        apply(&mut d, Op::Lock(l)).unwrap();
        assert!(rows(&d)[0].locked);
        d.sprite.undo();
        d.sprite.undo();
        assert!(rows(&d)[0].visible && !rows(&d)[0].locked);
    }
}
