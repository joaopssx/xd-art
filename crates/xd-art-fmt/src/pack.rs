//! Rectangle packing for sprite sheets: the maximal rectangles method.
//!
//! The free space of the sheet is kept as a list of rectangles that may overlap, each
//! as large as it can be. A box goes into the free rectangle where it leaves the
//! smallest leftover on its shorter side ("best short side fit"); every free rectangle
//! it overlaps is then split into the up to four parts around it, and free rectangles
//! inside other ones are dropped. With `rotate`, each box is also tried turned a quarter.
//!
//! The sheet width is not known in advance, so several widths are tried, from the
//! narrowest that fits the widest box to about twice the side of a square of the total
//! area, and the smallest resulting sheet wins (the squarer one on a tie). The area is
//! counted with one gap around the sheet, so a single long strip does not win just
//! because it has fewer gaps.

/// Where a box went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    /// Top left corner.
    pub x: u32,
    /// Top left corner.
    pub y: u32,
    /// Turned a quarter clockwise: it takes `h` by `w` on the sheet.
    pub rotated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Free {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Free {
    fn contains(self, o: Self) -> bool {
        o.x >= self.x
            && o.y >= self.y
            && o.x + o.w <= self.x + self.w
            && o.y + o.h <= self.y + self.h
    }

    fn overlaps(self, o: Self) -> bool {
        o.x < self.x + self.w && self.x < o.x + o.w && o.y < self.y + self.h && self.y < o.y + o.h
    }
}

/// Packs `boxes` (width, height) into a sheet `width` wide, `gap` pixels apart. Returns
/// the spots in the order of `boxes` and the height used, or `None` if a box is wider
/// than the sheet.
fn into_width(
    boxes: &[(u32, u32)],
    width: u32,
    gap: u32,
    rotate: bool,
) -> Option<(Vec<Spot>, u32)> {
    // Every box takes its size plus the gap on the right and below; the sheet is wider
    // by one gap so the last column needs none.
    let tall: u32 = boxes.iter().map(|b| b.0.max(b.1) + gap).sum::<u32>().max(1);
    let mut free = vec![Free {
        x: 0,
        y: 0,
        w: width + gap,
        h: tall,
    }];
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    // Larger boxes first: they are the hard ones to fit later.
    order
        .sort_by_key(|&i| std::cmp::Reverse((boxes[i].0.max(boxes[i].1), boxes[i].0 * boxes[i].1)));
    let mut spots = vec![
        Spot {
            x: 0,
            y: 0,
            rotated: false
        };
        boxes.len()
    ];
    let mut bottom = 0;
    for i in order {
        let (bw, bh) = (boxes[i].0 + gap, boxes[i].1 + gap);
        let mut best: Option<((u64, u64, u64), Free, bool)> = None;
        for f in &free {
            for (w, h, rot) in [(bw, bh, false), (bh, bw, true)] {
                if (rot && (!rotate || bw == bh)) || w > f.w || h > f.h {
                    continue;
                }
                let short = u64::from((f.w - w).min(f.h - h));
                let long = u64::from((f.w - w).max(f.h - h));
                // Lower first, then the tightest fit, so sheets grow down slowly.
                let key = (u64::from(f.y + h), short, long);
                if best.is_none_or(|b| key < b.0) {
                    best = Some((
                        key,
                        Free {
                            x: f.x,
                            y: f.y,
                            w,
                            h,
                        },
                        rot,
                    ));
                }
            }
        }
        let (_, used, rot) = best?;
        spots[i] = Spot {
            x: used.x,
            y: used.y,
            rotated: rot,
        };
        bottom = bottom.max(used.y + used.h - gap);
        // Free rectangles the box misses stay as they are; they already hold none of
        // each other. Only the pieces split off need checking, against everything.
        let (mut untouched, mut pieces) = (Vec::with_capacity(free.len()), Vec::new());
        for f in free {
            if !f.overlaps(used) {
                untouched.push(f);
                continue;
            }
            if used.x > f.x {
                pieces.push(Free {
                    w: used.x - f.x,
                    ..f
                });
            }
            if used.x + used.w < f.x + f.w {
                pieces.push(Free {
                    x: used.x + used.w,
                    w: f.x + f.w - used.x - used.w,
                    ..f
                });
            }
            if used.y > f.y {
                pieces.push(Free {
                    h: used.y - f.y,
                    ..f
                });
            }
            if used.y + used.h < f.y + f.h {
                pieces.push(Free {
                    y: used.y + used.h,
                    h: f.y + f.h - used.y - used.h,
                    ..f
                });
            }
        }
        // A piece inside an untouched rectangle or an earlier kept piece goes; an
        // untouched rectangle inside a kept piece goes too.
        let mut kept_pieces: Vec<Free> = Vec::with_capacity(pieces.len());
        for (a, &p) in pieces.iter().enumerate() {
            let inside = untouched.iter().any(|u| u.contains(p))
                || pieces
                    .iter()
                    .enumerate()
                    .any(|(b, &q)| a != b && q.contains(p) && (q != p || b < a));
            if !inside {
                kept_pieces.push(p);
            }
        }
        untouched.retain(|u| !kept_pieces.iter().any(|p| p.contains(*u)));
        untouched.extend(kept_pieces);
        free = untouched;
    }
    Some((spots, bottom))
}

/// Packs `boxes` (width, height) `gap` pixels apart, trying several sheet widths.
/// Returns where each box went, in the order given, and the sheet size.
#[must_use]
pub fn pack(boxes: &[(u32, u32)], gap: u32, rotate: bool) -> (Vec<Spot>, (u32, u32)) {
    if boxes.is_empty() {
        return (Vec::new(), (0, 0));
    }
    let widest = boxes
        .iter()
        .map(|b| if rotate { b.0.min(b.1) } else { b.0 })
        .max()
        .unwrap_or(1);
    let area: u64 = boxes
        .iter()
        .map(|b| u64::from(b.0 + gap) * u64::from(b.1 + gap))
        .sum();
    let square = (area as f64).sqrt().ceil() as u32;
    let lo = widest.max(1);
    let hi = (square * 2).max(lo);
    let mut best: Option<(Vec<Spot>, (u32, u32))> = None;
    let steps = 24u32;
    for k in 0..=steps {
        let w = lo + (hi - lo) * k / steps;
        let Some((spots, h)) = into_width(boxes, w, gap, rotate) else {
            continue;
        };
        let used_w = spots
            .iter()
            .zip(boxes)
            .map(|(s, b)| s.x + if s.rotated { b.1 } else { b.0 })
            .max()
            .unwrap_or(0);
        let size = (used_w, h);
        let better = best.as_ref().is_none_or(|(_, b)| {
            // Area counted with one gap around, so gaps do not favor a long strip.
            let area = |w: u32, h: u32| u64::from(w + gap) * u64::from(h + gap);
            let (a, ab) = (area(size.0, size.1), area(b.0, b.1));
            a < ab || (a == ab && size.0.abs_diff(size.1) < b.0.abs_diff(b.1))
        });
        if better {
            best = Some((spots, size));
        }
    }
    best.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No two boxes overlap, gaps included, and all are inside the sheet.
    fn check(boxes: &[(u32, u32)], gap: u32, rotate: bool) -> (u32, u32) {
        let (spots, size) = pack(boxes, gap, rotate);
        let r: Vec<Free> = spots
            .iter()
            .zip(boxes)
            .map(|(s, b)| {
                let (w, h) = if s.rotated { (b.1, b.0) } else { *b };
                assert!(!s.rotated || rotate);
                assert!(
                    s.x + w <= size.0 && s.y + h <= size.1,
                    "{s:?} {b:?} in {size:?}"
                );
                Free {
                    x: s.x,
                    y: s.y,
                    w: w + gap,
                    h: h + gap,
                }
            })
            .collect();
        for (i, a) in r.iter().enumerate() {
            for b in &r[i + 1..] {
                assert!(!a.overlaps(*b), "{a:?} {b:?}");
            }
        }
        size
    }

    #[test]
    fn same_size_boxes_fill_a_square() {
        assert_eq!(check(&[(8, 8); 16], 0, false), (32, 32));
        let (w, h) = check(&[(8, 8); 16], 2, false);
        assert_eq!((w, h), (38, 38));
    }

    #[test]
    fn mixed_boxes_never_overlap() {
        // A fixed pseudo random set, so the test is the same on every run.
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % 30 + 1
        };
        for gap in [0, 1, 3] {
            for rotate in [false, true] {
                let boxes: Vec<(u32, u32)> = (0..60).map(|_| (next(), next())).collect();
                let (w, h) = check(&boxes, gap, rotate);
                let area: u64 = boxes.iter().map(|b| u64::from(b.0) * u64::from(b.1)).sum();
                // Within twice the boxes' own area: a packing, not a row.
                assert!(u64::from(w) * u64::from(h) < area * 2, "{w}x{h} for {area}");
            }
        }
    }

    #[test]
    fn rotation_helps_long_boxes() {
        let boxes = [(40, 4), (4, 40), (40, 4), (4, 40)];
        let (w0, h0) = check(&boxes, 0, false);
        let (w1, h1) = check(&boxes, 0, true);
        assert!(w1 * h1 <= w0 * h0);
        assert!(w1 * h1 <= 40 * 16, "{w1}x{h1}");
    }

    #[test]
    fn edge_cases() {
        assert_eq!(pack(&[], 3, true).1, (0, 0));
        assert_eq!(check(&[(5, 9)], 4, false), (5, 9));
    }
}
