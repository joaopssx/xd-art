//! Sprite sheets: every frame in one PNG, with a JSON file saying where each one is.
//!
//! Layouts are a row, a column, a grid with a set number of columns, or packed: each
//! frame trimmed to what is drawn in it and placed on shelves, tallest first, in a
//! roughly square sheet, or with the maximal rectangles method of [`crate::pack`],
//! which wastes less and can turn frames a quarter. A trimmed frame records how far it
//! was trimmed (`offset`), so a game can put it back where it was in the sprite.
//!
//! With `merge`, frames whose pixels are the same are stored once and every one of them
//! points at that place.
//!
//! The JSON is written by hand here (a few fixed fields, no dependency); its layout is
//! described in `docs/studio/format-xda.md` next to the `.xda` format.

use std::fmt::Write;

use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;
use xd_art_paint::compose;

use crate::container::Limits;
use crate::png;
use crate::{Error, Result};

/// How frames are arranged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layout {
    /// One row.
    #[default]
    Horizontal,
    /// One column.
    Vertical,
    /// Rows of this many frames.
    Grid(u32),
    /// This many rows, as many columns as needed.
    Rows(u32),
    /// A grid with the number of columns that makes the sheet closest to square.
    Square,
    /// Trimmed frames packed on shelves.
    Packed,
    /// Trimmed frames packed with maximal rectangles.
    MaxRects,
}

impl Layout {
    /// Whether frames are trimmed to what is drawn.
    #[must_use]
    pub fn trims(self) -> bool {
        matches!(self, Self::Packed | Self::MaxRects)
    }
}

/// How the JSON lists the frames. Every style lists frames in frame order and tags in
/// timeline order, so the same sprite always gives the same file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum JsonStyle {
    /// `frames` is a list.
    #[default]
    Array,
    /// `frames` is an object keyed by a name per frame (`"<name> <index>"`), for
    /// engines that look frames up by name.
    Hash,
    /// Regions with their source rectangle, and animations as lists of frame numbers.
    Atlas,
}

impl JsonStyle {
    /// Every style, in the order the sheet dialog lists them.
    pub const ALL: [Self; 3] = [Self::Array, Self::Hash, Self::Atlas];

    /// The name used in settings and the dialog.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Array => "array",
            Self::Hash => "hash",
            Self::Atlas => "atlas",
        }
    }
}

/// Sheet settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    /// How the JSON lists frames.
    pub json: JsonStyle,
    /// The arrangement.
    pub layout: Layout,
    /// Pixels between frames.
    pub spacing: u32,
    /// Pixels around the whole sheet.
    pub margin: u32,
    /// Transparent pixels around each frame, inside its own box.
    pub padding: u32,
    /// Pixels around each frame that repeat its edge, so filtering or rounding when a
    /// game draws the frame does not pick up its neighbor. Between the frame and its
    /// padding.
    pub extrude: u32,
    /// Whole number scale, 0 or 1 for none.
    pub scale: u32,
    /// The frames to include, in order; empty for all of them.
    pub frames: Vec<usize>,
    /// With [`Layout::MaxRects`], frames may be turned a quarter clockwise to fit.
    pub rotate: bool,
    /// Frames with the same pixels are stored once.
    pub merge: bool,
    /// The sheet's sides are rounded up to powers of two (the frames stay where they
    /// are; the added room is transparent), for engines that want such textures.
    pub power_of_two: bool,
}

impl Sheet {
    /// The settings as one line of `key=value` pairs, for keeping in a document.
    #[must_use]
    pub fn to_text(&self) -> String {
        let layout = match self.layout {
            Layout::Horizontal => "row".to_owned(),
            Layout::Vertical => "column".to_owned(),
            Layout::Grid(c) => format!("grid:{c}"),
            Layout::Rows(r) => format!("rows:{r}"),
            Layout::Square => "square".to_owned(),
            Layout::Packed => "shelves".to_owned(),
            Layout::MaxRects => "packed".to_owned(),
        };
        format!(
            "layout={layout};spacing={};margin={};padding={};extrude={};scale={};rotate={};merge={};pow2={};json={}",
            self.spacing,
            self.margin,
            self.padding,
            self.extrude,
            self.scale.max(1),
            u8::from(self.rotate),
            u8::from(self.merge),
            u8::from(self.power_of_two),
            self.json.name(),
        )
    }

    /// Settings from [`Sheet::to_text`]. Unknown keys and bad values are skipped, so a
    /// line from a newer version still gives what this one understands.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut s = Self::default();
        for pair in text.split(';') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            let num = || v.parse::<u32>().ok().map(|n| n.min(256));
            match k {
                "layout" => {
                    let (name, arg) = v.split_once(':').unwrap_or((v, ""));
                    let arg = arg.parse::<u32>().unwrap_or(1).clamp(1, 256);
                    s.layout = match name {
                        "row" => Layout::Horizontal,
                        "column" => Layout::Vertical,
                        "grid" => Layout::Grid(arg),
                        "rows" => Layout::Rows(arg),
                        "square" => Layout::Square,
                        "shelves" => Layout::Packed,
                        "packed" => Layout::MaxRects,
                        _ => s.layout,
                    };
                }
                "spacing" => s.spacing = num().unwrap_or(s.spacing),
                "margin" => s.margin = num().unwrap_or(s.margin),
                "padding" => s.padding = num().unwrap_or(s.padding),
                "extrude" => s.extrude = num().unwrap_or(s.extrude),
                "scale" => s.scale = num().unwrap_or(s.scale).clamp(1, 16),
                "rotate" => s.rotate = v == "1",
                "merge" => s.merge = v == "1",
                "pow2" => s.power_of_two = v == "1",
                "json" => {
                    if let Some(j) = JsonStyle::ALL.into_iter().find(|j| j.name() == v) {
                        s.json = j;
                    }
                }
                _ => {}
            }
        }
        s
    }
}

/// The metadata key a document keeps its last sheet settings under.
pub const META_KEY: &str = "sheet";

/// The smallest power of two at least `n` (1 for 0).
#[must_use]
pub fn pow2(n: u32) -> u32 {
    n.max(1).next_power_of_two()
}

/// The number of columns, from 1 to `cells`, that makes a grid of `cells` boxes of
/// `cell` pixels (spacing included) closest to square; the smaller area on a tie, then
/// the wider sheet.
#[must_use]
pub fn square_columns(cells: u32, cell: (u32, u32)) -> u32 {
    let (cw, ch) = (u64::from(cell.0.max(1)), u64::from(cell.1.max(1)));
    (1..=cells.max(1))
        .min_by_key(|&c| {
            let rows = u64::from(cells.max(1).div_ceil(c));
            let (w, h) = (u64::from(c) * cw, rows * ch);
            (w.max(h), w * h, std::cmp::Reverse(c))
        })
        .unwrap_or(1)
}

/// Numbers about a sheet, before it is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    /// Sheet size in pixels, scale included.
    pub size: (u32, u32),
    /// Frames in the sheet.
    pub frames: usize,
    /// Frames stored, after merging the same ones.
    pub stored: usize,
    /// Of the sheet's area, the part covered by stored frames, in percent.
    pub used: u32,
}

/// A sheet laid out but not yet encoded: enough to draw a preview and the stats.
#[derive(Clone, Debug)]
pub struct Plan {
    placed: Vec<Placed>,
    images: Vec<Image>,
    size: (u32, u32),
    extrude: u32,
    /// Its numbers.
    pub stats: Stats,
}

/// A finished sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// The PNG.
    pub png: Vec<u8>,
    /// The JSON description.
    pub json: String,
}

/// Where one frame went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    frame: usize,
    at: (u32, u32),
    /// The part of the frame kept, in sprite pixels.
    part: Rect,
    /// Stored turned a quarter clockwise.
    rotated: bool,
    /// Stored at the place of an earlier frame with the same pixels.
    merged: bool,
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Lays out frames of `s` per `sheet` without encoding anything.
///
/// # Errors
///
/// A frame index past the end.
pub fn plan(s: &Sprite, sheet: &Sheet) -> Result<Plan> {
    let frames: Vec<usize> = if sheet.frames.is_empty() {
        (0..s.frame_count()).collect()
    } else {
        sheet.frames.clone()
    };
    if frames.iter().any(|&f| f >= s.frame_count()) {
        return Err(Error::Format("sheet frame out of range".into()));
    }
    let images: Vec<Image> = frames.iter().map(|&f| compose::frame_image(s, f)).collect();
    let (w, h) = s.size();
    let full = Rect::new(0, 0, w, h);
    let parts: Vec<Rect> = images
        .iter()
        .map(|img| {
            if sheet.layout.trims() {
                img.content(0).unwrap_or(Rect::new(0, 0, 1, 1))
            } else {
                full
            }
        })
        .collect();
    // The first frame with the same kept pixels as frame i, if merging.
    let same: Vec<Option<usize>> = (0..frames.len())
        .map(|i| {
            if !sheet.merge {
                return None;
            }
            (0..i).find(|&j| {
                parts[j].w == parts[i].w
                    && parts[j].h == parts[i].h
                    && images[j].crop(parts[j]).ok() == images[i].crop(parts[i]).ok()
            })
        })
        .collect();
    // Each frame takes its box: the kept part, then extrusion, then padding.
    let grow = sheet.padding.saturating_add(sheet.extrude).min(256);
    let boxes: Vec<Rect> = parts
        .iter()
        .map(|r| Rect::new(r.x, r.y, r.w + 2 * grow, r.h + 2 * grow))
        .collect();
    let (mut placed, size) = arrange(&frames, &boxes, &same, sheet);
    let size = if sheet.power_of_two {
        (pow2(size.0), pow2(size.1))
    } else {
        size
    };
    for (p, part) in placed.iter_mut().zip(&parts) {
        p.part = *part;
        p.at = (p.at.0 + grow, p.at.1 + grow);
    }
    let k = sheet.scale.max(1);
    let stored = same.iter().filter(|x| x.is_none()).count();
    let covered: u64 = placed
        .iter()
        .filter(|p| !p.merged)
        .map(|p| u64::from(p.part.w) * u64::from(p.part.h))
        .sum();
    let area = u64::from(size.0.max(1)) * u64::from(size.1.max(1));
    Ok(Plan {
        stats: Stats {
            size: (size.0 * k, size.1 * k),
            frames: frames.len(),
            stored,
            used: (covered * 100 / area) as u32,
        },
        placed,
        images,
        size,
        extrude: sheet.extrude.min(256),
    })
}

impl Plan {
    /// The sheet image, before scaling.
    ///
    /// # Errors
    ///
    /// The sheet is too large to make.
    pub fn image(&self) -> Result<Image> {
        let mut out = Image::new(self.size.0.max(1), self.size.1.max(1), ColorMode::Rgba)?;
        for (p, img) in self.placed.iter().zip(&self.images) {
            if p.merged {
                continue;
            }
            let part = img.crop(p.part)?;
            let part = if p.rotated { part.rotated(1) } else { part };
            let e = self.extrude;
            if e > 0 {
                out.blit(
                    &extruded(&part, e)?,
                    (p.at.0 - e) as i32,
                    (p.at.1 - e) as i32,
                );
            } else {
                out.blit(&part, p.at.0 as i32, p.at.1 as i32);
            }
        }
        Ok(out)
    }
}

/// `img` with `e` more pixels on every side, each a copy of the nearest edge pixel.
fn extruded(img: &Image, e: u32) -> Result<Image> {
    let (w, h) = (img.width(), img.height());
    let mut out = Image::new(w + 2 * e, h + 2 * e, img.mode())?;
    for y in 0..h + 2 * e {
        for x in 0..w + 2 * e {
            let sx = x.saturating_sub(e).min(w - 1);
            let sy = y.saturating_sub(e).min(h - 1);
            out.put(x, y, img.at(sx, sy));
        }
    }
    Ok(out)
}

/// Lays out frames of `s` per `sheet` and returns the PNG and its JSON. `image_name` is
/// the PNG's file name as the JSON should refer to it.
///
/// # Errors
///
/// A frame index past the end, or a sheet too large to make.
pub fn export(s: &Sprite, sheet: &Sheet, image_name: &str) -> Result<Output> {
    let plan = plan(s, sheet)?;
    let factor = sheet.scale.max(1);
    let png = png::encode(&plan.image()?, factor)?;
    Ok(Output {
        png,
        json: match sheet.json {
            JsonStyle::Array | JsonStyle::Hash => describe(
                s,
                &plan.placed,
                plan.stats.size,
                factor,
                image_name,
                sheet.json == JsonStyle::Hash,
            ),
            JsonStyle::Atlas => atlas(s, &plan.placed, plan.stats.size, factor, image_name),
        },
    })
}

/// [`arrange`] for [`Layout::MaxRects`]: only stored frames take room; merged ones copy
/// their twin's spot.
fn arrange_maxrects(
    frames: &[usize],
    parts: &[Rect],
    same: &[Option<usize>],
    sheet: &Sheet,
) -> (Vec<Placed>, (u32, u32)) {
    let (sp, m) = (sheet.spacing, sheet.margin);
    // Only the frames that are stored take room; merged ones copy their spot.
    let stored: Vec<usize> = (0..frames.len()).filter(|&i| same[i].is_none()).collect();
    let boxes: Vec<(u32, u32)> = stored.iter().map(|&i| (parts[i].w, parts[i].h)).collect();
    let (spots, size) = crate::pack::pack(&boxes, sp, sheet.rotate);
    let mut at = vec![None; frames.len()];
    for (&i, spot) in stored.iter().zip(spots) {
        at[i] = Some(spot);
    }
    let placed = (0..frames.len())
        .map(|i| {
            let spot = at[same[i].unwrap_or(i)].unwrap_or(crate::pack::Spot {
                x: 0,
                y: 0,
                rotated: false,
            });
            Placed {
                frame: frames[i],
                at: (m + spot.x, m + spot.y),
                part: parts[i],
                rotated: spot.rotated,
                merged: same[i].is_some(),
            }
        })
        .collect();
    (placed, (size.0 + 2 * m, size.1 + 2 * m))
}

/// Positions for every frame and the sheet size, before scaling.
fn arrange(
    frames: &[usize],
    parts: &[Rect],
    same: &[Option<usize>],
    sheet: &Sheet,
) -> (Vec<Placed>, (u32, u32)) {
    let (sp, m) = (sheet.spacing, sheet.margin);
    if sheet.layout == Layout::MaxRects {
        return arrange_maxrects(frames, parts, same, sheet);
    }
    let mut placed = Vec::with_capacity(frames.len());
    let n = frames.len() as u32;
    let cells = same.iter().filter(|x| x.is_none()).count() as u32;
    let first = parts.first().map_or((1, 1), |r| (r.w + sp, r.h + sp));
    let columns = match sheet.layout {
        Layout::Horizontal => n,
        Layout::Vertical => 1,
        Layout::Grid(c) => c.clamp(1, n.max(1)),
        Layout::Rows(r) => cells.max(1).div_ceil(r.max(1)),
        Layout::Square => square_columns(cells, first),
        Layout::MaxRects => unreachable!("handled above"),
        Layout::Packed => {
            // Shelves as wide as a square of the total area would be.
            let area: u64 = parts
                .iter()
                .map(|r| u64::from(r.w + sp) * u64::from(r.h + sp))
                .sum();
            let side = ((area as f64).sqrt().ceil() as u32)
                .max(parts.iter().map(|r| r.w).max().unwrap_or(1));
            let mut order: Vec<usize> = (0..frames.len()).filter(|&i| same[i].is_none()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(parts[i].h));
            let (mut x, mut y, mut shelf, mut right) = (m, m, 0, 0);
            let mut slots = vec![(0, 0); frames.len()];
            for i in order {
                let r = parts[i];
                if x > m && x + r.w > m + side {
                    x = m;
                    y += shelf + sp;
                    shelf = 0;
                }
                slots[i] = (x, y);
                x += r.w + sp;
                right = right.max(x - sp);
                shelf = shelf.max(r.h);
            }
            for (i, &f) in frames.iter().enumerate() {
                placed.push(Placed {
                    frame: f,
                    at: slots[same[i].unwrap_or(i)],
                    part: parts[i],
                    rotated: false,
                    merged: same[i].is_some(),
                });
            }
            return (placed, (right + m, y + shelf + m));
        }
    };
    let (cw, ch) = (
        parts.first().map_or(1, |r| r.w),
        parts.first().map_or(1, |r| r.h),
    );
    // Grids keep one cell per stored frame, in order; merged frames point back.
    let mut cell_of = vec![0u32; frames.len()];
    let mut cells = 0u32;
    for i in 0..frames.len() {
        cell_of[i] = if let Some(j) = same[i] {
            cell_of[j]
        } else {
            cells += 1;
            cells - 1
        };
    }
    for (i, &f) in frames.iter().enumerate() {
        let c = cell_of[i];
        let (col, row) = (c % columns, c / columns);
        placed.push(Placed {
            frame: f,
            at: (m + col * (cw + sp), m + row * (ch + sp)),
            part: parts[i],
            rotated: false,
            merged: same[i].is_some(),
        });
    }
    let n = cells.max(u32::from(frames.is_empty()));
    let columns = columns.min(n.max(1));
    let rows = n.div_ceil(columns.max(1));
    let width = 2 * m + columns * cw + columns.saturating_sub(1) * sp;
    let height = 2 * m + rows * ch + rows.saturating_sub(1) * sp;
    (placed, (width, height))
}

/// The name of frame `f` in hash and atlas JSON: the image's name without its
/// extension, a space, and the frame number.
fn frame_name(image: &str, f: usize) -> String {
    let stem = image.rsplit_once('.').map_or(image, |(a, _)| a);
    format!("{stem} {f}")
}

/// A frame's place on the sheet, size and offset, already scaled.
fn rect_fields(p: &Placed, k: u32) -> String {
    format!(
        "\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}",
        p.at.0 * k,
        p.at.1 * k,
        if p.rotated { p.part.h } else { p.part.w } * k,
        if p.rotated { p.part.w } else { p.part.h } * k,
    )
}

/// The atlas style: regions and animations.
fn atlas(s: &Sprite, placed: &[Placed], size: (u32, u32), k: u32, image: &str) -> String {
    let mut j = String::from("{\n  \"atlas\": {\"image\": ");
    json_str(&mut j, image);
    let _ = write!(
        j,
        ", \"w\": {}, \"h\": {}, \"scale\": {k}}},\n  \"regions\": [",
        size.0, size.1
    );
    let (w, h) = s.size();
    for (i, p) in placed.iter().enumerate() {
        j.push_str(if i == 0 {
            "\n    {\"name\": "
        } else {
            ",\n    {\"name\": "
        });
        json_str(&mut j, &frame_name(image, p.frame));
        let _ = write!(
            j,
            ", {}, \"rotated\": {}, \"source\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}}}}}",
            rect_fields(p, k),
            p.rotated,
            p.part.x * k as i32,
            p.part.y * k as i32,
            w * k,
            h * k
        );
    }
    j.push_str("\n  ],\n  \"animations\": [");
    // The whole timeline first, then each tag.
    let all = (
        String::new(),
        0,
        s.frame_count().saturating_sub(1),
        "forward",
    );
    let tags = s
        .tags()
        .iter()
        .map(|t| (t.name.clone(), t.from, t.to, t.direction.name()));
    for (i, (name, from, to, dir)) in std::iter::once(all).chain(tags).enumerate() {
        let frames: Vec<&Placed> = placed
            .iter()
            .filter(|p| (from..=to).contains(&p.frame))
            .collect();
        j.push_str(if i == 0 {
            "\n    {\"name\": "
        } else {
            ",\n    {\"name\": "
        });
        json_str(&mut j, &name);
        let list = |f: &dyn Fn(&Placed) -> String| {
            frames.iter().map(|p| f(p)).collect::<Vec<_>>().join(", ")
        };
        let _ = write!(
            j,
            ", \"direction\": \"{dir}\", \"frames\": [{}], \"durations\": [{}]}}",
            list(&|p| p.frame.to_string()),
            list(&|p| s.frames()[p.frame].duration.to_string()),
        );
    }
    j.push_str("\n  ]\n}\n");
    j
}

fn describe(
    s: &Sprite,
    placed: &[Placed],
    size: (u32, u32),
    k: u32,
    image: &str,
    hash: bool,
) -> String {
    let mut j = String::from("{\n  \"image\": ");
    json_str(&mut j, image);
    let (w, h) = s.size();
    let _ = write!(
        j,
        ",\n  \"size\": {{\"w\": {}, \"h\": {}}},\n  \"sprite\": {{\"w\": {}, \"h\": {}}},\n  \"scale\": {k},\n  \"frames\": {}",
        size.0,
        size.1,
        w * k,
        h * k,
        if hash { "{" } else { "[" }
    );
    for (i, p) in placed.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        j.push_str(sep);
        j.push_str("\n    ");
        if hash {
            json_str(&mut j, &frame_name(image, p.frame));
            j.push_str(": ");
        }
        let _ = write!(
            j,
            "{{\"frame\": {}, {}, \"offset\": {{\"x\": {}, \"y\": {}}}, \"duration\": {}{}}}",
            p.frame,
            rect_fields(p, k),
            p.part.x * k as i32,
            p.part.y * k as i32,
            s.frames()[p.frame].duration,
            if p.rotated { ", \"rotated\": true" } else { "" }
        );
    }
    j.push_str(if hash {
        "\n  },\n  \"tags\": ["
    } else {
        "\n  ],\n  \"tags\": ["
    });
    for (i, t) in s.tags().iter().enumerate() {
        j.push_str(if i == 0 {
            "\n    {\"name\": "
        } else {
            ",\n    {\"name\": "
        });
        json_str(&mut j, &t.name);
        let _ = write!(
            j,
            ", \"from\": {}, \"to\": {}, \"direction\": \"{}\"}}",
            t.from,
            t.to,
            t.direction.name()
        );
    }
    j.push_str("\n  ],\n  \"slices\": [");
    for (i, sl) in s.slices().iter().enumerate() {
        j.push_str(if i == 0 {
            "\n    {\"name\": "
        } else {
            ",\n    {\"name\": "
        });
        json_str(&mut j, &sl.name);
        j.push_str(", \"keys\": [");
        for (n, key) in sl.keys.iter().enumerate() {
            let b = key.bounds;
            let sep = if n == 0 { "" } else { ", " };
            let _ = write!(
                j,
                "{sep}{{\"frame\": {}, \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}",
                key.frame,
                b.x * k as i32,
                b.y * k as i32,
                b.w * k,
                b.h * k
            );
            if let Some(c) = key.center {
                let _ = write!(
                    j,
                    ", \"center\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}}}",
                    c.x * k as i32,
                    c.y * k as i32,
                    c.w * k,
                    c.h * k
                );
            }
            if let Some((x, y)) = key.pivot {
                let _ = write!(
                    j,
                    ", \"pivot\": {{\"x\": {}, \"y\": {}}}",
                    x * k as i32,
                    y * k as i32
                );
            }
            j.push('}');
        }
        j.push_str("]}");
    }
    j.push_str("\n  ]\n}\n");
    j
}

/// A sprite from a sheet laid out as a grid: every `w` by `h` cell, left to right and
/// top to bottom, becomes a frame; fully transparent cells at the end are dropped.
///
/// # Errors
///
/// Not a PNG, cells that do not fit, or larger than `limits`.
pub fn import_grid(
    bytes: &[u8],
    cell: (u32, u32),
    spacing: u32,
    margin: u32,
    limits: &Limits,
) -> Result<Sprite> {
    let (cw, ch) = cell;
    if cw == 0 || ch == 0 {
        return Err(Error::Format("cell size of zero".into()));
    }
    let d = png::decode(bytes, limits)?;
    let rgba = xd_art_doc::sprite::convert(&[&d.image], &d.palette, ColorMode::Rgba)?
        .0
        .remove(0);
    let fits = |len: u32, c: u32| (len.saturating_sub(2 * margin) + spacing) / (c + spacing);
    let (cols, rows) = (fits(rgba.width(), cw), fits(rgba.height(), ch));
    if cols == 0 || rows == 0 {
        return Err(Error::Format("no whole cell in the sheet".into()));
    }
    let mut cells: Vec<Image> = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let at = Rect::new(
                (margin + c * (cw + spacing)) as i32,
                (margin + r * (ch + spacing)) as i32,
                cw,
                ch,
            );
            cells.push(rgba.crop(at)?);
        }
    }
    while cells.len() > 1 && cells.last().is_some_and(|c| c.content(0).is_none()) {
        cells.pop();
    }
    let mut s = Sprite::bare(cw, ch, ColorMode::Rgba, limits.side)?;
    s.begin("open");
    let result = (|| {
        let l = s.add_layer("Layer 1", None, 0)?;
        for (i, img) in cells.into_iter().enumerate() {
            if i > 0 {
                s.add_frame(i);
            }
            if img.content(color::pack([0; 4])).is_some() {
                s.put_cel(l, i, img, (0, 0), 255)?;
            }
        }
        Ok::<(), Error>(())
    })();
    s.commit();
    s.clear_history();
    result.map(|()| s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::slice::Key;
    use xd_art_doc::tag::{Direction, Tag};

    /// Four 4x3 frames, frame `i` with a 1x1 dot at (i, i % 3).
    fn dots() -> Sprite {
        let mut s = Sprite::new(4, 3, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        for f in 0..4 {
            if f > 0 {
                s.add_frame(f);
            }
            s.begin("x");
            let r = Rect::new(f as i32, f as i32 % 3, 1, 1);
            let id = s.ensure_cel(l, f, r).unwrap();
            s.edit(id, Rect::new(0, 0, 1, 1))
                .unwrap()
                .fill(color::pack([200, 50, 50, 255]));
            s.commit();
        }
        s.add_tag(Tag {
            name: "run \"fast\"".into(),
            from: 1,
            to: 3,
            color: [0; 3],
            direction: Direction::Reverse,
        })
        .unwrap();
        let key = Key {
            frame: 0,
            bounds: Rect::new(0, 0, 2, 2),
            center: None,
            pivot: Some((1, 2)),
        };
        s.add_slice("feet", [0; 3], key).unwrap();
        s
    }

    fn sheet_size(o: &Output) -> (u32, u32) {
        let s = png::sprite(&o.png, &Limits::default()).unwrap();
        s.size()
    }

    #[test]
    fn layouts() {
        let s = dots();
        let row = export(&s, &Sheet::default(), "a.png").unwrap();
        assert_eq!(sheet_size(&row), (16, 3));
        let col = export(
            &s,
            &Sheet {
                layout: Layout::Vertical,
                spacing: 1,
                margin: 2,
                ..Sheet::default()
            },
            "a.png",
        )
        .unwrap();
        assert_eq!(sheet_size(&col), (8, 19));
        let grid = export(
            &s,
            &Sheet {
                layout: Layout::Grid(3),
                scale: 2,
                ..Sheet::default()
            },
            "a.png",
        )
        .unwrap();
        assert_eq!(sheet_size(&grid), (24, 12));
        assert!(
            grid.json.contains("\"x\": 8, \"y\": 0, \"w\": 8, \"h\": 6"),
            "{}",
            grid.json
        );
        let packed = export(
            &s,
            &Sheet {
                layout: Layout::Packed,
                ..Sheet::default()
            },
            "a.png",
        )
        .unwrap();
        let (pw, ph) = sheet_size(&packed);
        assert!(pw * ph <= 4, "four one pixel frames: {pw}x{ph}");
        assert!(
            packed.json.contains("\"offset\": {\"x\": 3, \"y\": 0}"),
            "{}",
            packed.json
        );
    }

    #[test]
    fn maxrects_rotation_and_merging() {
        let mut s = dots();
        // Frame 4 is a copy of frame 0.
        s.add_frame(4);
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 4, Rect::new(0, 0, 1, 1)).unwrap();
        s.edit(id, Rect::new(0, 0, 1, 1))
            .unwrap()
            .fill(color::pack([200, 50, 50, 255]));
        s.commit();
        let sheet = Sheet {
            layout: Layout::MaxRects,
            merge: true,
            rotate: true,
            ..Sheet::default()
        };
        let p = plan(&s, &sheet).unwrap();
        // Trimmed, every dot is the same red pixel: stored once, five offsets.
        assert_eq!((p.stats.frames, p.stats.stored), (5, 1));
        assert!(p.stats.used > 0 && p.stats.used <= 100);
        let o = export(&s, &sheet, "a.png").unwrap();
        // Frames 0 and 4 point at the same place.
        let spot = |f: usize| {
            let key = format!("\"frame\": {f}, ");
            let i = o.json.find(&key).unwrap();
            o.json[i..].split("\"w\"").next().unwrap()[key.len()..].to_owned()
        };
        assert_eq!(spot(0), spot(4));
        let grid = export(
            &s,
            &Sheet {
                layout: Layout::Horizontal,
                merge: true,
                ..Sheet::default()
            },
            "a.png",
        )
        .unwrap();
        assert_eq!(sheet_size(&grid), (16, 3), "four cells, not five");
        // Turning: a tall thin drawing goes in sideways when that is smaller.
        let mut tall = Sprite::new(1, 9, ColorMode::Rgba).unwrap();
        for f in 0..3 {
            if f > 0 {
                tall.add_frame(f);
            }
            let l = tall.image_layers()[0];
            tall.begin("x");
            let id = tall.ensure_cel(l, f, Rect::new(0, 0, 1, 9)).unwrap();
            tall.edit(id, Rect::new(0, 0, 1, 9))
                .unwrap()
                .fill(color::pack([f as u8 * 50, 9, 9, 255]));
            tall.commit();
        }
        let o = export(
            &tall,
            &Sheet {
                layout: Layout::MaxRects,
                rotate: true,
                ..Sheet::default()
            },
            "t.png",
        )
        .unwrap();
        let (w, h) = sheet_size(&o);
        assert_eq!(w * h, 27);
        assert!(!o.json.contains("rotated") || o.json.contains("\"w\": 9, \"h\": 1"));
    }

    /// Two 4x3 frames in a row, spacing 1, margin 2, padding 1, extrusion 1, worked out
    /// by hand: each box is 4 + 2 * 2 = 8 wide and 3 + 4 = 7 high.
    #[test]
    fn padding_and_extrusion_by_hand() {
        let mut s = Sprite::new(4, 3, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        for f in 0..2 {
            s.begin("x");
            let id = s.ensure_cel(l, f, Rect::new(0, 0, 4, 3)).unwrap();
            let img = s.edit(id, Rect::new(0, 0, 4, 3)).unwrap();
            img.fill(color::pack([10, 20, 30, 255]));
            img.set(0, 0, color::pack([255, 0, 0, 255]));
            s.commit();
        }
        let sheet = Sheet {
            spacing: 1,
            margin: 2,
            padding: 1,
            extrude: 1,
            ..Sheet::default()
        };
        let p = plan(&s, &sheet).unwrap();
        // 2 + 8 + 1 + 8 + 2 = 21 wide, 2 + 7 + 2 = 11 high.
        assert_eq!(p.stats.size, (21, 11));
        let img = p.image().unwrap();
        let px = |x, y| color::unpack(img.at(x, y));
        // Frame 0 starts at margin + padding + extrusion = 4.
        assert_eq!(px(4, 4), [255, 0, 0, 255]);
        // The extrusion copies the corner out to (3, 3), (3, 4) and (4, 3).
        assert_eq!(px(3, 3), [255, 0, 0, 255]);
        assert_eq!(px(3, 4), [255, 0, 0, 255]);
        assert_eq!(px(8, 4), [10, 20, 30, 255], "right edge extruded");
        // The padding around it stays clear.
        assert_eq!(px(2, 4)[3], 0);
        assert_eq!(px(9, 4)[3], 0);
        // Frame 1: 2 + 8 + 1 + 2 = 13.
        assert_eq!(px(13, 4), [255, 0, 0, 255]);
        let o = export(&s, &sheet, "a.png").unwrap();
        assert!(
            o.json
                .contains("\"frame\": 1, \"x\": 13, \"y\": 4, \"w\": 4, \"h\": 3"),
            "{}",
            o.json
        );
        // Packed layouts keep the boxes apart too.
        let packed = plan(
            &s,
            &Sheet {
                layout: Layout::MaxRects,
                padding: 2,
                ..Sheet::default()
            },
        )
        .unwrap();
        let (w, h) = packed.stats.size;
        assert!(w * h >= 2 * 8 * 7, "{w}x{h}");
    }

    #[test]
    fn square_grids_and_powers_of_two() {
        assert_eq!(square_columns(16, (8, 8)), 4);
        assert_eq!(square_columns(10, (8, 8)), 4, "4x3 beats 3x4 and 5x2");
        assert_eq!(square_columns(4, (40, 10)), 1, "wide cells stack");
        assert_eq!(square_columns(0, (8, 8)), 1);
        assert_eq!(
            (pow2(0), pow2(1), pow2(5), pow2(64), pow2(65)),
            (1, 1, 8, 64, 128)
        );
        let p = plan(
            &dots(),
            &Sheet {
                layout: Layout::Square,
                power_of_two: true,
                ..Sheet::default()
            },
        )
        .unwrap();
        // Two by two cells of 4x3 is 8x6, rounded up to 8x8.
        assert_eq!(p.stats.size, (8, 8));
        let rows = plan(
            &dots(),
            &Sheet {
                layout: Layout::Rows(3),
                ..Sheet::default()
            },
        )
        .unwrap();
        assert_eq!(
            rows.stats.size,
            (8, 6),
            "four frames in at most three rows: 2x2"
        );
    }

    #[test]
    fn settings_survive_as_text() {
        let s = Sheet {
            layout: Layout::Rows(3),
            spacing: 2,
            margin: 1,
            padding: 4,
            extrude: 1,
            scale: 3,
            rotate: true,
            merge: true,
            power_of_two: true,
            frames: Vec::new(),
            json: JsonStyle::Hash,
        };
        assert_eq!(Sheet::from_text(&s.to_text()), s);
        for l in [
            Layout::Horizontal,
            Layout::Vertical,
            Layout::Grid(7),
            Layout::Square,
            Layout::Packed,
            Layout::MaxRects,
        ] {
            let t = Sheet {
                layout: l,
                ..Sheet::default()
            };
            assert_eq!(Sheet::from_text(&t.to_text()).layout, l);
        }
        let odd = Sheet::from_text("layout=grid:x;spacing=-3;future=9;scale=99;junk");
        assert_eq!(odd.layout, Layout::Grid(1));
        assert_eq!((odd.spacing, odd.scale), (0, 16));
    }

    /// Many random sprites and settings: every frame is inside the sheet, stored frames
    /// never overlap (their boxes included), and powers of two are powers of two.
    #[test]
    fn random_sheets_hold_together() {
        let mut seed = 99u32;
        let mut rnd = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n.max(1)
        };
        let layouts = [
            Layout::Horizontal,
            Layout::Vertical,
            Layout::Grid(3),
            Layout::Rows(2),
            Layout::Square,
            Layout::Packed,
            Layout::MaxRects,
        ];
        for round in 0..60 {
            let (w, h) = (1 + rnd(12), 1 + rnd(12));
            let mut s = Sprite::new(w, h, ColorMode::Rgba).unwrap();
            let l = s.image_layers()[0];
            let frames = 1 + rnd(9) as usize;
            for f in 0..frames {
                if f > 0 {
                    s.add_frame(f);
                }
                let r = Rect::new(rnd(w) as i32, rnd(h) as i32, 1 + rnd(w), 1 + rnd(h))
                    .intersect(Rect::new(0, 0, w, h));
                if r.w == 0 || r.h == 0 || rnd(5) == 0 {
                    continue;
                }
                s.begin("x");
                let id = s.ensure_cel(l, f, r).unwrap();
                let v = color::pack([(rnd(3) * 100) as u8, 1, 2, 255]);
                s.edit(id, Rect::new(0, 0, r.w, r.h)).unwrap().fill(v);
                s.commit();
            }
            let sheet = Sheet {
                layout: layouts[round % layouts.len()],
                spacing: rnd(3),
                margin: rnd(3),
                padding: rnd(3),
                extrude: rnd(2),
                rotate: rnd(2) == 1,
                merge: rnd(2) == 1,
                power_of_two: rnd(2) == 1,
                ..Sheet::default()
            };
            let p = plan(&s, &sheet).unwrap();
            let (sw, sh) = p.size;
            if sheet.power_of_two {
                assert!(sw.is_power_of_two() && sh.is_power_of_two(), "{sw}x{sh}");
            }
            let g = sheet.padding + sheet.extrude;
            let boxes: Vec<(u32, u32, u32, u32)> = p
                .placed
                .iter()
                .filter(|q| !q.merged)
                .map(|q| {
                    let (bw, bh) = if q.rotated {
                        (q.part.h, q.part.w)
                    } else {
                        (q.part.w, q.part.h)
                    };
                    assert!(
                        q.at.0 + bw + g <= sw && q.at.1 + bh + g <= sh,
                        "{round}: {q:?} in {sw}x{sh}"
                    );
                    (q.at.0 - g, q.at.1 - g, bw + 2 * g, bh + 2 * g)
                })
                .collect();
            for (i, a) in boxes.iter().enumerate() {
                for b in &boxes[i + 1..] {
                    let apart = a.0 + a.2 <= b.0
                        || b.0 + b.2 <= a.0
                        || a.1 + a.3 <= b.1
                        || b.1 + b.3 <= a.1;
                    assert!(apart, "{round}: {a:?} {b:?} with {sheet:?}");
                }
            }
            assert_eq!(p.stats.frames, frames);
            p.image().unwrap();
        }
    }

    /// The sprite the samples in `docs/studio/sheets.md` come from: two 2x2 frames, the
    /// second a turned copy, and a tag.
    fn sample() -> Sprite {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        for (f, r) in [(0, Rect::new(0, 0, 2, 1)), (1, Rect::new(1, 0, 1, 2))] {
            s.begin("x");
            let id = s.ensure_cel(l, f, r).unwrap();
            s.edit(id, Rect::new(0, 0, r.w, r.h))
                .unwrap()
                .fill(color::pack([255, 255, 255, 255]));
            s.commit();
        }
        s.set_duration(1..=1, 150).unwrap();
        s.add_tag(Tag {
            name: "blink".into(),
            from: 0,
            to: 1,
            color: [0; 3],
            direction: Direction::PingPong,
        })
        .unwrap();
        s
    }

    /// Every sample in the docs is exactly what the code writes.
    #[test]
    fn docs_samples_are_real() {
        let docs = include_str!("../../../docs/studio/sheets.md").replace("\r\n", "\n");
        for style in JsonStyle::ALL {
            let o = export(
                &sample(),
                &Sheet {
                    layout: Layout::MaxRects,
                    json: style,
                    ..Sheet::default()
                },
                "blink.png",
            )
            .unwrap();
            assert!(
                docs.contains(&o.json),
                "docs/studio/sheets.md lacks the {} sample:\n{}",
                style.name(),
                o.json
            );
            assert_eq!(o.json.matches('{').count(), o.json.matches('}').count());
            assert_eq!(o.json.matches('[').count(), o.json.matches(']').count());
        }
    }

    #[test]
    fn json_styles_keep_frame_order() {
        let s = dots();
        for style in JsonStyle::ALL {
            let o = export(
                &s,
                &Sheet {
                    layout: Layout::MaxRects,
                    json: style,
                    ..Sheet::default()
                },
                "dots.png",
            )
            .unwrap();
            let at: Vec<usize> = (0..4)
                .map(|f| {
                    o.json
                        .find(&format!("\"frame\": {f}"))
                        .or_else(|| o.json.find(&format!("\"dots {f}\"")))
                        .unwrap()
                })
                .collect();
            assert!(
                at.windows(2).all(|w| w[0] < w[1]),
                "{}: {at:?}",
                style.name()
            );
            let again = export(
                &s,
                &Sheet {
                    layout: Layout::MaxRects,
                    json: style,
                    ..Sheet::default()
                },
                "dots.png",
            )
            .unwrap();
            assert_eq!(o.json, again.json, "same input, same file");
        }
        let hash = export(
            &s,
            &Sheet {
                json: JsonStyle::Hash,
                ..Sheet::default()
            },
            "dots.png",
        )
        .unwrap();
        assert!(
            hash.json.contains("\"dots 3\": {\"frame\": 3, "),
            "{}",
            hash.json
        );
        let atlas = export(
            &s,
            &Sheet {
                json: JsonStyle::Atlas,
                ..Sheet::default()
            },
            "dots.png",
        )
        .unwrap();
        assert!(
            atlas.json.contains(
                "{\"name\": \"run \\\"fast\\\"\", \"direction\": \"reverse\", \"frames\": [1, 2, 3]"
            ),
            "{}",
            atlas.json
        );
        assert_eq!(
            Sheet::from_text(
                &Sheet {
                    json: JsonStyle::Atlas,
                    ..Sheet::default()
                }
                .to_text()
            )
            .json,
            JsonStyle::Atlas
        );
    }

    #[test]
    fn json_has_frames_tags_and_slices() {
        let o = export(&dots(), &Sheet::default(), "dots.png").unwrap();
        let j = &o.json;
        assert!(j.contains("\"image\": \"dots.png\""));
        assert_eq!(j.matches("\"duration\": 100").count(), 4);
        assert!(j.contains("\"name\": \"run \\\"fast\\\"\""), "{j}");
        assert!(j.contains("\"direction\": \"reverse\""));
        assert!(j.contains("\"pivot\": {\"x\": 1, \"y\": 2}"));
        // Balanced brackets, so at least the shape is right.
        assert_eq!(j.matches('{').count(), j.matches('}').count());
        assert_eq!(j.matches('[').count(), j.matches(']').count());
    }

    #[test]
    fn grids_import_back_into_frames() {
        let s = dots();
        let o = export(
            &s,
            &Sheet {
                layout: Layout::Grid(2),
                spacing: 1,
                margin: 1,
                ..Sheet::default()
            },
            "a.png",
        )
        .unwrap();
        let back = import_grid(&o.png, (4, 3), 1, 1, &Limits::default()).unwrap();
        assert_eq!(back.frame_count(), 4);
        for f in 0..4 {
            assert_eq!(
                compose::frame_image(&back, f),
                compose::frame_image(&s, f),
                "frame {f}"
            );
        }
        assert!(import_grid(&o.png, (40, 3), 0, 0, &Limits::default()).is_err());
        assert!(import_grid(&o.png, (0, 3), 0, 0, &Limits::default()).is_err());
    }
}
