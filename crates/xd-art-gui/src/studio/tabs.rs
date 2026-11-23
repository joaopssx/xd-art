//! Document tabs (close, drag to reorder) and the split view.
//!
//! The split view shows a second document, or the same one, next to the main canvas,
//! with a zoom of its own: fitted (the whole sprite, the default), or wherever the
//! mouse wheel over it takes it, zooming around the pointer, so the detail can be in
//! one pane and the whole in the other. It only shows; drawing happens in the main
//! pane, and an edit there shows in both, since both draw the same composited frame.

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

/// How the second pane is zoomed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zoom {
    /// The whole sprite, fitted to the pane.
    #[default]
    Fit,
    /// At 100%, centered: how the sprite looks at its real size, whatever the main
    /// pane's zoom.
    Real,
    /// Where the wheel took it.
    Free(Camera),
}

/// The second pane.
pub struct Split {
    /// The document shown.
    pub doc: usize,
    /// How it is zoomed.
    pub zoom: Zoom,
    tiles: Tiles,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Rectangles the main pane changed, when both show the same document.
    pending: Vec<xd_art_doc::image::Rect>,
}

impl Split {
    /// A pane showing document `doc`, fitted.
    pub fn new(doc: usize) -> Self {
        Self {
            doc,
            zoom: Zoom::Fit,
            tiles: Tiles::default(),
            bounds: Rc::default(),
            pending: Vec::new(),
        }
    }

    /// The camera for a `w` by `h` sprite in a pane of `area` logical pixels.
    #[must_use]
    pub fn camera(&self, (w, h): (u32, u32), area: (f32, f32)) -> Camera {
        match self.zoom {
            Zoom::Fit => Camera::fit(w, h, area),
            Zoom::Real => Camera {
                zoom: 1.0,
                origin: (0.0, 0.0),
            }
            .centered((w, h), area),
            Zoom::Free(c) => c,
        }
    }

    /// One wheel step over the pane at `at` (pane coordinates), in or out.
    pub fn wheel(&mut self, size: (u32, u32), area: (f32, f32), at: (f32, f32), up: bool) {
        let c = self.camera(size, area);
        self.zoom = Zoom::Free(c.zoom_at(c.step(up), at).kept(size, area));
    }

    /// Takes the rectangles the main pane changed on document `active`, when this pane
    /// shows that document too.
    pub fn follow(&mut self, active: usize, dirty: &[xd_art_doc::image::Rect]) {
        if self.doc == active {
            self.pending.extend_from_slice(dirty);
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
    pub(crate) fn split_view(
        &mut self,
        t: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let backdrop = super::with_checker(
            super::backdrop(t, self.background, self.tools.wrap),
            self.background,
            self.prefs.checker,
        );
        let scale = window.scale_factor();
        let sp = self.split.as_mut()?;
        let doc = self.docs.get_mut(sp.doc)?;
        let b = sp.bounds.get();
        let area = (f32::from(b.size.width), f32::from(b.size.height));
        let cam = sp.camera(doc.sprite.size(), area);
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
        let zoom = format!("{}%", (cam.zoom * 100.0).round());
        let choice = |id: &'static str, label: &'static str, z: Zoom, on: bool| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .when(on, |d| d.bg(t.elevated).text_color(t.text))
                .hover(|d| d.text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| s.split_zoom(z, cx)))
                .child(xd_art_text::tr(label).to_owned())
        };
        let fit = choice("split-fit", "fit", Zoom::Fit, sp.zoom == Zoom::Fit);
        let real = choice(
            "split-real",
            xd_art_text::mark("real size"),
            Zoom::Real,
            sp.zoom == Zoom::Real,
        );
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
                        .flex()
                        .gap_2()
                        .text_size(theme::size::small())
                        .text_color(t.muted)
                        .bg(t.panel)
                        .child(div().flex_1().child(title))
                        .child(zoom)
                        .child(fit)
                        .child(real),
                )
                .child(
                    div()
                        .id("split-pane")
                        .flex_1()
                        .flex()
                        .bg(t.canvas)
                        .on_scroll_wheel(
                            cx.listener(|s, e: &gpui::ScrollWheelEvent, _, cx| {
                                s.split_wheel(e, cx)
                            }),
                        )
                        .child(canvas::element(
                            tiles,
                            retired,
                            sp.bounds.clone(),
                            |_, _, _| {},
                        )),
                )
                .into_any_element(),
        )
    }

    /// Lets the split pane follow edits made in the main pane on the same document.
    pub(crate) fn split_follow(&mut self, dirty: &[xd_art_doc::image::Rect]) {
        if let Some(sp) = &mut self.split {
            sp.follow(self.active, dirty);
        }
    }

    /// A wheel step over the split pane.
    pub(crate) fn split_wheel(&mut self, e: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = match e.delta {
            gpui::ScrollDelta::Pixels(p) => f32::from(p.y),
            gpui::ScrollDelta::Lines(l) => l.y * 20.0,
        };
        if dy.abs() < 0.5 {
            return;
        }
        let Some(sp) = self.split.as_mut() else {
            return;
        };
        let Some(size) = self.docs.get(sp.doc).map(|d| d.sprite.size()) else {
            return;
        };
        let b = sp.bounds.get();
        let area = (f32::from(b.size.width), f32::from(b.size.height));
        let at = (
            f32::from(e.position.x - b.origin.x),
            f32::from(e.position.y - b.origin.y),
        );
        sp.wheel(size, area, at, dy > 0.0);
        cx.stop_propagation();
        cx.notify();
    }

    /// Sets how the split pane is zoomed.
    pub(crate) fn split_zoom(&mut self, zoom: Zoom, cx: &mut Context<Self>) {
        if let Some(sp) = self.split.as_mut() {
            sp.zoom = zoom;
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_pane_zooms_on_its_own_and_follows_edits() {
        let mut sp = Split::new(0);
        let (size, area) = ((32, 16), (424.0, 424.0));
        assert_eq!(sp.camera(size, area), Camera::fit(32, 16, area));
        let at = (100.0, 150.0);
        let before = sp.camera(size, area).to_sprite(at);
        sp.wheel(size, area, at, true);
        let c = sp.camera(size, area);
        assert!(c.zoom > Camera::fit(32, 16, area).zoom);
        let after = c.to_sprite(at);
        assert!((before.0 - after.0).abs() < 0.2 && (before.1 - after.1).abs() < 0.2);
        sp.zoom = Zoom::Fit;
        assert_eq!(sp.camera(size, area), Camera::fit(32, 16, area));
        sp.zoom = Zoom::Real;
        let real = sp.camera(size, area);
        assert_eq!(
            (real.zoom, real.origin),
            (1.0, (196.0, 204.0)),
            "100%, centered"
        );
        sp.wheel(size, area, at, true);
        assert!(
            matches!(sp.zoom, Zoom::Free(c) if c.zoom > 1.0),
            "the wheel unpins it"
        );
        // An edit in the main pane on the same document reaches this one.
        let r = xd_art_doc::image::Rect::new(1, 2, 3, 4);
        sp.follow(0, &[r]);
        assert_eq!(std::mem::take(&mut sp.pending), [r]);
        sp.follow(1, &[r]);
        assert!(sp.pending.is_empty(), "another document has its own view");
    }

    #[test]
    fn tabs_reorder_and_the_active_one_follows() {
        assert_eq!(reorder(4, 0, 2, 0), Some((vec![1, 2, 0, 3], 2)));
        assert_eq!(reorder(4, 3, 0, 1), Some((vec![3, 0, 1, 2], 2)));
        assert_eq!(reorder(3, 1, 1, 0), None);
        assert_eq!(reorder(3, 5, 1, 0), None);
    }
}
