//! Animation tags: named frame ranges with a play direction.

use crate::sprite::Sprite;
use crate::{Error, Result};

/// The order a tag plays its frames in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// First to last.
    #[default]
    Forward,
    /// Last to first.
    Reverse,
    /// First to last, then back, without showing the ends twice.
    PingPong,
}

impl Direction {
    /// Every direction.
    pub const ALL: [Self; 3] = [Self::Forward, Self::Reverse, Self::PingPong];

    /// Short name, as used in files and scripts.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Reverse => "reverse",
            Self::PingPong => "ping-pong",
        }
    }

    /// The direction called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }
}

/// A named range of frames, like "walk" or "jump".
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tag {
    /// The name, also used for exported file names.
    pub name: String,
    /// First frame.
    pub from: usize,
    /// Last frame, inclusive.
    pub to: usize,
    /// Color in the timeline.
    pub color: [u8; 3],
    /// Play direction.
    pub direction: Direction,
    /// How many times the tag plays before stopping; 0 plays it over and over.
    pub repeat: u16,
}

impl Tag {
    /// The frames of one loop, in play order.
    ///
    /// ```
    /// use xd_art_doc::tag::{Direction, Tag};
    ///
    /// let t = Tag { name: "walk".into(), from: 2, to: 4, color: [0; 3], direction: Direction::PingPong, repeat: 0 };
    /// assert_eq!(t.sequence(), [2, 3, 4, 3]);
    /// ```
    #[must_use]
    pub fn sequence(&self) -> Vec<usize> {
        let up = self.from..=self.to;
        match self.direction {
            Direction::Forward => up.collect(),
            Direction::Reverse => up.rev().collect(),
            Direction::PingPong => {
                let back = (self.from + 1..self.to).rev();
                up.chain(back).collect()
            }
        }
    }
}

impl Sprite {
    /// The tags, in the order they were added.
    #[must_use]
    pub fn tags(&self) -> &[Tag] {
        &self.s.tags
    }

    /// Adds a tag and returns its index.
    ///
    /// # Errors
    ///
    /// The range is reversed or past the last frame, or the name is empty.
    pub fn add_tag(&mut self, tag: Tag) -> Result<usize> {
        self.change("new tag", |this| {
            this.check_tag(&tag)?;
            this.s.tags.push(tag);
            Ok(this.s.tags.len() - 1)
        })
    }

    /// Replaces tag `i`.
    ///
    /// # Errors
    ///
    /// No tag `i`, or the new one is not valid (see [`Sprite::add_tag`]).
    pub fn set_tag(&mut self, i: usize, tag: Tag) -> Result<()> {
        self.change("edit tag", |this| {
            this.check_tag(&tag)?;
            *this.s.tags.get_mut(i).ok_or(Error::Invalid("tag index"))? = tag;
            Ok(())
        })
    }

    /// Removes tag `i`.
    pub fn remove_tag(&mut self, i: usize) {
        self.change("remove tag", |this| {
            if i < this.s.tags.len() {
                this.s.tags.remove(i);
            }
        });
    }

    fn check_tag(&self, t: &Tag) -> Result<()> {
        if t.name.trim().is_empty() {
            return Err(Error::Invalid("tag name"));
        }
        if t.from > t.to || t.to >= self.s.frames.len() {
            return Err(Error::Invalid("tag range"));
        }
        Ok(())
    }

    /// The frames to show for one loop of tag `tag`, or of the whole animation for
    /// `None` (or a tag that does not exist).
    #[must_use]
    pub fn play_order(&self, tag: Option<usize>) -> Vec<usize> {
        match tag.and_then(|i| self.s.tags.get(i)) {
            Some(t) => t.sequence(),
            None => match self.loop_section() {
                Some((a, b)) => (a..=b).collect(),
                None => (0..self.s.frames.len()).collect(),
            },
        }
    }

    /// The frames playback repeats when no tag is chosen, if set.
    #[must_use]
    pub fn loop_section(&self) -> Option<(usize, usize)> {
        self.s
            .loop_section
            .filter(|&(a, b)| a <= b && b < self.s.frames.len())
    }

    /// Sets or clears the loop section, as one undo step.
    ///
    /// # Errors
    ///
    /// A frame past the end, or a range that runs backwards.
    pub fn set_loop_section(&mut self, range: Option<(usize, usize)>) -> Result<()> {
        if let Some((a, b)) = range
            && (a > b || b >= self.s.frames.len())
        {
            return Err(Error::Invalid("loop section"));
        }
        self.change("loop section", |this| this.s.loop_section = range);
        Ok(())
    }

    /// Keeps tags on the same frames after a frame was inserted at `at`.
    pub(crate) fn tags_after_insert(&mut self, at: usize) {
        if let Some((a, b)) = &mut self.s.loop_section {
            if *a >= at {
                *a += 1;
            }
            if *b >= at {
                *b += 1;
            }
        }
        for t in &mut self.s.tags {
            if t.from >= at {
                t.from += 1;
            }
            if t.to >= at {
                t.to += 1;
            }
        }
    }

    /// Keeps tags on the same frames after frame `i` was removed; a tag left with no
    /// frame goes away.
    pub(crate) fn tags_after_remove(&mut self, i: usize) {
        self.s.tags.retain(|t| !(t.from == i && t.to == i));
        if self.s.loop_section == Some((i, i)) {
            self.s.loop_section = None;
        }
        if let Some((a, b)) = &mut self.s.loop_section {
            if *a > i {
                *a -= 1;
            }
            if *b >= i {
                *b -= 1;
            }
        }
        for t in &mut self.s.tags {
            if t.from > i {
                t.from -= 1;
            }
            if t.to >= i {
                t.to -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_loop_section_plays_and_follows_frames() {
        let mut s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        for f in 0..5 {
            s.add_frame(f);
        }
        assert!(s.set_loop_section(Some((3, 9))).is_err());
        s.set_loop_section(Some((2, 4))).unwrap();
        assert_eq!(s.play_order(None), [2, 3, 4]);
        s.add_frame(0);
        assert_eq!(
            s.loop_section(),
            Some((3, 5)),
            "moves with an insert before it"
        );
        s.remove_frame(4).unwrap();
        assert_eq!(
            s.loop_section(),
            Some((3, 4)),
            "shrinks with a removal inside it"
        );
        s.undo();
        s.undo();
        assert_eq!(s.loop_section(), Some((2, 4)));
        s.set_loop_section(None).unwrap();
        assert_eq!(s.play_order(None).len(), 6);
    }
    use super::*;
    use crate::color::ColorMode;

    fn tag(from: usize, to: usize, direction: Direction) -> Tag {
        Tag {
            name: "t".into(),
            from,
            to,
            color: [200, 80, 80],
            direction,
            repeat: 0,
        }
    }

    #[test]
    fn sequences() {
        assert_eq!(tag(1, 3, Direction::Forward).sequence(), [1, 2, 3]);
        assert_eq!(tag(1, 3, Direction::Reverse).sequence(), [3, 2, 1]);
        assert_eq!(
            tag(0, 3, Direction::PingPong).sequence(),
            [0, 1, 2, 3, 2, 1]
        );
        assert_eq!(tag(5, 5, Direction::PingPong).sequence(), [5]);
        assert_eq!(tag(5, 6, Direction::PingPong).sequence(), [5, 6]);
    }

    #[test]
    fn tags_follow_inserted_and_removed_frames() {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        for i in 1..5 {
            s.add_frame(i);
        }
        let walk = s.add_tag(tag(1, 3, Direction::Forward)).unwrap();
        let one = s.add_tag(tag(4, 4, Direction::Forward)).unwrap();
        s.add_frame(2);
        assert_eq!((s.tags()[walk].from, s.tags()[walk].to), (1, 4));
        assert_eq!(s.tags()[one].from, 5);
        s.add_frame(0);
        assert_eq!((s.tags()[walk].from, s.tags()[walk].to), (2, 5));
        s.remove_frame(6).unwrap();
        assert_eq!(s.tags().len(), 1, "the one frame tag went with its frame");
        s.remove_frame(2).unwrap();
        assert_eq!((s.tags()[0].from, s.tags()[0].to), (2, 4));
        assert_eq!(s.play_order(Some(0)), [2, 3, 4]);
        assert_eq!(s.play_order(None).len(), 5);
    }

    #[test]
    fn bad_tags_are_refused() {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        assert!(s.add_tag(tag(0, 1, Direction::Forward)).is_err());
        let mut t = tag(0, 0, Direction::Forward);
        t.name = " ".into();
        assert!(s.add_tag(t).is_err());
        let i = s.add_tag(tag(0, 0, Direction::Reverse)).unwrap();
        assert!(s.set_tag(i, tag(1, 0, Direction::Forward)).is_err());
        s.remove_tag(i);
        assert!(s.tags().is_empty());
    }
}
