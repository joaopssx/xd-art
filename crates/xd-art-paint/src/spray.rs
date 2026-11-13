//! The spray: random dots inside a circle around the pointer.
//!
//! The dots come from a small xorshift generator. With a fixed seed, the same stroke
//! gives the same dots every time, which keeps scripts and tests repeatable; without
//! one, the seed comes from the clock.

use std::time::{SystemTime, UNIX_EPOCH};

/// A spray can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spray {
    /// Radius of the circle the dots land in, in pixels.
    pub radius: u32,
    /// Dots per dab.
    pub density: u32,
    state: u64,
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
        }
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
