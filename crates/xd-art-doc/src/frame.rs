//! Frames and their durations.

use std::ops::RangeInclusive;

use crate::sprite::Sprite;
use crate::{Error, Result};

/// How long a frame shows when nothing says otherwise, in milliseconds.
pub const DEFAULT_DURATION: u16 = 100;

/// One frame of the animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frame {
    /// How long it shows, in milliseconds, at least 1.
    pub duration: u16,
    /// This frame's own pivot, in place of the sprite's.
    pub pivot: Option<(i32, i32)>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            duration: DEFAULT_DURATION,
            pivot: None,
        }
    }
}

impl Sprite {
    /// The pivot of `frame`: its own, or the sprite's, or `None` when neither is set.
    #[must_use]
    pub fn pivot(&self, frame: usize) -> Option<(i32, i32)> {
        self.s
            .frames
            .get(frame)
            .and_then(|f| f.pivot)
            .or(self.s.pivot)
    }

    /// The sprite's own pivot, without any frame's.
    #[must_use]
    pub fn sprite_pivot(&self) -> Option<(i32, i32)> {
        self.s.pivot
    }

    /// Sets the sprite's pivot, or clears it, as one undo step. It may lie outside the
    /// canvas (feet below the bottom edge, say).
    pub fn set_pivot(&mut self, pivot: Option<(i32, i32)>) {
        self.change("pivot", |this| this.s.pivot = pivot);
    }

    /// Sets `frame`'s own pivot, or clears it so the sprite's applies, as one undo step.
    ///
    /// # Errors
    ///
    /// No such frame.
    pub fn set_frame_pivot(&mut self, frame: usize, pivot: Option<(i32, i32)>) -> Result<()> {
        if frame >= self.s.frames.len() {
            return Err(Error::Invalid("frame"));
        }
        self.change("frame pivot", |this| this.s.frames[frame].pivot = pivot);
        Ok(())
    }

    /// Moves every pivot, the sprite's and the frames', through `f`.
    pub(crate) fn map_pivots(&mut self, f: impl Fn((i32, i32)) -> (i32, i32)) {
        self.s.pivot = self.s.pivot.map(&f);
        for fr in &mut self.s.frames {
            fr.pivot = fr.pivot.map(&f);
        }
    }

    /// The frames, in order. There is always at least one.
    #[must_use]
    pub fn frames(&self) -> &[Frame] {
        &self.s.frames
    }

    /// Number of frames.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.s.frames.len()
    }

    /// Total length of the animation in milliseconds.
    #[must_use]
    pub fn total_duration(&self) -> u64 {
        self.s.frames.iter().map(|f| u64::from(f.duration)).sum()
    }

    pub(crate) fn check_frame(&self, i: usize) -> Result<()> {
        if i < self.s.frames.len() {
            Ok(())
        } else {
            Err(Error::NoFrame(i))
        }
    }

    fn check_range(&self, r: &RangeInclusive<usize>) -> Result<()> {
        self.check_frame(*r.start())?;
        self.check_frame(*r.end())?;
        if r.start() > r.end() {
            return Err(Error::Invalid("frame range"));
        }
        Ok(())
    }

    /// Sets the duration of every frame in `frames`; 0 becomes 1.
    ///
    /// # Errors
    ///
    /// The range is not inside the sprite.
    pub fn set_duration(&mut self, frames: RangeInclusive<usize>, ms: u16) -> Result<()> {
        self.change("frame duration", |this| {
            this.check_range(&frames)?;
            for f in &mut this.s.frames[frames] {
                f.duration = ms.max(1);
            }
            Ok(())
        })
    }

    /// Sets `frames` to the duration of one frame at `fps` frames per second, rounded
    /// to whole milliseconds (12 fps is 83 ms, 24 is 42, 30 is 33), as one undo step.
    ///
    /// # Errors
    ///
    /// A frame index past the end, or `fps` of zero.
    pub fn set_fps(&mut self, frames: RangeInclusive<usize>, fps: u16) -> Result<()> {
        if fps == 0 {
            return Err(Error::Invalid("frames per second"));
        }
        let ms = ((2000 + u32::from(fps)) / (2 * u32::from(fps))) as u16;
        self.set_duration(frames, ms)
    }

    /// Rounds every frame's duration to the nearest multiple of `step` milliseconds
    /// (never below one step), as one undo step. A step of 10 gives what GIF can store.
    /// Returns how many frames changed.
    pub fn round_durations(&mut self, step: u16) -> usize {
        let step = step.max(1);
        let mut changed = 0;
        self.change("round durations", |this| {
            for f in &mut this.s.frames {
                let d = u32::from(f.duration);
                let k = u32::from(step);
                let rounded = ((d + k / 2) / k).max(1) * k;
                let rounded = rounded.min(u32::from(u16::MAX) / k * k) as u16;
                if rounded != f.duration {
                    f.duration = rounded;
                    changed += 1;
                }
            }
        });
        changed
    }

    /// The shortest and longest frame and, when every frame has the same duration, the
    /// frames per second that gives (rounded to a hundredth).
    #[must_use]
    pub fn timing(&self) -> Timing {
        let d: Vec<u16> = self.s.frames.iter().map(|f| f.duration).collect();
        let (lo, hi) = (
            d.iter().copied().min().unwrap_or(0),
            d.iter().copied().max().unwrap_or(0),
        );
        Timing {
            shortest: lo,
            longest: hi,
            total: self.total_duration(),
            fps: (lo == hi && lo > 0).then(|| (100_000.0 / f64::from(lo)).round() / 100.0),
        }
    }

    /// Inserts an empty frame before `at` (at the end when past it) with the duration of
    /// the frame it follows, and returns its index. A tag around the new frame grows to
    /// include it.
    pub fn add_frame(&mut self, at: usize) -> usize {
        self.change("new frame", |this| {
            let at = at.min(this.s.frames.len());
            let like = this.s.frames[at.saturating_sub(1).min(this.s.frames.len() - 1)];
            this.s.frames.insert(at, like);
            this.reorder_frames(|f| if f >= at { f + 1 } else { f });
            this.tags_after_insert(at);
            this.slices_after_insert(at);
            at
        })
    }

    /// Inserts a copy of frame `i` right after it, with copies of its cels (a linked
    /// cel stays linked to the same image). Returns the new frame's index.
    ///
    /// # Errors
    ///
    /// No frame `i`.
    pub fn duplicate_frame(&mut self, i: usize) -> Result<usize> {
        self.change("duplicate frame", |this| {
            this.check_frame(i)?;
            let at = this.add_frame(i + 1);
            this.s.frames[at] = this.s.frames[i];
            let cels: Vec<_> = this
                .s
                .cels
                .iter()
                .filter(|((_, f), _)| *f == i)
                .map(|((l, _), c)| (*l, *c))
                .collect();
            for (layer, mut cel) in cels {
                if !this.is_linked(cel.image) {
                    cel.image = this.copy_image(cel.image);
                }
                this.s.cels.insert((layer, at), cel);
            }
            Ok(at)
        })
    }

    /// Removes frame `i` and its cels.
    ///
    /// # Errors
    ///
    /// No frame `i`, or it is the only one.
    pub fn remove_frame(&mut self, i: usize) -> Result<()> {
        self.change("remove frame", |this| {
            this.check_frame(i)?;
            if this.s.frames.len() == 1 {
                return Err(Error::Invalid("removing the only frame"));
            }
            this.s.frames.remove(i);
            this.s.cels.retain(|(_, f), _| *f != i);
            this.reorder_frames(|f| if f > i { f - 1 } else { f });
            this.tags_after_remove(i);
            this.slices_after_remove(i);
            Ok(())
        })
    }

    /// Moves frame `from` so it ends up at `to`, with its cels. Tags stay on the same
    /// frame numbers.
    ///
    /// # Errors
    ///
    /// Either index is past the last frame.
    pub fn move_frame(&mut self, from: usize, to: usize) -> Result<()> {
        self.change("move frame", |this| {
            this.check_frame(from)?;
            this.check_frame(to)?;
            let f = this.s.frames.remove(from);
            this.s.frames.insert(to, f);
            this.reorder_frames(|f| {
                if f == from {
                    to
                } else if from < to && f > from && f <= to {
                    f - 1
                } else if to < from && f >= to && f < from {
                    f + 1
                } else {
                    f
                }
            });
            Ok(())
        })
    }

    /// Reverses the order of the frames in `frames`, with their cels.
    ///
    /// # Errors
    ///
    /// The range is not inside the sprite.
    pub fn reverse_frames(&mut self, frames: RangeInclusive<usize>) -> Result<()> {
        self.change("reverse frames", |this| {
            this.check_range(&frames)?;
            let (a, b) = (*frames.start(), *frames.end());
            this.s.frames[a..=b].reverse();
            this.reorder_frames(|f| if (a..=b).contains(&f) { a + b - f } else { f });
            Ok(())
        })
    }

    /// Bakes a ping-pong of `frames` into the timeline: after the last one, the frames
    /// from the one before it back to the second come again, so playing forward goes
    /// there and back (a, b, c, d becomes a, b, c, d, c, b). The added frames' cels are
    /// linked to the originals, so no pixels are copied, and keep their durations. For
    /// formats with no ping-pong tags, such as GIF. Returns how many frames were added.
    ///
    /// # Errors
    ///
    /// A frame index past the end.
    pub fn bake_ping_pong(&mut self, frames: RangeInclusive<usize>) -> Result<usize> {
        self.change("ping-pong frames", |this| {
            this.check_range(&frames)?;
            let (a, b) = (*frames.start(), *frames.end());
            if b < a + 2 {
                return Ok(0);
            }
            for (at, src) in (b + 1..).zip((a + 1..b).rev()) {
                let new = this.add_frame(at);
                // Frames inserted before `src` shift it; here every insert is after it.
                this.s.frames[new].duration = this.s.frames[src].duration;
                let cels: Vec<_> = this
                    .s
                    .cels
                    .iter()
                    .filter(|((_, f), _)| *f == src)
                    .map(|((l, _), c)| (*l, *c))
                    .collect();
                for (layer, cel) in cels {
                    this.s.cels.insert((layer, new), cel);
                }
            }
            Ok(b - a - 1)
        })
    }

    /// Moves every cel from frame `f` to frame `to(f)`. `to` must be a permutation of
    /// the frames that exist afterwards.
    pub(crate) fn reorder_frames(&mut self, to: impl Fn(usize) -> usize) {
        let cels = std::mem::take(&mut self.s.cels);
        self.s.cels = cels
            .into_iter()
            .map(|((l, f), c)| ((l, to(f)), c))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use crate::color::ColorMode;
    use crate::layer::LayerId;
    use crate::sprite::Sprite;

    #[test]
    fn pivots_by_sprite_and_frame() {
        use crate::canvas::Anchor;
        use crate::image::Rect;
        let mut s = Sprite::new(10, 8, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        assert_eq!(s.pivot(0), None);
        s.set_pivot(Some((5, 7)));
        s.set_frame_pivot(1, Some((4, 6))).unwrap();
        assert_eq!((s.pivot(0), s.pivot(1)), (Some((5, 7)), Some((4, 6))));
        assert!(s.set_frame_pivot(9, None).is_err());
        s.undo();
        assert_eq!(s.pivot(1), Some((5, 7)), "the frame's own pivot undone");
        s.redo();
        // A new frame copied from frame 1 takes its pivot along.
        s.duplicate_frame(1).unwrap();
        assert_eq!(s.pivot(2), Some((4, 6)));
        // Cropping moves every pivot with the pixels.
        s.crop(Rect::new(2, 1, 8, 7)).unwrap();
        assert_eq!((s.sprite_pivot(), s.pivot(1)), (Some((3, 6)), Some((2, 5))));
        // A quarter turn clockwise: (x, y) in a w x h sprite goes to (h - 1 - y, x).
        let (_, h) = s.size();
        s.rotate(1);
        assert_eq!(s.sprite_pivot(), Some((h as i32 - 1 - 6, 3)));
        // Presets: corners, middles and the center of a 10 x 8 sprite.
        assert_eq!(Anchor::TopLeft.pivot(10, 8), (0, 0));
        assert_eq!(Anchor::Bottom.pivot(10, 8), (5, 7));
        assert_eq!(Anchor::Center.pivot(10, 8), (5, 4));
        assert_eq!(Anchor::Right.pivot(10, 8), (9, 4));
        let all: std::collections::HashSet<_> =
            Anchor::ALL.iter().map(|a| a.pivot(10, 8)).collect();
        assert_eq!(all.len(), 9);
    }

    fn sprite(frames: usize) -> Sprite {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        for i in 1..frames {
            s.add_frame(i);
        }
        for f in 0..frames {
            s.set_duration(f..=f, 10 * (f as u16 + 1)).unwrap();
            let img = s
                .ensure_cel(LayerId(0), f, crate::image::Rect::new(0, 0, 1, 1))
                .unwrap();
            std::sync::Arc::make_mut(s.images.get_mut(&img).unwrap()).set(0, 0, f as u32 + 1);
        }
        s
    }

    /// The pixel each frame's cel holds, which says where the cel came from.
    fn order(s: &Sprite) -> Vec<u32> {
        (0..s.frame_count())
            .map(|f| s.cel_image(LayerId(0), f).map_or(0, |i| i.at(0, 0)))
            .collect()
    }

    fn durations(s: &Sprite) -> Vec<u16> {
        s.frames().iter().map(|f| f.duration).collect()
    }

    #[test]
    fn frames_move_with_their_cels() {
        let mut s = sprite(4);
        assert_eq!(s.total_duration(), 100);
        s.move_frame(0, 2).unwrap();
        assert_eq!(order(&s), [2, 3, 1, 4]);
        assert_eq!(durations(&s), [20, 30, 10, 40]);
        s.reverse_frames(1..=3).unwrap();
        assert_eq!(order(&s), [2, 4, 1, 3]);
        s.remove_frame(0).unwrap();
        assert_eq!(order(&s), [4, 1, 3]);
        let d = s.duplicate_frame(1).unwrap();
        assert_eq!(d, 2);
        assert_eq!(order(&s), [4, 1, 1, 3]);
        assert_ne!(
            s.cel(LayerId(0), 1).unwrap().image,
            s.cel(LayerId(0), 2).unwrap().image
        );
        let e = s.add_frame(0);
        assert_eq!((e, order(&s)), (0, vec![0, 4, 1, 1, 3]));
    }

    #[test]
    fn bad_frames_are_refused() {
        let mut s = sprite(2);
        assert!(s.move_frame(0, 2).is_err());
        let (a, b) = (1, 0);
        assert!(s.set_duration(a..=b, 5).is_err());
        assert!(s.reverse_frames(0..=5).is_err());
        s.remove_frame(1).unwrap();
        assert!(s.remove_frame(0).is_err());
        s.set_duration(0..=0, 0).unwrap();
        assert_eq!(durations(&s), [1]);
    }
}

/// What [`Sprite::timing`] says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// Shortest frame, in milliseconds.
    pub shortest: u16,
    /// Longest frame.
    pub longest: u16,
    /// All frames together.
    pub total: u64,
    /// Frames per second, when every frame lasts the same.
    pub fps: Option<f64>,
}

#[cfg(test)]
mod timing_tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn fps_rounding_and_the_summary() {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        s.add_frame(2);
        s.set_fps(0..=2, 12).unwrap();
        assert!(s.frames().iter().all(|f| f.duration == 83));
        let t = s.timing();
        assert_eq!((t.shortest, t.longest, t.total), (83, 83, 249));
        assert_eq!(t.fps, Some(12.05));
        s.set_fps(1..=1, 24).unwrap();
        assert_eq!(s.frames()[1].duration, 42);
        assert_eq!(s.timing().fps, None, "not constant");
        assert_eq!(s.round_durations(10), 3);
        let d: Vec<u16> = s.frames().iter().map(|f| f.duration).collect();
        assert_eq!(d, [80, 40, 80]);
        assert_eq!(s.round_durations(10), 0, "already round");
        s.set_duration(0..=0, 3).unwrap();
        s.round_durations(10);
        assert_eq!(s.frames()[0].duration, 10, "never below one step");
        assert!(s.set_fps(0..=0, 0).is_err());
        assert_eq!(
            (s.set_fps(0..=0, 30).map(|()| s.frames()[0].duration)).unwrap(),
            33
        );
    }

    #[test]
    fn reversing_twice_and_baking_ping_pong() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        for f in 0..4 {
            if f > 0 {
                s.add_frame(f);
            }
            let id = s
                .ensure_cel(l, f, crate::image::Rect::new(0, 0, 1, 1))
                .unwrap();
            s.edit(id, crate::image::Rect::new(0, 0, 1, 1))
                .unwrap()
                .set(0, 0, f as u32 + 1);
            s.set_duration(f..=f, 100 + f as u16).unwrap();
        }
        let order = |s: &Sprite| {
            (0..s.frame_count())
                .map(|f| s.cel_image(l, f).unwrap().get(0, 0).unwrap())
                .collect::<Vec<_>>()
        };
        s.reverse_frames(1..=3).unwrap();
        assert_eq!(order(&s), [1, 4, 3, 2]);
        s.reverse_frames(1..=3).unwrap();
        assert_eq!(order(&s), [1, 2, 3, 4], "twice is no change");
        assert_eq!(s.bake_ping_pong(0..=3).unwrap(), 2);
        assert_eq!(order(&s), [1, 2, 3, 4, 3, 2]);
        assert_eq!(s.frames()[4].duration, 102);
        assert_eq!(
            s.cel(l, 4).unwrap().image,
            s.cel(l, 2).unwrap().image,
            "linked"
        );
        assert_eq!(s.bake_ping_pong(0..=1).unwrap(), 0, "nothing in between");
        s.undo();
        assert_eq!(s.frame_count(), 4, "one step");
    }
}
