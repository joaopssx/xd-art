//! Isometric mode: one click turns on a 2:1 grid over the canvas, snapping to its
//! points, and box drawing with the rectangle tool (drag the ground, release, move up
//! for the height, click to place). The box's faces take the foreground color for the
//! top, the background color for the left face and their mix for the right one, with
//! no outline.

use gpui::{Bounds, Context, PathBuilder, Pixels, Window, point, px};
use xd_art_paint::iso::{Gesture, IsoBox, shade};

use super::Studio;
use super::canvas::Camera;

/// The isometric grid point nearest `at`: points sit where `x` is even and `x / 2 + y`
/// is even, so ground steps go two pixels across for one down.
#[must_use]
pub fn snap(at: (f32, f32)) -> (i32, i32) {
    let (u, v) = (f32::midpoint(at.0 / 2.0, at.1), (at.1 - at.0 / 2.0) / 2.0);
    let (u, v) = (u.round() as i32, v.round() as i32);
    (2 * u - 2 * v, u + v)
}

/// Paints the isometric grid, one line every `step` ground steps, over the canvas at
/// `b` seen through `cam`, across a `w` by `h` sprite.
pub fn paint_grid(
    cam: Camera,
    (w, h): (u32, u32),
    b: Bounds<Pixels>,
    window: &mut Window,
    color: gpui::Hsla,
) {
    let step = 4i32;
    let at = |x: f32, y: f32| {
        let (sx, sy) = cam.to_canvas((x, y));
        b.origin + point(px(sx), px(sy))
    };
    let (w, h) = (w as f32, h as f32);
    let reach = (w + 2.0 * h) as i32;
    let mut line = |from: (f32, f32), to: (f32, f32)| {
        let mut pb = PathBuilder::stroke(px(1.0));
        pb.move_to(at(from.0, from.1));
        pb.line_to(at(to.0, to.1));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    };
    // Lines going down to the right (constant v) and down to the left (constant u).
    let mut k = -reach;
    while k <= reach {
        let c = k as f32;
        line((c, 0.0), (c + 2.0 * h, h));
        line((c, 0.0), (c - 2.0 * h, h));
        k += 2 * step;
    }
}

impl Studio {
    /// Turns isometric mode on or off.
    pub(crate) fn toggle_iso(&mut self, cx: &mut Context<Self>) {
        self.iso_mode = !self.iso_mode;
        self.iso_gesture = Gesture::Idle;
        if self.iso_mode {
            self.tools.tool = super::tool::Tool::Rect;
        }
        cx.notify();
    }

    fn iso_active(&self) -> bool {
        self.iso_mode && self.tools.tool == super::tool::Tool::Rect
    }

    /// A press in isometric mode; true when it was taken.
    pub(crate) fn iso_press(&mut self, at: (f32, f32), cx: &mut Context<Self>) -> bool {
        if !self.iso_active() {
            return false;
        }
        if let Some(b) = self.iso_gesture.press(snap(at)) {
            self.place_iso_box(b);
        }
        cx.notify();
        true
    }

    /// The pointer moved in isometric mode; true when it was taken.
    pub(crate) fn iso_move(&mut self, at: (f32, f32), cx: &mut Context<Self>) -> bool {
        if !self.iso_active() || self.iso_gesture == Gesture::Idle {
            return false;
        }
        let p = match self.iso_gesture {
            Gesture::Height(..) => (at.0.floor() as i32, at.1.floor() as i32),
            _ => snap(at),
        };
        self.iso_gesture.moved(p);
        cx.notify();
        true
    }

    /// The button came up in isometric mode; true when it was taken.
    pub(crate) fn iso_release(&mut self, at: (f32, f32), cx: &mut Context<Self>) -> bool {
        if !self.iso_active() || !matches!(self.iso_gesture, Gesture::Base(..)) {
            return false;
        }
        self.iso_gesture.released(snap(at));
        cx.notify();
        true
    }

    /// The pixels and colors of the box being drawn, for the canvas.
    pub(crate) fn iso_preview(&self) -> Vec<((i32, i32), [u8; 4])> {
        let Some(b) = self.iso_gesture.preview().filter(|_| self.iso_active()) else {
            return Vec::new();
        };
        let colors = self.iso_colors();
        shade(&b, [0, 1, 2], None)
            .into_iter()
            .map(|(p, i)| (p, colors[i as usize]))
            .collect()
    }

    fn iso_colors(&self) -> [[u8; 4]; 3] {
        let (fg, bg) = (self.tools.fg, self.tools.bg);
        let mid = std::array::from_fn(|k| ((u16::from(fg[k]) + u16::from(bg[k])) / 2) as u8);
        [fg, bg, mid]
    }

    fn place_iso_box(&mut self, b: IsoBox) {
        let colors = self.iso_colors();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let pixels = shade(&b, [0, 1, 2], None);
        let target = xd_art_paint::filter::Target::cel(layer, doc.frame);
        let done = xd_art_paint::filter::apply(&mut doc.sprite, "isometric box", &target, |img| {
            let mut out = img.clone();
            for &((x, y), i) in &pixels {
                if x >= 0 && y >= 0 {
                    out.set(x, y, xd_art_doc::color::pack(colors[i as usize]));
                }
            }
            out
        });
        if let Err(e) = done {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_snap_to_the_2_to_1_lattice() {
        for at in [(0.2, 0.1), (3.0, 1.4), (-5.0, 7.7), (10.9, 2.2)] {
            let (x, y) = snap(at);
            assert_eq!(x.rem_euclid(2), 0, "{at:?}");
            assert_eq!((x / 2 + y).rem_euclid(2), 0, "{at:?}");
            assert!(
                (x as f32 - at.0).abs() <= 2.5 && (y as f32 - at.1).abs() <= 1.5,
                "{at:?} -> {x}, {y}"
            );
        }
        assert_eq!(snap((4.0, 2.0)), (4, 2));
    }
}
