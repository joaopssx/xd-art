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
    /// The sprite's guides as they are being dragged; the sprite takes them when the
    /// drag ends, and they are read back from it after undo.
    pub guides: super::guides::Guides,
    /// Frames marked in the timeline, first and last.
    pub frames: Option<(usize, usize)>,
    /// Where the last plain click in the timeline was, for Shift and click.
    pub frame_anchor: Option<usize>,
    /// How far the timeline is scrolled sideways, in pixels.
    pub timeline_x: f32,
    /// The backup kept for this document, see `autosave`.
    pub backup: Backup,
    /// The title of the document this was recovered from, after a crash.
    pub recovered: Option<String>,
    /// The last sheet export of this document and the history version it was made at,
    /// for "export again" and the out of date mark.
    pub last_export: Option<(xd_art_fmt::split::Export, u64)>,
    /// Groups shown closed in the layers panel.
    pub collapsed: std::collections::HashSet<xd_art_doc::layer::LayerId>,
    /// The selection version the outline was made for, and the outline.
    outline: Option<(u64, Vec<Segment>)>,
    saved: Option<usize>,
    /// Pixels per palette color, with the history version it was counted at.
    usage: std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<u64>>)>>,
}

impl Session {
    /// A session for `sprite`, never saved.
    pub fn new(sprite: Sprite, untitled: usize) -> Self {
        let view = View::new(&sprite, 0);
        let layer = sprite.image_layers().last().copied();
        let guides = sprite.guides().clone();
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
            guides,
            collapsed: std::collections::HashSet::new(),
            last_export: None,
            backup: Backup::default(),
            recovered: None,
            frames: None,
            frame_anchor: None,
            timeline_x: 0.0,
            outline: None,
            saved: None,
            usage: std::cell::RefCell::default(),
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
            None => self.done() > 0 || self.recovered.is_some(),
        }
    }

    /// The name for tabs and the title bar.
    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            None => match &self.recovered {
                Some(t) => xd_art_text::fill(xd_art_text::tr("{0}, recovered"), &[t]),
                None => format!("untitled {}", self.untitled),
            },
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

    /// Writes a copy of the sprite to `path` without changing which file the session is
    /// saved in or whether it has unsaved changes. The format follows the extension:
    /// `.xda` and `.gif` keep every frame; the single image formats get the frame on
    /// screen, all layers, or with `numbered` every frame as `name_000.ext`,
    /// `name_001.ext` and so on.
    ///
    /// Returns notes about what the format rounded (FLI timing, for one).
    ///
    /// # Errors
    ///
    /// An extension Studio does not write, or a file cannot be written.
    pub fn save_copy(&mut self, path: &Path, numbered: bool) -> xd_art_fmt::Result<Vec<String>> {
        use xd_art_fmt::formats::kind::Kind;
        self.sprite.commit();
        let Some(kind) = Kind::of_path(path).filter(|k| k.caps().supported) else {
            // Not a format Studio knows: a format script may write it.
            let script =
                super::scriptfmt::find(super::scriptfmt::all(), path, true).ok_or_else(|| {
                    xd_art_fmt::Error::Format(format!("cannot save a copy as {}", path.display()))
                })?;
            let bytes = super::scriptfmt::write(&script, &self.sprite, self.frame)
                .map_err(xd_art_fmt::Error::Format)?;
            xd_art_fmt::file::write(path, &bytes)?;
            return Ok(Vec::new());
        };
        let write = xd_art_fmt::file::write;
        // The copy settings this document keeps, if any.
        let o = self
            .sprite
            .meta()
            .iter()
            .find(|(k, _)| k == xd_art_fmt::formats::options::META_KEY)
            .and_then(|(_, v)| xd_art_fmt::formats::options::Options::parse(v).ok())
            .unwrap_or_default();
        let encode = |f: usize| xd_art_fmt::formats::options::encode(kind, &self.sprite, f, &o);
        let mut notes = Vec::new();
        match kind {
            Kind::Fli => {
                let flc = !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("fli"));
                let (bytes, n) = xd_art_fmt::fli::write(&self.sprite, flc)?;
                write(path, &bytes)?;
                notes = n
                    .into_iter()
                    .map(|(t, args)| {
                        let args: Vec<&dyn std::fmt::Display> =
                            args.iter().map(|a| a as &dyn std::fmt::Display).collect();
                        xd_art_text::fill(xd_art_text::tr(t), &args)
                    })
                    .collect();
            }
            Kind::Xda | Kind::Gif => write(
                path,
                &xd_art_fmt::formats::options::document(kind, path, &self.sprite, 0, &o)?,
            )?,
            _ if numbered => {
                let n = self.sprite.frame_count();
                let stem = path
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                let ext = kind.extensions()[0];
                for f in 0..n {
                    let name = xd_art_fmt::png::numbered(&stem, f, n);
                    let name = format!("{}.{ext}", name.trim_end_matches(".png"));
                    write(&path.with_file_name(name), &encode(f)?)?;
                }
            }
            _ => write(path, &encode(self.frame)?)?,
        }
        Ok(notes)
    }

    /// The selection outline as segments, worked out again only when the selection
    /// changed.
    pub fn outline(&mut self) -> &[Segment] {
        let Some(m) = self.sprite.selection() else {
            self.outline = None;
            return &[];
        };
        let v = self.sprite.selection_version();
        if self.outline.as_ref().is_none_or(|(old, _)| *old != v) {
            self.outline = Some((v, xd_art_paint::select::edges(m)));
        }
        self.outline.as_ref().map_or(&[], |o| o.1.as_slice())
    }

    /// How many pixels use each palette color, over every cel; linked cels count once.
    /// Counted again only after the history moved.
    pub fn usage(&self) -> std::rc::Rc<Vec<u64>> {
        let v = self.sprite.history().version();
        if let Some((at, u)) = &*self.usage.borrow()
            && *at == v
        {
            return u.clone();
        }
        let u = std::rc::Rc::new(usage(&self.sprite));
        *self.usage.borrow_mut() = Some((v, u.clone()));
        u
    }

    /// Recomposites after the whole sprite may have changed (undo, structure edits).
    pub fn refresh(&mut self) {
        self.frame = self.frame.min(self.sprite.frame_count().saturating_sub(1));
        if self.layer.is_none_or(|l| self.sprite.layer(l).is_none()) {
            self.layer = self.sprite.image_layers().last().copied();
        }
        self.view.set_frame(&self.sprite, self.frame);
        self.guides = self.sprite.guides().clone();
    }
}

/// Pixels per palette color. Indexed pixels count for their index; others for the
/// palette color they match exactly, if any.
#[must_use]
pub fn usage(s: &Sprite) -> Vec<u64> {
    let pal = s.palette();
    let mut by_value: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
    let images: std::collections::HashSet<_> = s.cels().map(|(_, _, c)| c.image).collect();
    for id in images {
        if let Some(img) = s.image(id) {
            for v in img.pixels() {
                *by_value.entry(v).or_default() += 1;
            }
        }
    }
    let mut out = vec![0; pal.len()];
    for (v, n) in by_value {
        let i = if s.mode() == ColorMode::Indexed {
            Some(v as usize)
        } else {
            let c = s.rgba(v);
            pal.colors().position(|p| p == c)
        };
        if let Some(slot) = i.and_then(|i| out.get_mut(i)) {
            *slot += n;
        }
    }
    out
}

/// Where a document's backup stands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Backup {
    /// The backup's name, once there is one.
    pub id: Option<u64>,
    /// The history version backed up last.
    pub version: Option<u64>,
    /// When.
    pub at: Option<std::time::Instant>,
}

/// Reads an `.xda` file. Runs off the interface thread.
pub fn load(path: &Path) -> xd_art_fmt::Result<Sprite> {
    xda::load_file(path, &Limits::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guides_being_dragged_follow_the_sprite_after_undo() {
        let mut s = Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        s.guides.list(true).push(3);
        s.sprite.set_guides(s.guides.clone());
        s.guides.list(true).push(5);
        s.sprite.set_guides(s.guides.clone());
        s.sprite.undo();
        s.refresh();
        assert_eq!(s.guides.x, [3]);
        let again = Session::new(s.sprite.clone(), 2);
        assert_eq!(
            again.guides.x,
            [3],
            "a session starts with the sprite's guides"
        );
    }

    #[test]
    fn usage_counts_pixels_per_palette_color() {
        let mut s = Session::blank(4, 2, ColorMode::Indexed, 1).unwrap();
        let l = s.layer.unwrap();
        let pal =
            xd_art_doc::palette::Palette::new([[0, 0, 0, 255], [9, 9, 9, 255], [99, 9, 9, 255]]);
        s.sprite.set_palette(pal).unwrap();
        s.sprite.begin("dots");
        let id = s
            .sprite
            .ensure_cel(l, 0, xd_art_doc::image::Rect::new(0, 0, 4, 2))
            .unwrap();
        let img = s
            .sprite
            .edit(id, xd_art_doc::image::Rect::new(0, 0, 4, 2))
            .unwrap();
        img.set(0, 0, 1);
        img.set(1, 0, 1);
        img.set(2, 0, 2);
        s.sprite.commit();
        let u = s.usage();
        assert_eq!(u[1], 2);
        assert_eq!(u[2], 1);
        // The rest of the cel holds the transparent or first index.
        assert_eq!(u.iter().sum::<u64>(), 8);
        s.sprite.undo();
        assert_ne!(s.usage()[1], 2, "counted again after the undo");
    }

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

    #[test]
    fn a_failed_save_keeps_the_session_as_it_was() {
        let mut s = Session::blank(4, 4, ColorMode::Indexed, 3).unwrap();
        s.sprite.add_frame(1);
        let dir = std::env::temp_dir().join(format!("xd-art-fail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("missing").join("a.xda");
        assert!(s.save_to(&bad).is_err());
        assert!(s.dirty(), "still unsaved");
        assert_eq!(s.path, None);
        assert_eq!(s.title(), "untitled 3");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_does_not_change_the_document() {
        let mut s = Session::blank(4, 4, ColorMode::Indexed, 2).unwrap();
        let dir = std::env::temp_dir().join(format!("xd-art-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.xda");
        s.save_to(&main).unwrap();
        s.sprite.add_frame(1);
        for name in [
            "c.xda", "c.png", "c.gif", "c.bmp", "c.tga", "c.qoi", "c.pcx", "c.ico",
        ] {
            s.save_copy(&dir.join(name), false).unwrap();
            assert!(dir.join(name).is_file(), "{name}");
        }
        s.save_copy(&dir.join("n.bmp"), true).unwrap();
        assert!(dir.join("n_000.bmp").is_file() && dir.join("n_001.bmp").is_file());
        assert!(s.dirty(), "a copy is not a save");
        assert_eq!(s.path.as_deref(), Some(main.as_path()));
        assert_eq!(load(&dir.join("c.xda")).unwrap().frame_count(), 2);
        assert!(s.save_copy(&dir.join("c.txt"), false).is_err());
        // Saving as moves the session to the new file.
        let other = dir.join("other.xda");
        s.save_to(&other).unwrap();
        assert_eq!(s.title(), "other.xda");
        assert!(!s.dirty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
