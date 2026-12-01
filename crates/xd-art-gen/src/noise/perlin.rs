//! Classic gradient noise on a square grid, in two and three dimensions.
//!
//! Every grid corner gets a gradient picked by hashing its coordinates through a seeded
//! permutation. A point's value blends, over the corners of its cell, each gradient's
//! dot product with the offset to that corner, with the smooth weight `6t⁵ - 15t⁴ +
//! 10t³`, whose first and second derivatives are zero at the cell's edges so no seam
//! shows. Values are zero on the grid's corners.
//!
//! A period can be given for each axis: corner coordinates are then taken modulo it
//! before hashing, so the noise repeats exactly every that many cells. That is how a
//! picture repeats without a seam with this kind of noise (see [`super::field`]).

use super::simplex::lcg;

/// Corner coordinates are hashed modulo this.
const SIZE: usize = 256;

/// The 2D gradients: the eight directions of the compass, unit length.
const G2: [[f64; 2]; 8] = [
    [1.0, 0.0],
    [-1.0, 0.0],
    [0.0, 1.0],
    [0.0, -1.0],
    [
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
    ],
    [
        -std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
    ],
    [
        std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
    ],
    [
        -std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
    ],
];

/// The 3D gradients: toward the middles of a cube's twelve edges, unit length.
const G3: [[f64; 3]; 12] = {
    const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
    [
        [H, H, 0.0],
        [-H, H, 0.0],
        [H, -H, 0.0],
        [-H, -H, 0.0],
        [H, 0.0, H],
        [-H, 0.0, H],
        [H, 0.0, -H],
        [-H, 0.0, -H],
        [0.0, H, H],
        [0.0, -H, H],
        [0.0, H, -H],
        [0.0, -H, -H],
    ]
};

/// What brings the largest values to about 1: the largest raw value measured over
/// 360 000 samples on four seeds is 0.705 in 2D and 0.636 in 3D.
const SCALE: [f64; 2] = [1.41, 1.57];

/// Seeded grid noise.
#[derive(Clone)]
pub struct Perlin {
    /// A shuffle of `0..SIZE`, twice over so a hash never wraps.
    perm: Box<[u16]>,
}

impl std::fmt::Debug for Perlin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Perlin").finish_non_exhaustive()
    }
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Corner coordinate `c` wrapped to `period` (0 for none) and to the table.
fn wrap(c: i64, period: u32) -> usize {
    let c = if period > 0 {
        c.rem_euclid(i64::from(period))
    } else {
        c
    };
    (c & (SIZE as i64 - 1)) as usize
}

impl Perlin {
    /// Noise for `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let mut p: Vec<u16> = (0..SIZE as u16).collect();
        let mut x = seed ^ 0x5851_f42d_4c95_7f2d;
        for i in (1..SIZE).rev() {
            let j = (lcg(&mut x) >> 33) as usize % (i + 1);
            p.swap(i, j);
        }
        let perm: Vec<u16> = p.iter().chain(p.iter()).copied().collect();
        Self {
            perm: perm.into_boxed_slice(),
        }
    }

    fn hash(&self, c: &[usize]) -> usize {
        c.iter()
            .rev()
            .fold(0, |h, &v| usize::from(self.perm[v + h]))
    }

    /// The noise at `(x, y)`, about `-1..=1`, repeating every `period` cells on each
    /// axis (0 for never).
    #[must_use]
    pub fn noise2(&self, x: f64, y: f64, period: [u32; 2]) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (ix, iy) = (x0 as i64, y0 as i64);
        let corner = |dx: i64, dy: i64| {
            let g = G2[self.hash(&[wrap(ix + dx, period[0]), wrap(iy + dy, period[1])]) % 8];
            g[0] * (fx - dx as f64) + g[1] * (fy - dy as f64)
        };
        let (u, v) = (fade(fx), fade(fy));
        let v = lerp(
            lerp(corner(0, 0), corner(1, 0), u),
            lerp(corner(0, 1), corner(1, 1), u),
            v,
        );
        (v * SCALE[0]).clamp(-1.0, 1.0)
    }

    /// The noise at `(x, y, z)`, about `-1..=1`, repeating every `period` cells on each
    /// axis (0 for never).
    #[must_use]
    pub fn noise3(&self, x: f64, y: f64, z: f64, period: [u32; 3]) -> f64 {
        self.raw3([x, y, z], period) * SCALE[1]
    }

    fn raw3(&self, p: [f64; 3], period: [u32; 3]) -> f64 {
        let base = p.map(f64::floor);
        let f = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
        let i = base.map(|b| b as i64);
        let corner = |d: [i64; 3]| {
            let c = [
                wrap(i[0] + d[0], period[0]),
                wrap(i[1] + d[1], period[1]),
                wrap(i[2] + d[2], period[2]),
            ];
            let g = G3[self.hash(&c) % 12];
            (0..3).map(|a| g[a] * (f[a] - d[a] as f64)).sum::<f64>()
        };
        let w = f.map(fade);
        let along_x = |dy: i64, dz: i64| lerp(corner([0, dy, dz]), corner([1, dy, dz]), w[0]);
        let near = lerp(along_x(0, 0), along_x(1, 0), w[1]);
        let far = lerp(along_x(0, 1), along_x(1, 1), w[1]);
        lerp(near, far, w[2]).clamp(-1.0 / SCALE[1], 1.0 / SCALE[1])
    }
}

#[cfg(test)]
// Determinism means the very same bits, so equal values are compared exactly.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn grid_corners_are_zero_and_the_seed_decides() {
        let n = Perlin::new(1);
        assert_eq!(n.noise2(3.0, -2.0, [0, 0]), 0.0);
        assert_eq!(n.noise3(1.0, 2.0, 3.0, [0; 3]), 0.0);
        let (a, b) = (Perlin::new(5), Perlin::new(6));
        let differ = (0..100)
            .filter(|&i| {
                let x = f64::from(i) * 0.37 + 0.1;
                a.noise2(x, 0.4, [0, 0]) != b.noise2(x, 0.4, [0, 0])
            })
            .count();
        assert!(differ > 80);
        assert_eq!(
            a.noise3(0.3, 0.6, 0.9, [0; 3]),
            Perlin::new(5).noise3(0.3, 0.6, 0.9, [0; 3])
        );
    }

    #[test]
    fn values_reach_about_one_and_no_further() {
        let mut most = [0.0f64; 2];
        for seed in 0..4 {
            let n = Perlin::new(seed);
            for i in 0..300 {
                for j in 0..300 {
                    let (x, y) = (f64::from(i) * 0.0731, f64::from(j) * 0.0917);
                    let a = n.noise2(x, y, [0, 0]);
                    let b = n.noise3(x, y, x * 0.3 - y * 0.2, [0; 3]);
                    assert!((-1.0..=1.0).contains(&a) && (-1.0..=1.0).contains(&b));
                    most[0] = most[0].max(a.abs());
                    most[1] = most[1].max(b.abs());
                }
            }
        }
        assert!(most.iter().all(|m| *m > 0.85), "{most:?}");
    }

    #[test]
    fn neighbors_are_close() {
        let n = Perlin::new(2);
        for i in 0..500 {
            let x = f64::from(i) * 0.731;
            let d = (n.noise2(x, 0.3, [0, 0]) - n.noise2(x + 1e-4, 0.3, [0, 0])).abs();
            assert!(d < 0.01, "jump of {d} at {x}");
        }
    }

    #[test]
    fn a_period_repeats() {
        // Adding a whole period changes the fraction by a rounding step, no more.
        let n = Perlin::new(9);
        for i in 0..50 {
            let (x, y) = (f64::from(i) * 0.213, f64::from(i) * 0.117);
            let d2 = n.noise2(x, y, [5, 3]) - n.noise2(x + 5.0, y + 3.0, [5, 3]);
            let d3 = n.noise3(x, y, 0.5, [4, 4, 6]) - n.noise3(x, y + 4.0, 6.5, [4, 4, 6]);
            assert!(d2.abs() < 1e-12 && d3.abs() < 1e-12, "{i}");
        }
    }
}
