//! What the mouse wheel and the zoom drag do to the view, by the preferences.
//!
//! - The wheel zooms, or, with "the wheel scrolls", moves the view; Ctrl gives the
//!   other one either way.
//! - Zooming happens around the pointer, or around the middle of the view.
//! - "Invert the wheel" turns both directions around.
//! - Scrolling moves 1 to 4 times the wheel's own distance.
//! - Dragging with Space or the middle button while holding Ctrl zooms smoothly: up
//!   zooms in, down zooms out, doubling every 100 pixels.
//! - With "smooth zoom" a zoom step glides there in 100 ms instead of jumping, keeping
//!   the same point still all the way; never when motion is reduced.

use super::canvas::Camera;
use super::settings::Settings;

/// What one wheel event does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wheel {
    /// Zoom a step in (`true`) or out, keeping the sprite point under `at` (canvas
    /// coordinates) where it is.
    Zoom(bool, (f32, f32)),
    /// Move the view by this many logical pixels.
    Pan(f32, f32),
}

/// What a wheel turn of `delta` logical pixels (down positive) does, with Ctrl held or
/// not, the pointer at `pointer` and the middle of the view at `middle`. Nothing for a
/// turn too small to count.
#[must_use]
pub fn wheel(
    s: &Settings,
    delta: (f32, f32),
    ctrl: bool,
    pointer: (f32, f32),
    middle: (f32, f32),
) -> Option<Wheel> {
    let sign = if s.invert_wheel { -1.0 } else { 1.0 };
    let (dx, dy) = (delta.0 * sign, delta.1 * sign);
    if dx.abs() < 0.5 && dy.abs() < 0.5 {
        return None;
    }
    if s.wheel_scrolls != ctrl {
        let k = f32::from(s.scroll_speed.max(1));
        return Some(Wheel::Pan(dx * k, dy * k));
    }
    if dy.abs() < 0.5 {
        return None;
    }
    let at = if s.zoom_from_middle { middle } else { pointer };
    Some(Wheel::Zoom(dy > 0.0, at))
}

/// The camera after a zoom drag moved the pointer `dy` logical pixels down, zooming
/// around `at`, held between the smallest and largest zoom.
#[must_use]
pub fn slide(cam: &Camera, dy: f32, at: (f32, f32)) -> Camera {
    let levels = crate::preview::LEVELS;
    let z = (cam.zoom * 2f32.powf(-dy / 100.0)).clamp(levels[0], levels[levels.len() - 1]);
    let s = cam.to_sprite(at);
    // Not rounded, so a slow drag does not creep.
    Camera {
        zoom: z,
        origin: (at.0 - s.0 * z, at.1 - s.1 * z),
    }
}

/// How long a smooth zoom step takes.
pub const GLIDE: std::time::Duration = std::time::Duration::from_millis(100);

/// A zoom step on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    /// The camera it started from.
    pub from: Camera,
    /// The camera it ends at.
    pub to: Camera,
    /// The canvas point that stays still.
    pub at: (f32, f32),
}

impl Glide {
    /// The camera at `t`, from 0 (start) to 1 (end): the zoom changes by the same
    /// factor in equal times, and the sprite point under `at` stays under it.
    #[must_use]
    pub fn camera(&self, t: f32) -> Camera {
        if t >= 1.0 {
            return self.to;
        }
        let t = t.max(0.0);
        let z = self.from.zoom * (self.to.zoom / self.from.zoom).powf(t);
        let s = self.from.to_sprite(self.at);
        Camera {
            zoom: z,
            origin: (self.at.0 - s.0 * z, self.at.1 - s.1 * z),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::default()
    }

    #[test]
    fn the_wheel_zooms_or_scrolls_as_set() {
        let (p, m) = ((10.0, 20.0), (300.0, 200.0));
        let s = settings();
        assert_eq!(
            wheel(&s, (0.0, 30.0), false, p, m),
            Some(Wheel::Zoom(true, p))
        );
        assert_eq!(
            wheel(&s, (0.0, -30.0), false, p, m),
            Some(Wheel::Zoom(false, p))
        );
        assert_eq!(
            wheel(&s, (5.0, 30.0), true, p, m),
            Some(Wheel::Pan(5.0, 30.0)),
            "Ctrl scrolls"
        );
        let scrolls = Settings {
            wheel_scrolls: true,
            scroll_speed: 2,
            ..s
        };
        assert_eq!(
            wheel(&scrolls, (5.0, 30.0), false, p, m),
            Some(Wheel::Pan(10.0, 60.0))
        );
        assert_eq!(
            wheel(&scrolls, (0.0, 30.0), true, p, m),
            Some(Wheel::Zoom(true, p)),
            "Ctrl zooms"
        );
        let middle = Settings {
            zoom_from_middle: true,
            ..s
        };
        assert_eq!(
            wheel(&middle, (0.0, 30.0), false, p, m),
            Some(Wheel::Zoom(true, m))
        );
        let inverted = Settings {
            invert_wheel: true,
            ..s
        };
        assert_eq!(
            wheel(&inverted, (0.0, 30.0), false, p, m),
            Some(Wheel::Zoom(false, p))
        );
        assert_eq!(wheel(&s, (0.2, 0.1), false, p, m), None);
        assert_eq!(
            wheel(&s, (9.0, 0.0), false, p, m),
            None,
            "sideways does not zoom"
        );
    }

    #[test]
    fn the_pixel_under_the_cursor_stays_put_when_zooming() {
        let s = Settings::default();
        for zoom in crate::preview::LEVELS {
            for origin in [(0.0, 0.0), (-123.0, 47.0), (311.0, -9.0)] {
                let c = Camera { zoom, origin };
                // The pointer on the middle of sprite pixel (7, 3).
                let at = c.to_canvas((7.5, 3.5));
                for turn in [30.0, -30.0] {
                    let Some(Wheel::Zoom(up, p)) = wheel(&s, (0.0, turn), false, at, (0.0, 0.0))
                    else {
                        panic!("the wheel zooms");
                    };
                    let after = c.zoom_at(c.step(up), p);
                    if after.zoom >= 1.0 {
                        assert_eq!(after.pixel(at), (7, 3), "zoom {zoom} to {}", after.zoom);
                    } else {
                        // Below 1 a pixel is smaller than the half pixel the origin
                        // rounds to, so the point can only be close.
                        let q = after.to_sprite(at);
                        let reach = 0.5 / after.zoom + 0.5;
                        assert!((q.0 - 7.5).abs() <= reach && (q.1 - 3.5).abs() <= reach);
                    }
                }
            }
        }
    }

    #[test]
    fn a_glide_keeps_its_point_and_ends_exactly_at_the_step() {
        let from = Camera {
            zoom: 2.0,
            origin: (10.0, 30.0),
        };
        let at = (100.0, 80.0);
        let to = from.zoom_at(8.0, at);
        let g = Glide { from, to, at };
        assert_eq!(g.camera(0.0).zoom, 2.0);
        assert!(
            (g.camera(0.5).zoom - 4.0).abs() < 1e-4,
            "halfway in factor, not in amount"
        );
        assert_eq!(g.camera(1.0), to);
        assert_eq!(g.camera(3.0), to);
        let s = from.to_sprite(at);
        for t in [0.1, 0.4, 0.9] {
            let p = g.camera(t).to_sprite(at);
            assert!((p.0 - s.0).abs() < 1e-3 && (p.1 - s.1).abs() < 1e-3, "{t}");
        }
    }

    #[test]
    fn a_zoom_drag_doubles_every_hundred_pixels_around_its_point() {
        let c = Camera {
            zoom: 4.0,
            origin: (13.0, -7.0),
        };
        let at = (120.0, 90.0);
        let up = slide(&c, -100.0, at);
        assert!((up.zoom - 8.0).abs() < 1e-4);
        let before = c.to_sprite(at);
        let after = up.to_sprite(at);
        assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
        assert!((slide(&c, 200.0, at).zoom - 1.0).abs() < 1e-4);
        let levels = crate::preview::LEVELS;
        assert_eq!(slide(&c, 1e6, at).zoom, levels[0]);
        assert_eq!(slide(&c, -1e6, at).zoom, levels[levels.len() - 1]);
    }
}
