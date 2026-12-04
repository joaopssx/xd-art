//! The layers panel: the layer tree top to bottom, with visibility and lock switches,
//! the active layer's opacity and blend mode, renaming by double click and reordering
//! by dragging. Every change goes through [`apply`], which works on a session alone, so
//! it is tested without a window.

use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px, svg};
use xd_art_doc::layer::{Blend, LayerId};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::assets::icon;
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::{Tooltip, icon_button};

use super::Studio;
use super::field::Target;
use super::session::Session;

/// A change made from the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Make a layer the one drawn on.
    Select(LayerId),
    /// Show or hide a layer.
    Visible(LayerId),
    /// Lock or unlock a layer.
    Lock(LayerId),
    /// Show only this layer (and the groups around it); again shows every layer.
    Solo(LayerId),
    /// Lock every other layer; again unlocks them all.
    LockOthers(LayerId),
    /// A new image layer above the active one.
    AddLayer,
    /// A new group above the active layer.
    AddGroup,
    /// A new name.
    Rename(LayerId, String),
    /// A new opacity.
    Opacity(LayerId, u8),
    /// A new blend mode.
    Blend(LayerId, Blend),
    /// Put the first layer where the second one is: inside it when it is a group,
    /// right above it otherwise.
    Drop(LayerId, LayerId),
    /// Open or close a group in the panel.
    Collapse(LayerId),
    /// Copy the active layer right above it.
    Duplicate,
    /// Remove the active layer.
    Remove,
    /// Merge the active layer into the one below.
    MergeDown,
    /// One layer with what is seen.
    Flatten,
    /// One layer with what is seen, hidden layers kept as they are.
    FlattenKeepHidden,
    /// Switch whether the active group passes its layers through.
    PassThrough,
}

/// Shows only image layer `id` and the groups around it, hiding the other image layers,
/// as one undo step. When that is already so, shows every layer instead.
///
/// # Errors
///
/// No such layer.
pub fn solo(s: &mut xd_art_doc::sprite::Sprite, id: LayerId) -> xd_art_doc::Result<()> {
    s.layer(id).ok_or(xd_art_doc::Error::NoLayer(id.0))?;
    let images = s.image_layers();
    let visible =
        |s: &xd_art_doc::sprite::Sprite, l: LayerId| s.layer(l).is_some_and(|x| x.visible);
    let alone = s.is_shown(id) && images.iter().all(|&l| l == id || !visible(s, l));
    s.begin("solo");
    for &l in &images {
        s.set_layer(l, Some(alone || l == id), None, None, None)?;
    }
    // The groups around it are shown, or it would stay hidden.
    let mut at = s.layer(id).and_then(|x| x.parent);
    while let Some(g) = at {
        s.set_layer(g, Some(true), None, None, None)?;
        at = s.layer(g).and_then(|x| x.parent);
    }
    s.commit();
    Ok(())
}

/// Locks every image layer but `id`, as one undo step; when they all are already
/// locked, unlocks every layer instead.
///
/// # Errors
///
/// No such layer.
pub fn lock_others(s: &mut xd_art_doc::sprite::Sprite, id: LayerId) -> xd_art_doc::Result<()> {
    s.layer(id).ok_or(xd_art_doc::Error::NoLayer(id.0))?;
    let others: Vec<LayerId> = s.image_layers().into_iter().filter(|&l| l != id).collect();
    let all_locked = others.iter().all(|&l| s.layer(l).is_some_and(|x| x.locked));
    s.begin("lock others");
    for l in others {
        s.set_layer(l, None, Some(!all_locked), None, None)?;
    }
    if all_locked {
        s.set_layer(id, None, Some(false), None, None)?;
    }
    s.commit();
    Ok(())
}

/// The image layer above (`up`) or below the active one that can be drawn on: shown,
/// with its groups, and not locked. `None` at the end of the stack.
#[must_use]
pub fn next_layer(doc: &Session, up: bool) -> Option<LayerId> {
    let s = &doc.sprite;
    let all = s.image_layers();
    let usable = |l: LayerId| s.is_shown(l) && s.layer(l).is_some_and(|x| !x.locked);
    let at = doc.layer.and_then(|a| all.iter().position(|&l| l == a));
    let list: Vec<LayerId> = match (at, up) {
        (Some(i), true) => all[i + 1..].to_vec(),
        (Some(i), false) => all[..i].iter().rev().copied().collect(),
        (None, true) => all.clone(),
        (None, false) => all.iter().rev().copied().collect(),
    };
    list.into_iter().find(|&l| usable(l))
}

/// The topmost shown image layer with a pixel that is not fully transparent at `p` in
/// `frame`. A layer, group or cel at opacity 0 cannot be seen, so it is passed over.
#[must_use]
pub fn layer_at(s: &xd_art_doc::sprite::Sprite, frame: usize, p: (i32, i32)) -> Option<LayerId> {
    let seen = |l: LayerId| {
        let mut at = Some(l);
        while let Some(id) = at {
            match s.layer(id) {
                Some(x) if x.opacity > 0 => at = x.parent,
                _ => return false,
            }
        }
        true
    };
    s.image_layers().into_iter().rev().find(|&l| {
        s.is_shown(l)
            && seen(l)
            && s.cel(l, frame).is_some_and(|c| c.opacity > 0)
            && s.cel(l, frame)
                .zip(s.cel_image(l, frame))
                .is_some_and(|(c, img)| {
                    img.get(p.0 - c.x, p.1 - c.y)
                        .is_some_and(|v| s.rgba(v)[3] != 0)
                })
    })
}

/// Where a new layer goes: in the active layer's parent, right above it.
fn above_active(doc: &Session) -> (Option<LayerId>, usize) {
    let s = &doc.sprite;
    let Some(l) = doc.layer.and_then(|id| s.layer(id)) else {
        return (None, s.children(None).len());
    };
    (l.parent, above(doc, l.id))
}

/// The position right above `id` among its siblings.
fn above(doc: &Session, id: LayerId) -> usize {
    let s = &doc.sprite;
    let parent = s.layer(id).and_then(|l| l.parent);
    s.children(parent)
        .iter()
        .position(|&c| c == id)
        .map_or(0, |p| p + 1)
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Applies `op` to `doc`. Returns whether the picture may have changed.
///
/// # Errors
///
/// The sprite refused the change; the message is short and in English.
pub fn apply(doc: &mut Session, op: Op) -> Result<bool, String> {
    let n = doc.sprite.tree().len() + 1;
    let s = &mut doc.sprite;
    match op {
        Op::Select(id) => {
            if s.layer(id).is_some_and(|l| !l.is_group()) {
                doc.layer = Some(id);
            }
            Ok(false)
        }
        Op::Visible(id) => {
            let v = s.layer(id).ok_or("no layer")?.visible;
            s.set_layer(id, Some(!v), None, None, None).map_err(err)?;
            Ok(true)
        }
        Op::Lock(id) => {
            let v = s.layer(id).ok_or("no layer")?.locked;
            s.set_layer(id, None, Some(!v), None, None).map_err(err)?;
            Ok(false)
        }
        Op::Solo(id) => {
            solo(s, id).map_err(err)?;
            Ok(true)
        }
        Op::LockOthers(id) => {
            lock_others(s, id).map_err(err)?;
            Ok(false)
        }
        Op::AddLayer | Op::AddGroup => {
            let group = op == Op::AddGroup;
            let (parent, at) = above_active(doc);
            let s = &mut doc.sprite;
            let made = if group {
                s.add_group(&fill(tr("group {0}"), &[&n]), parent, at)
            } else {
                s.add_layer(&fill(tr("layer {0}"), &[&n]), parent, at)
            }
            .map_err(err)?;
            if !group {
                doc.layer = Some(made);
            }
            Ok(true)
        }
        Op::Rename(id, name) => {
            s.rename_layer(id, &name).map_err(err)?;
            Ok(false)
        }
        Op::Opacity(id, v) => {
            s.set_layer(id, None, None, Some(v), None).map_err(err)?;
            Ok(true)
        }
        Op::PassThrough => {
            let id = doc.layer.ok_or("no layer")?;
            // The active layer, or the group it is in.
            let s = &mut doc.sprite;
            let group = s
                .layer(id)
                .and_then(|l| if l.is_group() { Some(id) } else { l.parent })
                .ok_or("select a group or a layer in one")?;
            let on = s.layer(group).is_some_and(|l| l.pass_through);
            s.set_pass_through(group, !on).map_err(err)?;
            Ok(true)
        }
        Op::Blend(id, b) => {
            s.set_layer(id, None, None, None, Some(b)).map_err(err)?;
            Ok(true)
        }
        Op::Collapse(id) => {
            if !doc.collapsed.remove(&id) {
                doc.collapsed.insert(id);
            }
            Ok(false)
        }
        Op::Duplicate => {
            let l = doc.layer.ok_or("no layer")?;
            doc.layer = Some(doc.sprite.duplicate_layer(l).map_err(err)?);
            Ok(true)
        }
        Op::Remove => {
            let l = doc.layer.ok_or("no layer")?;
            if doc.sprite.image_layers().len() < 2 {
                return Err("the last layer stays".into());
            }
            doc.sprite.remove_layer(l).map_err(err)?;
            doc.layer = None;
            Ok(true)
        }
        Op::MergeDown => {
            let l = doc.layer.ok_or("no layer")?;
            let merged = xd_art_paint::compose::merge_down(&mut doc.sprite, l).map_err(err)?;
            doc.layer = Some(merged);
            Ok(true)
        }
        Op::Flatten => {
            doc.layer = Some(xd_art_paint::compose::flatten(&mut doc.sprite).map_err(err)?);
            doc.collapsed.clear();
            Ok(true)
        }
        Op::FlattenKeepHidden => {
            doc.layer =
                Some(xd_art_paint::compose::flatten_keep_hidden(&mut doc.sprite).map_err(err)?);
            doc.collapsed.clear();
            Ok(true)
        }
        Op::Drop(id, onto) => {
            if id == onto {
                return Ok(false);
            }
            let target = s.layer(onto).ok_or("no layer")?;
            let (parent, at) = if target.is_group() {
                (Some(onto), s.children(Some(onto)).len())
            } else {
                let parent = target.parent;
                // Measured before the layer leaves its place, which shifts the ones
                // above it down by one when both share a parent.
                let mut at = above(doc, onto);
                let s = &doc.sprite;
                let same = s.layer(id).ok_or("no layer")?.parent == parent;
                let from = s.children(parent).iter().position(|&c| c == id);
                if same && from.is_some_and(|f| f < at) {
                    at -= 1;
                }
                (parent, at)
            };
            doc.sprite.move_layer(id, parent, at).map_err(err)?;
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
    /// A group shown open.
    pub open: bool,
    /// The sprite's background layer.
    pub background: bool,
    /// A group that passes its layers through.
    pub pass_through: bool,
}

/// The lines of the panel, top to bottom.
#[must_use]
pub fn rows(doc: &Session) -> Vec<Row> {
    let s = &doc.sprite;
    s.tree()
        .into_iter()
        .filter(|&(id, _)| !doc.collapsed.iter().any(|&g| g != id && s.is_inside(id, g)))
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
                open: !doc.collapsed.contains(&id),
                background: l.background,
                pass_through: l.pass_through,
            })
        })
        .collect()
}

/// A layer being dragged in the panel.
#[derive(Clone, Debug)]
pub struct LayerDrag {
    id: LayerId,
    name: gpui::SharedString,
}

impl Render for LayerDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::colors(cx);
        div()
            .px_2()
            .py_1()
            .bg(t.elevated)
            .border_1()
            .border_color(t.accent)
            .rounded(px(4.0))
            .text_size(theme::size::small())
            .text_color(t.text)
            .child(self.name.clone())
    }
}

/// The operations menu: labels and what they do.
#[must_use]
pub fn menu_items() -> [(&'static str, Op); 6] {
    [
        (mark("duplicate layer"), Op::Duplicate),
        (mark("remove layer"), Op::Remove),
        (mark("merge down"), Op::MergeDown),
        (mark("flatten"), Op::Flatten),
        (mark("flatten, keep hidden layers"), Op::FlattenKeepHidden),
        (mark("group: pass layers through, or not"), Op::PassThrough),
    ]
}

/// Opacity steps of the minus and plus buttons, about 5%.
const OPACITY_STEP: i32 = 13;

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

    /// The active layer's opacity and blend mode.
    fn layer_properties(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = self.doc()?;
        let l = doc.sprite.layer(doc.layer?)?;
        let (id, opacity, blend) = (l.id, l.opacity, l.blend);
        let step = |key: usize, by: i32| {
            div()
                .id(("opacity-step", key))
                .w(px(18.0))
                .flex()
                .justify_center()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let v = (i32::from(opacity) + by).clamp(0, 255) as u8;
                    s.layer_op(Op::Opacity(id, v), cx);
                }))
                .child(if by < 0 { "-" } else { "+" })
        };
        let menu = self.blend_menu.then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(Blend::ALL.into_iter().enumerate().map(|(i, b)| {
                    div()
                        .id(("blend", i))
                        .px_1()
                        .rounded(px(3.0))
                        .text_color(if b == blend { t.text } else { t.muted })
                        .when(b == blend, |d| d.bg(t.elevated))
                        .hover(|d| d.text_color(t.text))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.blend_menu = false;
                            s.layer_op(Op::Blend(id, b), cx);
                        }))
                        .child(tr(blend_name(b)).to_owned())
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .border_t_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_color(t.muted).child(tr("opacity").to_owned()))
                        .child(step(0, -OPACITY_STEP))
                        .child(
                            div()
                                .min_w(px(34.0))
                                .flex()
                                .justify_center()
                                .font(theme::number_font())
                                .child(format!("{}%", (u32::from(opacity) * 100 + 127) / 255)),
                        )
                        .child(step(1, OPACITY_STEP))
                        .child(div().flex_1())
                        .when(self.prefs.advanced, |d| {
                            d.child(
                                div()
                                    .id("blend-open")
                                    .px_1()
                                    .rounded(px(3.0))
                                    .text_color(t.text)
                                    .hover(|d| d.bg(t.elevated))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.blend_menu = !s.blend_menu;
                                        cx.notify();
                                    }))
                                    .child(tr(blend_name(blend)).to_owned()),
                            )
                        }),
                )
                .children(menu.filter(|_| self.prefs.advanced))
                .into_any_element(),
        )
    }

    /// The layers panel.
    pub(crate) fn layers_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let props = self.layer_properties(t, cx);
        let references = self.references_view(t, cx);
        let lines: Vec<_> = rows(doc)
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                let id = r.id;
                // A click switches the layer; with Alt, the eye shows it alone and the
                // lock locks every other layer.
                let switch = |key: usize, name: &str, on: bool, op: Op, alt: Op| {
                    icon_button(("layer-switch", i * 4 + key), name, false, t)
                        .size(px(20.0))
                        .when(!on, |d| d.opacity(0.5))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let op = if e.modifiers.alt {
                                    alt.clone()
                                } else {
                                    op.clone()
                                };
                                s.layer_op(op, cx);
                            }),
                        )
                };
                let name = self
                    .field_view(Target::LayerName(id), t)
                    .unwrap_or_else(|| {
                        let old = r.name.clone();
                        div()
                            .id(("layer-name", i))
                            .flex_1()
                            .overflow_hidden()
                            .text_color(if r.active { t.text } else { t.muted })
                            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                                if e.click_count() == 2 {
                                    s.open_field(Target::LayerName(id), &old, cx);
                                }
                            }))
                            .child(r.name.clone())
                            .into_any_element()
                    });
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
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                            s.layer_op(Op::Select(id), cx);
                            s.open_menu(e.position, super::menu::for_layer(id), cx);
                        }),
                    )
                    .on_drag(
                        LayerDrag {
                            id,
                            name: r.name.clone().into(),
                        },
                        |d, _, _, cx| cx.new(|_| d.clone()),
                    )
                    .drag_over::<LayerDrag>(move |style, _, _, _| {
                        style.border_t_2().border_color(t.accent)
                    })
                    .on_drop(cx.listener(move |s, d: &LayerDrag, _, cx| {
                        s.layer_op(Op::Drop(d.id, id), cx);
                    }))
                    .child(switch(
                        0,
                        if r.visible { "eye" } else { "eye-off" },
                        r.visible,
                        Op::Visible(id),
                        Op::Solo(id),
                    ))
                    .child(switch(
                        1,
                        "lock",
                        r.locked,
                        Op::Lock(id),
                        Op::LockOthers(id),
                    ))
                    .child(div().w(px(12.0 * r.depth as f32)))
                    .when(r.group, |d| {
                        d.child(
                            div()
                                .id(("layer-open", i))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.layer_op(Op::Collapse(id), cx);
                                    }),
                                )
                                .child(
                                    svg()
                                        .path(icon(if r.open {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        }))
                                        .size(px(12.0))
                                        .text_color(t.muted),
                                ),
                        )
                        .child(
                            svg()
                                .path(icon("folder"))
                                .size(px(12.0))
                                .text_color(t.muted),
                        )
                    })
                    .child(name)
                    .when(r.pass_through, |d| {
                        d.child(
                            div()
                                .ml_1()
                                .text_size(theme::size::small())
                                .text_color(t.muted)
                                .child(tr("pass through").to_owned()),
                        )
                    })
                    .when(r.background, |d| {
                        d.child(
                            div()
                                .ml_1()
                                .text_size(theme::size::small())
                                .text_color(t.muted)
                                .child(tr("background").to_owned()),
                        )
                    })
            })
            .collect();
        let menu = self.layer_menu.then(|| {
            div()
                .flex()
                .flex_col()
                .p_1()
                .border_t_1()
                .border_color(t.border)
                .children(
                    menu_items()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, op))| {
                            div()
                                .id(("layer-menu-item", i))
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated).text_color(t.text))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.layer_menu = false;
                                    s.layer_op(op.clone(), cx);
                                }))
                                .child(tr(label).to_owned())
                        }),
                )
        });
        let tool = |id: &'static str, name: &str, tip: &'static str, op: Op| {
            icon_button(id, name, false, t)
                .tooltip(Tooltip::text(tr(tip), None, t))
                .on_click(cx.listener(move |s, _, _, cx| s.layer_op(op.clone(), cx)))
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
            .children(props)
            .child(references)
            .child(
                div()
                    .flex()
                    .gap_1()
                    .p_1()
                    .border_t_1()
                    .border_color(t.border)
                    .child(tool("layer-add", "plus", mark("new layer"), Op::AddLayer))
                    .child(tool("group-add", "folder", mark("new group"), Op::AddGroup))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("layer-menu")
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded(px(4.0))
                            .text_color(t.muted)
                            .hover(|d| d.bg(t.elevated).text_color(t.text))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.layer_menu = !s.layer_menu;
                                cx.notify();
                            }))
                            .child("..."),
                    ),
            )
            .children(menu)
            .into_any_element()
    }
}

/// The name of a blend mode as the panel shows it.
pub(crate) fn blend_name(b: Blend) -> &'static str {
    match b {
        Blend::Normal => mark("normal"),
        Blend::Multiply => mark("multiply"),
        Blend::Screen => mark("screen"),
        Blend::Overlay => mark("overlay"),
        Blend::Darken => mark("darken"),
        Blend::Lighten => mark("lighten"),
        Blend::Addition => mark("addition"),
        Blend::Subtract => mark("subtract"),
        Blend::Difference => mark("difference"),
        Blend::ColorDodge => mark("color dodge"),
        Blend::ColorBurn => mark("color burn"),
        Blend::HardLight => mark("hard light"),
        Blend::SoftLight => mark("soft light"),
        Blend::Exclusion => mark("exclusion"),
        Blend::Hue => mark("hue"),
        Blend::Saturation => mark("saturation"),
        Blend::Color => mark("color"),
        Blend::Luminosity => mark("luminosity"),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn next_layers_skip_hidden_and_locked_and_picking_finds_the_top() {
        use xd_art_doc::image::Rect;
        let mut d = Session::blank(4, 4, xd_art_doc::color::ColorMode::Rgba, 1).unwrap();
        let a = d.sprite.image_layers()[0];
        let b = d.sprite.add_layer("b", None, 1).unwrap();
        let c = d.sprite.add_layer("c", None, 2).unwrap();
        let e = d.sprite.add_layer("e", None, 3).unwrap();
        d.sprite
            .set_layer(b, Some(false), None, None, None)
            .unwrap();
        d.sprite.set_layer(c, None, Some(true), None, None).unwrap();
        d.layer = Some(a);
        assert_eq!(next_layer(&d, true), Some(e), "b is hidden, c locked");
        d.layer = Some(e);
        assert_eq!(next_layer(&d, false), Some(a));
        assert_eq!(next_layer(&d, true), None, "the top stays the top");
        // Picking: c (top drawn) at (1, 1) is locked but still seen, so it is found.
        for (l, x) in [(a, 0), (c, 1), (e, 2)] {
            d.sprite.begin("x");
            let id = d.sprite.ensure_cel(l, 0, Rect::new(x, 1, 1, 1)).unwrap();
            d.sprite
                .edit(id, Rect::new(0, 0, 1, 1))
                .unwrap()
                .fill(xd_art_doc::color::pack([9, 9, 9, 255]));
            d.sprite.commit();
        }
        assert_eq!(layer_at(&d.sprite, 0, (0, 1)), Some(a));
        assert_eq!(layer_at(&d.sprite, 0, (1, 1)), Some(c));
        assert_eq!(layer_at(&d.sprite, 0, (3, 3)), None, "nothing drawn there");
        // Drawn over c by e, but e cannot be seen: c is found.
        d.sprite.begin("x");
        // e's cel grows to cover (1, 1) and (2, 1); fill all of it.
        let id = d.sprite.ensure_cel(e, 0, Rect::new(1, 1, 1, 1)).unwrap();
        let (w, h) = {
            let img = d.sprite.cel_image(e, 0).unwrap();
            (img.width(), img.height())
        };
        d.sprite
            .edit(id, Rect::new(0, 0, w, h))
            .unwrap()
            .fill(xd_art_doc::color::pack([9, 9, 9, 255]));
        d.sprite.commit();
        d.sprite.set_layer(e, None, None, Some(0), None).unwrap();
        assert_eq!(layer_at(&d.sprite, 0, (1, 1)), Some(c), "e at opacity 0");
        d.sprite.set_layer(e, None, None, Some(255), None).unwrap();
        d.sprite.set_cel_opacity(e, 0, 0);
        assert_eq!(
            layer_at(&d.sprite, 0, (1, 1)),
            Some(c),
            "e's cel at opacity 0"
        );
        d.sprite.set_cel_opacity(e, 0, 255);
        assert_eq!(layer_at(&d.sprite, 0, (1, 1)), Some(e));
    }

    #[test]
    fn pass_through_switches_the_group_of_the_active_layer() {
        let mut d = Session::blank(4, 4, xd_art_doc::color::ColorMode::Rgba, 1).unwrap();
        let g = d.sprite.add_group("g", None, 1).unwrap();
        let inner = d.sprite.add_layer("in", Some(g), 0).unwrap();
        d.layer = Some(inner);
        apply(&mut d, Op::PassThrough).unwrap();
        assert!(d.sprite.layer(g).unwrap().pass_through);
        apply(&mut d, Op::PassThrough).unwrap();
        assert!(!d.sprite.layer(g).unwrap().pass_through);
        d.layer = d.sprite.image_layers().first().copied();
        assert!(apply(&mut d, Op::PassThrough).is_err(), "not in a group");
    }

    #[test]
    fn solo_and_lock_others_go_both_ways() {
        let mut s =
            xd_art_doc::sprite::Sprite::new(4, 4, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let a = s.image_layers()[0];
        let g = s.add_group("g", None, 1).unwrap();
        let b = s.add_layer("b", Some(g), 0).unwrap();
        let c = s.add_layer("c", None, 2).unwrap();
        s.set_layer(g, Some(false), None, None, None).unwrap();
        solo(&mut s, b).unwrap();
        assert!(s.is_shown(b), "its hidden group is shown");
        assert!(!s.is_shown(a) && !s.is_shown(c));
        solo(&mut s, b).unwrap();
        assert!(
            [a, b, c].iter().all(|&l| s.is_shown(l)),
            "again shows them all"
        );
        let before = s.history().done().count();
        lock_others(&mut s, a).unwrap();
        assert_eq!(s.history().done().count(), before + 1, "one step");
        let locked = |s: &xd_art_doc::sprite::Sprite, l| s.layer(l).unwrap().locked;
        assert!(!locked(&s, a) && locked(&s, b) && locked(&s, c));
        lock_others(&mut s, a).unwrap();
        assert!(!locked(&s, b) && !locked(&s, c));
    }

    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        Session::blank(4, 4, ColorMode::Rgba, 1).unwrap()
    }

    fn order(d: &Session) -> Vec<LayerId> {
        rows(d).iter().map(|r| r.id).collect()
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
        // Top to bottom: second, the new one, first.
        assert_eq!(order(&d)[0], second);
        assert_eq!(order(&d)[2], first);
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

    #[test]
    fn properties_and_names_change() {
        let mut d = doc();
        let l = d.layer.unwrap();
        apply(&mut d, Op::Rename(l, "ink".into())).unwrap();
        apply(&mut d, Op::Opacity(l, 128)).unwrap();
        apply(&mut d, Op::Blend(l, Blend::Multiply)).unwrap();
        let layer = d.sprite.layer(l).unwrap();
        assert_eq!(
            (layer.name.as_str(), layer.opacity, layer.blend),
            ("ink", 128, Blend::Multiply)
        );
    }

    #[test]
    fn collapsed_groups_hide_what_is_inside() {
        let mut d = doc();
        let a = d.layer.unwrap();
        apply(&mut d, Op::AddGroup).unwrap();
        let g = rows(&d).into_iter().find(|r| r.group).unwrap().id;
        apply(&mut d, Op::Drop(a, g)).unwrap();
        assert_eq!(rows(&d).len(), 2);
        apply(&mut d, Op::Collapse(g)).unwrap();
        let r = rows(&d);
        assert_eq!(r.len(), 1);
        assert!(!r[0].open);
        apply(&mut d, Op::Collapse(g)).unwrap();
        assert_eq!(rows(&d).len(), 2);
    }

    #[test]
    fn menu_operations() {
        let mut d = doc();
        assert!(apply(&mut d, Op::Remove).is_err(), "the last layer stays");
        apply(&mut d, Op::Duplicate).unwrap();
        assert_eq!(d.sprite.image_layers().len(), 2);
        apply(&mut d, Op::MergeDown).unwrap();
        assert_eq!(d.sprite.image_layers().len(), 1);
        apply(&mut d, Op::Duplicate).unwrap();
        apply(&mut d, Op::Remove).unwrap();
        d.refresh();
        assert_eq!(d.sprite.image_layers().len(), 1);
        assert!(d.layer.is_some());
        apply(&mut d, Op::AddLayer).unwrap();
        apply(&mut d, Op::Flatten).unwrap();
        assert_eq!(d.sprite.image_layers().len(), 1);
    }

    #[test]
    fn dropping_moves_above_or_into_groups() {
        let mut d = doc();
        let a = d.layer.unwrap();
        apply(&mut d, Op::AddLayer).unwrap();
        let b = d.layer.unwrap();
        apply(&mut d, Op::AddLayer).unwrap();
        let c = d.layer.unwrap();
        assert_eq!(order(&d), vec![c, b, a]);
        // The bottom one dropped on the top one goes above it.
        apply(&mut d, Op::Drop(a, c)).unwrap();
        assert_eq!(order(&d), vec![a, c, b]);
        // And back down onto the bottom one.
        apply(&mut d, Op::Drop(a, b)).unwrap();
        assert_eq!(order(&d), vec![c, a, b]);
        apply(&mut d, Op::AddGroup).unwrap();
        let g = rows(&d).into_iter().find(|r| r.group).unwrap().id;
        apply(&mut d, Op::Drop(c, g)).unwrap();
        assert_eq!(d.sprite.layer(c).unwrap().parent, Some(g));
        assert!(apply(&mut d, Op::Drop(g, g)).is_ok());
    }
}
