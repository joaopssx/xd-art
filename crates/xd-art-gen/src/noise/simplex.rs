//! Smooth gradient noise on a simplex lattice, in two, three and four dimensions.
//!
//! Space is cut into simplices (triangles in 2D, tetrahedra in 3D, their cousins in
//! 4D) by skewing the square grid. Each corner of the simplex holding a point gets a
//! gradient picked by hashing its lattice coordinates through a seeded permutation, and
//! the point's value is the sum, over the corners, of the gradient's dot product with
//! the offset to that corner, faded by `(r² - d²)⁴`. With `r² = 0.5` every corner's
//! share is already zero on the far side of the simplex, so the noise has no seams.
//!
//! The same seed and coordinates give the same value on every machine: the permutation
//! comes from integer arithmetic and the gradients are small integer vectors made unit
//! length with `sqrt`, which IEEE floats round exactly, so no trigonometry is involved.
//! Written from the general description of simplex noise; it is not a copy of any
//! particular implementation and its values are its own.

use std::sync::OnceLock;

/// Lattice coordinates are hashed modulo this.
const SIZE: usize = 1024;
const MASK: i64 = SIZE as i64 - 1;

/// The kernel's radius, squared.
const R2: f64 = 0.5;

/// The factors that skew a point onto the simplex lattice and back, for 2, 3 and 4
/// dimensions: `(sqrt(n + 1) - 1) / n` and `(1 - 1 / sqrt(n + 1)) / n`, written out so
/// they are not worked out again for every point.
const SKEW: [(f64, f64); 4] = [
    (0.366_025_403_784_438_6, 0.211_324_865_405_187_1),
    (1.0 / 3.0, 1.0 / 6.0),
    (0.309_016_994_374_947_4, 0.138_196_601_125_010_5),
    (0.274_291_885_177_431_8, 0.103_672_587_831_795_5),
];

/// Where dimension `n` (2, 3, 4 or 6) is in the per-dimension tables.
const fn slot(n: usize) -> usize {
    match n {
        2 => 0,
        3 => 1,
        4 => 2,
        _ => 3,
    }
}

/// Seeded noise.
#[derive(Clone)]
pub struct Simplex {
    /// A shuffle of `0..SIZE`, twice over so a hash never wraps.
    perm: Box<[u16]>,
}

impl std::fmt::Debug for Simplex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Simplex").finish_non_exhaustive()
    }
}

/// The next value of a 64-bit linear congruential generator (Knuth's constants).
pub(crate) fn lcg(x: &mut u64) -> u64 {
    *x = x
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *x
}

/// Unit gradients for `n` dimensions: every vector of -1, 0 and 1 but the zero one
/// (and in 2D also the knight's moves, to fill the gaps between the eight), made unit
/// length.
fn gradients(n: usize) -> Vec<f64> {
    let mut out = Vec::new();
    let mut push = |v: &[i32]| {
        let len = f64::from(v.iter().map(|c| c * c).sum::<i32>()).sqrt();
        out.extend(v.iter().map(|&c| f64::from(c) / len));
    };
    let total = 3usize.pow(n as u32);
    for code in 0..total {
        let mut v = vec![0i32; n];
        let mut c = code;
        for a in &mut v {
            *a = (c % 3) as i32 - 1;
            c /= 3;
        }
        if v.iter().any(|&c| c != 0) {
            push(&v);
        }
    }
    if n == 2 {
        for (a, b) in [(1, 2), (2, 1)] {
            for (sa, sb) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                push(&[a * sa, b * sb]);
            }
        }
    }
    out
}

/// The gradients for dimensions 2, 3 and 4, made once.
fn table(n: usize) -> &'static [f64] {
    static T: OnceLock<[Vec<f64>; 4]> = OnceLock::new();
    &T.get_or_init(|| [gradients(2), gradients(3), gradients(4), gradients(6)])[slot(n)]
}

/// What brings the largest sums seen to about 1, per dimension: one over the largest
/// raw value over 640 000 samples on four seeds (0.0101 in 2D, 0.00926 in 3D, 0.00919
/// in 4D, 0.00875 in 6D). The result is clamped, so a rare larger value stays in range.
const SCALE: [f64; 4] = [99.0, 108.0, 108.0, 114.0];

impl Simplex {
    /// Noise for `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let mut p: Vec<u16> = (0..SIZE as u16).collect();
        let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
        for i in (1..SIZE).rev() {
            let j = (lcg(&mut x) >> 33) as usize % (i + 1);
            p.swap(i, j);
        }
        let mut perm = Vec::with_capacity(2 * SIZE);
        perm.extend_from_slice(&p);
        perm.extend_from_slice(&p);
        Self {
            perm: perm.into_boxed_slice(),
        }
    }

    fn hash<const N: usize>(&self, c: [i64; N]) -> usize {
        let mut h = 0usize;
        for &v in c.iter().rev() {
            h = usize::from(self.perm[(v & MASK) as usize + h]);
        }
        h
    }

    /// The raw sum at `p`, before scaling.
    fn sum<const N: usize>(&self, p: [f64; N]) -> f64 {
        let (skew, unskew) = SKEW[slot(N)];
        let s = p.iter().sum::<f64>() * skew;
        let cell = p.map(|v| (v + s).floor() as i64);
        let t = cell.iter().sum::<i64>() as f64 * unskew;
        let mut d0 = [0.0; N];
        for a in 0..N {
            d0[a] = p[a] - (cell[a] as f64 - t);
        }
        // Rank 0 is the largest offset: the simplex's corners step along the axes
        // from the largest offset to the smallest.
        let mut rank = [0usize; N];
        for a in 0..N {
            rank[a] = (0..N)
                .filter(|&b| d0[b].total_cmp(&d0[a]).then_with(|| a.cmp(&b)).is_gt())
                .count();
        }
        let grads = table(N);
        let count = grads.len() / N;
        let mut total = 0.0;
        for k in 0..=N {
            let mut corner = cell;
            let mut d = [0.0; N];
            let mut r = R2;
            for a in 0..N {
                let step = usize::from(rank[a] < k);
                corner[a] += step as i64;
                d[a] = d0[a] - step as f64 + k as f64 * unskew;
                r -= d[a] * d[a];
            }
            if r <= 0.0 {
                continue;
            }
            let g = &grads[(self.hash(corner) % count) * N..][..N];
            let dot: f64 = g.iter().zip(&d).map(|(g, d)| g * d).sum();
            let r2 = r * r;
            total += r2 * r2 * dot;
        }
        total
    }

    fn scaled<const N: usize>(&self, p: [f64; N]) -> f64 {
        (self.sum(p) * SCALE[slot(N)]).clamp(-1.0, 1.0)
    }

    /// The noise at `(x, y)`, in `-1..=1`.
    ///
    /// ```
    /// use xd_art_gen::noise::simplex::Simplex;
    ///
    /// let n = Simplex::new(7);
    /// let v = n.noise2(3.25, -1.5);
    /// assert!((-1.0..=1.0).contains(&v));
    /// assert_eq!(v, Simplex::new(7).noise2(3.25, -1.5));
    /// ```
    #[must_use]
    pub fn noise2(&self, x: f64, y: f64) -> f64 {
        self.scaled([x, y])
    }

    /// The noise at `(x, y, z)`, in `-1..=1`.
    #[must_use]
    pub fn noise3(&self, x: f64, y: f64, z: f64) -> f64 {
        self.scaled([x, y, z])
    }

    /// The noise at `(x, y, z, w)`, in `-1..=1`.
    #[must_use]
    pub fn noise4(&self, x: f64, y: f64, z: f64, w: f64) -> f64 {
        self.scaled([x, y, z, w])
    }

    /// The noise at a point of six coordinates, in `-1..=1`: room for two circles of a
    /// tile and one of time.
    #[must_use]
    pub fn noise6(&self, p: [f64; 6]) -> f64 {
        self.scaled(p)
    }
}

#[cfg(test)]
// Determinism means the very same bits, so the tests compare floats exactly.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_noise_and_others_differ() {
        let (a, b, c) = (Simplex::new(1), Simplex::new(1), Simplex::new(2));
        let mut differ = 0;
        for i in 0..200 {
            let (x, y) = (f64::from(i) * 0.37, f64::from(i) * -0.19);
            assert_eq!(a.noise2(x, y), b.noise2(x, y));
            assert_eq!(a.noise4(x, y, 0.5, x), b.noise4(x, y, 0.5, x));
            differ += usize::from(a.noise2(x, y) != c.noise2(x, y));
        }
        assert!(differ > 150, "{differ}");
    }

    /// Mean, standard deviation and largest size over a grid, for each dimension.
    fn stats(n: &Simplex, dims: usize) -> (f64, f64, f64) {
        let (mut sum, mut sq, mut most) = (0.0, 0.0, 0.0f64);
        let mut count = 0.0;
        for i in 0..160 {
            for j in 0..160 {
                let (x, y) = (f64::from(i) * 0.173, f64::from(j) * 0.191);
                let raw = match dims {
                    2 => n.sum([x, y]),
                    3 => n.sum([x, y, x * 0.3 - y]),
                    _ => n.sum([x, y, y * 0.7, x - y * 0.2]),
                };
                let v = raw * SCALE[slot(dims)];
                sum += v;
                sq += v * v;
                most = most.max(v.abs());
                count += 1.0;
            }
        }
        let mean = sum / count;
        (mean, (sq / count - mean * mean).sqrt(), most)
    }

    #[test]
    fn values_spread_over_the_range_around_zero() {
        let n = Simplex::new(42);
        for dims in 2..=4 {
            let (mean, dev, most) = stats(&n, dims);
            assert!(mean.abs() < 0.05, "{dims}d mean {mean}");
            // Measured: about 0.54, 0.39 and 0.25 for 2D, 3D and 4D.
            assert!((0.2..0.6).contains(&dev), "{dims}d deviation {dev}");
            assert!((0.7..=1.05).contains(&most), "{dims}d largest {most}");
        }
    }

    #[test]
    fn neighbors_are_close() {
        let n = Simplex::new(3);
        let step = 1e-4;
        for i in 0..500 {
            let (x, y) = (f64::from(i) * 0.731, f64::from(i) * 0.277);
            let d = (n.noise2(x, y) - n.noise2(x + step, y)).abs();
            assert!(d < 0.01, "jump of {d} at {x} {y}");
            let d = (n.noise3(x, y, 0.5) - n.noise3(x, y, 0.5 + step)).abs();
            assert!(d < 0.01, "3d jump of {d}");
        }
    }

    #[test]
    fn the_skew_factors_are_the_formulas() {
        for (&(f, g), n) in SKEW.iter().zip([2.0f64, 3.0, 4.0, 6.0]) {
            let root = (n + 1.0).sqrt();
            assert!((f - (root - 1.0) / n).abs() < 1e-15);
            assert!((g - (1.0 - 1.0 / root) / n).abs() < 1e-15);
        }
    }

    #[test]
    fn one_thread_and_many_fill_the_same() {
        let n = Simplex::new(11);
        let cancel = xd_art_core::cancel::Cancel::default();
        let make = || {
            let mut buf = vec![0f32; 300 * 200];
            super::super::fill(&mut buf, 300, &cancel, |x, y| {
                n.noise2(x as f64 * 0.05, y as f64 * 0.05) as f32
            })
            .unwrap();
            buf
        };
        let one = xd_art_core::par::with_threads(1, make);
        let many = xd_art_core::par::with_threads(8, make);
        assert_eq!(one, many);
        assert!(one.iter().any(|&v| v != 0.0));
    }

    #[test]
    fn a_cancelled_fill_stops() {
        let cancel = xd_art_core::cancel::Cancel::default();
        cancel.cancel();
        let mut buf = vec![0f32; 64 * 64];
        let r = super::super::fill(&mut buf, 64, &cancel, |_, _| 1.0);
        assert!(matches!(r, Err(crate::Error::Cancelled)));
    }

    /// A fingerprint of a grid of values for seed 7, each rounded to a millionth.
    fn fingerprint(dims: usize) -> u64 {
        let n = Simplex::new(7);
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for i in 0..64 {
            for j in 0..64 {
                let (x, y) = (f64::from(i) * 0.137, f64::from(j) * 0.211);
                let v = match dims {
                    2 => n.noise2(x, y),
                    3 => n.noise3(x, y, 0.75),
                    _ => n.noise4(x, y, 0.75, -1.25),
                };
                for b in ((v * 1e6).round() as i64).to_le_bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        h
    }

    /// Changing these means every saved noise picture comes out different: only on
    /// purpose, and the pictures in recipes are made again.
    #[test]
    fn the_values_for_a_seed_stay_the_same() {
        assert_eq!(fingerprint(2), 0x8a67_8b86_02c0_0539);
        assert_eq!(fingerprint(3), 0x17ce_7914_48b8_4446);
        assert_eq!(fingerprint(4), 0x328d_12ce_a33b_53a3);
    }

    proptest::proptest! {
        #[test]
        fn every_value_is_in_range(
            seed: u64,
            x in -1e4f64..1e4,
            y in -1e4f64..1e4,
            z in -1e4f64..1e4,
            w in -1e4f64..1e4,
        ) {
            let n = Simplex::new(seed);
            let six = n.noise6([x, y, z, w, x - z, y + w]);
            for v in [n.noise2(x, y), n.noise3(x, y, z), n.noise4(x, y, z, w), six] {
                proptest::prop_assert!(v.is_finite() && (-1.0..=1.0).contains(&v));
            }
        }
    }

    #[test]
    fn lattice_points_are_zero() {
        let n = Simplex::new(9);
        assert_eq!(n.noise2(0.0, 0.0), 0.0);
        assert_eq!(n.noise3(0.0, 0.0, 0.0), 0.0);
        assert_eq!(n.noise4(0.0, 0.0, 0.0, 0.0), 0.0);
    }
}
