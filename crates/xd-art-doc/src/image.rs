//! Pixel buffers in the three color modes, and the rectangles that address them.

use crate::color::ColorMode;
use crate::{Error, Result};

/// A rectangle in pixels. `x` and `y` may be negative: cels can sit partly outside the
/// canvas, and tools work in sprite coordinates before clipping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

impl Rect {
    /// A rectangle from its position and size.
    #[must_use]
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// The smallest rectangle holding both corners, inclusive.
    #[must_use]
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self::new(x0, y0, (x1 - x0) as u32 + 1, (y1 - y0) as u32 + 1)
    }

    /// One past the right edge.
    #[must_use]
    pub const fn right(self) -> i32 {
        self.x + self.w as i32
    }

    /// One past the bottom edge.
    #[must_use]
    pub const fn bottom(self) -> i32 {
        self.y + self.h as i32
    }

    /// Whether it covers no pixel.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// Whether `(x, y)` is inside.
    #[must_use]
    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// The part both rectangles cover, empty if none.
    #[must_use]
    pub fn intersect(self, o: Self) -> Self {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        if r <= x || b <= y {
            return Self::default();
        }
        Self::new(x, y, (r - x) as u32, (b - y) as u32)
    }

    /// The smallest rectangle covering both. An empty rectangle adds nothing.
    #[must_use]
    pub fn union(self, o: Self) -> Self {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        Self::new(x, y, (r - x) as u32, (b - y) as u32)
    }

    /// The rectangle moved by `(dx, dy)`.
    #[must_use]
    pub const fn shift(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

/// A grid of pixels in one color mode. Every pixel is read and written as a `u32`, see
/// [`crate::color`].
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    mode: ColorMode,
    data: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Image({}x{} {})",
            self.width,
            self.height,
            self.mode.name()
        )
    }
}

impl Image {
    /// An image with every pixel 0: transparent in RGBA and gray, index 0 when indexed.
    ///
    /// # Errors
    ///
    /// A zero side, or a size whose bytes do not fit in memory addresses.
    pub fn new(width: u32, height: u32, mode: ColorMode) -> Result<Self> {
        let len = byte_len(width, height, mode)?;
        Ok(Self {
            width,
            height,
            mode,
            data: vec![0; len],
        })
    }

    /// An image from its raw bytes, `mode.bytes()` per pixel, rows top to bottom.
    ///
    /// # Errors
    ///
    /// The byte count does not match the size.
    pub fn from_bytes(width: u32, height: u32, mode: ColorMode, data: Vec<u8>) -> Result<Self> {
        if byte_len(width, height, mode)? != data.len() {
            return Err(Error::Invalid("image data length"));
        }
        Ok(Self {
            width,
            height,
            mode,
            data,
        })
    }

    /// Width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The color mode.
    #[must_use]
    pub fn mode(&self) -> ColorMode {
        self.mode
    }

    /// `(0, 0, width, height)`.
    #[must_use]
    pub fn rect(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// The raw bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The raw bytes, writable.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Bytes per row.
    #[must_use]
    pub fn stride(&self) -> usize {
        self.width as usize * self.mode.bytes()
    }

    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * self.mode.bytes()
    }

    /// The pixel at `(x, y)`, or `None` outside the image.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> Option<u32> {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        Some(self.at(x as u32, y as u32))
    }

    /// The pixel at `(x, y)`, which must be inside.
    #[must_use]
    pub fn at(&self, x: u32, y: u32) -> u32 {
        let o = self.offset(x, y);
        match self.mode {
            ColorMode::Rgba => u32::from_le_bytes([
                self.data[o],
                self.data[o + 1],
                self.data[o + 2],
                self.data[o + 3],
            ]),
            ColorMode::Indexed => u32::from(self.data[o]),
            ColorMode::Gray => u32::from(self.data[o]) | u32::from(self.data[o + 1]) << 8,
        }
    }

    /// Sets the pixel at `(x, y)`; does nothing outside the image.
    pub fn set(&mut self, x: i32, y: i32, v: u32) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let o = self.offset(x as u32, y as u32);
        let b = v.to_le_bytes();
        let n = self.mode.bytes();
        self.data[o..o + n].copy_from_slice(&b[..n]);
    }

    /// Sets the pixel at `(x, y)`, which must be inside; the counterpart of
    /// [`Image::at`] for code that walks an image by unsigned coordinates.
    ///
    /// # Panics
    ///
    /// The pixel is outside the image.
    pub fn put(&mut self, x: u32, y: u32, v: u32) {
        assert!(x < self.width && y < self.height, "pixel outside the image");
        let o = self.offset(x, y);
        let b = v.to_le_bytes();
        let n = self.mode.bytes();
        self.data[o..o + n].copy_from_slice(&b[..n]);
    }

    /// Sets every pixel to `v`.
    pub fn fill(&mut self, v: u32) {
        let b = v.to_le_bytes();
        let n = self.mode.bytes();
        for px in self.data.chunks_exact_mut(n) {
            px.copy_from_slice(&b[..n]);
        }
    }

    /// Every pixel value, row by row.
    pub fn pixels(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.height).flat_map(move |y| (0..self.width).map(move |x| self.at(x, y)))
    }

    /// A copy of the part under `r`; pixels outside the image come out as 0.
    ///
    /// # Errors
    ///
    /// `r` is empty or too large.
    pub fn crop(&self, r: Rect) -> Result<Self> {
        let mut out = Self::new(r.w, r.h, self.mode)?;
        out.blit(self, -r.x, -r.y);
        Ok(out)
    }

    /// Copies `src` over this image with its top left corner at `(dx, dy)`, clipped to
    /// both images. Both must have the same mode.
    pub fn blit(&mut self, src: &Self, dx: i32, dy: i32) {
        debug_assert_eq!(self.mode, src.mode);
        let dst = self.rect().intersect(src.rect().shift(dx, dy));
        if dst.is_empty() {
            return;
        }
        let n = self.mode.bytes();
        let len = dst.w as usize * n;
        for y in dst.y..dst.bottom() {
            let d = self.offset(dst.x as u32, y as u32);
            let s = src.offset((dst.x - dx) as u32, (y - dy) as u32);
            self.data[d..d + len].copy_from_slice(&src.data[s..s + len]);
        }
    }

    /// The smallest rectangle holding every pixel that is not `clear`, or `None` when
    /// all of them are.
    #[must_use]
    pub fn content(&self, clear: u32) -> Option<Rect> {
        let mut r = Rect::default();
        for y in 0..self.height {
            let Some(first) = (0..self.width).find(|&x| self.at(x, y) != clear) else {
                continue;
            };
            let last = (first..self.width)
                .rev()
                .find(|&x| self.at(x, y) != clear)
                .unwrap_or(first);
            r = r.union(Rect::new(first as i32, y as i32, last - first + 1, 1));
        }
        (!r.is_empty()).then_some(r)
    }

    /// The image mirrored left to right (`horizontal`) or top to bottom.
    #[must_use]
    pub fn flipped(&self, horizontal: bool) -> Self {
        let (w, h) = (self.width, self.height);
        self.map(w, h, |x, y| {
            if horizontal {
                (w - 1 - x, y)
            } else {
                (x, h - 1 - y)
            }
        })
    }

    /// The image turned clockwise by `quarters` quarter turns.
    #[must_use]
    pub fn rotated(&self, quarters: u8) -> Self {
        let (w, h) = (self.width, self.height);
        match quarters % 4 {
            1 => self.map(h, w, |x, y| (y, h - 1 - x)),
            2 => self.map(w, h, |x, y| (w - 1 - x, h - 1 - y)),
            3 => self.map(h, w, |x, y| (w - 1 - y, x)),
            _ => self.clone(),
        }
    }

    /// A `w` by `h` image whose pixel `(x, y)` is this one's pixel `src(x, y)`.
    fn map(&self, w: u32, h: u32, src: impl Fn(u32, u32) -> (u32, u32)) -> Self {
        let n = self.mode.bytes();
        let mut data = vec![0; self.data.len()];
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = src(x, y);
                let s = self.offset(sx, sy);
                let d = (y as usize * w as usize + x as usize) * n;
                data[d..d + n].copy_from_slice(&self.data[s..s + n]);
            }
        }
        Self {
            width: w,
            height: h,
            mode: self.mode,
            data,
        }
    }

    /// Bytes used by the pixels.
    #[must_use]
    pub fn heap_size(&self) -> usize {
        self.data.capacity()
    }
}

fn byte_len(width: u32, height: u32, mode: ColorMode) -> Result<usize> {
    let too_big = Error::Size {
        width,
        height,
        limit: u32::MAX,
    };
    if width == 0 || height == 0 {
        return Err(too_big);
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(mode.bytes()))
        .filter(|&n| isize::try_from(n).is_ok())
        .ok_or(too_big)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_read_back_in_every_mode() {
        for mode in ColorMode::ALL {
            let mut img = Image::new(3, 2, mode).unwrap();
            let v = match mode {
                ColorMode::Rgba => 0x8040_2010,
                ColorMode::Indexed => 7,
                ColorMode::Gray => 0x80ff,
            };
            img.set(2, 1, v);
            img.set(-1, 0, v);
            img.set(3, 0, v);
            assert_eq!(img.get(2, 1), Some(v));
            assert_eq!(img.get(3, 1), None);
            assert_eq!(img.pixels().filter(|&p| p == v).count(), 1);
        }
    }

    #[test]
    fn zero_or_huge_sizes_are_refused() {
        assert!(Image::new(0, 4, ColorMode::Rgba).is_err());
        assert!(Image::new(u32::MAX, u32::MAX, ColorMode::Rgba).is_err());
        assert!(Image::from_bytes(2, 2, ColorMode::Gray, vec![0; 7]).is_err());
    }

    #[test]
    fn blit_and_crop_clip_to_both_images() {
        let mut src = Image::new(2, 2, ColorMode::Indexed).unwrap();
        src.fill(5);
        let mut dst = Image::new(3, 3, ColorMode::Indexed).unwrap();
        dst.blit(&src, 2, -1);
        let set: Vec<u32> = dst.pixels().collect();
        assert_eq!(set, [0, 0, 5, 0, 0, 0, 0, 0, 0]);
        let c = dst.crop(Rect::new(1, -1, 3, 2)).unwrap();
        assert_eq!(c.pixels().collect::<Vec<_>>(), [0, 0, 0, 0, 5, 0]);
    }

    #[test]
    fn content_finds_the_drawn_area() {
        let mut img = Image::new(5, 4, ColorMode::Indexed).unwrap();
        assert_eq!(img.content(0), None);
        img.set(1, 2, 3);
        img.set(3, 1, 3);
        assert_eq!(img.content(0), Some(Rect::new(1, 1, 3, 2)));
    }

    #[test]
    fn flips_and_turns() {
        let mut img = Image::new(3, 2, ColorMode::Indexed).unwrap();
        for (i, v) in [1, 2, 3, 4, 5, 6].into_iter().enumerate() {
            img.set(i as i32 % 3, i as i32 / 3, v);
        }
        let px = |i: &Image| i.pixels().collect::<Vec<_>>();
        assert_eq!(px(&img.flipped(true)), [3, 2, 1, 6, 5, 4]);
        assert_eq!(px(&img.flipped(false)), [4, 5, 6, 1, 2, 3]);
        let cw = img.rotated(1);
        assert_eq!((cw.width(), cw.height()), (2, 3));
        assert_eq!(px(&cw), [4, 1, 5, 2, 6, 3]);
        assert_eq!(px(&img.rotated(2)), [6, 5, 4, 3, 2, 1]);
        assert_eq!(px(&img.rotated(3)), [3, 6, 2, 5, 1, 4]);
        assert_eq!(img.rotated(1).rotated(3), img);
    }

    #[test]
    fn rect_math() {
        let a = Rect::new(0, 0, 4, 4);
        let b = Rect::new(2, -1, 4, 2);
        assert_eq!(a.intersect(b), Rect::new(2, 0, 2, 1));
        assert_eq!(a.union(b), Rect::new(0, -1, 6, 5));
        assert!(a.intersect(Rect::new(4, 0, 1, 1)).is_empty());
        assert_eq!(Rect::from_corners((3, 1), (1, 2)), Rect::new(1, 1, 3, 2));
    }
}
