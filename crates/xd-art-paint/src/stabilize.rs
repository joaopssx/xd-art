//! Steadier freehand strokes: the brush follows the pointer instead of sitting on it.
//!
//! - **Smooth**: each time the pointer moves, the brush goes part of the way toward it,
//!   so the shake of a hand or a mouse is averaged out. The more lag, the steadier and
//!   the slower to follow. When the stroke ends, the brush catches up to where the
//!   pointer was let go, so the stroke still ends there.
//! - **Rope**: the brush is pulled by a rope of a set length. While the pointer moves
//!   inside that length the brush stays still; past it, the brush follows at the rope's
//!   length. Small wobbles draw nothing, and curves come out clean. The stroke ends
//!   where the brush is, short of the pointer.

/// How the brush follows the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// On the pointer.
    #[default]
    Off,
    /// Part of the way each move: lag in percent, 0 (none) to 95.
    Smooth(u8),
    /// Pulled by a rope this many pixels long.
    Rope(u32),
}

/// The brush's place in a stroke being stabilized.
#[derive(Clone, Debug, PartialEq)]
pub struct Stabilizer {
    mode: Mode,
    at: Option<(f32, f32)>,
}

impl Stabilizer {
    /// A stabilizer for a new stroke.
    #[must_use]
    pub fn new(mode: Mode) -> Self {
        Self { mode, at: None }
    }

    /// Where the brush is for the pointer at `p`. The first point of a stroke puts the
    /// brush on the pointer.
    pub fn follow(&mut self, p: (f32, f32)) -> (f32, f32) {
        let Some(at) = self.at else {
            self.at = Some(p);
            return p;
        };
        let next = match self.mode {
            Mode::Off => p,
            Mode::Smooth(lag) => {
                let k = 1.0 - f32::from(lag.min(95)) / 100.0;
                (at.0 + (p.0 - at.0) * k, at.1 + (p.1 - at.1) * k)
            }
            Mode::Rope(len) => {
                let (dx, dy) = (p.0 - at.0, p.1 - at.1);
                let d = dx.hypot(dy);
                let len = len as f32;
                if d <= len {
                    at
                } else {
                    (p.0 - dx / d * len, p.1 - dy / d * len)
                }
            }
        };
        self.at = Some(next);
        next
    }

    /// The brush's last steps when the pointer is let go at `p`: with smoothing, the
    /// way to `p`, so the stroke ends where it was let go; otherwise nothing.
    pub fn finish(&mut self, p: (f32, f32)) -> Vec<(f32, f32)> {
        let Mode::Smooth(_) = self.mode else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for _ in 0..64 {
            let at = self.follow(p);
            out.push(at);
            if (at.0 - p.0).hypot(at.1 - p.1) < 0.5 {
                break;
            }
        }
        if out.last() != Some(&p) {
            self.at = Some(p);
            out.push(p);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shaky horizontal line: up and down by `amp` every step.
    fn shaky(amp: f32) -> Vec<(f32, f32)> {
        (0..60)
            .map(|i| (i as f32, if i % 2 == 0 { amp } else { -amp }))
            .collect()
    }

    fn spread(pts: &[(f32, f32)]) -> f32 {
        let (lo, hi) = pts
            .iter()
            .skip(40)
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p.1), hi.max(p.1))
            });
        hi - lo
    }

    #[test]
    fn off_stays_on_the_pointer() {
        let mut s = Stabilizer::new(Mode::Off);
        for p in shaky(2.0) {
            assert_eq!(s.follow(p), p);
        }
        assert!(s.finish((3.0, 3.0)).is_empty());
    }

    #[test]
    fn smoothing_damps_shake_and_ends_on_the_pointer() {
        let mut s = Stabilizer::new(Mode::Smooth(80));
        let out: Vec<(f32, f32)> = shaky(2.0).into_iter().map(|p| s.follow(p)).collect();
        assert!(spread(&out) < 1.5, "shake of 4 down to {}", spread(&out));
        let tail = s.finish((70.0, 0.0));
        assert_eq!(tail.last(), Some(&(70.0, 0.0)));
        // More lag, steadier.
        let mut more = Stabilizer::new(Mode::Smooth(90));
        let calmer: Vec<(f32, f32)> = shaky(2.0).into_iter().map(|p| more.follow(p)).collect();
        assert!(spread(&calmer) < spread(&out));
    }

    #[test]
    fn the_rope_ignores_wobbles_and_follows_at_its_length() {
        let mut s = Stabilizer::new(Mode::Rope(5));
        s.follow((10.0, 10.0));
        for p in [(12.0, 11.0), (8.0, 13.0), (13.0, 7.0)] {
            assert_eq!(s.follow(p), (10.0, 10.0), "inside the rope: still");
        }
        let at = s.follow((30.0, 10.0));
        assert!(
            (at.0 - 25.0).abs() < 1e-4 && (at.1 - 10.0).abs() < 1e-4,
            "{at:?}"
        );
        // A shaky line drawn with a rope longer than the shake is straight.
        let mut r = Stabilizer::new(Mode::Rope(4));
        let out: Vec<(f32, f32)> = shaky(2.0).into_iter().map(|p| r.follow(p)).collect();
        assert!(spread(&out) < 1.0, "{}", spread(&out));
        assert!(
            r.finish((99.0, 0.0)).is_empty(),
            "the stroke ends at the brush"
        );
    }
}
