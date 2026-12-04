//! Saving and loading sprites as `.xda` files.
//!
//! The chunk layouts are in `docs/studio/format-xda.md`. Loading checks everything the
//! file claims (sizes against the limits, every reference to a layer, frame or image)
//! and builds the sprite through the document's own methods, so a file that loads is
//! a sprite that keeps its invariants. Chunks this version does not know are skipped,
//! which is what lets an older xd-art open a newer file of the same version number.
//!
//! ```
//! use xd_art_doc::color::ColorMode;
//! use xd_art_doc::sprite::Sprite;
//! use xd_art_fmt::container::Limits;
//! use xd_art_fmt::xda;
//!
//! let s = Sprite::new(16, 16, ColorMode::Indexed)?;
//! let bytes = xda::save(&s);
//! let back = xda::load(&bytes, &Limits::default())?;
//! assert_eq!(back.size(), (16, 16));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::collections::HashMap;

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Blend, LayerId};
use xd_art_doc::palette::Palette;
use xd_art_doc::reference::{Reference, Source};
use xd_art_doc::slice::Key;
use xd_art_doc::sprite::{ImageId, Sprite};
use xd_art_doc::tag::{Direction, Tag};

use crate::container::{self, Chunk, Fields, Limits, Put, Writer};
use crate::{Error, Result};

const NONE: u32 = u32::MAX;

fn mode_byte(m: ColorMode) -> u8 {
    match m {
        ColorMode::Rgba => 0,
        ColorMode::Indexed => 1,
        ColorMode::Gray => 2,
    }
}

fn mode_of(b: u8) -> Result<ColorMode> {
    match b {
        0 => Ok(ColorMode::Rgba),
        1 => Ok(ColorMode::Indexed),
        2 => Ok(ColorMode::Gray),
        _ => Err(Error::Format(format!("unknown color mode {b}"))),
    }
}

/// The sprite as an `.xda` file. Undo history and the selection are not saved.
#[must_use]
pub fn save(s: &Sprite) -> Vec<u8> {
    let mut w = Writer::default();
    let (width, height) = s.size();
    let mut info = Vec::new();
    info.put_u32(width);
    info.put_u32(height);
    info.push(mode_byte(s.mode()));
    // Added later: readers that stop after the mode skip it.
    info.extend_from_slice(&s.background());
    w.chunk(*b"INFO", &info, false);
    w.chunk(*b"PALT", &palette(s), true);
    let mut frames = Vec::new();
    frames.put_u32(s.frame_count() as u32);
    for f in s.frames() {
        frames.put_u16(f.duration);
    }
    w.chunk(*b"FRAM", &frames, true);
    for d in layers(s) {
        w.chunk(*b"LAYR", &d, false);
    }
    cels(s, &mut w);
    w.chunk(*b"TAGS", &tags(s), true);
    if let Some((a, b)) = s.loop_section() {
        let mut d = Vec::new();
        d.put_u32(a as u32);
        d.put_u32(b as u32);
        w.chunk(*b"LOOP", &d, false);
    }
    // The pivots: the sprite's (a flag, then x and y) and every frame's own.
    let own: Vec<(usize, (i32, i32))> = (0..s.frame_count())
        .filter_map(|i| s.frames()[i].pivot.map(|p| (i, p)))
        .collect();
    if s.sprite_pivot().is_some() || !own.is_empty() {
        let mut d = Vec::new();
        let (x, y) = s.sprite_pivot().unwrap_or_default();
        d.push(u8::from(s.sprite_pivot().is_some()));
        d.put_i32(x);
        d.put_i32(y);
        d.put_u32(own.len() as u32);
        for (i, (x, y)) in own {
            d.put_u32(i as u32);
            d.put_i32(x);
            d.put_i32(y);
        }
        w.chunk(*b"PIVT", &d, false);
    }
    // Added later, in its own chunk so TAGS keeps its layout: how often each tag plays.
    if s.tags().iter().any(|t| t.repeat != 0) {
        let mut d = Vec::new();
        d.put_u32(s.tags().len() as u32);
        for t in s.tags() {
            d.put_u16(t.repeat);
        }
        w.chunk(*b"TREP", &d, false);
    }
    w.chunk(*b"SLIC", &slices(s), true);
    if !s.guides().is_empty() {
        let g = s.guides();
        let mut d = Vec::new();
        for list in [&g.x, &g.y] {
            d.put_u32(list.len() as u32);
            for &v in list {
                d.put_i32(v);
            }
        }
        w.chunk(*b"GUID", &d, true);
    }
    if let Some(g) = s.grid() {
        let mut d = Vec::new();
        d.put_u32(g.cell.0);
        d.put_u32(g.cell.1);
        d.put_i32(g.offset.0);
        d.put_i32(g.offset.1);
        d.extend(g.color);
        d.push(u8::from(g.auto));
        w.chunk(*b"GRID", &d, false);
    }
    if let Some(d) = perspective(s) {
        w.chunk(*b"PRSP", &d, false);
    }
    if !s.links().is_empty() {
        w.chunk(*b"LINK", &links(s), false);
    }
    let mut meta = Vec::new();
    meta.put_u32(s.meta().len() as u32);
    for (k, v) in s.meta() {
        meta.put_str(k);
        meta.put_str(v);
    }
    w.chunk(*b"META", &meta, true);
    if !s.references().is_empty() {
        w.chunk(*b"REFS", &references(s), true);
    }
    w.chunk(*b"THMB", &thumbnail(s), true);
    // Chunks a newer version wrote go back as they came, so opening and saving a file
    // here does not lose what that version stored.
    for (kind, data) in s.kept() {
        w.chunk(*kind, data, true);
    }
    w.finish()
}

/// Largest side of the thumbnail stored in every file.
pub const THUMB: u32 = 64;

/// Frame 0 shrunk to fit [`THUMB`] (nearest, never enlarged), as RGBA.
fn thumbnail(s: &Sprite) -> Vec<u8> {
    let img = xd_art_paint::compose::frame_image(s, 0);
    let (w, h) = (img.width(), img.height());
    let k = w.max(h).div_ceil(THUMB).max(1);
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let mut d = Vec::with_capacity(8 + (tw * th * 4) as usize);
    d.put_u32(tw);
    d.put_u32(th);
    for y in 0..th {
        for x in 0..tw {
            d.extend_from_slice(&xd_art_doc::color::unpack(img.at(x * k, y * k)));
        }
    }
    d
}

/// What a file holds, read without decoding its pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Sprite width and height.
    pub size: (u32, u32),
    /// Color mode.
    pub mode: ColorMode,
    /// Number of frames.
    pub frames: usize,
    /// Number of layers and groups.
    pub layers: usize,
    /// Frame 0, at most [`THUMB`] on a side, as width, height and RGBA bytes. Files
    /// from before thumbnails were stored have none.
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
}

/// Reads the size, mode, frame and layer counts and thumbnail of an `.xda` file,
/// skipping over the pixels.
///
/// # Errors
///
/// Not an `.xda` file, a newer version, or a damaged INFO, FRAM, LAYR or THMB chunk.
pub fn summary(file: &[u8], limits: &Limits) -> Result<Summary> {
    let chunks = container::scan(file, &[*b"INFO", *b"FRAM", *b"LAYR", *b"THMB"], limits)?;
    let info = chunks
        .iter()
        .find(|c| &c.kind == b"INFO")
        .ok_or_else(|| Error::Format("no INFO chunk".into()))?;
    let mut f = Fields::new(info);
    let size = (f.u32()?, f.u32()?);
    let mode = mode_of(f.u8()?)?;
    let frames = match chunks.iter().find(|c| &c.kind == b"FRAM") {
        Some(c) => Fields::new(c).u32()? as usize,
        None => 1,
    };
    let layers = chunks.iter().filter(|c| &c.kind == b"LAYR").count();
    let thumbnail = match chunks.iter().find(|c| &c.kind == b"THMB") {
        Some(c) => {
            let mut f = Fields::new(c);
            let (w, h) = (f.u32()?, f.u32()?);
            if w > THUMB || h > THUMB {
                return Err(Error::Format("thumbnail too large".into()));
            }
            Some((w, h, f.bytes((w * h * 4) as usize)?.to_vec()))
        }
        None => None,
    };
    Ok(Summary {
        size,
        mode,
        frames,
        layers,
        thumbnail,
    })
}

/// [`summary`] of a file on disk.
///
/// # Errors
///
/// See [`summary`]; also when the file cannot be read.
pub fn summary_file(path: &std::path::Path, limits: &Limits) -> Result<Summary> {
    summary(&std::fs::read(path)?, limits)
}

fn references(s: &Sprite) -> Vec<u8> {
    let mut d = Vec::new();
    d.put_u32(s.references().len() as u32);
    for r in s.references() {
        d.put_str(&r.name);
        match &r.source {
            Source::Linked(path) => {
                d.push(0);
                d.put_str(path);
            }
            Source::Embedded(img) => {
                d.push(1);
                d.put_u32(img.width());
                d.put_u32(img.height());
                d.extend_from_slice(img.bytes());
            }
        }
        d.put_i32(r.x);
        d.put_i32(r.y);
        d.put_u16(r.scale);
        d.extend_from_slice(&[r.opacity, u8::from(r.visible), u8::from(r.locked)]);
    }
    d
}

/// The perspective guides' chunk, when there are any: the mode (0 one point, 1 two,
/// 2 horizon), flags (bit 0 shown, bit 1 snapping), then the points and the horizon as
/// `f32` bits: a.x, a.y, b.x, b.y, horizon.
fn perspective(s: &Sprite) -> Option<Vec<u8>> {
    use xd_art_doc::perspective::Mode;
    let p = s.perspective()?;
    let mut d = vec![
        match p.mode {
            Mode::One => 0,
            Mode::Two => 1,
            Mode::Horizon => 2,
        },
        u8::from(p.shown) | u8::from(p.snap) << 1,
    ];
    for v in [p.a.0, p.a.1, p.b.0, p.b.1, p.horizon] {
        d.put_u32(v.to_bits());
    }
    Some(d)
}

/// The links of derived layers: a count, then for each the derived layer and its source
/// (`u32` ids as in `LAYR`), the color (4 bytes RGBA), the width `u8` and whether
/// diagonals count `u8`.
fn links(s: &Sprite) -> Vec<u8> {
    let mut d = Vec::new();
    d.put_u32(s.links().len() as u32);
    for l in s.links() {
        d.put_u32(l.layer.0);
        d.put_u32(l.source.0);
        d.extend(l.color);
        d.push(l.width);
        d.push(u8::from(l.eight));
    }
    d
}

fn read_references(s: &mut Sprite, f: &mut Fields, c: &Chunk, limits: &Limits) -> Result<()> {
    for _ in 0..count(f, c, 18)? {
        let name = f.str()?;
        let source = match f.u8()? {
            0 => Source::Linked(f.str()?),
            1 => {
                let (w, h) = (f.u32()?, f.u32()?);
                if w > limits.side || h > limits.side {
                    return Err(Error::TooLarge);
                }
                let len = (w as usize) * (h as usize) * 4;
                let img = Image::from_bytes(w, h, ColorMode::Rgba, f.bytes(len)?.to_vec())?;
                Source::Embedded(std::sync::Arc::new(img))
            }
            k => return Err(Error::Format(format!("reference kind {k}"))),
        };
        let (x, y, scale) = (f.i32()?, f.i32()?, f.u16()?);
        let (opacity, visible, locked) = (f.u8()?, f.u8()? != 0, f.u8()? != 0);
        s.add_reference(Reference {
            name,
            source,
            x,
            y,
            scale,
            opacity,
            visible,
            locked,
        })?;
    }
    Ok(())
}

fn palette(s: &Sprite) -> Vec<u8> {
    let p = s.palette();
    let mut d = Vec::new();
    match p.transparent() {
        Some(t) => d.extend_from_slice(&[1, t]),
        None => d.extend_from_slice(&[0, 0]),
    }
    d.put_u16(p.len() as u16);
    for e in p.entries() {
        d.extend_from_slice(&e.rgba);
        d.put_str(e.name.as_deref().unwrap_or(""));
    }
    d
}

/// One payload per layer, parents before children and children in drawing order: the
/// reader adds each layer on top of its parent's list.
fn layers(s: &Sprite) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut stack: Vec<Option<LayerId>> = vec![None];
    while let Some(parent) = stack.pop() {
        for &id in s.children(parent) {
            let Some(l) = s.layer(id) else { continue };
            if l.is_group() {
                stack.push(Some(id));
            }
            let mut d = Vec::new();
            d.put_u32(id.0);
            d.put_u32(l.parent.map_or(NONE, |p| p.0));
            d.push(u8::from(l.is_group()));
            d.push(
                u8::from(l.visible)
                    | u8::from(l.locked) << 1
                    | u8::from(l.background) << 2
                    | u8::from(l.pass_through) << 3,
            );
            d.push(l.opacity);
            d.put_str(l.blend.name());
            d.put_str(&l.name);
            out.push(d);
        }
    }
    out
}

/// An `IMAG` chunk for every image, once, then the `CELS` chunk.
fn cels(s: &Sprite, w: &mut Writer) {
    let mut seen = std::collections::HashSet::new();
    let mut d = Vec::new();
    let all: Vec<_> = s.cels().collect();
    d.put_u32(all.len() as u32);
    for (layer, frame, cel) in all {
        if seen.insert(cel.image)
            && let Some(img) = s.image(cel.image)
        {
            let mut i = Vec::with_capacity(img.bytes().len() + 13);
            i.put_u32(cel.image.0);
            i.put_u32(img.width());
            i.put_u32(img.height());
            i.push(mode_byte(img.mode()));
            i.extend_from_slice(img.bytes());
            w.chunk(*b"IMAG", &i, true);
        }
        d.put_u32(layer.0);
        d.put_u32(frame as u32);
        d.put_u32(cel.image.0);
        d.put_i32(cel.x);
        d.put_i32(cel.y);
        d.push(cel.opacity);
    }
    w.chunk(*b"CELS", &d, true);
}

fn tags(s: &Sprite) -> Vec<u8> {
    let mut d = Vec::new();
    d.put_u32(s.tags().len() as u32);
    for t in s.tags() {
        d.put_str(&t.name);
        d.put_u32(t.from as u32);
        d.put_u32(t.to as u32);
        d.extend_from_slice(&t.color);
        d.put_str(t.direction.name());
    }
    d
}

fn slices(s: &Sprite) -> Vec<u8> {
    let mut d = Vec::new();
    d.put_u32(s.slices().len() as u32);
    for sl in s.slices() {
        d.put_str(&sl.name);
        d.extend_from_slice(&sl.color);
        d.put_u32(sl.keys.len() as u32);
        for k in &sl.keys {
            d.put_u32(k.frame as u32);
            put_rect(&mut d, k.bounds);
            if let Some(c) = k.center {
                d.push(1);
                put_rect(&mut d, c);
            } else {
                d.push(0);
            }
            if let Some((x, y)) = k.pivot {
                d.push(1);
                d.put_i32(x);
                d.put_i32(y);
            } else {
                d.push(0);
            }
        }
    }
    d
}

fn put_rect(d: &mut Vec<u8>, r: Rect) {
    d.put_i32(r.x);
    d.put_i32(r.y);
    d.put_u32(r.w);
    d.put_u32(r.h);
}

fn rect(f: &mut Fields) -> Result<Rect> {
    Ok(Rect::new(f.i32()?, f.i32()?, f.u32()?, f.u32()?))
}

/// A count that cannot claim more entries than the payload has bytes for.
fn count(f: &mut Fields, chunk: &Chunk, entry: usize) -> Result<usize> {
    let n = f.u32()? as usize;
    if n.saturating_mul(entry) > chunk.data.len() {
        return Err(Error::Format(format!(
            "chunk {} claims too many entries",
            container::name(chunk.kind)
        )));
    }
    Ok(n)
}

/// Reads a sprite from an `.xda` file.
///
/// # Errors
///
/// Not an `.xda` file, a newer version, damaged data, references to things that do
/// not exist, or more than `limits` allow.
pub fn load(file: &[u8], limits: &Limits) -> Result<Sprite> {
    let (_, chunks) = container::read(file, limits)?;
    let info = chunks
        .iter()
        .find(|c| &c.kind == b"INFO")
        .ok_or_else(|| Error::Format("no INFO chunk".into()))?;
    let mut f = Fields::new(info);
    let (width, height, mode) = (f.u32()?, f.u32()?, mode_of(f.u8()?)?);
    // Files from before the background color have none: white.
    let paper = f.bytes(4).map(|b| [b[0], b[1], b[2], b[3]]).ok();
    if width > limits.side || height > limits.side {
        return Err(Error::TooLarge);
    }
    let mut s = Sprite::bare(width, height, mode, limits.side)?;
    s.begin("load");
    if let Some(c) = paper {
        s.set_background(c);
    }
    let mut reader = Reader::default();
    let result = reader.read(&mut s, &chunks, limits).and_then(|()| {
        // Marked last, once every layer is in place under it.
        match reader.background {
            Some(l) => s
                .set_background_layer(Some(l))
                .map_err(|_| Error::Format("the background layer is not at the bottom".into())),
            None => Ok(()),
        }
    });
    s.commit();
    s.clear_history();
    result?;
    Ok(s)
}

/// What loading has seen so far: file ids of layers and images, and the ids they got.
#[derive(Default)]
struct Reader {
    layers: HashMap<u32, LayerId>,
    images: HashMap<u32, Image>,
    placed: HashMap<u32, ImageId>,
    background: Option<LayerId>,
}

impl Reader {
    fn read(&mut self, s: &mut Sprite, chunks: &[Chunk], limits: &Limits) -> Result<()> {
        // Chunks that point at others are read after them, whatever order the file has
        // them in: frames before tags, layers and images before cels. The sort is
        // stable, so unknown chunks keep their order.
        let rank = |k: &[u8; 4]| match k {
            b"INFO" | b"PALT" | b"FRAM" => 0,
            b"LAYR" | b"IMAG" => 1,
            b"CELS" => 2,
            b"TREP" | b"LOOP" | b"PIVT" | b"LINK" => 4,
            _ => 3,
        };
        let mut chunks: Vec<&Chunk> = chunks.iter().collect();
        chunks.sort_by_key(|c| rank(&c.kind));
        for c in chunks {
            let mut f = Fields::new(c);
            match &c.kind {
                b"PALT" => read_palette(s, &mut f)?,
                b"FRAM" => read_frames(s, &mut f, c)?,
                b"LAYR" => self.layer(s, &mut f)?,
                b"IMAG" => self.image(&mut f, limits)?,
                b"CELS" => self.cels(s, &mut f, c)?,
                b"TAGS" => read_tags(s, &mut f, c)?,
                b"LOOP" => {
                    let (a, b) = (f.u32()? as usize, f.u32()? as usize);
                    s.set_loop_section(Some((a, b)))?;
                }
                b"PIVT" => {
                    let has = f.u8()? != 0;
                    let (x, y) = (f.i32()?, f.i32()?);
                    if has {
                        s.set_pivot(Some((x, y)));
                    }
                    for _ in 0..count(&mut f, c, 12)? {
                        let (i, x, y) = (f.u32()? as usize, f.i32()?, f.i32()?);
                        s.set_frame_pivot(i, Some((x, y)))?;
                    }
                }
                b"TREP" => {
                    for i in 0..count(&mut f, c, 2)? {
                        let r = f.u16()?;
                        if let Some(mut t) = s.tags().get(i).cloned() {
                            t.repeat = r;
                            s.set_tag(i, t)?;
                        }
                    }
                }
                b"SLIC" => read_slices(s, &mut f, c)?,
                b"GUID" => {
                    let mut g = xd_art_doc::guide::Guides::default();
                    for list in [&mut g.x, &mut g.y] {
                        for _ in 0..count(&mut f, c, 4)? {
                            list.push(f.i32()?);
                        }
                    }
                    s.set_guides(g);
                }
                b"GRID" => {
                    let cell = (f.u32()?, f.u32()?);
                    let offset = (f.i32()?, f.i32()?);
                    let color = [f.u8()?, f.u8()?, f.u8()?, f.u8()?];
                    let auto = f.u8()? != 0;
                    s.set_grid(Some(xd_art_doc::guide::Grid {
                        cell,
                        offset,
                        color,
                        auto,
                    }));
                }
                b"LINK" => self.links(s, &mut f, c)?,
                b"PRSP" => {
                    use xd_art_doc::perspective::{Mode, Perspective};
                    let mode = match f.u8()? {
                        0 => Mode::One,
                        1 => Mode::Two,
                        _ => Mode::Horizon,
                    };
                    let flags = f.u8()?;
                    let mut v = [0f32; 5];
                    for x in &mut v {
                        *x = f32::from_bits(f.u32()?);
                    }
                    if v.iter().all(|x| x.is_finite()) {
                        s.set_perspective(Some(Perspective {
                            mode,
                            a: (v[0], v[1]),
                            b: (v[2], v[3]),
                            horizon: v[4],
                            shown: flags & 1 != 0,
                            snap: flags & 2 != 0,
                        }));
                    }
                }
                b"REFS" => read_references(s, &mut f, c, limits)?,
                b"META" => {
                    for _ in 0..count(&mut f, c, 4)? {
                        let (k, v) = (f.str()?, f.str()?);
                        s.set_meta(&k, &v);
                    }
                }
                // INFO was read first; the thumbnail is only for previews.
                b"INFO" | b"THMB" => {}
                // From a newer writer: kept to be written back unchanged.
                _ => s.keep(c.kind, c.data.clone()),
            }
        }
        Ok(())
    }

    fn layer(&mut self, s: &mut Sprite, f: &mut Fields) -> Result<()> {
        let (id, parent) = (f.u32()?, f.u32()?);
        let (kind, flags, opacity) = (f.u8()?, f.u8()?, f.u8()?);
        let blend = Blend::from_name(&f.str()?).unwrap_or_default();
        let name = f.str()?;
        let parent = match parent {
            NONE => None,
            p => Some(
                *self
                    .layers
                    .get(&p)
                    .ok_or_else(|| Error::Format(format!("layer {id} has no parent {p}")))?,
            ),
        };
        let at = s.children(parent).len();
        let new = if kind == 1 {
            s.add_group(&name, parent, at)?
        } else {
            s.add_layer(&name, parent, at)?
        };
        s.set_layer(
            new,
            Some(flags & 1 != 0),
            Some(flags & 2 != 0),
            Some(opacity),
            Some(blend),
        )?;
        if flags & 4 != 0 {
            self.background = Some(new);
        }
        if flags & 8 != 0 && kind == 1 {
            s.set_pass_through(new, true)?;
        }
        if self.layers.insert(id, new).is_some() {
            return Err(Error::Format(format!("layer {id} twice")));
        }
        Ok(())
    }

    fn links(&self, s: &mut Sprite, f: &mut Fields, c: &Chunk) -> Result<()> {
        let mut links = Vec::new();
        for _ in 0..count(f, c, 14)? {
            let (layer, source) = (f.u32()?, f.u32()?);
            let color = [f.u8()?, f.u8()?, f.u8()?, f.u8()?];
            let (width, eight) = (f.u8()?, f.u8()? != 0);
            if let (Some(&layer), Some(&source)) =
                (self.layers.get(&layer), self.layers.get(&source))
            {
                links.push(xd_art_doc::derived::Link {
                    layer,
                    source,
                    color,
                    width: width.clamp(1, 8),
                    eight,
                });
            }
        }
        s.set_links(links);
        Ok(())
    }

    fn image(&mut self, f: &mut Fields, limits: &Limits) -> Result<()> {
        let (id, width, height, mode) = (f.u32()?, f.u32()?, f.u32()?, mode_of(f.u8()?)?);
        if width > limits.side || height > limits.side {
            return Err(Error::TooLarge);
        }
        let len = (width as usize) * (height as usize) * mode.bytes();
        let img = Image::from_bytes(width, height, mode, f.bytes(len)?.to_vec())?;
        self.images.insert(id, img);
        Ok(())
    }

    fn cels(&mut self, s: &mut Sprite, f: &mut Fields, c: &Chunk) -> Result<()> {
        for _ in 0..count(f, c, 21)? {
            let (l, frame, img) = (f.u32()?, f.u32()? as usize, f.u32()?);
            let at = (f.i32()?, f.i32()?);
            let opacity = f.u8()?;
            let layer = *self
                .layers
                .get(&l)
                .ok_or_else(|| Error::Format(format!("cel on missing layer {l}")))?;
            if let Some(&id) = self.placed.get(&img) {
                s.put_linked(layer, frame, id, at, opacity)?;
            } else {
                let image = self
                    .images
                    .remove(&img)
                    .ok_or_else(|| Error::Format(format!("cel uses missing image {img}")))?;
                let id = s.put_cel(layer, frame, image, at, opacity)?;
                self.placed.insert(img, id);
            }
        }
        Ok(())
    }
}

fn read_palette(s: &mut Sprite, f: &mut Fields) -> Result<()> {
    let (has, t) = (f.u8()?, f.u8()?);
    let n = usize::from(f.u16()?);
    let mut colors = Vec::with_capacity(n.min(256));
    let mut names = Vec::new();
    for _ in 0..n {
        let b = f.bytes(4)?;
        colors.push([b[0], b[1], b[2], b[3]]);
        names.push(f.str()?);
    }
    let mut p = Palette::new(colors);
    p.set_transparent((has == 1).then_some(t));
    for (i, name) in names.iter().enumerate() {
        p.rename(i, name);
    }
    s.set_palette(p)?;
    Ok(())
}

fn read_frames(s: &mut Sprite, f: &mut Fields, c: &Chunk) -> Result<()> {
    let n = count(f, c, 2)?;
    if n == 0 {
        return Err(Error::Format("no frames".into()));
    }
    for i in 0..n {
        let d = f.u16()?;
        if i > 0 {
            s.add_frame(i);
        }
        s.set_duration(i..=i, d)?;
    }
    Ok(())
}

fn read_tags(s: &mut Sprite, f: &mut Fields, c: &Chunk) -> Result<()> {
    for _ in 0..count(f, c, 15)? {
        let name = f.str()?;
        let (from, to) = (f.u32()? as usize, f.u32()? as usize);
        let col = f.bytes(3)?;
        let direction = Direction::from_name(&f.str()?).unwrap_or_default();
        s.add_tag(Tag {
            name,
            from,
            to,
            color: [col[0], col[1], col[2]],
            direction,
            repeat: 0,
        })?;
    }
    Ok(())
}

fn read_slices(s: &mut Sprite, f: &mut Fields, c: &Chunk) -> Result<()> {
    for _ in 0..count(f, c, 9)? {
        let name = f.str()?;
        let col = f.bytes(3)?;
        let mut index = None;
        for _ in 0..count(f, c, 22)? {
            let frame = f.u32()? as usize;
            let bounds = rect(f)?;
            let center = if f.u8()? == 1 { Some(rect(f)?) } else { None };
            let pivot = if f.u8()? == 1 {
                Some((f.i32()?, f.i32()?))
            } else {
                None
            };
            let key = Key {
                frame,
                bounds,
                center,
                pivot,
            };
            match index {
                None => index = Some(s.add_slice(&name, [col[0], col[1], col[2]], key)?),
                Some(i) => s.set_slice_key(i, key)?,
            }
        }
    }
    Ok(())
}

/// Saves `s` to `path`, writing a temporary file next to it first and renaming it into
/// place, so a crash or a full disk never leaves a half written `.xda` where a good
/// one was.
///
/// # Errors
///
/// The file cannot be written.
pub fn save_file(s: &Sprite, path: &std::path::Path) -> Result<()> {
    crate::file::write(path, &save(s))?;
    Ok(())
}

/// Loads an `.xda` file from `path`.
///
/// # Errors
///
/// See [`load`]; also when the file cannot be read or is larger than the limit.
pub fn load_file(path: &std::path::Path, limits: &Limits) -> Result<Sprite> {
    let len = std::fs::metadata(path)?.len();
    if len > limits.bytes as u64 {
        return Err(Error::TooLarge);
    }
    load(&std::fs::read(path)?, limits)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fmt::Write;
    use xd_art_doc::color::pack;

    /// A sprite with a bit of everything: groups, linked cels, tags, slices, names.
    pub fn busy() -> Sprite {
        let mut s = Sprite::new(12, 9, ColorMode::Indexed).unwrap();
        let mut p = Palette::new([
            [0, 0, 0, 0],
            [20, 30, 40, 255],
            [200, 100, 50, 255],
            [9, 9, 9, 128],
        ]);
        p.set_transparent(Some(0));
        p.rename(2, "skin");
        s.set_palette(p).unwrap();
        let base = s.image_layers()[0];
        let g = s.add_group("body", None, 1).unwrap();
        let arm = s.add_layer("arm", Some(g), 0).unwrap();
        s.set_layer(g, Some(false), Some(true), Some(90), Some(Blend::Overlay))
            .unwrap();
        s.add_frame(1);
        s.add_frame(2);
        s.set_duration(1..=1, 250).unwrap();
        for (l, f, r, v) in [
            (base, 0, Rect::new(0, 0, 4, 3), 1),
            (arm, 1, Rect::new(5, 5, 3, 2), 2),
            (arm, 2, Rect::new(11, 8, 1, 1), 3),
        ] {
            s.begin("draw");
            let id = s.ensure_cel(l, f, r).unwrap();
            let c = *s.cel(l, f).unwrap();
            s.edit(id, r.shift(-c.x, -c.y)).unwrap().fill(v);
            s.commit();
        }
        s.link_cel(base, 0, 2).unwrap();
        s.set_cel_opacity(arm, 1, 77);
        s.add_tag(Tag {
            name: "walk".into(),
            from: 0,
            to: 2,
            color: [1, 2, 3],
            direction: Direction::PingPong,
            repeat: 0,
        })
        .unwrap();
        let key = Key {
            frame: 0,
            bounds: Rect::new(1, 1, 6, 5),
            center: Some(Rect::new(1, 1, 4, 3)),
            pivot: Some((3, 5)),
        };
        let i = s.add_slice("hit", [9, 8, 7], key).unwrap();
        s.set_slice_key(
            i,
            Key {
                frame: 2,
                pivot: None,
                ..key
            },
        )
        .unwrap();
        s.set_meta("author", "me");
        s
    }

    /// Everything about a sprite, by value.
    pub fn snapshot(s: &Sprite) -> String {
        let mut out = format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}\n",
            s.size(),
            s.mode(),
            s.palette(),
            s.frames(),
            s.tags(),
            s.slices(),
            s.meta()
        );
        for (id, depth) in s.tree() {
            let l = s.layer(id).unwrap();
            writeln!(
                out,
                "{depth} {} {:?} {} {} {} {:?}",
                l.name,
                l.is_group(),
                l.visible,
                l.locked,
                l.opacity,
                l.blend
            )
            .unwrap();
            for f in 0..s.frame_count() {
                if let (Some(c), Some(img)) = (s.cel(id, f), s.cel_image(id, f)) {
                    let linked = s.is_linked(c.image);
                    writeln!(
                        out,
                        "  {f} {} {} {} {linked} {:?}",
                        c.x,
                        c.y,
                        c.opacity,
                        img.pixels().collect::<Vec<_>>()
                    )
                    .unwrap();
                }
            }
        }
        out
    }

    #[test]
    fn everything_survives_a_round_trip() {
        let s = busy();
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(snapshot(&back), snapshot(&s));
        assert_eq!(back.history().done().count(), 0);
    }

    #[test]
    fn rgba_and_gray_round_trip() {
        for mode in [ColorMode::Rgba, ColorMode::Gray] {
            let mut s = Sprite::new(3, 2, mode).unwrap();
            let l = s.image_layers()[0];
            s.begin("x");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, 3, 2)).unwrap();
            s.edit(id, Rect::new(0, 0, 3, 2)).unwrap().fill(
                pack([1, 2, 3, 4])
                    & if mode == ColorMode::Gray {
                        0xffff
                    } else {
                        u32::MAX
                    },
            );
            s.commit();
            let back = load(&save(&s), &Limits::default()).unwrap();
            assert_eq!(snapshot(&back), snapshot(&s));
        }
    }

    #[test]
    fn references_round_trip_linked_and_embedded() {
        let mut s = busy();
        let mut img = Image::new(3, 2, ColorMode::Rgba).unwrap();
        img.fill(pack([9, 8, 7, 200]));
        let mut a = Reference::new("photo", Source::Embedded(std::sync::Arc::new(img)));
        a.x = -4;
        a.scale = 250;
        a.locked = true;
        s.add_reference(a).unwrap();
        s.add_reference(Reference::new(
            "sketch",
            Source::Linked("C:/refs/é.png".into()),
        ))
        .unwrap();
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.references(), s.references());
        assert_eq!(snapshot(&back), snapshot(&s));
        // A file without references has no REFS chunk at all.
        assert!(!save(&busy()).windows(4).any(|w| w == b"REFS"));
    }

    #[test]
    fn the_background_layer_and_color_are_kept() {
        let mut s = busy();
        let bottom = s.children(None)[0];
        if s.layer(bottom).is_some_and(|l| !l.is_group()) {
            s.set_background_layer(Some(bottom)).unwrap();
        }
        s.set_background([9, 8, 7, 255]);
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.background(), [9, 8, 7, 255]);
        assert_eq!(
            back.background_layer().is_some(),
            s.background_layer().is_some()
        );
        // A file without the color reads as white.
        let full = container::read(&save(&s), &Limits::default()).unwrap().1;
        let mut w = Writer::default();
        for c in &full {
            let data = if &c.kind == b"INFO" {
                c.data[..9].to_vec()
            } else {
                c.data.clone()
            };
            w.chunk(c.kind, &data, false);
        }
        assert_eq!(
            load(&w.finish(), &Limits::default()).unwrap().background(),
            [255; 4]
        );
    }

    #[test]
    fn the_loop_section_is_kept() {
        let mut s = busy();
        s.set_loop_section(Some((0, 1))).unwrap();
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.loop_section(), Some((0, 1)));
    }

    #[test]
    fn pivots_are_kept() {
        let mut s = busy();
        let plain = save(&s);
        assert!(
            !plain.windows(4).any(|w| w == b"PIVT"),
            "no chunk without pivots"
        );
        s.set_pivot(Some((3, -2)));
        s.set_frame_pivot(1, Some((1, 9))).unwrap();
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.sprite_pivot(), Some((3, -2)));
        assert_eq!(
            (back.pivot(0), back.pivot(1)),
            (Some((3, -2)), Some((1, 9)))
        );
        // A frame pivot alone, without the sprite's.
        s.set_pivot(None);
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!((back.pivot(0), back.pivot(1)), (None, Some((1, 9))));
    }

    #[test]
    fn guides_and_the_grid_are_kept() {
        let mut s = busy();
        let plain = save(&s);
        assert!(!plain.windows(4).any(|w| w == b"GUID" || w == b"GRID"));
        s.set_guides(xd_art_doc::guide::Guides {
            x: vec![-3, 8, 400],
            y: vec![5],
        });
        let grid = xd_art_doc::guide::Grid {
            cell: (16, 8),
            offset: (-2, 3),
            color: [10, 20, 30, 40],
            auto: false,
        };
        s.set_grid(Some(grid));
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.guides(), s.guides());
        assert_eq!(back.grid(), Some(grid));
        assert_eq!(load(&plain, &Limits::default()).unwrap().grid(), None);
    }

    #[test]
    fn derived_layer_links_are_kept() {
        let mut s = busy();
        let src = s.image_layers()[0];
        let out = s.add_layer("outline", None, 0).unwrap();
        s.set_links(vec![xd_art_doc::derived::Link {
            layer: out,
            source: src,
            color: [1, 2, 3, 4],
            width: 3,
            eight: true,
        }]);
        let back = load(&save(&s), &Limits::default()).unwrap();
        let l = back.links()[0];
        assert_eq!((l.color, l.width, l.eight), ([1, 2, 3, 4], 3, true));
        assert_eq!(
            back.layer(l.layer).map(|x| x.name.as_str()),
            Some("outline")
        );
        assert_eq!(
            back.layer(l.source).map(|x| x.name.clone()),
            s.layer(src).map(|x| x.name.clone())
        );
    }

    #[test]
    fn perspective_guides_are_kept() {
        use xd_art_doc::perspective::{Mode, Perspective};
        let mut s = busy();
        assert!(!save(&s).windows(4).any(|w| w == b"PRSP"));
        let mut p = Perspective::for_canvas(40, 30, Mode::Two);
        p.a = (-17.25, 9.5);
        p.snap = false;
        s.set_perspective(Some(p));
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.perspective(), Some(p));
    }

    #[test]
    fn tag_repeats_are_kept() {
        let mut s = busy();
        let mut t = s.tags()[0].clone();
        t.repeat = 3;
        s.set_tag(0, t).unwrap();
        let back = load(&save(&s), &Limits::default()).unwrap();
        assert_eq!(back.tags()[0].repeat, 3);
        // Without repeats there is no chunk at all.
        let plain = busy();
        assert!(!save(&plain).windows(4).any(|w| w == b"TREP"));
    }

    #[test]
    fn summary_reads_without_the_pixels() {
        let s = busy();
        let bytes = save(&s);
        let sum = summary(&bytes, &Limits::default()).unwrap();
        assert_eq!(sum.size, s.size());
        assert_eq!(sum.frames, s.frame_count());
        assert_eq!(sum.mode, s.mode());
        let (w, h, px) = sum.thumbnail.unwrap();
        assert_eq!((w, h), s.size(), "small sprites are not enlarged");
        assert_eq!(px.len(), (w * h * 4) as usize);
        let big = Sprite::new(300, 100, ColorMode::Rgba).unwrap();
        let (w, h, _) = summary(&save(&big), &Limits::default())
            .unwrap()
            .thumbnail
            .unwrap();
        assert!(w <= THUMB && h <= THUMB && w > h);
        for n in 0..bytes.len() {
            let _ = summary(&bytes[..n], &Limits::default());
        }
    }

    /// Files from earlier builds had no META, SLIC, TAGS, REFS or THMB chunk, or had
    /// them in another order. They must still open the same.
    #[test]
    fn older_layouts_still_open() {
        let s = busy();
        let full = container::read(&save(&s), &Limits::default()).unwrap().1;
        let keep = |kinds: &[&[u8; 4]], reorder: bool| {
            let mut w = Writer::default();
            let mut picked: Vec<&Chunk> =
                full.iter().filter(|c| kinds.contains(&&c.kind)).collect();
            if reorder {
                // TAGS and SLIC before the layers, as an earlier writer might put them.
                picked.sort_by_key(|c| !matches!(&c.kind, b"INFO" | b"TAGS" | b"SLIC"));
            }
            for c in picked {
                w.chunk(c.kind, &c.data, true);
            }
            w.finish()
        };
        let base: [&[u8; 4]; 6] = [b"INFO", b"PALT", b"FRAM", b"LAYR", b"IMAG", b"CELS"];
        let old = load(&keep(&base, false), &Limits::default()).unwrap();
        assert_eq!(old.frame_count(), s.frame_count());
        for f in 0..s.frame_count() {
            assert_eq!(
                xd_art_paint::compose::frame_image(&old, f).bytes(),
                xd_art_paint::compose::frame_image(&s, f).bytes()
            );
        }
        assert!(
            summary(&keep(&base, false), &Limits::default())
                .unwrap()
                .thumbnail
                .is_none()
        );
        let mut all = base.to_vec();
        all.extend([b"TAGS", b"SLIC", b"META"]);
        let reordered = load(&keep(&all, true), &Limits::default()).unwrap();
        assert_eq!(snapshot(&reordered), snapshot(&s));
    }

    #[test]
    fn unknown_chunks_survive_a_save() {
        let s = busy();
        let mut bytes = save(&s);
        // Put an extra chunk right before END.
        let end = bytes.len() - 13;
        let mut w = Writer::default();
        w.chunk(*b"NEW!", b"from the future", false);
        let extra = w.finish();
        let chunk = &extra[12..extra.len() - 13];
        bytes.splice(end..end, chunk.iter().copied());
        let back = load(&bytes, &Limits::default()).unwrap();
        assert_eq!(snapshot(&back), snapshot(&s));
        assert_eq!(back.kept(), &[(*b"NEW!", b"from the future".to_vec())]);
        let again = load(&save(&back), &Limits::default()).unwrap();
        assert_eq!(again.kept(), back.kept(), "saved back and read again");
    }

    #[test]
    fn bad_references_are_errors() {
        let mut w = Writer::default();
        let mut info = Vec::new();
        info.put_u32(4);
        info.put_u32(4);
        info.push(0);
        w.chunk(*b"INFO", &info, false);
        let mut cels = Vec::new();
        cels.put_u32(1);
        cels.put_u32(7);
        cels.put_u32(0);
        cels.put_u32(0);
        cels.put_i32(0);
        cels.put_i32(0);
        cels.push(255);
        w.chunk(*b"CELS", &cels, false);
        assert!(load(&w.finish(), &Limits::default()).is_err());
        let mut big = Writer::default();
        let mut info = Vec::new();
        info.put_u32(9000);
        info.put_u32(4);
        info.push(0);
        big.chunk(*b"INFO", &info, false);
        assert!(matches!(
            load(&big.finish(), &Limits::default()),
            Err(Error::TooLarge)
        ));
    }

    #[test]
    fn files_on_disk() {
        let dir = std::env::temp_dir().join(format!("xd-art-fmt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("busy.xda");
        let s = busy();
        save_file(&s, &path).unwrap();
        assert!(!path.with_extension("xda.part").exists());
        assert_eq!(
            snapshot(&load_file(&path, &Limits::default()).unwrap()),
            snapshot(&s)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
