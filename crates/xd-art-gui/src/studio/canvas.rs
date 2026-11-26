//! The canvas: the composited frame drawn at the screen's resolution, in tiles.
//!
//! See the 2026-11-14 entry in `docs/decisions.md`. The view keeps one `RenderImage` per
//! 256x256 device pixel tile. Each frame it rebuilds the tiles that changed (an edit's
//! rectangle, or all of them after the zoom, the position or the window changed) and
//! gpui draws the tiles 1:1. Every device pixel takes the sprite pixel under its center,
//! so pixels stay square and sharp at any zoom and on high density screens.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Corners, Pixels, RenderImage, Window, canvas, point, prelude::*, px, size,
};
use image::{Frame, RgbaImage};
use xd_art_doc::color;
use xd_art_doc::image::{Image, Rect};

/// Side of a tile in device pixels.
pub const TILE: i32 = 256;

/// How much of the sprite, in logical pixels each way, stays in view however far it is
/// moved: the rest of the view is room to work past the edges.
pub const KEEP: f32 = 48.0;

/// Where the sprite is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Logical pixels per sprite pixel.
    pub zoom: f32,
    /// Where sprite pixel (0, 0) starts, in logical pixels from the canvas' corner.
    pub origin: (f32, f32),
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 8.0,
            origin: (0.0, 0.0),
        }
    }
}

impl Camera {
    /// The sprite position under the logical point `p` (canvas coordinates), with
    /// fractions.
    pub fn to_sprite(&self, p: (f32, f32)) -> (f32, f32) {
        (
            (p.0 - self.origin.0) / self.zoom,
            (p.1 - self.origin.1) / self.zoom,
        )
    }

    /// Where sprite position `p` (with fractions) is on the canvas, in logical pixels:
    /// the inverse of [`Camera::to_sprite`].
    #[must_use]
    pub fn to_canvas(&self, p: (f32, f32)) -> (f32, f32) {
        (
            self.origin.0 + p.0 * self.zoom,
            self.origin.1 + p.1 * self.zoom,
        )
    }

    /// The camera moved as little as needed so that at least [`KEEP`] logical pixels
    /// of a `w` by `h` sprite (or all of it, when smaller) stay inside `view` each way.
    #[must_use]
    pub fn kept(&self, (w, h): (u32, u32), view: (f32, f32)) -> Self {
        let axis = |o: f32, size: f32, view: f32| {
            let keep = KEEP.min(size).min(view);
            let (lo, hi) = (keep - size, view - keep);
            if lo > hi { o } else { o.clamp(lo, hi) }
        };
        Self {
            zoom: self.zoom,
            origin: (
                axis(self.origin.0, w as f32 * self.zoom, view.0),
                axis(self.origin.1, h as f32 * self.zoom, view.1),
            ),
        }
    }

    /// The camera with the same zoom and a `w` by `h` sprite in the middle of `view`.
    #[must_use]
    pub fn centered(&self, (w, h): (u32, u32), view: (f32, f32)) -> Self {
        Self {
            zoom: self.zoom,
            origin: (
                ((view.0 - w as f32 * self.zoom) / 2.0).round(),
                ((view.1 - h as f32 * self.zoom) / 2.0).round(),
            ),
        }
    }

    /// Whether every sprite pixel covers a whole number of screen pixels, so it shows
    /// sharp.
    #[must_use]
    pub fn crisp(&self) -> bool {
        self.zoom >= 1.0 && self.zoom.fract() == 0.0
    }

    /// The camera at the zoom nearest its own where a sprite pixel covers a whole
    /// number of device pixels on a screen of `dpr` device pixels per logical pixel,
    /// keeping the sprite point under `anchor` still. Zooms where a sprite pixel is
    /// smaller than a device pixel stay as they are.
    #[must_use]
    pub fn on_device_pixels(&self, dpr: f32, anchor: (f32, f32)) -> Self {
        let z = whole_device_zoom(self.zoom, dpr);
        if z == self.zoom {
            *self
        } else {
            self.zoom_at(z, anchor)
        }
    }

    /// When sprite area `r` is not wholly inside a canvas of `view` logical pixels, the
    /// camera moved (same zoom) so that `r`'s center is in the middle; `None` when it is
    /// already in view.
    #[must_use]
    pub fn reveal(&self, r: xd_art_doc::image::Rect, view: (f32, f32)) -> Option<Self> {
        let (x0, y0) = (
            self.origin.0 + r.x as f32 * self.zoom,
            self.origin.1 + r.y as f32 * self.zoom,
        );
        let (x1, y1) = (x0 + r.w as f32 * self.zoom, y0 + r.h as f32 * self.zoom);
        if x0 >= 0.0 && y0 >= 0.0 && x1 <= view.0 && y1 <= view.1 {
            return None;
        }
        let center = (
            (r.x as f32 + r.w as f32 / 2.0) * self.zoom,
            (r.y as f32 + r.h as f32 / 2.0) * self.zoom,
        );
        Some(Self {
            zoom: self.zoom,
            origin: (
                (view.0 / 2.0 - center.0).round(),
                (view.1 / 2.0 - center.1).round(),
            ),
        })
    }

    /// The whole sprite pixel under `p`.
    pub fn pixel(&self, p: (f32, f32)) -> (i32, i32) {
        let s = self.to_sprite(p);
        (s.0.floor() as i32, s.1.floor() as i32)
    }

    /// The camera zoomed to `zoom`, keeping the sprite point under `anchor` (canvas
    /// coordinates) where it is. The origin goes to a whole logical pixel, halves
    /// rounded up on both sides of zero, so the pixel under the anchor stays under it
    /// wherever the sprite is.
    pub fn zoom_at(&self, zoom: f32, anchor: (f32, f32)) -> Self {
        let s = self.to_sprite(anchor);
        let whole = |v: f32| (v + 0.5).floor();
        Self {
            zoom,
            origin: (whole(anchor.0 - s.0 * zoom), whole(anchor.1 - s.1 * zoom)),
        }
    }

    /// The next zoom level up or down.
    pub fn step(&self, up: bool) -> f32 {
        crate::preview::step(self.zoom, up)
    }

    /// The camera that shows sprite area `r` as large as fits in `area`, centered: a
    /// whole number zoom when that is at least 1, and never past the largest zoom level.
    #[must_use]
    pub fn show(r: Rect, area: (f32, f32)) -> Self {
        let max = crate::preview::LEVELS[crate::preview::LEVELS.len() - 1];
        let z = (area.0 / r.w.max(1) as f32)
            .min(area.1 / r.h.max(1) as f32)
            .clamp(crate::preview::LEVELS[0], max);
        let zoom = if z >= 1.0 { z.floor() } else { z };
        let center = (
            (r.x as f32 + r.w as f32 / 2.0) * zoom,
            (r.y as f32 + r.h as f32 / 2.0) * zoom,
        );
        Self {
            zoom,
            origin: (
                (area.0 / 2.0 - center.0).round(),
                (area.1 / 2.0 - center.1).round(),
            ),
        }
    }

    /// The camera that shows a `w` by `h` sprite whole and centered in `area`, at a whole
    /// number zoom when it is at least 1.
    pub fn fit(w: u32, h: u32, area: (f32, f32)) -> Self {
        let z = ((area.0 - 24.0) / w as f32)
            .min((area.1 - 24.0) / h as f32)
            .max(0.05);
        let zoom = if z >= 1.0 { z.floor() } else { z };
        Self {
            zoom,
            origin: (
                ((area.0 - w as f32 * zoom) / 2.0).round(),
                ((area.1 - h as f32 * zoom) / 2.0).round(),
            ),
        }
    }
}

/// The zoom nearest `zoom` at which a sprite pixel covers a whole number of device
/// pixels at `dpr`: `k / dpr` for a whole `k`. Below one device pixel a sprite pixel,
/// `zoom` itself.
#[must_use]
pub fn whole_device_zoom(zoom: f32, dpr: f32) -> f32 {
    let dpr = if dpr > 0.0 { dpr } else { 1.0 };
    let device = zoom * dpr;
    if device < 1.0 {
        return zoom;
    }
    device.round().max(1.0) / dpr
}

/// What shows behind transparent pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// The theme's dark checkerboard.
    #[default]
    Checker,
    /// The theme's canvas color, flat.
    Solid,
    /// A color of the user's.
    Custom([u8; 3]),
}

impl Background {
    /// The next one, for the cycle shortcut.
    pub fn next(self, custom: [u8; 3]) -> Self {
        match self {
            Self::Checker => Self::Solid,
            Self::Solid => Self::Custom(custom),
            Self::Custom(_) => Self::Checker,
        }
    }
}

/// The two colors of the checkerboard behind transparent pixels, the color around the
/// sprite, and whether the sprite repeats around itself (the tiled preview).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backdrop {
    /// Checker squares; the same color twice for a flat background.
    pub checker: [[u8; 3]; 2],
    /// Outside the sprite.
    pub outside: [u8; 3],
    /// Repeat the sprite across, down or both, as tiled drawing wraps.
    pub tiled: xd_art_paint::tiled::Wrap,
    /// The side of a checker square: device pixels, or sprite pixels with `follow`.
    pub square: u32,
    /// Checker squares are sized in sprite pixels and grow with the zoom.
    pub follow: bool,
}

impl Backdrop {
    /// The checker square counted along one axis at device position `d` over sprite
    /// position `s`.
    fn square(&self, d: i32, s: i32) -> i32 {
        let side = self.square.max(1) as i32;
        if self.follow { s } else { d }.div_euclid(side)
    }
}

/// A reference image as the canvas draws it: under the sprite, over the backdrop.
#[derive(Clone, Debug)]
pub struct RefDraw {
    /// RGBA pixels.
    pub image: Arc<Image>,
    /// Top left corner in sprite pixels.
    pub at: (i32, i32),
    /// Sprite pixels per image pixel.
    pub zoom: f32,
    /// 0 to 255.
    pub opacity: u8,
}

/// What tells two lists of references apart without comparing pixels.
fn refs_key(refs: &[RefDraw]) -> Vec<(usize, (i32, i32), u32, u8)> {
    refs.iter()
        .map(|r| {
            (
                Arc::as_ptr(&r.image) as usize,
                r.at,
                r.zoom.to_bits(),
                r.opacity,
            )
        })
        .collect()
}

/// `under` with the references over it at sprite point `(sx, sy)`.
fn under_refs(mut under: [u8; 3], refs: &[RefDraw], sx: f32, sy: f32) -> [u8; 3] {
    for r in refs {
        let ix = ((sx - r.at.0 as f32) / r.zoom).floor();
        let iy = ((sy - r.at.1 as f32) / r.zoom).floor();
        if ix < 0.0 || iy < 0.0 || ix >= r.image.width() as f32 || iy >= r.image.height() as f32 {
            continue;
        }
        let p = color::unpack(r.image.at(ix as u32, iy as u32));
        let a = u32::from(p[3]) * u32::from(r.opacity) / 255;
        for i in 0..3 {
            under[i] = ((u32::from(p[i]) * a + u32::from(under[i]) * (255 - a) + 127) / 255) as u8;
        }
    }
    under
}

/// Writes tile `(tx, ty)` as BGRA. `scale` is device pixels per sprite pixel and
/// `origin` where sprite pixel (0, 0) is, in device pixels. References are drawn
/// between the backdrop and the sprite.
pub fn render_tile(
    img: &Image,
    tile: (i32, i32),
    origin: (f32, f32),
    scale: f32,
    bd: &Backdrop,
    refs: &[RefDraw],
    out: &mut Vec<u8>,
) {
    let n = TILE as usize;
    out.clear();
    out.resize(n * n * 4, 255);
    let (w, h) = (img.width() as i32, img.height() as i32);
    let col = |d: i32| ((d as f32 + 0.5 - origin.0) / scale).floor() as i32;
    let row = |d: i32| ((d as f32 + 0.5 - origin.1) / scale).floor() as i32;
    let cols: Vec<i32> = (0..TILE).map(|x| col(tile.0 * TILE + x)).collect();
    // The checker pattern for the tile, worked out once: the square each column and
    // each row falls in. A pixel's color is then the parity of the two, with no
    // division per pixel.
    let squares: Vec<i32> = cols
        .iter()
        .enumerate()
        .map(|(x, &sx)| bd.square(tile.0 * TILE + x as i32, sx))
        .collect();
    for y in 0..TILE {
        let dy = tile.1 * TILE + y;
        let sy = row(dy);
        let row_square = bd.square(dy, sy);
        let line = &mut out[y as usize * n * 4..(y as usize + 1) * n * 4];
        for ((x, &sx), &col_square) in cols.iter().enumerate().zip(&squares) {
            let dx = tile.0 * TILE + x as i32;
            let px = &mut line[x * 4..x * 4 + 4];
            let (sx, sy) = bd.tiled.point((sx, sy), w as u32, h as u32);
            let c = if sx < 0 || sy < 0 || sx >= w || sy >= h {
                bd.outside
            } else {
                let mut under = bd.checker[((col_square + row_square) & 1) as usize];
                if !refs.is_empty() {
                    let fx = (dx as f32 + 0.5 - origin.0) / scale;
                    let fy = (dy as f32 + 0.5 - origin.1) / scale;
                    under = under_refs(under, refs, fx, fy);
                }
                let p = color::unpack(img.at(sx as u32, sy as u32));
                let a = u32::from(p[3]);
                let mix = |i: usize| {
                    ((u32::from(p[i]) * a + u32::from(under[i]) * (255 - a) + 127) / 255) as u8
                };
                [mix(0), mix(1), mix(2)]
            };
            px.copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
    }
}

/// A tile and where it goes, relative to the canvas.
pub type Placed = (Bounds<Pixels>, Arc<RenderImage>);

/// The tiles of one document's canvas.
#[derive(Default)]
pub struct Tiles {
    tiles: HashMap<(i32, i32), Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
    key: Option<(Camera, (i32, i32), u32, Backdrop)>,
    refs: Vec<RefDraw>,
    refs_key: Vec<(usize, (i32, i32), u32, u8)>,
    buf: Vec<u8>,
    /// How long the last update took.
    pub last: Duration,
}

impl Tiles {
    /// Brings the tiles up to date for a canvas of `bounds` (logical) at `scale` device
    /// pixels per logical pixel, rebuilding those touched by the sprite rectangles
    /// `dirty`, or all after a change of camera, size or backdrop.
    pub fn update(
        &mut self,
        img: &Image,
        cam: Camera,
        bounds: (f32, f32),
        scale: f32,
        bd: Backdrop,
        dirty: &[Rect],
    ) {
        let started = Instant::now();
        let dev = (
            (bounds.0 * scale).ceil() as i32,
            (bounds.1 * scale).ceil() as i32,
        );
        let key = (cam, dev, scale.to_bits(), bd);
        let rk = refs_key(&self.refs);
        if rk != self.refs_key {
            self.refs_key = rk;
            self.key = None;
        }
        let origin = (cam.origin.0 * scale, cam.origin.1 * scale);
        let z = cam.zoom * scale;
        let grid = ((dev.0 + TILE - 1) / TILE, (dev.1 + TILE - 1) / TILE);
        let mut todo: Vec<(i32, i32)> = Vec::new();
        if self.key != Some(key) {
            self.retired.extend(self.tiles.drain().map(|(_, t)| t));
            self.key = Some(key);
            todo.extend((0..grid.1).flat_map(|y| (0..grid.0).map(move |x| (x, y))));
        } else {
            for r in dirty {
                let x0 = ((origin.0 + r.x as f32 * z).floor() as i32).div_euclid(TILE);
                let y0 = ((origin.1 + r.y as f32 * z).floor() as i32).div_euclid(TILE);
                let x1 = ((origin.0 + r.right() as f32 * z).ceil() as i32 - 1).div_euclid(TILE);
                let y1 = ((origin.1 + r.bottom() as f32 * z).ceil() as i32 - 1).div_euclid(TILE);
                for ty in y0.max(0)..=y1.min(grid.1 - 1) {
                    for tx in x0.max(0)..=x1.min(grid.0 - 1) {
                        if !todo.contains(&(tx, ty)) {
                            todo.push((tx, ty));
                        }
                    }
                }
            }
        }
        for t in todo {
            render_tile(img, t, origin, z, &bd, &self.refs, &mut self.buf);
            let n = TILE as u32;
            let Some(frame) = RgbaImage::from_raw(n, n, std::mem::take(&mut self.buf)) else {
                continue;
            };
            let fresh = Arc::new(RenderImage::new(vec![Frame::new(frame)]));
            if let Some(old) = self.tiles.insert(t, fresh) {
                self.retired.push(old);
            }
        }
        self.last = started.elapsed();
    }

    /// Sets the references drawn under the sprite; tiles are rebuilt when they changed.
    pub fn set_refs(&mut self, refs: Vec<RefDraw>) {
        self.refs = refs;
    }

    /// Every tile with its logical bounds inside a canvas at `at`, and the images to
    /// drop; for the paint step.
    pub fn drawable(&mut self, scale: f32) -> (Vec<Placed>, Vec<Arc<RenderImage>>) {
        let side = TILE as f32 / scale;
        let tiles = self
            .tiles
            .iter()
            .map(|(&(x, y), img)| {
                (
                    Bounds::new(
                        point(px(x as f32 * side), px(y as f32 * side)),
                        size(px(side), px(side)),
                    ),
                    img.clone(),
                )
            })
            .collect();
        (tiles, std::mem::take(&mut self.retired))
    }
}

/// Lines between sprite pixels, as `(x, y, width, height)` in canvas coordinates, when
/// pixels are at least `GRID_FROM` device pixels wide; only those inside `bounds`.
pub fn grid_lines(
    cam: &Camera,
    sprite: (u32, u32),
    bounds: (f32, f32),
    scale: f32,
) -> Vec<(f32, f32, f32, f32)> {
    if cam.zoom * scale < crate::preview::GRID_FROM {
        return Vec::new();
    }
    let (w, h) = (sprite.0 as f32 * cam.zoom, sprite.1 as f32 * cam.zoom);
    let (x0, y0) = (cam.origin.0.max(0.0), cam.origin.1.max(0.0));
    let (x1, y1) = (
        (cam.origin.0 + w).min(bounds.0),
        (cam.origin.1 + h).min(bounds.1),
    );
    let mut out = Vec::new();
    for i in 0..=sprite.0 {
        let x = cam.origin.0 + i as f32 * cam.zoom;
        if x >= 0.0 && x <= bounds.0 {
            out.push((x, y0, 1.0 / scale, y1 - y0));
        }
    }
    for j in 0..=sprite.1 {
        let y = cam.origin.1 + j as f32 * cam.zoom;
        if y >= 0.0 && y <= bounds.1 {
            out.push((x0, y, x1 - x0, 1.0 / scale));
        }
    }
    out
}

/// The canvas element: paints `tiles` (bounds relative to the canvas) and remembers the
/// canvas' bounds in `seen` for the next update.
pub fn element(
    tiles: Vec<Placed>,
    retired: Vec<Arc<RenderImage>>,
    seen: Rc<Cell<Bounds<Pixels>>>,
    overlay: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            // The tiles were made for the size seen last frame; a new size needs one more.
            if seen.get() != bounds {
                seen.set(bounds);
                window.request_animation_frame();
            }
        },
        move |bounds, (), window: &mut Window, cx| {
            for old in retired {
                window.drop_image(old).ok();
            }
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                for (b, img) in tiles {
                    let at = Bounds::new(bounds.origin + b.origin, b.size);
                    window
                        .paint_image(at, Corners::default(), img, 0, false)
                        .ok();
                }
                overlay(bounds, window, cx);
            });
        },
    )
    .flex_1()
    .size_full()
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_zoom_box_fills_the_view_at_a_whole_zoom() {
        // 10x5 pixels into 400x300: 40 by width, 60 by height, so 40.
        let c = Camera::show(Rect::new(20, 30, 10, 5), (400.0, 300.0));
        assert!((c.zoom - 40.0).abs() < f32::EPSILON);
        // The box's center lands in the middle of the view.
        let mid = c.to_sprite((200.0, 150.0));
        assert!(
            (mid.0 - 25.0).abs() < 0.05 && (mid.1 - 32.5).abs() < 0.05,
            "{mid:?}"
        );
        // A single pixel stops at the largest level; a huge box goes under 1.
        let max = crate::preview::LEVELS[crate::preview::LEVELS.len() - 1];
        assert!(
            (Camera::show(Rect::new(0, 0, 1, 1), (800.0, 800.0)).zoom - max).abs() < f32::EPSILON
        );
        assert!(Camera::show(Rect::new(0, 0, 4000, 10), (400.0, 300.0)).zoom < 1.0);
        // 7.6 rounds down to a whole 7.
        assert!(
            (Camera::show(Rect::new(0, 0, 50, 50), (380.0, 900.0)).zoom - 7.0).abs() < f32::EPSILON
        );
    }

    #[test]
    fn reveal_moves_only_when_needed() {
        use xd_art_doc::image::Rect;
        let c = Camera {
            zoom: 4.0,
            origin: (0.0, 0.0),
        };
        assert!(c.reveal(Rect::new(1, 1, 10, 10), (200.0, 200.0)).is_none());
        let moved = c
            .reveal(Rect::new(100, 100, 10, 10), (200.0, 200.0))
            .unwrap();
        // The center (105, 105) lands in the middle of the canvas.
        assert_eq!(moved.zoom, 4.0);
        assert_eq!(moved.origin, (100.0 - 420.0, 100.0 - 420.0));
        assert!(
            moved
                .reveal(Rect::new(100, 100, 10, 10), (200.0, 200.0))
                .is_none()
        );
    }

    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    const BD: Backdrop = Backdrop {
        checker: [[10, 10, 10], [20, 20, 20]],
        outside: [1, 2, 3],
        tiled: xd_art_paint::tiled::Wrap::Off,
        square: 8,
        follow: false,
    };

    /// Prints how long 16 tiles of a clear sprite take, best of nine.
    /// `cargo test --release -p xd-art-gui canvas::tests::checker_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "a timing, not a check"]
    fn checker_timing() {
        let clear = Image::new(1024, 1024, ColorMode::Rgba).unwrap();
        let mut buf = Vec::new();
        for (name, bd) in [
            ("on screen", Backdrop { square: 8, ..BD }),
            (
                "with the zoom",
                Backdrop {
                    square: 8,
                    follow: true,
                    ..BD
                },
            ),
        ] {
            let mut best = f64::MAX;
            for _ in 0..9 {
                let t = std::time::Instant::now();
                for ty in 0..4 {
                    for tx in 0..4 {
                        render_tile(&clear, (tx, ty), (0.0, 0.0), 1.0, &bd, &[], &mut buf);
                    }
                }
                best = best.min(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!("checker {name}: {best:.2} ms for 16 tiles");
        }
    }

    #[test]
    fn a_clear_pixel_shows_the_checker_square_for_the_zoom() {
        let clear = Image::new(64, 64, ColorMode::Rgba).unwrap();
        let mut buf = Vec::new();
        // Screen squares of 4 device pixels whatever the zoom.
        let screen = Backdrop { square: 4, ..BD };
        render_tile(&clear, (0, 0), (0.0, 0.0), 3.0, &screen, &[], &mut buf);
        assert_eq!(pixel(&buf, 0, 0), [10, 10, 10]);
        assert_eq!(pixel(&buf, 4, 0), [20, 20, 20]);
        assert_eq!(pixel(&buf, 4, 4), [10, 10, 10]);
        // Squares of 2 sprite pixels at zoom 3: 6 device pixels each.
        let follow = Backdrop {
            square: 2,
            follow: true,
            ..BD
        };
        render_tile(&clear, (0, 0), (0.0, 0.0), 3.0, &follow, &[], &mut buf);
        assert_eq!(pixel(&buf, 5, 0), [10, 10, 10]);
        assert_eq!(pixel(&buf, 6, 0), [20, 20, 20]);
        assert_eq!(pixel(&buf, 6, 6), [10, 10, 10]);
        render_tile(&clear, (0, 0), (0.0, 0.0), 1.0, &follow, &[], &mut buf);
        assert_eq!(
            pixel(&buf, 2, 0),
            [20, 20, 20],
            "at zoom 1 the same square is 2 wide"
        );
    }

    fn pixel(buf: &[u8], x: usize, y: usize) -> [u8; 3] {
        let i = (y * TILE as usize + x) * 4;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    #[test]
    fn tiles_show_square_pixels_and_the_backdrop() {
        let mut img = Image::new(2, 2, ColorMode::Rgba).unwrap();
        img.set(0, 0, pack([255, 0, 0, 255]));
        img.set(1, 1, pack([0, 0, 255, 128]));
        let mut buf = Vec::new();
        // 3 device pixels per sprite pixel, sprite starting at device (4, 4).
        render_tile(&img, (0, 0), (4.0, 4.0), 3.0, &BD, &[], &mut buf);
        assert_eq!(pixel(&buf, 3, 3), [1, 2, 3], "outside");
        assert_eq!(pixel(&buf, 4, 4), [255, 0, 0]);
        assert_eq!(pixel(&buf, 6, 6), [255, 0, 0]);
        assert_eq!(
            pixel(&buf, 7, 4),
            BD.checker[0],
            "transparent shows the checker"
        );
        let half = pixel(&buf, 8, 8);
        assert!(half[2] > 120 && half[0] < 20, "{half:?}");
        assert_eq!(pixel(&buf, 10, 10), [1, 2, 3]);
    }

    #[test]
    fn the_tiled_preview_repeats_the_sprite() {
        let mut img = Image::new(2, 1, ColorMode::Rgba).unwrap();
        img.set(0, 0, pack([255, 0, 0, 255]));
        img.set(1, 0, pack([0, 255, 0, 255]));
        let mut buf = Vec::new();
        let bd = Backdrop {
            tiled: xd_art_paint::tiled::Wrap::Both,
            ..BD
        };
        render_tile(&img, (0, 0), (10.0, 10.0), 1.0, &bd, &[], &mut buf);
        assert_eq!(
            pixel(&buf, 8, 3),
            [255, 0, 0],
            "left of the sprite, wrapped"
        );
        assert_eq!(pixel(&buf, 13, 40), [0, 255, 0]);
        assert_eq!(Background::Checker.next([1, 1, 1]), Background::Solid);
        assert_eq!(
            Background::Solid.next([1, 1, 1]),
            Background::Custom([1, 1, 1])
        );
    }

    #[test]
    fn only_touched_tiles_are_rebuilt() {
        let img = Image::new(200, 200, ColorMode::Rgba).unwrap();
        let mut t = Tiles::default();
        let cam = Camera {
            zoom: 4.0,
            origin: (0.0, 0.0),
        };
        t.update(&img, cam, (800.0, 800.0), 1.0, BD, &[]);
        assert_eq!(t.tiles.len(), 16);
        let (_, retired) = t.drawable(1.0);
        assert!(retired.is_empty());
        let before: Vec<_> = t.tiles.values().map(|a| Arc::as_ptr(a) as usize).collect();
        // A dab at sprite (70, 70) is device 280: tile (1, 1) only.
        t.update(
            &img,
            cam,
            (800.0, 800.0),
            1.0,
            BD,
            &[Rect::new(70, 70, 2, 2)],
        );
        let after: Vec<_> = t.tiles.values().map(|a| Arc::as_ptr(a) as usize).collect();
        assert_eq!(before.iter().filter(|p| !after.contains(p)).count(), 1);
        assert_eq!(t.drawable(1.0).1.len(), 1, "the old tile is retired");
        t.update(
            &img,
            Camera { zoom: 5.0, ..cam },
            (800.0, 800.0),
            1.0,
            BD,
            &[],
        );
        assert_eq!(
            t.drawable(1.0).1.len(),
            16,
            "a new zoom rebuilds everything"
        );
    }

    #[test]
    fn references_show_under_clear_pixels_only() {
        let img = Image::new(2, 1, ColorMode::Rgba).unwrap();
        let mut img = img;
        img.set(1, 0, pack([0, 0, 255, 255]));
        let mut photo = Image::new(1, 1, ColorMode::Rgba).unwrap();
        photo.set(0, 0, pack([255, 0, 0, 255]));
        let refs = [RefDraw {
            image: Arc::new(photo),
            at: (0, 0),
            zoom: 2.0,
            opacity: 255,
        }];
        let mut buf = Vec::new();
        render_tile(&img, (0, 0), (0.0, 0.0), 4.0, &BD, &refs, &mut buf);
        // Sprite pixel 0 is clear: the red reference shows.
        assert_eq!(pixel(&buf, 1, 1), [255, 0, 0]);
        // Sprite pixel 1 is blue and covers the reference.
        assert_eq!(pixel(&buf, 5, 1), [0, 0, 255]);
        // Past the sprite, the outside color.
        assert_eq!(pixel(&buf, 9, 1), BD.outside);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let c = Camera {
            zoom: 4.0,
            origin: (10.0, 20.0),
        };
        let z = c.zoom_at(8.0, (50.0, 60.0));
        assert_eq!(c.to_sprite((50.0, 60.0)), z.to_sprite((50.0, 60.0)));
        assert_eq!(c.step(true), 5.0);
        assert_eq!(c.step(false), 3.0);
    }

    #[test]
    fn grid_needs_big_pixels() {
        let c = Camera {
            zoom: 10.0,
            origin: (0.0, 0.0),
        };
        assert_eq!(grid_lines(&c, (4, 2), (100.0, 100.0), 1.0).len(), 5 + 3);
        let small = Camera { zoom: 2.0, ..c };
        assert!(grid_lines(&small, (4, 2), (100.0, 100.0), 1.0).is_empty());
    }

    #[test]
    fn screen_and_sprite_positions_round_trip() {
        for zoom in [0.25, 0.5, 1.0, 3.0, 8.0, 12.5, 64.0] {
            for origin in [(0.0, 0.0), (-37.0, 12.0), (250.5, -980.25)] {
                let c = Camera { zoom, origin };
                for p in [(0.0, 0.0), (13.0, 7.5), (-4.25, 900.0), (511.0, 2.0)] {
                    let screen = c.to_canvas(p);
                    let back = c.to_sprite(screen);
                    assert!(
                        (back.0 - p.0).abs() < 1e-3 && (back.1 - p.1).abs() < 1e-3,
                        "zoom {zoom} origin {origin:?}: {p:?} came back as {back:?}"
                    );
                    let s = c.to_sprite(p);
                    let again = c.to_canvas(s);
                    assert!((again.0 - p.0).abs() < 1e-3 && (again.1 - p.1).abs() < 1e-3);
                }
                // A whole pixel's top left corner maps back to that pixel.
                let corner = c.to_canvas((5.0, 9.0));
                assert_eq!(c.pixel((corner.0 + 0.01, corner.1 + 0.01)), (5, 9));
            }
        }
    }

    #[test]
    fn moving_far_keeps_some_of_the_sprite_in_view() {
        let c = Camera {
            zoom: 4.0,
            origin: (5000.0, -9000.0),
        };
        let k = c.kept((100, 50), (800.0, 600.0));
        assert_eq!(k.origin, (800.0 - KEEP, KEEP - 200.0));
        let inside = Camera {
            zoom: 4.0,
            origin: (100.0, 100.0),
        };
        assert_eq!(
            inside.kept((100, 50), (800.0, 600.0)),
            inside,
            "nothing to do"
        );
        // A tiny sprite stays whole.
        let tiny = Camera {
            zoom: 2.0,
            origin: (-50.0, 900.0),
        };
        assert_eq!(tiny.kept((4, 4), (800.0, 600.0)).origin, (0.0, 592.0));
        let mid = inside.centered((100, 50), (800.0, 600.0));
        assert_eq!(mid.origin, (200.0, 200.0));
        assert!(
            Camera {
                zoom: 3.0,
                origin: (0.0, 0.0)
            }
            .crisp()
        );
        assert!(
            !Camera {
                zoom: 2.5,
                origin: (0.0, 0.0)
            }
            .crisp()
        );
        assert!(
            !Camera {
                zoom: 0.5,
                origin: (0.0, 0.0)
            }
            .crisp()
        );
    }

    #[test]
    fn logical_and_device_pixels_at_the_usual_scales() {
        for dpr in [1.0f32, 1.25, 1.5, 1.75, 2.0, 3.0] {
            for zoom in [1.0f32, 1.3, 2.0, 2.6, 4.0, 7.9, 16.0] {
                let z = whole_device_zoom(zoom, dpr);
                let device = z * dpr;
                assert!(
                    (device - device.round()).abs() < 1e-4,
                    "{zoom} at {dpr}: {device}"
                );
                assert!(
                    (z - zoom).abs() <= 0.5 / dpr + 1e-4,
                    "nearest: {zoom} at {dpr} gave {z}"
                );
            }
            // A sprite pixel smaller than a device pixel is left alone.
            assert_eq!(whole_device_zoom(0.25, dpr.min(2.0)), 0.25);
        }
        assert!(
            (whole_device_zoom(1.0, 1.5) - 2.0 / 1.5).abs() < 1e-6,
            "1.5 device pixels to 2"
        );
        assert!(
            (whole_device_zoom(2.0, 1.25) - 3.0 / 1.25).abs() < 1e-6,
            "2.5 device pixels to 3"
        );
        let c = Camera {
            zoom: 1.0,
            origin: (10.0, 10.0),
        };
        let at = (50.0, 40.0);
        let d = c.on_device_pixels(1.5, at);
        assert!(
            (d.zoom * 1.5 - 2.0).abs() < 1e-4,
            "100% at 150% is 1.5 device pixels; 2 is nearest"
        );
        let p = c.to_sprite(at);
        let q = d.to_sprite(at);
        assert!((p.0 - q.0).abs() < 1.0 && (p.1 - q.1).abs() < 1.0);
        assert_eq!(c.on_device_pixels(1.0, at), c);
    }

    #[test]
    fn camera_maps_and_fits() {
        let c = Camera {
            zoom: 4.0,
            origin: (10.0, 20.0),
        };
        assert_eq!(c.pixel((10.0, 20.0)), (0, 0));
        assert_eq!(c.pixel((13.9, 23.9)), (0, 0));
        assert_eq!(c.pixel((9.0, 20.0)), (-1, 0));
        let f = Camera::fit(32, 16, (424.0, 424.0));
        assert_eq!(f.zoom, 12.0);
        assert_eq!(f.origin, (20.0, 116.0));
    }
}
