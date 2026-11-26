//! Context menus: a right click on a layer, a frame number, a cel, a tag, a palette
//! color, or the canvas with a selection or move tool opens a short list of what can
//! be done there, each line with its shortcut when it has one. A click outside closes
//! it. With a drawing tool a right click on the canvas still draws with the background
//! color, as it always did.

use gpui::{AnyElement, Context, MouseButton, Pixels, Point, Window, div, prelude::*, px};
use xd_art_doc::color::Rgba;
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::cels::CelOp;
use super::keys::{self, effective};
use super::layers::Op;
use super::tagbar::TagOp;
use super::timeline::FrameOp;
use crate::commands::pretty;

/// What a menu line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A layer change.
    Layer(Op),
    /// Edit a layer's name.
    Rename(xd_art_doc::layer::LayerId),
    /// A frame change.
    Frame(FrameOp),
    /// A cel change.
    Cel(CelOp),
    /// A tag change.
    Tag(TagOp),
    /// Studio action `i` of the shortcut table.
    Command(usize),
    /// Take a palette color as background.
    Background(Rgba),
    /// Copy palette color `i` right after it.
    DuplicateColor(usize),
    /// Remove palette color `i`.
    RemoveColor(usize),
    /// Show or hide an overlay.
    Overlay(super::overlays::Overlay),
    /// Hide every overlay, or bring them back.
    HideOverlays,
    /// The next checker square size.
    CheckerSize,
    /// Checker squares follow the zoom or stay put.
    CheckerFollow,
    /// The next checker colors.
    CheckerColors,
    /// The checker in the foreground and background colors.
    CheckerFromColors,
    /// The tool bar on the next side.
    ToolbarSide,
    /// Small tool buttons or not.
    ToolbarCompact,
    /// The floating tool column outside focus mode or not.
    FloatingTools,
    /// Put action `.1` in slot `.0` of the quick actions bar.
    Quick(usize, u8),
    /// Show or hide the quick actions bar.
    QuickBar,
}

/// An open menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Its top left corner, in window coordinates.
    pub at: Point<Pixels>,
    /// Labels and what they do.
    pub items: Vec<(&'static str, Item)>,
}

/// The index of a Studio action by its label in the shortcut table.
fn action(label: &str) -> usize {
    keys::SHORTCUTS
        .iter()
        .position(|s| s.2 == label)
        .unwrap_or(0)
}

/// The view menu: every overlay, then hiding them all.
#[must_use]
pub fn for_view() -> Vec<(&'static str, Item)> {
    let mut v: Vec<(&'static str, Item)> = super::overlays::Overlay::ALL
        .iter()
        .map(|&o| (o.name(), Item::Overlay(o)))
        .collect();
    v.push((mark("hide all, or show them again"), Item::HideOverlays));
    v.push((
        mark("work grid settings"),
        Item::Command(action("work grid settings")),
    ));
    v.extend([
        (mark("checker square size"), Item::CheckerSize),
        (mark("checker grows with the zoom"), Item::CheckerFollow),
        (mark("next checker colors"), Item::CheckerColors),
        (
            mark("checker in the foreground and background colors"),
            Item::CheckerFromColors,
        ),
        (mark("tool bar side"), Item::ToolbarSide),
        (mark("compact tool bar"), Item::ToolbarCompact),
        (mark("floating tools"), Item::FloatingTools),
        (mark("quick actions bar"), Item::QuickBar),
    ]);
    v
}

/// The menu for a layer.
#[must_use]
pub fn for_layer(id: xd_art_doc::layer::LayerId) -> Vec<(&'static str, Item)> {
    let mut v = vec![
        (mark("rename"), Item::Rename(id)),
        (mark("new layer"), Item::Layer(Op::AddLayer)),
        (mark("new group"), Item::Layer(Op::AddGroup)),
    ];
    v.extend(
        super::layers::menu_items()
            .into_iter()
            .map(|(l, op)| (l, Item::Layer(op))),
    );
    v
}

/// The menu for a frame number.
#[must_use]
pub fn for_frame() -> Vec<(&'static str, Item)> {
    vec![
        (mark("new frame"), Item::Frame(FrameOp::Add)),
        (mark("duplicate"), Item::Frame(FrameOp::Duplicate)),
        (mark("reverse"), Item::Frame(FrameOp::Reverse)),
        (mark("remove"), Item::Frame(FrameOp::Remove)),
        (mark("new tag"), Item::Tag(TagOp::New)),
    ]
}

/// The menu for a cel.
#[must_use]
pub fn for_cel() -> Vec<(&'static str, Item)> {
    vec![
        (mark("copy"), Item::Cel(CelOp::Copy)),
        (mark("paste"), Item::Cel(CelOp::Paste)),
        (mark("link"), Item::Cel(CelOp::Link)),
        (mark("unlink"), Item::Cel(CelOp::Unlink)),
        (mark("clear"), Item::Cel(CelOp::Clear)),
    ]
}

/// The menu for tag `i`.
#[must_use]
pub fn for_tag(i: usize) -> Vec<(&'static str, Item)> {
    vec![
        (mark("next direction"), Item::Tag(TagOp::Direction(i))),
        (mark("next color"), Item::Tag(TagOp::Color(i))),
        (mark("to marked"), Item::Tag(TagOp::Range(i))),
        (mark("remove"), Item::Tag(TagOp::Remove(i))),
    ]
}

/// The menu for palette color `i`.
#[must_use]
pub fn for_color(i: usize, c: Rgba) -> Vec<(&'static str, Item)> {
    vec![
        (mark("use as background"), Item::Background(c)),
        (mark("duplicate color"), Item::DuplicateColor(i)),
        (mark("remove color"), Item::RemoveColor(i)),
    ]
}

/// The menu for the canvas, with a selection or move tool.
#[must_use]
pub fn for_canvas() -> Vec<(&'static str, Item)> {
    [
        "copy",
        "cut",
        "clear the selected pixels",
        "paste on a new layer",
        "select everything",
        "select nothing",
        "invert the selection",
        "select again",
        "grow the selection",
        "shrink the selection",
        "keep the selection's border",
    ]
    .into_iter()
    .map(|l| {
        let i = action(l);
        (keys::SHORTCUTS[i].2, Item::Command(i))
    })
    .collect()
}

impl Studio {
    /// Opens a menu at window position `at`.
    pub(crate) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(Menu { at, items });
        cx.notify();
    }

    fn run_item(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            Item::Layer(op) => self.layer_op(op, cx),
            Item::Rename(id) => {
                let name = self
                    .doc()
                    .and_then(|d| d.sprite.layer(id))
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                self.open_field(super::field::Target::LayerName(id), &name, cx);
            }
            Item::Frame(op) => self.frame_op(op, cx),
            Item::Cel(op) => self.cel_op(op, cx),
            Item::Tag(op) => self.tag_op(op, cx),
            Item::Command(i) => {
                if let Some(a) = keys::command(i) {
                    window.dispatch_action(a, cx);
                }
            }
            Item::Background(c) => self.tools.bg = c,
            Item::Overlay(o) => {
                self.prefs.overlays.toggle(o);
                self.store(cx);
            }
            Item::HideOverlays => {
                self.prefs.overlays.hide_all();
                self.store(cx);
            }
            Item::CheckerSize => {
                self.prefs.checker = self.prefs.checker.next_size();
                self.store(cx);
            }
            Item::CheckerFollow => {
                self.prefs.checker.follow = !self.prefs.checker.follow;
                self.store(cx);
            }
            Item::CheckerColors => {
                self.prefs.checker = self.prefs.checker.next_colors();
                self.store(cx);
            }
            Item::ToolbarSide => {
                self.prefs.toolbar = self.prefs.toolbar.next_side();
                self.store(cx);
            }
            Item::ToolbarCompact => {
                self.prefs.toolbar.compact = !self.prefs.toolbar.compact;
                self.store(cx);
            }
            Item::Quick(slot, a) => {
                if let Some(s) = self.prefs.quick.actions.get_mut(slot) {
                    *s = a;
                }
                self.store(cx);
            }
            Item::QuickBar => {
                self.prefs.quick.shown = !self.prefs.quick.shown;
                self.store(cx);
            }
            Item::FloatingTools => {
                self.prefs.toolbar.floating = !self.prefs.toolbar.floating;
                self.store(cx);
            }
            Item::CheckerFromColors => {
                let (f, b) = (self.tools.fg, self.tools.bg);
                self.prefs.checker.colors = Some([[f[0], f[1], f[2]], [b[0], b[1], b[2]]]);
                self.store(cx);
            }
            Item::DuplicateColor(i) => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    let c = doc.sprite.palette().get(i);
                    if let Err(e) = doc.sprite.palette_insert(i + 1, c) {
                        self.notice = Some(tr(&e.to_string()).to_owned().into());
                    }
                    doc.refresh();
                }
            }
            Item::RemoveColor(i) => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    if let Err(e) = doc.sprite.palette_remove(i) {
                        self.notice = Some(tr(&e.to_string()).to_owned().into());
                    }
                    doc.refresh();
                }
            }
        }
        cx.notify();
    }

    /// The open menu, over everything, with a catcher behind it that closes it.
    pub(crate) fn menu_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let keys = effective(&self.prefs.keys);
        let rows = m
            .items
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, (label, item))| {
                let k = match &item {
                    Item::Command(c) => pretty(&keys[*c]),
                    Item::Overlay(o) if self.prefs.overlays.shows(*o) => tr("on").to_owned(),
                    Item::HideOverlays if self.prefs.overlays.all_hidden() => {
                        tr("hidden").to_owned()
                    }
                    Item::CheckerSize => format!("{}", self.prefs.checker.size),
                    Item::ToolbarSide => tr(self.prefs.toolbar.side.name()).to_owned(),
                    Item::ToolbarCompact if self.prefs.toolbar.compact => tr("on").to_owned(),
                    Item::FloatingTools if self.prefs.toolbar.floating => tr("on").to_owned(),
                    Item::QuickBar if self.prefs.quick.shown => tr("on").to_owned(),
                    Item::CheckerFollow if self.prefs.checker.follow => tr("on").to_owned(),
                    Item::CheckerColors => self
                        .prefs
                        .checker
                        .colors
                        .and_then(|c| super::checker::PRESETS.iter().find(|(_, p)| *p == c))
                        .map_or_else(|| tr("theme").to_owned(), |(n, _)| tr(n).to_owned()),
                    _ => String::new(),
                };
                div()
                    .id(("menu-item", i))
                    .flex()
                    .justify_between()
                    .gap_4()
                    .px_2()
                    .py(px(3.0))
                    .rounded(px(3.0))
                    .text_color(t.text)
                    .hover(|d| d.bg(t.elevated))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, window, cx| {
                            cx.stop_propagation();
                            s.run_item(item.clone(), window, cx);
                        }),
                    )
                    .child(tr(label).to_owned())
                    .child(
                        div()
                            .text_color(t.muted)
                            .font(theme::number_font())
                            .child(k),
                    )
            });
        Some(
            div()
                .absolute()
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|s, _, _, cx| {
                        s.menu = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .left(m.at.x)
                        .top(m.at.y)
                        .min_w(px(180.0))
                        .flex()
                        .flex_col()
                        .p_1()
                        .rounded(px(5.0))
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .text_size(theme::size::small())
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    /// The keys of Studio action `label` as shown in tooltips, if it has any.
    pub(crate) fn keys_of(&self, label: &str) -> Option<String> {
        let k = pretty(&effective(&self.prefs.keys)[action(label)]);
        (!k.is_empty()).then_some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_commands_are_real_actions() {
        let m = for_canvas();
        assert_eq!(m.len(), 11);
        for (label, item) in m {
            let Item::Command(i) = item else {
                panic!("{label}")
            };
            assert_eq!(keys::SHORTCUTS[i].2, label);
            assert!(keys::command(i).is_some());
        }
    }

    #[test]
    fn menus_cover_their_places() {
        assert!(for_layer(xd_art_doc::layer::LayerId(1)).len() >= 6);
        assert_eq!(for_frame().len(), 5);
        assert_eq!(for_cel().len(), 5);
        assert_eq!(for_tag(0).len(), 4);
        assert_eq!(for_color(2, [0; 4]).len(), 3);
    }
}
