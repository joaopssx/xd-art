//! Selection masks and the boolean operations on them.
//!
//! A mask has one byte per sprite pixel: 0 is outside, 255 inside, anything between is
//! partly selected (only feathering makes those). Tools treat a pixel as selected from
//! 128 up, and blend by the value when they can.
//!
//! The selection is not part of the undo history: it changes far more often than the
//! drawing, and each copy would cost a byte per pixel. Saved selections keep the ones
//! worth going back to.

use crate::image::Rect;
use crate::sprite::Sprite;
use crate::{Error, Result};

/// How a new selection combines with the current one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Op {
    /// The new one replaces it.
    #[default]
    Replace,
    /// Both together.
    Add,
    /// The current one without the new one.
    Subtract,
    /// Only where both are.
    Intersect,
}

/// The squared distance at which a pixel counts as within reach `r`: a disc of radius
/// `r + 1/2` with the ties at exactly that distance left out, so growing by 1 takes the
/// eight neighbours and growing by 2 gives a rounded five by five.
fn reach(r: u32) -> u64 {
    u64::from(r) * u64::from(r) + u64::from(r)
}

/// The squared Euclidean distance from every pixel of a `w` by `h` grid to the nearest
/// pixel where `feature` holds, computed exactly with the lower envelope of parabolas,
/// one row and then one column at a time, so the cost does not depend on how far it
/// is. With `edge`, the ring of pixels just outside the grid counts as features too.
#[must_use]
pub fn distances(w: u32, h: u32, feature: impl Fn(i32, i32) -> bool, edge: bool) -> Vec<u64> {
    const FAR: u64 = u64::MAX / 4;
    let (w, h) = (w as usize, h as usize);
    // Padded by one on every side when the edge counts.
    let pad = usize::from(edge);
    let (pw, ph) = (w + 2 * pad, h + 2 * pad);
    let mut g = vec![FAR; pw * ph];
    for y in 0..ph {
        for x in 0..pw {
            let inside = x >= pad && y >= pad && x < w + pad && y < h + pad;
            let on = if inside {
                feature((x - pad) as i32, (y - pad) as i32)
            } else {
                true
            };
            if on {
                g[y * pw + x] = 0;
            }
        }
    }
    let mut f = vec![0u64; pw.max(ph)];
    let mut out = vec![0u64; pw.max(ph)];
    for y in 0..ph {
        f[..pw].copy_from_slice(&g[y * pw..(y + 1) * pw]);
        envelope(&f[..pw], &mut out[..pw]);
        g[y * pw..(y + 1) * pw].copy_from_slice(&out[..pw]);
    }
    for x in 0..pw {
        for y in 0..ph {
            f[y] = g[y * pw + x];
        }
        envelope(&f[..ph], &mut out[..ph]);
        for y in 0..ph {
            g[y * pw + x] = out[y];
        }
    }
    let mut d = Vec::with_capacity(w * h);
    for y in 0..h {
        d.extend_from_slice(&g[(y + pad) * pw + pad..(y + pad) * pw + pad + w]);
    }
    d
}

/// One pass of the distance transform: `out[q]` is the least of `f[p] + (q - p)^2`.
fn envelope(f: &[u64], out: &mut [u64]) {
    const FAR: u64 = u64::MAX / 4;
    let n = f.len();
    if n == 0 {
        return;
    }
    // Parabolas of the lower envelope (their apex) and where each one starts winning.
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    let mut k = 0usize;
    let mut first = None;
    for q in 0..n {
        if f[q] >= FAR {
            continue;
        }
        if first.is_none() {
            first = Some(q);
            v[0] = q;
            z[0] = f64::NEG_INFINITY;
            z[1] = f64::INFINITY;
            continue;
        }
        let fq = f[q] as f64 + (q * q) as f64;
        loop {
            let p = v[k];
            let s = (fq - (f[p] as f64 + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f64::INFINITY;
                break;
            }
        }
    }
    if first.is_none() {
        out.fill(FAR);
        return;
    }
    let mut k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        let d = q.abs_diff(p) as u64;
        *o = f[p] + d * d;
    }
}

/// A mask stored as runs: each run is a value and how many pixels in a row (left to
/// right, top to bottom) have it. A selection is mostly long runs of 0 and 255, so this
/// takes a few runs per row where the mask takes a byte per pixel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Runs {
    width: u32,
    height: u32,
    spans: Vec<(u8, u32)>,
}

impl Runs {
    /// How many runs it holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// Whether it holds no runs (an empty mask of no pixels).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Bytes it takes, roughly: five per run.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.spans.len() * 5
    }

    /// The mask back.
    #[must_use]
    pub fn mask(&self) -> Mask {
        let mut data = Vec::with_capacity(self.width as usize * self.height as usize);
        for &(v, n) in &self.spans {
            data.extend(std::iter::repeat_n(v, n as usize));
        }
        Mask {
            width: self.width,
            height: self.height,
            data,
        }
    }
}

/// How many dropped selections [`Sprite::reselect`] can go back through.
pub const RESELECT: usize = 16;

/// A selection the size of the sprite.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mask {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Mask {
    /// The mask as runs.
    #[must_use]
    pub fn runs(&self) -> Runs {
        let mut runs: Vec<(u8, u32)> = Vec::new();
        for &v in &self.data {
            match runs.last_mut() {
                Some((last, n)) if *last == v => *n += 1,
                _ => runs.push((v, 1)),
            }
        }
        Runs {
            width: self.width,
            height: self.height,
            spans: runs,
        }
    }

    /// Nothing selected.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; width as usize * height as usize],
        }
    }

    /// Everything selected.
    #[must_use]
    pub fn full(width: u32, height: u32) -> Self {
        let mut m = Self::new(width, height);
        m.data.fill(255);
        m
    }

    /// The pixels inside `r`.
    #[must_use]
    pub fn rect(width: u32, height: u32, r: Rect) -> Self {
        let mut m = Self::new(width, height);
        let r = r.intersect(Rect::new(0, 0, width, height));
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                m.set(x, y, 255);
            }
        }
        m
    }

    /// Width and height.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The raw values, row by row.
    #[must_use]
    pub fn values(&self) -> &[u8] {
        &self.data
    }

    /// How much `(x, y)` is selected, 0 outside the mask.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return 0;
        }
        self.data[y as usize * self.width as usize + x as usize]
    }

    /// Whether `(x, y)` counts as selected.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.get(x, y) >= 128
    }

    /// Sets how much `(x, y)` is selected; nothing outside the mask.
    pub fn set(&mut self, x: i32, y: i32, v: u8) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            self.data[y as usize * self.width as usize + x as usize] = v;
        }
    }

    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|&v| v < 128)
    }

    /// Number of selected pixels.
    #[must_use]
    pub fn count(&self) -> usize {
        self.data.iter().filter(|&&v| v >= 128).count()
    }

    /// The smallest rectangle around the selected pixels.
    #[must_use]
    pub fn bounds(&self) -> Option<Rect> {
        let w = self.width as usize;
        let mut r = Rect::default();
        for (y, row) in self.data.chunks_exact(w.max(1)).enumerate() {
            if let Some(a) = row.iter().position(|&v| v >= 128) {
                let b = row.iter().rposition(|&v| v >= 128).unwrap_or(a);
                r = r.union(Rect::new(a as i32, y as i32, (b - a + 1) as u32, 1));
            }
        }
        (!r.is_empty()).then_some(r)
    }

    /// Combines `other` into this mask. Both must have the same size; a mismatch leaves
    /// this one unchanged.
    pub fn combine(&mut self, other: &Self, op: Op) {
        if other.size() != self.size() {
            return;
        }
        for (a, &b) in self.data.iter_mut().zip(&other.data) {
            *a = match op {
                Op::Replace => b,
                Op::Add => (*a).max(b),
                Op::Subtract => (*a).min(255 - b),
                Op::Intersect => (*a).min(b),
            };
        }
    }

    /// Selects what was not selected.
    pub fn invert(&mut self) {
        for v in &mut self.data {
            *v = 255 - *v;
        }
    }

    /// Grows the selection by `r` pixels in every direction, rounded at the corners: a
    /// pixel is added when a selected pixel is within reach `r` of it (see
    /// [`distances`]). Selected pixels keep their own values; added ones are fully
    /// selected.
    pub fn expand(&mut self, r: u32) {
        if r == 0 {
            return;
        }
        let d = distances(self.width, self.height, |x, y| self.contains(x, y), false);
        let reach = reach(r);
        for (v, &dist) in self.data.iter_mut().zip(&d) {
            if *v == 0 && dist <= reach {
                *v = 255;
            }
        }
    }

    /// Shrinks the selection by `r` pixels: a pixel goes when an unselected one is
    /// within reach `r` of it. Outside the sprite counts as not selected.
    pub fn contract(&mut self, r: u32) {
        if r == 0 {
            return;
        }
        let d = distances(self.width, self.height, |x, y| !self.contains(x, y), true);
        let reach = reach(r);
        for (v, &dist) in self.data.iter_mut().zip(&d) {
            if dist <= reach {
                *v = 0;
            }
        }
    }

    /// Keeps only a band `r` pixels wide along the inside of the selection's edge
    /// (outside the sprite counts as an edge).
    pub fn border(&mut self, r: u32) {
        let d = distances(self.width, self.height, |x, y| !self.contains(x, y), true);
        let reach = reach(r.max(1));
        for (v, &dist) in self.data.iter_mut().zip(&d) {
            if dist > reach {
                *v = 0;
            }
        }
    }

    /// Removes single pixel bumps and dents: each pixel becomes what most of its 3x3
    /// neighbourhood is.
    pub fn smooth(&mut self) {
        let src = self.clone();
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                let on = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                    .filter(|&(dx, dy)| src.contains(x + dx, y + dy))
                    .count();
                self.set(x, y, if on >= 5 { 255 } else { 0 });
            }
        }
    }

    /// Softens the edge over about `r` pixels: two box blurs, so pixels near the edge
    /// end up partly selected.
    pub fn feather(&mut self, r: u32) {
        if r == 0 {
            return;
        }
        for _ in 0..2 {
            self.blur_pass(r as i32, true);
            self.blur_pass(r as i32, false);
        }
    }

    fn blur_pass(&mut self, r: i32, horizontal: bool) {
        let src = self.clone();
        let n = (2 * r + 1) as u32;
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                let sum: u32 = (-r..=r)
                    .map(|d| {
                        let (sx, sy) = if horizontal { (x + d, y) } else { (x, y + d) };
                        u32::from(src.get(sx, sy))
                    })
                    .sum();
                self.set(x, y, (sum / n) as u8);
            }
        }
    }
}

impl Sprite {
    /// The current selection; `None` means nothing is selected and tools work
    /// everywhere.
    #[must_use]
    pub fn selection(&self) -> Option<&Mask> {
        self.selection.as_ref()
    }

    /// Combines `mask` with the current selection. An empty result clears it.
    ///
    /// # Errors
    ///
    /// The mask is not the size of the sprite.
    pub fn select(&mut self, mask: &Mask, op: Op) -> Result<()> {
        if mask.size() != self.size() {
            return Err(Error::Invalid("selection size"));
        }
        let m = match (op, self.selection.take()) {
            (Op::Replace, old) => {
                if let Some(old) = old {
                    self.drop_selection(&old);
                }
                mask.clone()
            }
            (Op::Add, None) => mask.clone(),
            (Op::Subtract | Op::Intersect, None) => Mask::new(self.s.width, self.s.height),
            (_, Some(mut cur)) => {
                cur.combine(mask, op);
                cur
            }
        };
        self.selection = (!m.is_empty()).then_some(m);
        self.selection_version += 1;
        Ok(())
    }

    /// Selects nothing. The selection that was there can come back with
    /// [`Sprite::reselect`].
    pub fn deselect(&mut self) {
        if let Some(old) = self.selection.take() {
            self.drop_selection(&old);
            self.selection_version += 1;
        }
    }

    /// Keeps a selection that was cleared or replaced, for [`Sprite::reselect`]; the
    /// oldest goes when there are more than [`RESELECT`].
    fn drop_selection(&mut self, m: &Mask) {
        if self.dropped.last().is_some_and(|r| r.mask() == *m) {
            return;
        }
        self.dropped.push(m.runs());
        if self.dropped.len() > RESELECT {
            self.dropped.remove(0);
        }
    }

    /// Brings back the last selection cleared or replaced, and keeps the current one in
    /// its place, so reselecting twice goes back and forth. Returns whether there was
    /// one; selections from before a change of the sprite's size are dropped.
    pub fn reselect(&mut self) -> bool {
        self.dropped
            .retain(|r| (r.width, r.height) == (self.s.width, self.s.height));
        let Some(r) = self.dropped.pop() else {
            return false;
        };
        let back = r.mask();
        if let Some(cur) = self.selection.take() {
            self.dropped.push(cur.runs());
        }
        self.selection = (!back.is_empty()).then_some(back);
        self.selection_version += 1;
        true
    }

    /// Sets the selection as it is, without keeping the one there was for reselecting:
    /// for previews that are shown while being adjusted and then kept or taken back.
    pub fn put_selection(&mut self, m: Option<Mask>) {
        self.selection = m.filter(|m| !m.is_empty() && m.size() == self.size());
        self.selection_version += 1;
    }

    /// A number that changes whenever the selection may have changed, so a view can
    /// keep what it works out from the selection (its outline) until then, instead of
    /// comparing the whole mask.
    #[must_use]
    pub fn selection_version(&self) -> u64 {
        self.selection_version
    }

    /// How many dropped selections can come back.
    #[must_use]
    pub fn reselect_depth(&self) -> usize {
        self.dropped.len()
    }

    /// Selects everything that is not selected now.
    pub fn invert_selection(&mut self) {
        let mut m = self
            .selection
            .take()
            .unwrap_or_else(|| Mask::new(self.s.width, self.s.height));
        m.invert();
        self.selection = (!m.is_empty()).then_some(m);
        self.selection_version += 1;
    }

    /// Changes the current selection with `f` (expand, contract, smooth, feather).
    pub fn reshape_selection(&mut self, f: impl FnOnce(&mut Mask)) {
        if let Some(mut m) = self.selection.take() {
            f(&mut m);
            self.selection = (!m.is_empty()).then_some(m);
            self.selection_version += 1;
        }
    }

    /// Saved selections, by name.
    #[must_use]
    pub fn saved_selections(&self) -> &[(String, Mask)] {
        &self.saved
    }

    /// Saves the current selection as `name`, replacing one with that name.
    ///
    /// # Errors
    ///
    /// Nothing is selected, or the name is empty.
    pub fn save_selection(&mut self, name: &str) -> Result<()> {
        let m = self
            .selection
            .clone()
            .ok_or(Error::Invalid("empty selection"))?;
        if name.trim().is_empty() {
            return Err(Error::Invalid("selection name"));
        }
        match self.saved.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = m,
            None => self.saved.push((name.to_owned(), m)),
        }
        Ok(())
    }

    /// Combines the saved selection `name` with the current one.
    ///
    /// # Errors
    ///
    /// No saved selection by that name.
    pub fn load_selection(&mut self, name: &str, op: Op) -> Result<()> {
        let m = self
            .saved
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, m)| m.clone())
            .ok_or(Error::Invalid("selection name"))?;
        self.select(&m, op)
    }

    /// Forgets the saved selection `name`.
    pub fn forget_selection(&mut self, name: &str) {
        self.saved.retain(|(n, _)| n != name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn runs_take_little_and_give_the_mask_back() {
        let mut m = Mask::new(200, 100);
        m.combine(&Mask::rect(200, 100, Rect::new(20, 10, 60, 50)), Op::Add);
        m.set(150, 90, 128);
        let r = m.runs();
        assert_eq!(r.mask(), m);
        // Two runs per row of the box, give or take: far less than 20000 bytes.
        assert!(r.bytes() < 1000, "{} bytes", r.bytes());
        assert_eq!(Mask::new(3, 3).runs().len(), 1);
        assert_eq!(Mask::new(0, 0).runs().mask(), Mask::new(0, 0));
    }

    #[test]
    fn reselect_brings_back_cleared_and_replaced_selections() {
        let mut s = Sprite::new(10, 10, ColorMode::Rgba).unwrap();
        assert!(!s.reselect(), "nothing to bring back");
        let a = Mask::rect(10, 10, Rect::new(0, 0, 3, 3));
        let b = Mask::rect(10, 10, Rect::new(5, 5, 2, 2));
        s.select(&a, Op::Replace).unwrap();
        s.deselect();
        assert!(s.selection().is_none());
        assert!(s.reselect());
        assert_eq!(s.selection(), Some(&a));
        s.select(&b, Op::Replace).unwrap();
        assert!(s.reselect(), "a again");
        assert_eq!(s.selection(), Some(&a));
        assert!(s.reselect(), "and back to b");
        assert_eq!(s.selection(), Some(&b));
        // Only so many are kept.
        for i in 0..(RESELECT as i32 + 5) {
            s.select(&Mask::rect(10, 10, Rect::new(i % 9, 0, 1, 1)), Op::Replace)
                .unwrap();
        }
        assert_eq!(s.reselect_depth(), RESELECT);
    }

    fn shape(m: &Mask) -> Vec<String> {
        let (w, h) = m.size();
        (0..h as i32)
            .map(|y| {
                (0..w as i32)
                    .map(|x| if m.contains(x, y) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn boolean_operations() {
        let mut s = Sprite::new(6, 3, ColorMode::Rgba).unwrap();
        s.select(&Mask::rect(6, 3, Rect::new(0, 0, 3, 3)), Op::Replace)
            .unwrap();
        s.select(&Mask::rect(6, 3, Rect::new(2, 1, 3, 1)), Op::Add)
            .unwrap();
        assert_eq!(
            shape(s.selection().unwrap()),
            ["###...", "#####.", "###..."]
        );
        s.select(&Mask::rect(6, 3, Rect::new(1, 0, 1, 3)), Op::Subtract)
            .unwrap();
        assert_eq!(
            shape(s.selection().unwrap()),
            ["#.#...", "#.###.", "#.#..."]
        );
        s.select(&Mask::rect(6, 3, Rect::new(2, 1, 9, 9)), Op::Intersect)
            .unwrap();
        assert_eq!(
            shape(s.selection().unwrap()),
            ["......", "..###.", "..#..."]
        );
        assert_eq!(s.selection().unwrap().bounds(), Some(Rect::new(2, 1, 3, 2)));
        s.invert_selection();
        assert_eq!(s.selection().unwrap().count(), 14);
        s.select(&Mask::new(6, 3), Op::Replace).unwrap();
        assert!(s.selection().is_none());
        s.select(&Mask::rect(6, 3, Rect::new(0, 0, 1, 1)), Op::Subtract)
            .unwrap();
        assert!(s.selection().is_none());
        assert!(s.select(&Mask::new(2, 2), Op::Add).is_err());
    }

    #[test]
    fn every_change_moves_the_selection_version() {
        let mut s = Sprite::new(6, 6, ColorMode::Rgba).unwrap();
        let m = Mask::rect(6, 6, Rect::new(1, 1, 3, 3));
        let mut last = s.selection_version();
        let mut step = |s: &Sprite, what: &str| {
            assert_ne!(s.selection_version(), last, "{what}");
            last = s.selection_version();
        };
        s.select(&m, Op::Replace).unwrap();
        step(&s, "select");
        s.reshape_selection(|m| m.expand(1));
        step(&s, "reshape");
        s.invert_selection();
        step(&s, "invert");
        s.deselect();
        step(&s, "deselect");
        assert!(s.reselect());
        step(&s, "reselect");
        s.put_selection(Some(m.clone()));
        step(&s, "put");
        s.crop(Rect::new(1, 1, 4, 4)).unwrap();
        step(&s, "crop");
        s.rotate(1);
        step(&s, "turn");
    }

    #[test]
    fn modes_at_their_edges() {
        let mut s = Sprite::new(4, 1, ColorMode::Rgba).unwrap();
        let one = Mask::rect(4, 1, Rect::new(1, 0, 2, 1));
        // With nothing selected: add selects, subtract and intersect leave nothing.
        s.select(&one, Op::Intersect).unwrap();
        assert!(s.selection().is_none());
        s.select(&one, Op::Subtract).unwrap();
        assert!(s.selection().is_none());
        s.select(&one, Op::Add).unwrap();
        assert_eq!(s.selection(), Some(&one));
        // Taking away all of it leaves nothing, not an empty mask.
        s.select(&Mask::full(4, 1), Op::Subtract).unwrap();
        assert!(s.selection().is_none());
        // Inverting nothing selects everything, and back.
        s.invert_selection();
        assert_eq!(s.selection().map(Mask::count), Some(4));
        s.invert_selection();
        assert!(s.selection().is_none());
        // Partial values: add keeps the larger, subtract takes away as much as the new
        // one has, intersect keeps the smaller.
        let mut soft = Mask::new(4, 1);
        soft.set(0, 0, 200);
        soft.set(1, 0, 60);
        let mut other = Mask::new(4, 1);
        other.set(0, 0, 100);
        other.set(1, 0, 255);
        for (op, want) in [
            (Op::Add, [200, 255]),
            (Op::Subtract, [155, 0]),
            (Op::Intersect, [100, 60]),
        ] {
            let mut m = soft.clone();
            m.combine(&other, op);
            assert_eq!([m.get(0, 0), m.get(1, 0)], want, "{op:?}");
        }
        // A mask of another size changes nothing.
        let mut m = soft.clone();
        m.combine(&Mask::full(2, 2), Op::Replace);
        assert_eq!(m, soft);
    }

    /// The distance transform against brute force, and growing and shrinking against
    /// their definitions, on random masks; a rectangle grown and shrunk comes back.
    #[test]
    fn distances_are_exact() {
        let mut seed = 0x5eed_1234_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..60 {
            let (w, h) = (1 + next() % 17, 1 + next() % 13);
            let mut m = Mask::new(w, h);
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    if next() % 5 == 0 {
                        m.set(x, y, 255);
                    }
                }
            }
            let on: Vec<(i32, i32)> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| m.contains(x, y))
                .collect();
            let d = distances(w, h, |x, y| m.contains(x, y), false);
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let want = on
                        .iter()
                        .map(|&(a, b)| ((a - x) * (a - x) + (b - y) * (b - y)) as u64)
                        .min();
                    let got = d[(y as u32 * w + x as u32) as usize];
                    match want {
                        Some(v) => assert_eq!(got, v, "{w}x{h} at {x},{y}"),
                        None => assert!(got >= u64::MAX / 8, "nothing selected"),
                    }
                }
            }
            for r in [1u32, 2, 3] {
                let reach = u64::from(r * r + r);
                let mut grown = m.clone();
                grown.expand(r);
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        let near = on.iter().any(|&(a, b)| {
                            (((a - x) * (a - x) + (b - y) * (b - y)) as u64) <= reach
                        });
                        assert_eq!(grown.contains(x, y), near, "grow {r} at {x},{y}");
                    }
                }
            }
        }
        for r in 1..4 {
            let mut box_ = Mask::rect(20, 20, Rect::new(5, 6, 8, 7));
            let before = box_.clone();
            box_.expand(r);
            box_.contract(r);
            assert_eq!(box_, before, "grown and shrunk by {r}");
        }
    }

    #[test]
    fn borders_keep_a_band_inside_the_edge() {
        let mut m = Mask::rect(10, 10, Rect::new(2, 2, 6, 6));
        m.border(1);
        assert_eq!(m.count(), 20, "the ring of a 6x6 square");
        assert!(!m.contains(4, 4) && m.contains(2, 4));
        let mut full = Mask::full(5, 5);
        full.border(2);
        assert_eq!(
            full.count(),
            25 - 1,
            "only the middle pixel is further than 2 from outside"
        );
    }

    #[test]
    fn grow_shrink_and_smooth() {
        let mut m = Mask::rect(7, 7, Rect::new(3, 3, 1, 1));
        m.expand(2);
        assert_eq!(
            shape(&m),
            [
                ".......", "..###..", ".#####.", ".#####.", ".#####.", "..###..", "......."
            ]
        );
        // Shrinking by 1 takes off every pixel with an unselected one among its eight
        // neighbours.
        m.contract(1);
        assert_eq!(
            shape(&m)[1..6],
            [".......", "...#...", "..###..", "...#...", "......."]
        );
        let mut full = Mask::full(4, 4);
        full.contract(1);
        assert_eq!(full.count(), 4, "edges of the sprite count as outside");
        let mut bump = Mask::rect(5, 5, Rect::new(0, 0, 5, 3));
        bump.set(2, 3, 255);
        bump.smooth();
        assert!(!bump.contains(2, 3));
    }

    #[test]
    fn feathering_makes_a_soft_edge() {
        let mut m = Mask::rect(20, 9, Rect::new(0, 0, 10, 9));
        m.feather(2);
        assert_eq!(m.get(5, 4), 255);
        assert!(m.get(9, 4) >= 128 && m.get(9, 4) < 255);
        assert!(m.get(10, 4) > 0 && m.get(10, 4) < 128);
        assert_eq!(m.get(15, 4), 0);
    }

    #[test]
    fn saved_selections() {
        let mut s = Sprite::new(4, 4, ColorMode::Gray).unwrap();
        assert!(s.save_selection("a").is_err());
        s.select(&Mask::rect(4, 4, Rect::new(0, 0, 2, 2)), Op::Replace)
            .unwrap();
        s.save_selection("a").unwrap();
        s.deselect();
        s.load_selection("a", Op::Add).unwrap();
        assert_eq!(s.selection().unwrap().count(), 4);
        s.forget_selection("a");
        assert!(s.load_selection("a", Op::Add).is_err());
        // One step takes the eight neighbours: the 2x2 square in the corner becomes 3x3.
        s.reshape_selection(|m| m.expand(1));
        assert_eq!(s.selection().unwrap().count(), 9);
    }
}
