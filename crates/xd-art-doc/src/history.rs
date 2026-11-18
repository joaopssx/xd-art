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
//!
//! A XOR buffer is mostly zeros (every byte that did not change), so it is stored
//! packed: runs of zeros as a count, the rest as literal bytes. The history has a step
//! limit and a memory limit; past either, the oldest steps are dropped and counted, so
//! the interface can say so once.

use std::collections::{BTreeMap, HashSet};

use crate::image::{Image, Rect};
use crate::sprite::{ImageId, Sprite, Structure};

/// Side of the squares pixel changes are tracked in.
pub const TILE: u32 = 64;

/// One changed area of one image: `after XOR before` over `rect`, packed.
#[derive(Clone, Debug)]
struct PixelDiff {
    image: ImageId,
    rect: Rect,
    packed: Vec<u8>,
}

/// Steps kept unless set otherwise.
pub const DEFAULT_STEPS: usize = 500;

/// Bytes the history may use unless set otherwise.
pub const DEFAULT_BYTES: usize = 256 << 20;

/// Something the interface hangs on a step, such as a small picture for the history
/// panel. The history only keeps it with its step through undo, redo and trimming.
pub type Note = std::sync::Arc<dyn std::any::Any + Send + Sync>;

/// One undo step.
#[derive(Clone)]
struct Entry {
    label: String,
    pixels: Vec<PixelDiff>,
    structure: Option<Box<(Structure, Structure)>>,
    bytes: usize,
    note: Option<Note>,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("label", &self.label)
            .field("bytes", &self.bytes)
            .field("note", &self.note.is_some())
            .finish_non_exhaustive()
    }
}

impl Entry {
    fn new(
        label: String,
        pixels: Vec<PixelDiff>,
        structure: Option<Box<(Structure, Structure)>>,
    ) -> Self {
        let bytes = std::mem::size_of::<Self>()
            + label.len()
            + pixels
                .iter()
                .map(|d| d.packed.capacity() + std::mem::size_of::<PixelDiff>())
                .sum::<usize>()
            + structure
                .as_deref()
                .map_or(0, |(a, b)| a.bytes() + b.bytes());
        Self {
            label,
            pixels,
            structure,
            bytes,
            note: None,
        }
    }
}

/// A transaction in progress.
#[derive(Clone, Debug, Default)]
struct Open {
    label: String,
    tiles: BTreeMap<(ImageId, u32, u32), Vec<u8>>,
    structure: Option<Box<Structure>>,
}

/// Steps that were undone and then left for a new change, kept instead of dropped when
/// the history keeps branches.
#[derive(Clone, Debug)]
struct Branch {
    name: String,
    /// How many steps were done where it forks off.
    base: usize,
    /// Its steps, first to redo first.
    steps: Vec<Entry>,
    pinned: bool,
    /// Order of making, to prune the oldest first.
    made: u64,
}

/// What the interface shows of a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchInfo {
    /// Its name: the label of its first step until renamed.
    pub name: String,
    /// How many steps are done where it forks off.
    pub base: usize,
    /// How many steps it has.
    pub len: usize,
    /// Pinned branches are not pruned to save memory.
    pub pinned: bool,
}

/// The undo and redo lists of a sprite.
#[derive(Clone, Debug)]
pub struct History {
    done: Vec<Entry>,
    undone: Vec<Entry>,
    /// Only used when `tree` is on.
    branches: Vec<Branch>,
    tree: bool,
    made: u64,
    open: Option<Open>,
    steps: usize,
    max_bytes: usize,
    dropped: usize,
    version: u64,
}

impl Default for History {
    fn default() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            branches: Vec::new(),
            tree: false,
            made: 0,
            open: None,
            steps: DEFAULT_STEPS,
            max_bytes: DEFAULT_BYTES,
            dropped: 0,
            version: 0,
        }
    }
}

impl History {
    /// An empty history with the same limits.
    pub(crate) fn emptied(&self) -> Self {
        Self {
            steps: self.steps,
            max_bytes: self.max_bytes,
            tree: self.tree,
            ..Self::default()
        }
    }

    /// Bytes the steps take, an estimate that counts pixel data exactly.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.done
            .iter()
            .chain(&self.undone)
            .chain(self.branches.iter().flat_map(|b| &b.steps))
            .map(|e| e.bytes)
            .sum()
    }

    /// Whether undone steps are kept as branches when a new change is made.
    #[must_use]
    pub fn tree(&self) -> bool {
        self.tree
    }

    /// The kept branches, oldest first.
    pub fn branches(&self) -> impl Iterator<Item = BranchInfo> + '_ {
        self.branches.iter().map(|b| BranchInfo {
            name: b.name.clone(),
            base: b.base,
            len: b.steps.len(),
            pinned: b.pinned,
        })
    }

    /// Renames branch `i`.
    pub fn rename_branch(&mut self, i: usize, name: &str) {
        if let Some(b) = self.branches.get_mut(i) {
            name.trim().clone_into(&mut b.name);
        }
    }

    /// Pins or unpins branch `i`.
    pub fn pin_branch(&mut self, i: usize, on: bool) {
        if let Some(b) = self.branches.get_mut(i) {
            b.pinned = on;
        }
    }

    /// Turns the undone steps into a branch forking at the current point. Branches that
    /// forked from a point inside them are copied to fork here, with the steps between.
    fn stash_undone(&mut self) {
        if !self.tree || self.undone.is_empty() {
            self.undone.clear();
            return;
        }
        let base = self.done.len();
        let steps: Vec<Entry> = self.undone.drain(..).rev().collect();
        let mut kept = Vec::with_capacity(self.branches.len() + 1);
        for b in self.branches.drain(..) {
            if b.base > base && b.base - base <= steps.len() {
                let mut chained = steps[..b.base - base].to_vec();
                chained.extend(b.steps);
                kept.push(Branch {
                    base,
                    steps: chained,
                    ..b
                });
            } else if b.base <= base {
                kept.push(b);
            }
        }
        self.made += 1;
        kept.push(Branch {
            name: steps[0].label.clone(),
            base,
            steps,
            pinned: false,
            made: self.made,
        });
        self.branches = kept;
    }

    /// How many old steps were dropped to stay within the limits since the last call,
    /// and resets the count.
    pub fn take_dropped(&mut self) -> usize {
        std::mem::take(&mut self.dropped)
    }

    /// Drops the oldest steps until both limits hold. The newest step always stays.
    fn trim(&mut self) {
        let mut bytes = self.bytes();
        // Unpinned branches go first, oldest first, when memory runs short.
        while bytes > self.max_bytes {
            let Some(i) = (0..self.branches.len())
                .filter(|&i| !self.branches[i].pinned)
                .min_by_key(|&i| self.branches[i].made)
            else {
                break;
            };
            bytes -= self.branches[i]
                .steps
                .iter()
                .map(|e| e.bytes)
                .sum::<usize>();
            self.branches.remove(i);
        }
        // Old steps go next, but never the ones a pinned branch forks after.
        let floor = self
            .branches
            .iter()
            .filter(|b| b.pinned)
            .map(|b| b.base)
            .min()
            .unwrap_or(usize::MAX);
        let mut n = 0;
        while self.done.len() - n > 1
            && n < floor
            && (self.done.len() - n > self.steps || bytes > self.max_bytes)
        {
            bytes -= self.done[n].bytes;
            n += 1;
        }
        self.done.drain(..n);
        self.dropped += n;
        // Branches that forked from a dropped step cannot be reached any more.
        self.branches.retain(|b| b.base >= n);
        for b in &mut self.branches {
            b.base -= n;
        }
    }

    /// A number that changes whenever a step is added, undone or redone, so views
    /// can tell that what they made from the sprite is out of date. Changes made
    /// outside a transaction are not counted.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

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

    /// The notes of the steps that can be undone, in the order of [`History::done`].
    pub fn done_notes(&self) -> impl Iterator<Item = Option<&Note>> {
        self.done.iter().map(|e| e.note.as_ref())
    }

    /// The notes of the steps that can be redone, in the order of [`History::undone`].
    pub fn undone_notes(&self) -> impl Iterator<Item = Option<&Note>> {
        self.undone.iter().rev().map(|e| e.note.as_ref())
    }

    /// Hangs `note` on the newest step that can be undone, counting `bytes` against the
    /// memory limit. Returns false when there is no step, or it already has a note.
    pub fn note_newest(&mut self, note: Note, bytes: usize) -> bool {
        match self.done.last_mut() {
            Some(e) if e.note.is_none() => {
                e.note = Some(note);
                e.bytes += bytes;
                true
            }
            _ => false,
        }
    }

    fn images(&self) -> impl Iterator<Item = ImageId> + '_ {
        let entries = self
            .done
            .iter()
            .chain(&self.undone)
            .chain(self.branches.iter().flat_map(|b| &b.steps));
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

/// Packs a mostly zero buffer: a run of zeros, then a run of literal bytes, repeated.
/// Each count is a LEB128 varint.
fn pack(delta: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < delta.len() {
        let zeros = delta[i..].iter().take_while(|&&b| b == 0).count();
        i += zeros;
        let lit = delta[i..].iter().take_while(|&&b| b != 0).count();
        varint(&mut out, zeros);
        varint(&mut out, lit);
        out.extend_from_slice(&delta[i..i + lit]);
        i += lit;
    }
    out
}

fn varint(out: &mut Vec<u8>, mut v: usize) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn read_varint(packed: &[u8], at: &mut usize) -> usize {
    let mut v = 0;
    let mut shift = 0;
    while let Some(&b) = packed.get(*at) {
        *at += 1;
        v |= usize::from(b & 0x7f) << shift;
        if b < 0x80 {
            break;
        }
        shift += 7;
    }
    v
}

/// The bytes `pack` was given.
fn unpack(packed: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut at = 0;
    while at < packed.len() {
        let zeros = read_varint(packed, &mut at);
        let lit = read_varint(packed, &mut at);
        out.resize(out.len() + zeros, 0);
        out.extend_from_slice(&packed[at..at + lit]);
        at += lit;
    }
    out.resize(len, 0);
    out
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

fn apply(images: &mut BTreeMap<ImageId, std::sync::Arc<Image>>, d: &PixelDiff) {
    if let Some(img) = images.get_mut(&d.image).map(std::sync::Arc::make_mut) {
        let len = d.rect.w as usize * d.rect.h as usize * img.mode().bytes();
        xor(img, d.rect, &unpack(&d.packed, len));
    }
}

impl Sprite {
    /// The history.
    #[must_use]
    pub fn history(&self) -> &History {
        &self.history
    }

    /// The undo history, to hang notes on its steps.
    pub fn history_mut(&mut self) -> &mut History {
        &mut self.history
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
                    packed: pack(&delta),
                });
            }
        }
        let structure = open
            .structure
            .filter(|before| **before != self.s)
            .map(|before| Box::new((*before, self.s.clone())));
        if !pixels.is_empty() || structure.is_some() {
            self.history.stash_undone();
            self.history
                .done
                .push(Entry::new(open.label, pixels, structure));
            self.history.trim();
            self.history.version += 1;
        }
        self.drop_unused_images();
    }

    /// Throws away the open transaction, putting back everything it changed.
    pub fn rollback(&mut self) {
        let Some(open) = self.history.open.take() else {
            return;
        };
        for ((id, tx, ty), before) in open.tiles {
            if let Some(img) = self.images.get_mut(&id).map(std::sync::Arc::make_mut) {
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
            apply(&mut self.images, d);
        }
        if let Some(s) = &e.structure {
            self.s = s.0.clone();
        }
        let label = e.label.clone();
        self.history.undone.push(e);
        self.history.version += 1;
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
            apply(&mut self.images, d);
        }
        let label = e.label.clone();
        self.history.done.push(e);
        self.history.version += 1;
        Some(label)
    }

    /// Where the pixels of the step last undone (`redo` false) or last redone or done
    /// (`redo` true) changed: the first frame showing them and the bounds, in sprite
    /// pixels, of every changed tile on that frame. `None` when that step changed no
    /// pixel, such as a new frame or a palette change.
    #[must_use]
    pub fn step_area(&self, redo: bool) -> Option<(usize, Rect)> {
        let e = if redo {
            self.history.done.last()?
        } else {
            self.history.undone.last()?
        };
        let mut found: Option<(usize, Rect)> = None;
        for d in &e.pixels {
            // Every cel showing this image, now or before and after the step (undoing
            // a stroke can remove the cel it made); the earliest frame wins.
            let cels = self.s.cels.iter().chain(
                e.structure
                    .iter()
                    .flat_map(|b| b.0.cels.iter().chain(b.1.cels.iter())),
            );
            for (&(_, f), c) in cels {
                if c.image != d.image {
                    continue;
                }
                let r = d.rect.shift(c.x, c.y);
                found = match found {
                    Some((ff, fr)) if ff == f => Some((f, fr.union(r))),
                    Some((ff, _)) if ff < f => found,
                    _ => Some((f, r)),
                };
            }
        }
        found
    }

    /// Keeps undone steps as branches when a new change is made (off by default), or
    /// stops, dropping the branches kept so far.
    pub fn set_history_tree(&mut self, on: bool) {
        self.history.tree = on;
        if !on {
            self.history.branches.clear();
            self.drop_unused_images();
        }
    }

    /// Goes to the end of branch `i`: back to where it forks, the steps that could be
    /// redone there become a branch of their own, and the branch's steps are redone.
    /// Returns false when there is no such branch.
    pub fn switch_branch(&mut self, i: usize) -> bool {
        self.commit();
        let Some(base) = self.history.branches.get(i).map(|b| b.base) else {
            return false;
        };
        self.undo_to(base);
        // undo_to keeps the branch list as it is; the one to take may have moved if it
        // was rebuilt, so find it again by its order of making.
        let made = self.history.branches[i].made;
        self.history.stash_undone();
        let Some(at) = self.history.branches.iter().position(|b| b.made == made) else {
            return false;
        };
        let b = self.history.branches.remove(at);
        self.history.undone = b.steps.into_iter().rev().collect();
        while self.redo().is_some() {}
        true
    }

    /// Sets how many steps the history keeps and roughly how many bytes it may use,
    /// dropping old steps now if needed.
    pub fn set_history_limits(&mut self, steps: usize, bytes: usize) {
        self.history.steps = steps.max(1);
        self.history.max_bytes = bytes;
        self.history.trim();
        self.drop_unused_images();
    }

    /// How many old steps were dropped to stay within the limits since the last call.
    pub fn take_dropped_steps(&mut self) -> usize {
        self.history.take_dropped()
    }

    /// Undoes or redoes until exactly `done` steps are done, as when clicking a line of
    /// the history list. Returns whether anything changed.
    pub fn undo_to(&mut self, done: usize) -> bool {
        self.commit();
        let mut changed = false;
        while self.history.done.len() > done && self.undo().is_some() {
            changed = true;
        }
        while self.history.done.len() < done && self.redo().is_some() {
            changed = true;
        }
        changed
    }

    /// Forgets every undo and redo step.
    pub fn clear_history(&mut self) {
        self.commit();
        self.history.done.clear();
        self.history.undone.clear();
        self.history.branches.clear();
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
        self.images.get_mut(&id).map(std::sync::Arc::make_mut)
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
    use crate::image::Rect;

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
    fn snapshots_keep_the_drawing_and_drop_the_history() {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("pencil");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 4, 4)).unwrap();
        s.edit(id, Rect::new(1, 1, 1, 1))
            .unwrap()
            .set(1, 1, 0xff00_00ff);
        s.commit();
        s.add_frame(1);
        let c = s.snapshot();
        assert_eq!(snapshot(&c), snapshot(&s));
        assert_eq!(c.history().done().count(), 0);
        assert!(c.images.len() <= s.images.len());
    }

    #[test]
    fn the_version_moves_with_every_step() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        let v0 = s.history().version();
        s.add_frame(1);
        let v1 = s.history().version();
        assert_ne!(v0, v1);
        s.undo();
        let v2 = s.history().version();
        assert_ne!(v1, v2);
        // A new step after an undo leaves as many steps done as before, but a new
        // version.
        s.add_frame(1);
        assert_ne!(s.history().version(), v1);
        assert_ne!(s.history().version(), v2);
        // Nothing changed: no new version.
        let v = s.history().version();
        s.begin("nothing");
        s.commit();
        assert_eq!(s.history().version(), v);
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
    fn packing_round_trips() {
        for delta in [
            vec![],
            vec![0; 100],
            vec![1, 2, 3],
            vec![0, 0, 9, 0, 0, 0, 7, 7, 0],
        ] {
            assert_eq!(unpack(&pack(&delta), delta.len()), delta);
        }
        let mut big = vec![0u8; 70_000];
        big[69_999] = 1;
        assert!(pack(&big).len() < 10);
        assert_eq!(unpack(&pack(&big), big.len()), big);
    }

    #[test]
    fn old_steps_go_past_the_limits() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        s.set_history_limits(3, usize::MAX);
        for i in 0..5 {
            s.add_frame(i);
        }
        assert_eq!(s.history().done().count(), 3);
        assert_eq!(s.take_dropped_steps(), 2);
        assert_eq!(s.take_dropped_steps(), 0);
        s.set_history_limits(100, 1);
        assert_eq!(s.history().done().count(), 1, "the newest step stays");
        assert!(s.history().bytes() > 0);
    }

    #[test]
    fn notes_travel_with_their_steps() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        assert!(!s.history_mut().note_newest(std::sync::Arc::new(0u8), 1));
        for i in 0..3u8 {
            s.add_frame(usize::from(i));
            assert!(s.history_mut().note_newest(std::sync::Arc::new(i), 1));
            assert!(
                !s.history_mut().note_newest(std::sync::Arc::new(9u8), 1),
                "once"
            );
        }
        let read = |n: Option<&Note>| n.and_then(|n| n.downcast_ref::<u8>().copied());
        s.undo();
        let done: Vec<_> = s.history().done_notes().map(read).collect();
        let undone: Vec<_> = s.history().undone_notes().map(read).collect();
        assert_eq!((done, undone), (vec![Some(0), Some(1)], vec![Some(2)]));
        s.redo();
        assert_eq!(read(s.history().done_notes().last().unwrap()), Some(2));
        // A new step after an undo has no note and the dropped one is gone.
        s.undo();
        s.add_frame(0);
        assert_eq!(s.history().undone_notes().count(), 0);
        assert!(s.history().done_notes().last().unwrap().is_none());
    }

    #[test]
    fn branches_keep_what_a_new_change_would_drop() {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        s.set_history_tree(true);
        s.add_frame(0); // a
        s.add_frame(0); // b
        s.add_frame(0); // c: four frames
        s.undo();
        s.undo(); // two frames, b and c can be redone
        s.add_layer("x", None, 1).unwrap(); // a new change
        let b: Vec<BranchInfo> = s.history().branches().collect();
        assert_eq!(b.len(), 1);
        assert_eq!(
            (b[0].base, b[0].len, b[0].name.as_str()),
            (1, 2, "new frame")
        );
        let with_layer = snapshot(&s);
        assert!(s.switch_branch(0));
        assert_eq!(s.frame_count(), 4, "back at the end of the branch");
        assert_eq!(s.image_layers().len(), 1);
        // The layer is a branch now, and switching back brings it.
        let b: Vec<BranchInfo> = s.history().branches().collect();
        assert_eq!((b.len(), b[0].len, b[0].name.as_str()), (1, 1, "new layer"));
        assert!(s.switch_branch(0));
        assert!(snapshot(&s) == with_layer);
        assert!(!s.switch_branch(5));
        s.history_mut().rename_branch(0, " frames ");
        assert_eq!(s.history().branches().next().unwrap().name, "frames");
        // Off by default, and turning it off drops the branches.
        assert!(
            !Sprite::new(4, 4, ColorMode::Indexed)
                .unwrap()
                .history()
                .tree()
        );
        s.set_history_tree(false);
        assert_eq!(s.history().branches().count(), 0);
    }

    #[test]
    fn a_branch_forking_inside_another_is_kept() {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        s.set_history_tree(true);
        for i in 0..3 {
            s.add_frame(i); // 2, 3, 4 frames
        }
        s.undo(); // 3 frames
        s.add_layer("y", None, 1).unwrap(); // branch A: the fourth frame
        s.undo();
        s.undo();
        s.undo(); // 1 frame: three frame steps... now done = 0
        assert_eq!(s.frame_count(), 1);
        s.add_layer("z", None, 1).unwrap(); // branch B forks at 0
        // A forked at 2, inside B's steps: it is copied to fork at 0 too.
        let all: Vec<BranchInfo> = s.history().branches().collect();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|b| b.base == 0));
        let a = all.iter().position(|b| b.len == 3).unwrap();
        assert!(s.switch_branch(a));
        assert_eq!(s.frame_count(), 4);
    }

    #[test]
    fn memory_prunes_branches_before_steps_but_not_pinned_ones() {
        let mut s = Sprite::new(64, 64, ColorMode::Rgba).unwrap();
        s.set_history_tree(true);
        let l = s.image_layers()[0];
        let stroke = |s: &mut Sprite, v: u32| {
            s.begin("pencil");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, 64, 64)).unwrap();
            s.edit(id, Rect::new(0, 0, 64, 64)).unwrap().fill(v);
            s.commit();
        };
        for v in 1..4 {
            stroke(&mut s, 0xff00_0000 | v);
        }
        s.undo();
        stroke(&mut s, 0xff00_00aa); // branch 1
        s.undo();
        stroke(&mut s, 0xff00_00bb); // branch 2
        assert_eq!(s.history().branches().count(), 2);
        s.history_mut().pin_branch(0, true);
        let step = s.history().bytes() / 6;
        s.set_history_limits(100, step * 4);
        let left: Vec<BranchInfo> = s.history().branches().collect();
        assert_eq!(left.len(), 1, "the unpinned branch went first");
        assert!(left[0].pinned);
        // Steps a pinned branch forks after stay even past the limit.
        s.set_history_limits(100, 1);
        assert_eq!(s.history().branches().count(), 1);
        assert!(s.switch_branch(0));
    }

    #[test]
    fn undo_says_where_it_changed_pixels() {
        let mut s = Sprite::new(200, 100, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        s.begin("pencil");
        let id = s.ensure_cel(l, 1, Rect::new(150, 70, 10, 10)).unwrap();
        s.edit(id, Rect::new(2, 3, 1, 1))
            .unwrap()
            .set(2, 3, 0xff00_00ff);
        s.commit();
        let (f, r) = s.step_area(true).unwrap();
        assert_eq!(f, 1);
        assert!(r.contains(152, 73), "{r:?}");
        s.undo();
        assert_eq!(s.step_area(false).map(|a| a.0), Some(1));
        s.redo();
        // A step without pixels has no area.
        s.add_frame(0);
        assert!(s.step_area(true).is_none());
    }

    #[test]
    fn jumping_through_the_history() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        for i in 0..4 {
            s.add_frame(i);
        }
        assert!(s.undo_to(1));
        assert_eq!(s.frame_count(), 2);
        assert!(s.undo_to(3));
        assert_eq!(s.frame_count(), 4);
        assert!(!s.undo_to(3));
        assert_eq!(s.history().undone().collect::<Vec<_>>(), ["new frame"]);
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
