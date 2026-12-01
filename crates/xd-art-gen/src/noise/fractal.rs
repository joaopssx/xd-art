//! Fractal noise: several octaves of a base noise added up, each finer and fainter
//! than the one before.
//!
//! Octave `k` samples the base noise at `lacunarity^k` times the frequency and adds it
//! with `gain^k` times the weight. The sum is divided by the total weight, so it stays
//! in `-1..=1` like the base noise whatever the number of octaves. Every octave after
//! the first is moved by a fixed offset so the octaves do not all pass through zero at
//! the same lattice points; with one octave the result is exactly the base noise.

/// How each octave goes into the total.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Compose {
    /// The octaves as they are: soft hills and valleys, from -1 to 1.
    #[default]
    Sum,
    /// The size of the plain sum: wherever it crosses zero a sharp fold appears, like
    /// creases or veins. From 0 to 1.
    Folded,
    /// The size of every octave added up: billowing, cloud and fire like. From 0 to 1.
    Turbulence,
}

impl Compose {
    /// Every way, in menu order.
    pub const ALL: [Self; 3] = [Self::Sum, Self::Folded, Self::Turbulence];

    /// Short name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Folded => "folded",
            Self::Turbulence => "turbulence",
        }
    }

    /// A total of this way brought to `0..=1`.
    #[must_use]
    pub fn unit(self, v: f64) -> f64 {
        match self {
            Self::Sum => super::unit(v),
            Self::Folded | Self::Turbulence => v.clamp(0.0, 1.0),
        }
    }
}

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
    sum_with(o, Compose::Sum, p, base)
}

/// [`sum`] with the octaves going in the way `how` says.
#[must_use]
pub fn sum_with<const N: usize>(
    o: &Octaves,
    how: Compose,
    p: [f64; N],
    base: impl Fn([f64; N]) -> f64,
) -> f64 {
    let (mut total, mut weight) = (0.0, 0.0);
    let (mut freq, mut amp) = (1.0, 1.0);
    for k in 0..o.count.clamp(1, MOST) {
        let shift = f64::from(k) * SHIFT;
        let q = p.map(|v| v * freq + shift);
        let v = base(q);
        total += if how == Compose::Turbulence {
            v.abs()
        } else {
            v
        } * amp;
        weight += amp;
        freq *= o.lacunarity;
        amp *= o.gain;
    }
    let v = if weight > 0.0 {
        (total / weight).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    if how == Compose::Folded { v.abs() } else { v }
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
    fn the_three_ways_relate_as_they_should() {
        let n = Simplex::new(6);
        let base = |q: [f64; 2]| n.noise2(q[0], q[1]);
        let o = Octaves::default();
        let one = Octaves {
            count: 1,
            ..Octaves::default()
        };
        for i in 0..400 {
            let p = [f64::from(i) * 0.093, f64::from(i) * 0.051];
            let plain = sum(&o, p, base);
            let folded = sum_with(&o, Compose::Folded, p, base);
            let turb = sum_with(&o, Compose::Turbulence, p, base);
            assert_eq!(folded, plain.abs());
            assert!(folded >= 0.0 && (0.0..=1.0).contains(&turb));
            assert!(
                turb >= folded - 1e-12,
                "the size of a sum is at most the sum of sizes"
            );
            assert_eq!(sum_with(&one, Compose::Turbulence, p, base), base(p).abs());
        }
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
