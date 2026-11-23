//! The minimap: the whole frame fitted in the panel, with a rectangle around the part
//! the canvas shows. Pressing or dragging on it moves the canvas there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseButton, Pixels, Point, canvas, div, prelude::*, px};
use xd_art_ui::theme::Palette;

use super::Studio;
use super::canvas::Camera;
use super::panels::Drag;

/// Logical pixels per sprite pixel that fit a `sprite` sized image in `area`.
#[must_use]
pub fn fit(sprite: (u32, u32), area: (f32, f32)) -> f32 {
    let (w, h) = (sprite.0.max(1) as f32, sprite.1.max(1) as f32);
    (area.0 / w).min(area.1 / h).max(0.01)
}

/// The part of the sprite the canvas shows, `(x, y, w, h)` in sprite pixels, cut to
/// the sprite.
#[must_use]
pub fn view_rect(cam: &Camera, canvas: (f32, f32), sprite: (u32, u32)) -> (f32, f32, f32, f32) {
    let x0 = (-cam.origin.0 / cam.zoom).max(0.0);
    let y0 = (-cam.origin.1 / cam.zoom).max(0.0);
    let x1 = ((canvas.0 - cam.origin.0) / cam.zoom).min(sprite.0 as f32);
    let y1 = ((canvas.1 - cam.origin.1) / cam.zoom).min(sprite.1 as f32);
    (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

/// The camera moved so sprite point `p` is in the middle of the canvas.
#[must_use]
pub fn center_on(cam: &Camera, canvas: (f32, f32), p: (f32, f32)) -> Camera {
    Camera {
        origin: (
            canvas.0 / 2.0 - p.0 * cam.zoom,
            canvas.1 / 2.0 - p.1 * cam.zoom,
        ),
        ..*cam
    }
}

/// Where the fitted image sits inside the panel area: its corner and scale.
fn layout(b: Bounds<Pixels>, sprite: (u32, u32)) -> (Point<Pixels>, f32) {
    let area = (f32::from(b.size.width), f32::from(b.size.height));
    let k = fit(sprite, area);
    let (w, h) = (sprite.0 as f32 * k, sprite.1 as f32 * k);
    let at = gpui::point(
        b.origin.x + px((area.0 - w) / 2.0),
        b.origin.y + px((area.1 - h) / 2.0),
    );
    (at, k)
}

impl Studio {
    /// Moves the canvas to the sprite point under window position `p` on the minimap.
    pub(crate) fn minimap_at(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.map_bounds.get();
        let canvas = self.canvas_bounds.get();
        let area = (f32::from(canvas.size.width), f32::from(canvas.size.height));
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let (at, k) = layout(b, doc.sprite.size());
        let sp = (f32::from(p.x - at.x) / k, f32::from(p.y - at.y) / k);
        doc.camera = center_on(&doc.camera, area, sp);
        doc.fitted = false;
        cx.notify();
    }

    /// The minimap panel.
    pub(crate) fn minimap_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let size = doc.sprite.size();
        let b = self.map_bounds.get();
        let (at, k) = layout(b, size);
        let dpr = self.dpr;
        let px_size = (
            ((size.0 as f32 * k * dpr).round() as u32).clamp(1, 1024),
            ((size.1 as f32 * k * dpr).round() as u32).clamp(1, 1024),
        );
        let bd = super::backdrop(
            t,
            super::canvas::Background::Checker,
            xd_art_paint::tiled::Wrap::Off,
        );
        let (img, retired) = self.map_shown.borrow_mut().get(
            self.active,
            &doc.sprite,
            doc.frame,
            px_size,
            bd.checker,
        );
        let canvas_b = self.canvas_bounds.get();
        let (vx, vy, vw, vh) = view_rect(
            &doc.camera,
            (
                f32::from(canvas_b.size.width),
                f32::from(canvas_b.size.height),
            ),
            size,
        );
        let frame = div()
            .absolute()
            .left(at.x - b.origin.x + px(vx * k))
            .top(at.y - b.origin.y + px(vy * k))
            .w(px(vw * k))
            .h(px(vh * k))
            .border_1()
            .border_color(t.accent);
        let seen: Rc<Cell<Bounds<Pixels>>> = self.map_bounds.clone();
        let place = canvas(
            move |bounds, window, _| {
                if seen.get() != bounds {
                    seen.set(bounds);
                    window.request_animation_frame();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id("minimap")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(t.canvas)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                    s.drag = Some(Drag::Minimap);
                    s.minimap_at(e.position, cx);
                }),
            )
            .child(place)
            .child(super::anim::picture(img, retired))
            .child(frame)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_rectangle_follows_the_camera() {
        let cam = Camera {
            zoom: 4.0,
            origin: (-40.0, 0.0),
        };
        // 100 logical pixels wide at 4x show 25 sprite pixels, from pixel 10.
        assert_eq!(
            view_rect(&cam, (100.0, 400.0), (64, 64)),
            (10.0, 0.0, 25.0, 64.0)
        );
        let c = center_on(&cam, (100.0, 100.0), (32.0, 32.0));
        assert_eq!(c.origin, (50.0 - 128.0, 50.0 - 128.0));
        assert_eq!(c.zoom, 4.0);
    }

    #[test]
    fn the_map_fits_the_panel() {
        assert_eq!(fit((64, 32), (128.0, 128.0)), 2.0);
        assert_eq!(fit((256, 64), (128.0, 128.0)), 0.5);
    }
}
