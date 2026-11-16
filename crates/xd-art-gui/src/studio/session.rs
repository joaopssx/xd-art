//! One open document: the sprite, where it lives on disk and whether it changed.
//!
//! Whether there are unsaved changes is worked out from the undo history: the session
//! remembers how many steps were done when it was saved. Undoing back to that point
//! counts as unchanged again, which is what people expect after "undo, undo".

use std::path::{Path, PathBuf};

use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_fmt::xda;
use xd_art_paint::dirty::View;

/// A piece of the selection outline, from one pixel corner to another.
pub type Segment = ((i32, i32), (i32, i32));

/// An open document.
pub struct Session {
    /// The drawing.
    pub sprite: Sprite,
    /// Where it was opened from or last saved to; `None` for a new one.
    pub path: Option<PathBuf>,
    /// Number shown in the title of documents that were never saved.
    pub untitled: usize,
    /// The composited frame shown on the canvas.
    pub view: View,
    /// Frame, layer and other per document editing state.
    pub frame: usize,
    /// The layer tools draw on.
    pub layer: Option<xd_art_doc::layer::LayerId>,
    /// Where the sprite is on screen.
    pub camera: super::canvas::Camera,
    /// Whether the camera follows the canvas size to keep the whole sprite in view.
    pub fitted: bool,
    /// The canvas tiles.
    pub tiles: super::canvas::Tiles,
    /// Guides; they belong to the session and are not saved.
    pub guides: super::guides::Guides,
    /// Groups shown closed in the layers panel.
    pub collapsed: std::collections::HashSet<xd_art_doc::layer::LayerId>,
    /// The selection the outline was made for, and the outline.
    outline: Option<(xd_art_doc::selection::Mask, Vec<Segment>)>,
    saved: Option<usize>,
}

impl Session {
    /// A session for `sprite`, never saved.
    pub fn new(sprite: Sprite, untitled: usize) -> Self {
        let view = View::new(&sprite, 0);
        let layer = sprite.image_layers().last().copied();
        Self {
            sprite,
            path: None,
            untitled,
            view,
            frame: 0,
            layer,
            camera: super::canvas::Camera::default(),
            fitted: true,
            tiles: super::canvas::Tiles::default(),
            guides: super::guides::Guides::default(),
            collapsed: std::collections::HashSet::new(),
            outline: None,
            saved: None,
        }
    }

    /// A session for a sprite read from `path`, unchanged.
    pub fn opened(sprite: Sprite, path: PathBuf) -> Self {
        let mut s = Self::new(sprite, 0);
        s.path = Some(path);
        s.saved = Some(s.done());
        s
    }

    /// A blank sprite.
    pub fn blank(w: u32, h: u32, mode: ColorMode, untitled: usize) -> xd_art_doc::Result<Self> {
        Ok(Self::new(Sprite::new(w, h, mode)?, untitled))
    }

    fn done(&self) -> usize {
        self.sprite.history().done().count()
    }

    /// Whether there are changes that are not on disk.
    pub fn dirty(&self) -> bool {
        match self.saved {
            Some(n) => n != self.done() || self.sprite.history().is_open(),
            None => self.done() > 0,
        }
    }

    /// The name for tabs and the title bar.
    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            None => format!("untitled {}", self.untitled),
        }
    }

    /// Writes the sprite to `path` and remembers it as saved there.
    pub fn save_to(&mut self, path: &Path) -> xd_art_fmt::Result<()> {
        self.sprite.commit();
        xda::save_file(&self.sprite, path)?;
        self.path = Some(path.to_path_buf());
        self.saved = Some(self.done());
        Ok(())
    }

    /// The selection outline as segments, worked out again only when the selection
    /// changed.
    pub fn outline(&mut self) -> &[Segment] {
        let Some(m) = self.sprite.selection() else {
            self.outline = None;
            return &[];
        };
        if self.outline.as_ref().is_none_or(|(old, _)| old != m) {
            self.outline = Some((m.clone(), xd_art_paint::select::edges(m)));
        }
        self.outline.as_ref().map_or(&[], |o| o.1.as_slice())
    }

    /// Recomposites after the whole sprite may have changed (undo, structure edits).
    pub fn refresh(&mut self) {
        self.frame = self.frame.min(self.sprite.frame_count().saturating_sub(1));
        if self.layer.is_none_or(|l| self.sprite.layer(l).is_none()) {
            self.layer = self.sprite.image_layers().last().copied();
        }
        self.view.set_frame(&self.sprite, self.frame);
    }
}

/// Reads an `.xda` file. Runs off the interface thread.
pub fn load(path: &Path) -> xd_art_fmt::Result<Sprite> {
    xda::load_file(path, &Limits::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_follows_the_history() {
        let mut s = Session::blank(8, 8, ColorMode::Indexed, 1).unwrap();
        assert!(!s.dirty());
        assert_eq!(s.title(), "untitled 1");
        s.sprite.add_frame(1);
        assert!(s.dirty());
        let dir = std::env::temp_dir().join(format!("xd-art-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.xda");
        s.save_to(&path).unwrap();
        assert!(!s.dirty());
        assert_eq!(s.title(), "a.xda");
        s.sprite.add_frame(1);
        assert!(s.dirty());
        s.sprite.undo();
        assert!(!s.dirty(), "undo back to the saved state");
        let back = Session::opened(load(&path).unwrap(), path.clone());
        assert!(!back.dirty());
        assert_eq!(back.sprite.frame_count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
