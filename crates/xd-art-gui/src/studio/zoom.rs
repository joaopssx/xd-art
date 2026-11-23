//! What the mouse wheel and the zoom drag do to the view, by the preferences.
//!
//! - The wheel zooms, or, with "the wheel scrolls", moves the view; Ctrl gives the
//!   other one either way.
//! - Zooming happens around the pointer, or around the middle of the view.
//! - "Invert the wheel" turns both directions around.
//! - Scrolling moves 1 to 4 times the wheel's own distance.
//! - Dragging with Space or the middle button while holding Ctrl zooms smoothly: up
//!   zooms in, down zooms out, doubling every 100 pixels.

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
