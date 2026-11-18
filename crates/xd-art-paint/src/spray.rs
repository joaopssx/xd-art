//! The spray: random dots inside a circle around the pointer.
//!
//! The dots come from a small xorshift generator. With a fixed seed, the same stroke
//! gives the same dots every time, which keeps scripts and tests repeatable; without
//! one, the seed comes from the clock.
//!
//! A pointer moved fast reports points far apart; [`Spray::to`] puts dabs along the way,
//! one every radius, so a quick sweep leaves no gaps. With a speed set, [`Spray::hold`]
//! keeps spraying where the pointer rests, so many dabs a second.

use std::time::{SystemTime, UNIX_EPOCH};

/// A spray can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spray {
    /// Radius of the circle the dots land in, in pixels.
    pub radius: u32,
    /// Dots per dab.
    pub density: u32,
    /// Dabs per second while the pointer rests, 0 for none.
    pub speed: u32,
    state: u64,
    last: Option<(i32, i32)>,
    // Thousandths of a dab owed by the time held.
    owed: u64,
}

impl Spray {
    /// A spray with the given radius and dots per dab. `seed` fixes the dots; `None`
    /// takes a seed from the clock.
    #[must_use]
    pub fn new(radius: u32, density: u32, seed: Option<u64>) -> Self {
        let seed = seed.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
        });
        Self {
            radius,
            density,
            // xorshift never leaves zero, so zero is not a valid state.
            state: seed.max(1),
            speed: 0,
            last: None,
            owed: 0,
        }
    }

    /// The same spray, spraying `speed` dabs a second while the pointer rests.
    #[must_use]
    pub fn with_speed(self, speed: u32) -> Self {
        Self { speed, ..self }
    }

    /// The dots for a move to `at`: a dab there, and dabs every radius on the way from
    /// the last point, so a fast move leaves no gap.
    pub fn to(&mut self, at: (i32, i32)) -> Vec<(i32, i32)> {
        let from = self.last.replace(at);
        let Some(from) = from else {
            return self.dab(at);
        };
        let (dx, dy) = (f64::from(at.0 - from.0), f64::from(at.1 - from.1));
        let steps = (dx.hypot(dy) / f64::from(self.radius.max(1)))
            .ceil()
            .max(1.0) as u32;
        (1..=steps)
            .flat_map(|i| {
                let f = f64::from(i) / f64::from(steps);
                let p = (
                    from.0 + (dx * f).round() as i32,
                    from.1 + (dy * f).round() as i32,
                );
                self.dab(p)
            })
            .collect()
    }

    /// The dots owed after the pointer rested `ms` milliseconds at the last point.
    pub fn hold(&mut self, ms: u32) -> Vec<(i32, i32)> {
        let Some(at) = self.last else {
            return Vec::new();
        };
        self.owed += u64::from(self.speed) * u64::from(ms);
        let n = self.owed / 1000;
        self.owed %= 1000;
        (0..n).flat_map(|_| self.dab(at)).collect()
    }

    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// A number in `0..1`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The dots of one dab at `at`, spread evenly over the circle.
    pub fn dab(&mut self, at: (i32, i32)) -> Vec<(i32, i32)> {
        let r = f64::from(self.radius);
        (0..self.density)
            .map(|_| {
                // The square root spreads dots evenly over the area instead of
                // bunching them at the center.
                let d = r * self.unit().sqrt();
                let a = self.unit() * std::f64::consts::TAU;
                (
                    at.0 + (d * a.cos()).round() as i32,
                    at.1 + (d * a.sin()).round() as i32,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_move_leaves_no_gap() {
        let mut s = Spray::new(3, 10, Some(5));
        s.to((0, 0));
        let dots = s.to((40, 0));
        // 40 pixels at one dab every 3: 14 dabs.
        assert_eq!(dots.len(), 14 * 10);
        // Every stretch of the way has dots near it.
        for x in (0..=40).step_by(3) {
            assert!(
                dots.iter().any(|&(dx, _)| (dx - x).abs() <= 3),
                "gap at {x}"
            );
        }
        assert_eq!(s.to((40, 0)).len(), 10, "no move: one dab");
    }

    #[test]
    fn resting_sprays_by_speed() {
        let mut s = Spray::new(2, 4, Some(5)).with_speed(30);
        assert!(s.hold(1000).is_empty(), "nowhere yet");
        s.to((5, 5));
        assert_eq!(s.hold(100).len(), 3 * 4);
        // A third of a dab at a time adds up.
        let n: usize = (0..3).map(|_| s.hold(12).len()).sum();
        assert_eq!(n, 4, "36 ms at 30 a second is one dab");
        assert!(Spray::new(2, 4, Some(5)).hold(1000).is_empty());
    }

    #[test]
    fn a_fixed_seed_repeats() {
        let a = Spray::new(6, 20, Some(42)).dab((10, 10));
        let b = Spray::new(6, 20, Some(42)).dab((10, 10));
        let c = Spray::new(6, 20, Some(43)).dab((10, 10));
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn dots_stay_in_the_circle_and_spread_out() {
        let mut s = Spray::new(8, 400, Some(7));
        let dots = s.dab((0, 0));
        assert!(dots.iter().all(|&(x, y)| x * x + y * y <= 64 + 8));
        let far = dots.iter().filter(|&&(x, y)| x * x + y * y > 16).count();
        // Three quarters of the area is outside radius 4.
        assert!((240..=360).contains(&far), "{far}");
    }
}
