//! Where the tool bar goes: down the left (the default), down the right, or across the
//! top above the options bar, at the full size or compact (smaller buttons, for more
//! room to draw). The floating tool column, which focus mode always shows, can also be
//! shown outside it and dragged anywhere over the canvas.

use xd_art_text::mark;

/// The side the tool bar is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    /// Down the left, next to the left dock.
    #[default]
    Left,
    /// Down the right, next to the right dock.
    Right,
    /// Across the top, above the options bar.
    Top,
}

impl Side {
    /// Every side, in the order the menu goes through them.
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Top];

    /// Its name in the menu.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => mark("left"),
            Self::Right => mark("right"),
            Self::Top => mark("top"),
        }
    }
}

/// The tool bar settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Toolbar {
    /// Where it is.
    pub side: Side,
    /// Small buttons.
    pub compact: bool,
    /// Show the floating tool column outside focus mode too.
    pub floating: bool,
    /// Where the floating column is, in logical pixels from the canvas' top left.
    pub float_at: (i16, i16),
}

impl Default for Toolbar {
    fn default() -> Self {
        Self {
            side: Side::Left,
            compact: false,
            floating: false,
            float_at: (12, 12),
        }
    }
}

impl Toolbar {
    /// The side of a button, in logical pixels.
    #[must_use]
    pub fn button(&self) -> f32 {
        if self.compact { 20.0 } else { 26.0 }
    }

    /// How thick the bar is across its length, in logical pixels.
    #[must_use]
    pub fn thickness(&self) -> f32 {
        self.button() + 8.0
    }

    /// The next side.
    #[must_use]
    pub fn next_side(self) -> Self {
        let i = Side::ALL.iter().position(|&s| s == self.side).unwrap_or(0);
        Self {
            side: Side::ALL[(i + 1) % Side::ALL.len()],
            ..self
        }
    }

    /// Six bytes for the preferences.
    #[must_use]
    pub fn encode(&self) -> [u8; 6] {
        let side = Side::ALL.iter().position(|&s| s == self.side).unwrap_or(0) as u8;
        let [x0, x1] = self.float_at.0.to_le_bytes();
        let [y0, y1] = self.float_at.1.to_le_bytes();
        [
            side,
            u8::from(self.compact) | u8::from(self.floating) << 1,
            x0,
            x1,
            y0,
            y1,
        ]
    }

    /// Settings from [`Toolbar::encode`]'s bytes.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: [u8; 6] = b.get(..6)?.try_into().ok()?;
        Some(Self {
            side: *Side::ALL.get(usize::from(b[0])).unwrap_or(&Side::Left),
            compact: b[1] & 1 != 0,
            floating: b[1] & 2 != 0,
            float_at: (
                i16::from_le_bytes([b[2], b[3]]),
                i16::from_le_bytes([b[4], b[5]]),
            ),
        })
    }
}

/// Where the floating column goes with the pointer at `at` holding it `grip` from its
/// corner: kept so its corner, and a grip's worth of it, stay inside a canvas of
/// `view` logical pixels.
#[must_use]
pub fn place(at: (f32, f32), grip: (f32, f32), view: (f32, f32)) -> (i16, i16) {
    let axis = |a: f32, g: f32, v: f32| (a - g).clamp(0.0, (v - 32.0).max(0.0)).round() as i16;
    (axis(at.0, grip.0, view.0), axis(at.1, grip.1, view.1))
}

/// Heights of the rows above and below the canvas that are always there: the top bar,
/// the options bar, the status bar and the footer, in logical pixels.
pub const ROWS: f32 = 36.0 + 28.0 + 22.0 + 22.0;

/// The canvas' width and height in a window of `window` logical pixels, with docks of
/// `left`, `right` and `bottom` (0 when closed) and the tool bar `bar`. The footer and
/// the status bar always keep their rows.
#[must_use]
pub fn canvas_room(
    window: (f32, f32),
    (left, right, bottom): (f32, f32, f32),
    bar: &Toolbar,
) -> (f32, f32) {
    let across = if bar.side == Side::Top {
        0.0
    } else {
        bar.thickness()
    };
    let down = if bar.side == Side::Top {
        bar.thickness()
    } else {
        0.0
    };
    (
        window.0 - left - right - across,
        window.1 - ROWS - bottom - down,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_toolbar_choice_hides_the_canvas_at_the_smallest_window() {
        // The smallest window the app allows (lib.rs) with every default dock open.
        let window = (640.0, 420.0);
        let docks = (220.0, 240.0, 150.0);
        for side in Side::ALL {
            for compact in [false, true] {
                for floating in [false, true] {
                    let bar = Toolbar {
                        side,
                        compact,
                        floating,
                        ..Toolbar::default()
                    };
                    let (w, h) = canvas_room(window, docks, &bar);
                    assert!(w >= 100.0 && h >= 100.0, "{side:?} {compact}: {w} x {h}");
                }
            }
        }
        let wide = canvas_room(window, docks, &Toolbar::default());
        let compact = canvas_room(
            window,
            docks,
            &Toolbar {
                compact: true,
                ..Toolbar::default()
            },
        );
        assert!(compact.0 > wide.0, "compact gives room back");
    }

    #[test]
    fn the_floating_column_follows_its_grip_and_stays_in_view() {
        assert_eq!(place((100.0, 50.0), (10.0, 4.0), (800.0, 600.0)), (90, 46));
        assert_eq!(place((-40.0, 50.0), (10.0, 4.0), (800.0, 600.0)), (0, 46));
        assert_eq!(
            place((900.0, 700.0), (0.0, 0.0), (800.0, 600.0)),
            (768, 568)
        );
        assert_eq!(
            place((5.0, 5.0), (0.0, 0.0), (10.0, 10.0)),
            (0, 0),
            "a tiny canvas"
        );
    }

    #[test]
    fn toolbar_settings_round_trip_and_cycle() {
        let t = Toolbar {
            side: Side::Top,
            compact: true,
            floating: true,
            float_at: (-30, 400),
        };
        assert_eq!(Toolbar::decode(&t.encode()), Some(t));
        assert_eq!(
            Toolbar::decode(&[9, 0, 0, 0, 0, 0]).map(|t| t.side),
            Some(Side::Left)
        );
        assert_eq!(Toolbar::default().next_side().side, Side::Right);
        assert_eq!(t.next_side().side, Side::Left);
    }
}
