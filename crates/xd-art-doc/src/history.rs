//! Undo and redo as transactions of pixel and structure changes.
//!
//! A transaction groups everything one user action does: a whole pencil stroke, adding
//! a layer, a palette change. It records two kinds of change:
//!
//! - Pixels. Before a tool writes into an image it calls [`Sprite::edit`] with the area
//!   it is about to change. The first time a 64x64 tile of an image is touched in a
//!   transaction, its bytes are copied. When the transaction ends, each copied tile is
//!   `XORed` with the tile as it is now; tiles that did not change are dropped. XOR makes
//!   one buffer serve both directions: applying it again turns "after" back into
//!   "before" and the other way round.
//! - Structure: everything except pixels (layers, frames, cels, tags, slices, palette,
//!   size). The first structural change in a transaction keeps a copy of how things
//!   were; the end of the transaction keeps a copy of how they are. Pixels are never in
//!   those copies, only image ids, so they stay small.
//!
//! Images are never changed in size or mode once made. Growing a cel or converting the
//! color mode makes new images under new ids, so a pixel diff always fits the image it
//! names. Images that neither the sprite nor the history refer to any more are dropped
//! when a transaction ends.
//!
//! Changes made outside a transaction (methods called with none open) are each wrapped
//! in one of their own.

use std::collections::{BTreeMap, HashSet};

use crate::image::{Image, Rect};
use crate::sprite::{ImageId, Sprite, Structure};

/// Side of the squares pixel changes are tracked in.
pub const TILE: u32 = 64;

/// One changed area of one image: `after XOR before` over `rect`.
#[derive(Clone, Debug)]
struct PixelDiff {
    image: ImageId,
    rect: Rect,
    delta: Vec<u8>,
}

/// One undo step.
#[derive(Clone, Debug)]
struct Entry {
    label: String,
    pixels: Vec<PixelDiff>,
    structure: Option<Box<(Structure, Structure)>>,
}

/// A transaction in progress.
#[derive(Clone, Debug, Default)]
struct Open {
    label: String,
    tiles: BTreeMap<(ImageId, u32, u32), Vec<u8>>,
    structure: Option<Box<Structure>>,
}

/// The undo and redo lists of a sprite.
#[derive(Clone, Debug, Default)]
pub struct History {
    done: Vec<Entry>,
    undone: Vec<Entry>,
    open: Option<Open>,
}

impl History {
    /// Whether a transaction is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Labels of the steps that can be undone, oldest first.
    pub fn done(&self) -> impl Iterator<Item = &str> {
        self.done.iter().map(|e| e.label.as_str())
    }

    /// Labels of the steps that can be redone, next first.
    pub fn undone(&self) -> impl Iterator<Item = &str> {
        self.undone.iter().rev().map(|e| e.label.as_str())
    }

    fn images(&self) -> impl Iterator<Item = ImageId> + '_ {
        let entries = self.done.iter().chain(&self.undone);
        let pixels = entries
            .clone()
            .flat_map(|e| e.pixels.iter().map(|d| d.image));
        let structures = entries
            .filter_map(|e| e.structure.as_deref())
            .flat_map(|(a, b)| a.cels.values().chain(b.cels.values()).map(|c| c.image));
        let open = self.open.iter().flat_map(|o| {
            o.tiles.keys().map(|k| k.0).chain(
                o.structure
                    .iter()
                    .flat_map(|s| s.cels.values().map(|c| c.image)),
            )
        });
        pixels.chain(structures).chain(open)
    }
}

fn tile_rect(image: &Image, tx: u32, ty: u32) -> Rect {
    Rect::new((tx * TILE) as i32, (ty * TILE) as i32, TILE, TILE).intersect(image.rect())
}

fn read(image: &Image, r: Rect) -> Vec<u8> {
    let n = image.mode().bytes();
    let stride = image.stride();
    let mut out = Vec::with_capacity(r.w as usize * r.h as usize * n);
    for y in r.y..r.bottom() {
        let at = y as usize * stride + r.x as usize * n;
        out.extend_from_slice(&image.bytes()[at..at + r.w as usize * n]);
    }
    out
}

fn xor(image: &mut Image, r: Rect, delta: &[u8]) {
    let n = image.mode().bytes();
    let stride = image.stride();
    let row = r.w as usize * n;
    for (i, y) in (r.y..r.bottom()).enumerate() {
        let at = y as usize * stride + r.x as usize * n;
        for (b, d) in image.bytes_mut()[at..at + row]
            .iter_mut()
            .zip(&delta[i * row..(i + 1) * row])
        {
            *b ^= d;
        }
    }
}

impl Sprite {
    /// The history.
    #[must_use]
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Opens a transaction called `label`. Everything until [`Sprite::commit`] becomes
    /// one undo step. Opening one while another is open does nothing: the outer one
    /// keeps everything.
    pub fn begin(&mut self, label: &str) {
        if self.history.open.is_none() {
            self.history.open = Some(Open {
                label: label.to_owned(),
                ..Open::default()
            });
        }
    }

    /// Closes the open transaction. If it changed anything it becomes the newest undo
    /// step and the redo list is cleared.
    pub fn commit(&mut self) {
        let Some(open) = self.history.open.take() else {
            return;
        };
        let mut pixels = Vec::new();
        for ((id, tx, ty), before) in open.tiles {
            let Some(img) = self.images.get(&id) else {
                continue;
            };
            let rect = tile_rect(img, tx, ty);
            let mut delta = read(img, rect);
            for (d, b) in delta.iter_mut().zip(&before) {
                *d ^= b;
            }
            if delta.iter().any(|&b| b != 0) {
                pixels.push(PixelDiff {
                    image: id,
                    rect,
                    delta,
                });
            }
        }
        let structure = open
            .structure
            .filter(|before| **before != self.s)
            .map(|before| Box::new((*before, self.s.clone())));
        if !pixels.is_empty() || structure.is_some() {
            self.history.done.push(Entry {
                label: open.label,
                pixels,
                structure,
            });
            self.history.undone.clear();
        }
        self.drop_unused_images();
    }

    /// Throws away the open transaction, putting back everything it changed.
    pub fn rollback(&mut self) {
        let Some(open) = self.history.open.take() else {
            return;
        };
        for ((id, tx, ty), before) in open.tiles {
            if let Some(img) = self.images.get_mut(&id) {
                let rect = tile_rect(img, tx, ty);
                let now = read(img, rect);
                let delta: Vec<u8> = now.iter().zip(&before).map(|(a, b)| a ^ b).collect();
                xor(img, rect, &delta);
            }
        }
        if let Some(before) = open.structure {
            self.s = *before;
        }
        self.drop_unused_images();
    }

    /// Undoes the newest step and returns its label. An open transaction is committed
    /// first.
    pub fn undo(&mut self) -> Option<String> {
        self.commit();
        let e = self.history.done.pop()?;
        for d in e.pixels.iter().rev() {
            if let Some(img) = self.images.get_mut(&d.image) {
                xor(img, d.rect, &d.delta);
            }
        }
        if let Some(s) = &e.structure {
            self.s = s.0.clone();
        }
        let label = e.label.clone();
        self.history.undone.push(e);
        Some(label)
    }

    /// Redoes the step undone last and returns its label.
    pub fn redo(&mut self) -> Option<String> {
        self.commit();
        let e = self.history.undone.pop()?;
        if let Some(s) = &e.structure {
            self.s = s.1.clone();
        }
        for d in &e.pixels {
            if let Some(img) = self.images.get_mut(&d.image) {
                xor(img, d.rect, &d.delta);
            }
        }
        let label = e.label.clone();
        self.history.done.push(e);
        Some(label)
    }

    /// Forgets every undo and redo step.
    pub fn clear_history(&mut self) {
        self.commit();
        self.history.done.clear();
        self.history.undone.clear();
        self.drop_unused_images();
    }

    /// The image `id`, to change the pixels in `area` (image coordinates). The area's
    /// current pixels are recorded first, so the change can be undone; with no
    /// transaction open the change is not recorded at all.
    pub fn edit(&mut self, id: ImageId, area: Rect) -> Option<&mut Image> {
        let img = self.images.get(&id)?;
        if let Some(open) = &mut self.history.open {
            let area = area.intersect(img.rect());
            if !area.is_empty() {
                let (x0, y0) = (area.x as u32 / TILE, area.y as u32 / TILE);
                let (x1, y1) = (
                    (area.right() as u32 - 1) / TILE,
                    (area.bottom() as u32 - 1) / TILE,
                );
                for ty in y0..=y1 {
                    for tx in x0..=x1 {
                        open.tiles
                            .entry((id, tx, ty))
                            .or_insert_with(|| read(img, tile_rect(img, tx, ty)));
                    }
                }
            }
        }
        self.images.get_mut(&id)
    }

    /// Runs `f`, a change to the sprite, inside the open transaction, or inside one of
    /// its own called `label` when none is open. Keeps a copy of the structure first.
    pub(crate) fn change<R>(&mut self, label: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let own = self.history.open.is_none();
        self.begin(label);
        if let Some(open) = &mut self.history.open
            && open.structure.is_none()
        {
            open.structure = Some(Box::new(self.s.clone()));
        }
        let r = f(self);
        if own {
            self.commit();
        }
        r
    }

    /// Forgets images that neither the sprite nor the history refer to.
    pub(crate) fn drop_unused_images(&mut self) {
        let mut used: HashSet<ImageId> = self.s.cels.values().map(|c| c.image).collect();
        used.extend(self.history.images());
        self.images.retain(|id, _| used.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    fn snapshot(s: &Sprite) -> (Structure, Vec<(ImageId, Vec<u8>)>) {
        let used: Vec<ImageId> = s.s.cels.values().map(|c| c.image).collect();
        let pixels = used
            .iter()
            .map(|id| (*id, s.images[id].bytes().to_vec()))
            .collect();
        (s.s.clone(), pixels)
    }

    #[test]
    fn a_stroke_over_several_tiles_is_one_step() {
        let mut s = Sprite::new(200, 100, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let start = snapshot(&s);
        s.begin("pencil");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 200, 100)).unwrap();
        for x in 0..150 {
            s.edit(id, Rect::new(x, 50, 1, 1))
                .unwrap()
                .set(x, 50, 0xff00_00ff);
        }
        s.commit();
        let end = snapshot(&s);
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["pencil"]);
        assert_eq!(s.undo().as_deref(), Some("pencil"));
        assert_eq!(snapshot(&s), start);
        assert_eq!(s.redo().as_deref(), Some("pencil"));
        assert_eq!(snapshot(&s), end);
    }

    #[test]
    fn structure_changes_undo_and_redo() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        let start = snapshot(&s);
        let g = s.add_group("g", None, 1).unwrap();
        s.add_layer("a", Some(g), 0).unwrap();
        s.add_frame(1);
        let end = snapshot(&s);
        assert_eq!(s.history().done().count(), 3);
        while s.undo().is_some() {}
        assert_eq!(snapshot(&s), start);
        while s.redo().is_some() {}
        assert_eq!(snapshot(&s), end);
    }

    #[test]
    fn a_new_action_clears_redo_and_unchanged_steps_vanish() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        s.add_frame(1);
        s.undo();
        assert_eq!(s.history().undone().count(), 1);
        s.add_frame(1);
        assert_eq!(s.history().undone().count(), 0);
        s.begin("nothing");
        s.commit();
        let l = s.image_layers()[0];
        s.rename_layer(l, "Layer 1").unwrap();
        assert_eq!(s.history().done().count(), 1);
    }

    #[test]
    fn rollback_puts_everything_back() {
        let mut s = Sprite::new(8, 8, ColorMode::Gray).unwrap();
        let l = s.image_layers()[0];
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 8, 8)).unwrap();
        let start = snapshot(&s);
        s.begin("stroke");
        s.edit(id, Rect::new(0, 0, 8, 8)).unwrap().fill(0xffff);
        s.add_frame(1);
        s.rollback();
        assert_eq!(snapshot(&s), start);
        assert_eq!(s.history().done().count(), 1);
    }

    #[test]
    fn removed_layers_come_back_with_their_pixels() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("draw");
        let id = s.ensure_cel(l, 0, Rect::new(2, 2, 2, 2)).unwrap();
        s.edit(id, Rect::new(0, 0, 2, 2)).unwrap().fill(0x8000_00ff);
        s.commit();
        let before = snapshot(&s);
        s.remove_layer(l).unwrap();
        assert!(s.image(id).is_some(), "kept for undo");
        s.undo();
        assert_eq!(snapshot(&s), before);
        s.clear_history();
        s.remove_layer(l).unwrap();
        s.clear_history();
        assert!(s.image(id).is_none());
    }
}
