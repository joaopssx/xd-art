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

/// A selection the size of the sprite.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mask {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Mask {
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

    /// Grows the selection by `r` pixels in every direction, rounded at the corners.
    pub fn expand(&mut self, r: u32) {
        for i in 0..r {
            // Alternating cross and square steps gives an octagon, close enough to a
            // circle at these sizes and much cheaper than a distance transform.
            self.dilate(i % 2 == 1);
        }
    }

    /// Shrinks the selection by `r` pixels. Outside the sprite counts as not selected.
    pub fn contract(&mut self, r: u32) {
        let (w, h) = (self.width as i32, self.height as i32);
        // The border would otherwise grow back in from outside after inverting.
        let mut big = Self::new(self.width + 2, self.height + 2);
        for y in 0..h {
            for x in 0..w {
                big.set(x + 1, y + 1, self.get(x, y));
            }
        }
        big.invert();
        big.expand(r);
        big.invert();
        for y in 0..h {
            for x in 0..w {
                self.set(x, y, big.get(x + 1, y + 1));
            }
        }
    }

    fn dilate(&mut self, diagonals: bool) {
        let src = self.clone();
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                let mut v = src.get(x, y);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    v = v.max(src.get(x + dx, y + dy));
                }
                if diagonals {
                    for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                        v = v.max(src.get(x + dx, y + dy));
                    }
                }
                self.set(x, y, v);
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
            (Op::Replace, _) | (Op::Add, None) => mask.clone(),
            (Op::Subtract | Op::Intersect, None) => Mask::new(self.s.width, self.s.height),
            (_, Some(mut cur)) => {
                cur.combine(mask, op);
                cur
            }
        };
        self.selection = (!m.is_empty()).then_some(m);
        Ok(())
    }

    /// Selects nothing.
    pub fn deselect(&mut self) {
        self.selection = None;
    }

    /// Selects everything that is not selected now.
    pub fn invert_selection(&mut self) {
        let mut m = self
            .selection
            .take()
            .unwrap_or_else(|| Mask::new(self.s.width, self.s.height));
        m.invert();
        self.selection = (!m.is_empty()).then_some(m);
    }

    /// Changes the current selection with `f` (expand, contract, smooth, feather).
    pub fn reshape_selection(&mut self, f: impl FnOnce(&mut Mask)) {
        if let Some(mut m) = self.selection.take() {
            f(&mut m);
            self.selection = (!m.is_empty()).then_some(m);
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
    fn grow_shrink_and_smooth() {
        let mut m = Mask::rect(7, 7, Rect::new(3, 3, 1, 1));
        m.expand(2);
        assert_eq!(
            shape(&m),
            [
                ".......", "..###..", ".#####.", ".#####.", ".#####.", "..###..", "......."
            ]
        );
        m.contract(1);
        assert_eq!(
            shape(&m)[1..6],
            [".......", "..###..", "..###..", "..###..", "......."]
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
        // One step grows along the axes only: the 2x2 square becomes a rounded 4x4.
        s.reshape_selection(|m| m.expand(1));
        assert_eq!(s.selection().unwrap().count(), 8);
    }
}
