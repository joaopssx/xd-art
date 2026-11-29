//! Fractal noise: several octaves of a base noise added up, each finer and fainter
//! than the one before.
//!
//! Octave `k` samples the base noise at `lacunarity^k` times the frequency and adds it
//! with `gain^k` times the weight. The sum is divided by the total weight, so it stays
//! in `-1..=1` like the base noise whatever the number of octaves. Every octave after
//! the first is moved by a fixed offset so the octaves do not all pass through zero at
//! the same lattice points; with one octave the result is exactly the base noise.

/// How octaves are added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Octaves {
    /// How many, 1 to 16.
    pub count: u32,
    /// How much the frequency grows from one octave to the next; 2 doubles it.
    pub lacunarity: f64,
    /// How much the weight shrinks from one octave to the next; 0.5 halves it. Also
    /// called persistence.
    pub gain: f64,
}

impl Default for Octaves {
    fn default() -> Self {
        Self {
            count: 4,
            lacunarity: 2.0,
            gain: 0.5,
        }
    }
}

/// The most octaves.
pub const MOST: u32 = 16;

/// How far each octave after the first is moved, per axis and per octave: a number
/// with no simple ratio to the lattice, so the octaves never line up.
const SHIFT: f64 = 17.137;

/// The fractal sum at `p` of `base`, called with the point to sample for each octave.
///
/// ```
/// use xd_art_gen::noise::fractal::{Octaves, sum};
/// use xd_art_gen::noise::simplex::Simplex;
///
/// let n = Simplex::new(1);
/// let one = Octaves { count: 1, ..Octaves::default() };
/// let p = [0.3, 1.7];
/// assert_eq!(sum(&one, p, |q| n.noise2(q[0], q[1])), n.noise2(0.3, 1.7));
/// ```
#[must_use]
pub fn sum<const N: usize>(o: &Octaves, p: [f64; N], base: impl Fn([f64; N]) -> f64) -> f64 {
    let (mut total, mut weight) = (0.0, 0.0);
    let (mut freq, mut amp) = (1.0, 1.0);
    for k in 0..o.count.clamp(1, MOST) {
        let shift = f64::from(k) * SHIFT;
        let q = p.map(|v| v * freq + shift);
        total += base(q) * amp;
        weight += amp;
        freq *= o.lacunarity;
        amp *= o.gain;
    }
    if weight > 0.0 {
        (total / weight).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
// Equal results here are meant to be the very same bits.
#[allow(clippy::float_cmp)]
mod tests {
    use super::super::simplex::Simplex;
    use super::*;

    #[test]
    fn one_octave_is_the_base_noise() {
        let n = Simplex::new(4);
        let one = Octaves {
            count: 1,
            ..Octaves::default()
        };
        for i in 0..100 {
            let p = [f64::from(i) * 0.31, f64::from(i) * -0.17, 0.5];
            assert_eq!(
                sum(&one, p, |q| n.noise3(q[0], q[1], q[2])),
                n.noise3(p[0], p[1], p[2])
            );
        }
    }

    #[test]
    fn more_octaves_stay_in_range_and_add_detail() {
        let n = Simplex::new(4);
        let base = |q: [f64; 2]| n.noise2(q[0], q[1]);
        let rough = Octaves {
            count: 8,
            gain: 0.9,
            ..Octaves::default()
        };
        let (mut change1, mut change8) = (0.0, 0.0);
        let one = Octaves {
            count: 1,
            ..Octaves::default()
        };
        for i in 0..2000 {
            let x = f64::from(i) * 0.01;
            let v = sum(&rough, [x, 0.4], base);
            assert!((-1.0..=1.0).contains(&v));
            change8 += (sum(&rough, [x + 0.01, 0.4], base) - v).abs();
            change1 += (sum(&one, [x + 0.01, 0.4], base) - sum(&one, [x, 0.4], base)).abs();
        }
        assert!(
            change8 > change1 * 1.5,
            "finer octaves move faster: {change8} {change1}"
        );
    }

    #[test]
    fn a_count_out_of_range_is_brought_in() {
        let n = Simplex::new(2);
        let base = |q: [f64; 2]| n.noise2(q[0], q[1]);
        let zero = Octaves {
            count: 0,
            ..Octaves::default()
        };
        let one = Octaves {
            count: 1,
            ..Octaves::default()
        };
        assert_eq!(sum(&zero, [0.2, 0.9], base), sum(&one, [0.2, 0.9], base));
        let many = Octaves {
            count: 99,
            ..Octaves::default()
        };
        let most = Octaves {
            count: MOST,
            ..Octaves::default()
        };
        assert_eq!(sum(&many, [0.2, 0.9], base), sum(&most, [0.2, 0.9], base));
    }
}
