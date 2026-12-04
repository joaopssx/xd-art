//! A brush whose color walks a ramp of palette colors as the stroke goes, instead of
//! fading with transparency: by speed (slow is the dark end), by pressure, or by the
//! distance travelled (going round the ramp every so many pixels).
//!
//! The driving value, from 0 to 1, goes through a response curve (input across, output
//! up, the curve of the color curves) and is then squeezed between a low and a high
//! limit before it picks the ramp entry. The framework does not report pen pressure yet
//! (`docs/decisions.md`), so pressure is made from speed, like the pressure of
//! [`crate::pressure`]; the pressure mode is there for when it does, and for strokes
//! replayed from samples that carry pressure.

use crate::filter::curve::Curve;
use crate::pressure::Speed;

/// What moves the color along the ramp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Drive {
    /// How fast the stroke moves: slow is the start of the ramp, fast its end.
    #[default]
    Speed,
    /// How hard it is pressed: light is the start, heavy the end.
    Pressure,
    /// How far it went: once along the ramp every `period` pixels, then again.
    Distance {
        /// Pixels for one pass along the ramp, at least 1.
        period: u32,
    },
}

/// The brush's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RampBrush {
    /// The ramp's palette indices, darkest first.
    pub ramp: Vec<u8>,
    /// What drives it.
    pub drive: Drive,
    /// The response: driving value in, place along the ramp out, both 0 to 255.
    pub curve: Curve,
    /// The lowest place used, 0 to 255 (0 is the ramp's start).
    pub low: u8,
    /// The highest place used, 0 to 255 (255 is its end).
    pub high: u8,
}

impl RampBrush {
    /// The ramp entry for driving value `v` (0 to 1); `None` for an empty ramp.
    #[must_use]
    pub fn pick(&self, v: f32) -> Option<u8> {
        let last = self.ramp.len().checked_sub(1)?;
        let t = self.curve.table();
        let shaped = f32::from(t[(v.clamp(0.0, 1.0) * 255.0).round() as usize]) / 255.0;
        let (lo, hi) = (
            f32::from(self.low.min(self.high)),
            f32::from(self.high.max(self.low)),
        );
        let place = (lo + (hi - lo) * shaped) / 255.0;
        Some(self.ramp[((place * last as f32).round() as usize).min(last)])
    }
}

/// A stroke in progress with a [`RampBrush`]: feed it every point and it says the color.
#[derive(Clone, Debug)]
pub struct Follow {
    brush: RampBrush,
    speed: Speed,
    last: Option<(i32, i32)>,
    travelled: f32,
}

impl Follow {
    /// The start of a stroke.
    #[must_use]
    pub fn new(brush: RampBrush) -> Self {
        Self {
            brush,
            speed: Speed::new(2.0, 0.0),
            last: None,
            travelled: 0.0,
        }
    }

    /// The palette index for the point `at`, reached at `t` milliseconds, pressed with
    /// `pressure` when known; `None` for an empty ramp.
    pub fn next(&mut self, at: (i32, i32), t: f64, pressure: Option<f32>) -> Option<u8> {
        if let Some(l) = self.last {
            self.travelled += ((at.0 - l.0) as f32).hypot((at.1 - l.1) as f32);
        }
        self.last = Some(at);
        // Speed made into a heaviness: 1 standing still, 0 at full speed.
        let heavy = self.speed.next(at, t);
        let v = match self.brush.drive {
            Drive::Speed => 1.0 - heavy,
            Drive::Pressure => pressure.unwrap_or(heavy),
            Drive::Distance { period } => (self.travelled / period.max(1) as f32).fract(),
        };
        self.brush.pick(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush(drive: Drive) -> RampBrush {
        RampBrush {
            ramp: vec![9, 4, 6, 1],
            drive,
            curve: Curve::identity(),
            low: 0,
            high: 255,
        }
    }

    #[test]
    fn picks_span_the_ramp_within_the_limits() {
        let b = brush(Drive::Speed);
        assert_eq!((b.pick(0.0), b.pick(1.0)), (Some(9), Some(1)));
        assert_eq!(b.pick(0.4), Some(4));
        let narrow = RampBrush {
            low: 85,
            high: 170,
            ..b.clone()
        };
        assert_eq!(
            (narrow.pick(0.0), narrow.pick(1.0)),
            (Some(4), Some(6)),
            "the ends are cut off"
        );
        let flat = RampBrush {
            curve: Curve::new(vec![(0, 255), (255, 255)]),
            ..b.clone()
        };
        assert_eq!(flat.pick(0.0), Some(1), "the curve shapes the value");
        assert_eq!(RampBrush { ramp: vec![], ..b }.pick(0.5), None);
    }

    #[test]
    fn speed_distance_and_pressure_drive_it() {
        let mut slow = Follow::new(brush(Drive::Speed));
        assert_eq!(
            slow.next((0, 0), 0.0, None),
            Some(9),
            "standing still: the start"
        );
        let mut fast = Follow::new(brush(Drive::Speed));
        fast.next((0, 0), 0.0, None);
        let mut last = None;
        for i in 1..20 {
            last = fast.next((i * 10, 0), f64::from(i), None);
        }
        assert_eq!(last, Some(1), "fast: the end");
        let mut far = Follow::new(brush(Drive::Distance { period: 8 }));
        let picks: Vec<Option<u8>> = (0..9)
            .map(|x| far.next((x, 0), f64::from(x) * 100.0, None))
            .collect();
        assert_eq!(picks[0], Some(9));
        assert_eq!(picks[8], Some(9), "once round, back at the start");
        assert!(picks[4..7].contains(&Some(6)));
        let mut pressed = Follow::new(brush(Drive::Pressure));
        assert_eq!(pressed.next((0, 0), 0.0, Some(1.0)), Some(1));
        assert_eq!(pressed.next((0, 0), 5.0, Some(0.0)), Some(9));
    }
}
