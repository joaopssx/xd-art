//! Named rectangles with a pivot and nine-patch borders.
//!
//! A slice marks a part of the sprite for a game engine: a hit box, a button that
//! stretches, the point a character stands on. It can change over the animation: each
//! key holds from its frame until the next key.

use crate::image::Rect;
use crate::sprite::Sprite;
use crate::{Error, Result};

/// A slice's shape from one frame on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    /// The first frame this key applies to.
    pub frame: usize,
    /// The rectangle, in sprite pixels.
    pub bounds: Rect,
    /// The middle part of a nine-patch, relative to `bounds`: what stretches when the
    /// slice is resized. The parts around it keep their size.
    pub center: Option<Rect>,
    /// A point relative to `bounds`, such as where a character's feet are.
    pub pivot: Option<(i32, i32)>,
}

/// A named slice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Slice {
    /// The name, unique within the sprite.
    pub name: String,
    /// Outline color in the editor.
    pub color: [u8; 3],
    /// Keys, sorted by frame. The first one starts at frame 0.
    pub keys: Vec<Key>,
}

impl Slice {
    /// The key in effect at `frame`.
    #[must_use]
    pub fn at(&self, frame: usize) -> Option<&Key> {
        self.keys.iter().rev().find(|k| k.frame <= frame)
    }
}

impl Sprite {
    /// The slices.
    #[must_use]
    pub fn slices(&self) -> &[Slice] {
        &self.s.slices
    }

    /// Adds a slice with one key from frame 0 and returns its index.
    ///
    /// # Errors
    ///
    /// The name is empty or taken, or the key is not valid (see [`Sprite::set_slice_key`]).
    pub fn add_slice(&mut self, name: &str, color: [u8; 3], key: Key) -> Result<usize> {
        self.change("new slice", |this| {
            if name.trim().is_empty() || this.s.slices.iter().any(|sl| sl.name == name) {
                return Err(Error::Invalid("slice name"));
            }
            let key = Key { frame: 0, ..key };
            this.check_key(&key)?;
            this.s.slices.push(Slice {
                name: name.to_owned(),
                color,
                keys: vec![key],
            });
            Ok(this.s.slices.len() - 1)
        })
    }

    /// Sets the shape of slice `i` from `key.frame` on, replacing a key at that frame.
    ///
    /// # Errors
    ///
    /// No slice `i`, no such frame, empty bounds, or a center that is not inside the
    /// bounds.
    pub fn set_slice_key(&mut self, i: usize, key: Key) -> Result<()> {
        self.change("edit slice", |this| {
            this.check_key(&key)?;
            let slice = this
                .s
                .slices
                .get_mut(i)
                .ok_or(Error::Invalid("slice index"))?;
            match slice.keys.binary_search_by_key(&key.frame, |k| k.frame) {
                Ok(at) => slice.keys[at] = key,
                Err(at) => slice.keys.insert(at, key),
            }
            Ok(())
        })
    }

    /// Renames slice `i`.
    ///
    /// # Errors
    ///
    /// No slice `i`, or the name is empty or taken.
    pub fn rename_slice(&mut self, i: usize, name: &str) -> Result<()> {
        self.change("rename slice", |this| {
            if name.trim().is_empty()
                || this
                    .s
                    .slices
                    .iter()
                    .enumerate()
                    .any(|(j, sl)| j != i && sl.name == name)
            {
                return Err(Error::Invalid("slice name"));
            }
            name.clone_into(
                &mut this
                    .s
                    .slices
                    .get_mut(i)
                    .ok_or(Error::Invalid("slice index"))?
                    .name,
            );
            Ok(())
        })
    }

    /// Removes slice `i`.
    pub fn remove_slice(&mut self, i: usize) {
        self.change("remove slice", |this| {
            if i < this.s.slices.len() {
                this.s.slices.remove(i);
            }
        });
    }

    fn check_key(&self, k: &Key) -> Result<()> {
        self.check_frame(k.frame)?;
        if k.bounds.is_empty() {
            return Err(Error::Invalid("slice bounds"));
        }
        let local = Rect::new(0, 0, k.bounds.w, k.bounds.h);
        if k.center
            .is_some_and(|c| c.is_empty() || c.intersect(local) != c)
        {
            return Err(Error::Invalid("nine-patch center"));
        }
        Ok(())
    }

    /// Keeps slice keys on the same frames after a frame was inserted at `at`.
    pub(crate) fn slices_after_insert(&mut self, at: usize) {
        for k in self.s.slices.iter_mut().flat_map(|s| &mut s.keys) {
            if k.frame >= at && k.frame > 0 {
                k.frame += 1;
            }
        }
    }

    /// Keeps slice keys on the same frames after frame `i` was removed. A key on the
    /// removed frame goes, unless it is the first one, which moves to cover frame 0.
    pub(crate) fn slices_after_remove(&mut self, i: usize) {
        for s in &mut self.s.slices {
            if i > 0 {
                s.keys.retain(|k| k.frame != i);
            }
            for k in &mut s.keys {
                if k.frame > i {
                    k.frame -= 1;
                }
            }
            s.keys.dedup_by_key(|k| k.frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    fn key(frame: usize, x: i32) -> Key {
        Key {
            frame,
            bounds: Rect::new(x, 0, 8, 8),
            center: Some(Rect::new(2, 2, 4, 4)),
            pivot: Some((4, 8)),
        }
    }

    #[test]
    fn keys_hold_until_the_next_one() {
        let mut s = Sprite::new(16, 16, ColorMode::Rgba).unwrap();
        for f in 1..4 {
            s.add_frame(f);
        }
        let i = s.add_slice("button", [0, 200, 0], key(3, 0)).unwrap();
        s.set_slice_key(i, key(2, 5)).unwrap();
        let sl = &s.slices()[i];
        assert_eq!(sl.keys.len(), 2);
        assert_eq!(sl.at(1).unwrap().bounds.x, 0);
        assert_eq!(sl.at(3).unwrap().bounds.x, 5);
        s.add_frame(1);
        assert_eq!(s.slices()[i].keys[1].frame, 3);
        s.remove_frame(3).unwrap();
        assert_eq!(s.slices()[i].keys.len(), 1);
        s.remove_frame(0).unwrap();
        assert_eq!(s.slices()[i].keys[0].frame, 0);
    }

    #[test]
    fn bad_slices_are_refused() {
        let mut s = Sprite::new(16, 16, ColorMode::Rgba).unwrap();
        let mut k = key(0, 0);
        k.center = Some(Rect::new(6, 6, 4, 4));
        assert!(s.add_slice("a", [0; 3], k).is_err());
        k.center = None;
        k.bounds.w = 0;
        assert!(s.add_slice("a", [0; 3], k).is_err());
        let a = s.add_slice("a", [0; 3], key(0, 0)).unwrap();
        assert!(s.add_slice("a", [0; 3], key(0, 0)).is_err());
        let b = s.add_slice("b", [0; 3], key(0, 0)).unwrap();
        assert!(s.rename_slice(b, "a").is_err());
        s.rename_slice(a, "c").unwrap();
        assert!(s.set_slice_key(a, key(5, 0)).is_err());
        s.remove_slice(a);
        assert_eq!(s.slices()[0].name, "b");
    }
}
