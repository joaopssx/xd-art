//! Document tabs (close, drag to reorder) and the split view.
//!
//! The split view shows a second document, or the same one, next to the main canvas,
//! always fitted: the detail in one pane and the whole in the other. It only shows;
//! drawing happens in the main pane.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, Pixels, Window, div, prelude::*, px, svg};
use xd_art_ui::assets::icon;
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::canvas::{self, Camera, Tiles};

/// A tab being dragged, by index.
#[derive(Clone, Debug)]
pub struct TabDrag {
    /// Index of the dragged tab.
    pub from: usize,
    title: gpui::SharedString,
}

impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::colors(cx);
        div()
            .px_2()
            .py_1()
            .bg(t.elevated)
            .border_1()
            .border_color(t.accent)
            .rounded(px(4.0))
            .text_color(t.text)
            .child(self.title.clone())
    }
}

/// Where tab `from` lands when dropped on tab `to`, and the new active index for an
/// active tab at `active`.
#[must_use]
pub fn reorder(len: usize, from: usize, to: usize, active: usize) -> Option<(Vec<usize>, usize)> {
    if from >= len || to >= len || from == to {
        return None;
    }
    let mut order: Vec<usize> = (0..len).collect();
    let moved = order.remove(from);
    order.insert(to, moved);
    let now = order.iter().position(|&i| i == active).unwrap_or(0);
    Some((order, now))
}

/// The second pane.
pub struct Split {
    /// The document shown.
    pub doc: usize,
    tiles: Tiles,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Rectangles the main pane changed, when both show the same document.
    pending: Vec<xd_art_doc::image::Rect>,
}

impl Split {
    /// A pane showing document `doc`.
    pub fn new(doc: usize) -> Self {
        Self {
            doc,
            tiles: Tiles::default(),
            bounds: Rc::default(),
            pending: Vec::new(),
        }
    }
}

impl Studio {
    /// Moves tab `from` to `to`.
    pub(crate) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Some((order, active)) = reorder(self.docs.len(), from, to, self.active) else {
            return;
        };
        let mut docs: Vec<Option<_>> = std::mem::take(&mut self.docs)
            .into_iter()
            .map(Some)
            .collect();
        self.docs = order.iter().filter_map(|&i| docs[i].take()).collect();
        if let Some(sp) = &mut self.split {
            sp.doc = order.iter().position(|&i| i == sp.doc).unwrap_or(0);
        }
        self.active = active;
        cx.notify();
    }

    /// Shows or hides the split view: the next document, or the same one when there is
    /// only one.
    pub(crate) fn toggle_split(&mut self, cx: &mut Context<Self>) {
        self.split = match self.split {
            Some(_) => None,
            None if self.docs.is_empty() => None,
            None => Some(Split::new((self.active + 1) % self.docs.len())),
        };
        cx.notify();
    }

    /// The tabs of the top bar.
    pub(crate) fn tabs(&self, t: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.docs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let on = i == self.active;
                let title = if d.dirty() {
                    format!("{} *", d.title())
                } else {
                    d.title()
                };
                let drag = TabDrag {
                    from: i,
                    title: title.clone().into(),
                };
                div()
                    .id(("doc-tab", i))
                    .pl_2()
                    .pr_1()
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(4.0))
                    .text_color(if on { t.text } else { t.muted })
                    .when(on, |d| d.bg(t.elevated))
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.active = i;
                        cx.notify();
                    }))
                    .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<TabDrag>(move |style, _, _, _| {
                        style.border_l_2().border_color(t.accent)
                    })
                    .on_drop(cx.listener(move |s, d: &TabDrag, _, cx| s.move_tab(d.from, i, cx)))
                    .child(title)
                    .child(
                        div()
                            .id(("tab-close", i))
                            .size(px(16.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(3.0))
                            .hover(|d| d.bg(t.border))
                            .on_click(cx.listener(move |s, _, window, cx| {
                                s.active = i;
                                s.close(window, cx);
                                cx.stop_propagation();
                            }))
                            .child(svg().path(icon("close")).size(px(10.0)).text_color(t.muted)),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The split pane, fitted to its size.
    pub(crate) fn split_view(&mut self, t: Palette, window: &mut Window) -> Option<AnyElement> {
        let backdrop = super::backdrop(t, self.background, self.tiled);
        let scale = window.scale_factor();
        let sp = self.split.as_mut()?;
        let doc = self.docs.get_mut(sp.doc)?;
        let b = sp.bounds.get();
        let area = (f32::from(b.size.width), f32::from(b.size.height));
        let (w, h) = doc.sprite.size();
        let cam: Camera = Camera::fit(w, h, area);
        // The main pane takes the dirty rectangles of its own document; this one only
        // needs them when it shows another document.
        let dirty = if sp.doc == self.active {
            std::mem::take(&mut sp.pending)
        } else {
            doc.view.update(&doc.sprite)
        };
        sp.tiles
            .update(doc.view.image(), cam, area, scale, backdrop, &dirty);
        let (tiles, retired) = sp.tiles.drawable(scale);
        let title = doc.title();
        Some(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(t.border)
                .child(
                    div()
                        .px_2()
                        .py(px(2.0))
                        .text_size(theme::size::small())
                        .text_color(t.muted)
                        .bg(t.panel)
                        .child(title),
                )
                .child(div().flex_1().flex().bg(t.canvas).child(canvas::element(
                    tiles,
                    retired,
                    sp.bounds.clone(),
                    |_, _, _| {},
                )))
                .into_any_element(),
        )
    }

    /// Lets the split pane follow edits made in the main pane on the same document.
    pub(crate) fn split_follow(&mut self, dirty: &[xd_art_doc::image::Rect]) {
        if let Some(sp) = &mut self.split
            && sp.doc == self.active
        {
            sp.pending.extend_from_slice(dirty);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_reorder_and_the_active_one_follows() {
        assert_eq!(reorder(4, 0, 2, 0), Some((vec![1, 2, 0, 3], 2)));
        assert_eq!(reorder(4, 3, 0, 1), Some((vec![3, 0, 1, 2], 2)));
        assert_eq!(reorder(3, 1, 1, 0), None);
        assert_eq!(reorder(3, 5, 1, 0), None);
    }
}
