//! FLI and FLC animations, from the public description of the Autodesk Animator
//! formats.
//!
//! A file is a 128 byte header and a list of frames; each frame is a list of chunks
//! that either set palette entries or change pixels compared to the previous frame.
//! Reading goes frame by frame from any `Read`, so a long file is never held whole in
//! memory before decoding. Writing tries each kind of pixel chunk for every frame and
//! keeps the smallest.
//!
//! FLI stores one speed for the whole animation, in 70ths of a second; FLC stores it in
//! milliseconds and xd-art also writes each frame's own duration in the frame header,
//! a field older players ignore. Both are 256 color formats without transparency.

use std::io::{Cursor, Read};

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Image;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::{Sprite, convert};
use xd_art_paint::compose;

use crate::container::Limits;
use crate::{Error, Result};

const FLI: u16 = 0xaf11;
const FLC: u16 = 0xaf12;
const FRAME: u16 = 0xf1fa;
const COLOR_256: u16 = 4;
const DELTA_FLC: u16 = 7;
const COLOR_64: u16 = 11;
const DELTA_FLI: u16 = 12;
const BLACK: u16 = 13;
const BYTE_RUN: u16 = 15;
const COPY: u16 = 16;

fn bad(why: &str) -> Error {
    Error::Format(format!("fli: {why}"))
}

/// Whether `bytes` start like an FLI or FLC file.
#[must_use]
pub fn is_fli(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && matches!(u16::from_le_bytes([bytes[4], bytes[5]]), FLI | FLC)
}

fn exact(r: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    let mut v = vec![0; n];
    r.read_exact(&mut v)
        .map_err(|_| bad("the file is cut short"))?;
    Ok(v)
}

/// A cursor over one chunk's bytes.
struct Data<'a> {
    b: &'a [u8],
    at: usize,
}

impl Data<'_> {
    fn u8(&mut self) -> Result<u8> {
        let v = *self
            .b
            .get(self.at)
            .ok_or_else(|| bad("a chunk is cut short"))?;
        self.at += 1;
        Ok(v)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let s = self
            .b
            .get(self.at..self.at + n)
            .ok_or_else(|| bad("a chunk is cut short"))?;
        self.at += n;
        Ok(s)
    }
}

/// Applies one chunk to the frame buffer and palette.
#[allow(clippy::too_many_lines)] // one branch per chunk kind, each short
fn apply(
    kind: u16,
    data: &[u8],
    w: usize,
    h: usize,
    px: &mut [u8],
    pal: &mut [[u8; 3]; 256],
) -> Result<()> {
    let mut d = Data { b: data, at: 0 };
    let line = |y: usize| y * w;
    match kind {
        COLOR_256 | COLOR_64 => {
            let mut i = 0usize;
            for _ in 0..d.u16()? {
                i += usize::from(d.u8()?);
                let n = match d.u8()? {
                    0 => 256,
                    n => usize::from(n),
                };
                for _ in 0..n {
                    let c = d.take(3)?;
                    if i < 256 {
                        pal[i] = if kind == COLOR_64 {
                            [
                                c[0] << 2 | c[0] >> 4,
                                c[1] << 2 | c[1] >> 4,
                                c[2] << 2 | c[2] >> 4,
                            ]
                        } else {
                            [c[0], c[1], c[2]]
                        };
                    }
                    i += 1;
                }
            }
        }
        BLACK => px.fill(0),
        COPY => px.copy_from_slice(d.take(w * h)?),
        BYTE_RUN => {
            for y in 0..h {
                d.u8()?;
                let mut x = 0;
                while x < w {
                    let c = d.u8()? as i8;
                    if c >= 0 {
                        let v = d.u8()?;
                        let n = (c as usize).min(w - x);
                        px[line(y) + x..line(y) + x + n].fill(v);
                        x += c as usize;
                    } else {
                        let n = usize::from(c.unsigned_abs());
                        let s = d.take(n)?;
                        let k = n.min(w - x);
                        px[line(y) + x..line(y) + x + k].copy_from_slice(&s[..k]);
                        x += n;
                    }
                }
            }
        }
        DELTA_FLI => {
            let first = usize::from(d.u16()?);
            for y in first..first + usize::from(d.u16()?) {
                let mut x = 0;
                for _ in 0..d.u8()? {
                    x += usize::from(d.u8()?);
                    let c = d.u8()? as i8;
                    if c >= 0 {
                        let s = d.take(c as usize)?;
                        for (i, &v) in s.iter().enumerate() {
                            if y < h && x + i < w {
                                px[line(y) + x + i] = v;
                            }
                        }
                        x += c as usize;
                    } else {
                        let v = d.u8()?;
                        let n = usize::from(c.unsigned_abs());
                        for i in 0..n {
                            if y < h && x + i < w {
                                px[line(y) + x + i] = v;
                            }
                        }
                        x += n;
                    }
                }
            }
        }
        DELTA_FLC => {
            let mut y = 0usize;
            for _ in 0..d.u16()? {
                let mut word = d.u16()?;
                loop {
                    match word & 0xc000 {
                        0xc000 => {
                            y += usize::from((word as i16).unsigned_abs());
                            word = d.u16()?;
                        }
                        0x8000 => {
                            if y < h && w > 0 {
                                px[line(y) + w - 1] = word as u8;
                            }
                            word = d.u16()?;
                        }
                        _ => break,
                    }
                }
                let mut x = 0;
                for _ in 0..word {
                    x += usize::from(d.u8()?);
                    let c = d.u8()? as i8;
                    let put = |px: &mut [u8], x: usize, v: u8| {
                        if y < h && x < w {
                            px[line(y) + x] = v;
                        }
                    };
                    if c >= 0 {
                        let s = d.take(c as usize * 2)?;
                        for (i, &v) in s.iter().enumerate() {
                            put(px, x + i, v);
                        }
                        x += c as usize * 2;
                    } else {
                        let pair = d.take(2)?;
                        for i in 0..usize::from(c.unsigned_abs()) {
                            put(px, x + 2 * i, pair[0]);
                            put(px, x + 2 * i + 1, pair[1]);
                        }
                        x += usize::from(c.unsigned_abs()) * 2;
                    }
                }
                y += 1;
            }
        }
        // Postage stamps and anything newer: not needed to show the frames.
        _ => {}
    }
    Ok(())
}

/// Reads an FLI or FLC animation from `r` as an indexed sprite, one frame per frame.
///
/// # Errors
///
/// Not an FLI or FLC file, damaged, or over the limits.
pub fn read_from(r: &mut impl Read, limits: &Limits) -> Result<Sprite> {
    let head = exact(r, 128)?;
    let word = |i: usize| u16::from_le_bytes([head[i], head[i + 1]]);
    let magic = word(4);
    if !matches!(magic, FLI | FLC) {
        return Err(bad("not an fli or flc file"));
    }
    let frames = usize::from(word(6));
    let (w, h) = (u32::from(word(8)), u32::from(word(10)));
    if frames == 0 || w == 0 || h == 0 {
        return Err(bad("no frames"));
    }
    if w > limits.side || h > limits.side || frames > limits.chunks {
        return Err(Error::TooLarge);
    }
    let speed = u32::from_le_bytes([head[16], head[17], head[18], head[19]]);
    let speed_ms = if magic == FLI {
        (u32::from(word(16)) * 1000 + 35) / 70
    } else {
        speed
    };
    let (wu, hu) = (w as usize, h as usize);
    if wu * hu * 4 * frames > limits.bytes {
        return Err(Error::TooLarge);
    }
    let mut px = vec![0u8; wu * hu];
    let mut pal = [[0u8; 3]; 256];
    let mut out: Vec<(Vec<u8>, u16)> = Vec::with_capacity(frames);
    while out.len() < frames {
        let fh = exact(r, 16)?;
        let size = u32::from_le_bytes([fh[0], fh[1], fh[2], fh[3]]) as usize;
        let kind = u16::from_le_bytes([fh[4], fh[5]]);
        if size < 16 || size - 16 > limits.bytes {
            return Err(bad("bad frame size"));
        }
        let body = exact(r, size - 16)?;
        if kind != FRAME {
            continue;
        }
        let chunks = u16::from_le_bytes([fh[6], fh[7]]);
        let delay = u16::from_le_bytes([fh[8], fh[9]]);
        let mut at = 0;
        for _ in 0..chunks {
            let c = body
                .get(at..at + 6)
                .ok_or_else(|| bad("a chunk is cut short"))?;
            let csize = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
            let ckind = u16::from_le_bytes([c[4], c[5]]);
            let data = body
                .get(at + 6..at + csize.max(6))
                .ok_or_else(|| bad("a chunk is cut short"))?;
            apply(ckind, data, wu, hu, &mut px, &mut pal)?;
            at += csize.max(6);
        }
        let ms = if magic == FLC && delay > 0 {
            delay
        } else {
            speed_ms.clamp(1, 65535) as u16
        };
        // The palette can change per frame; keep each frame as colors, and turn the
        // whole animation into one palette at the end.
        let rgba: Vec<u8> = px
            .iter()
            .flat_map(|&i| {
                let c = pal[usize::from(i)];
                [c[0], c[1], c[2], 255]
            })
            .collect();
        out.push((rgba, ms));
    }
    let palette = Palette::new(pal.iter().map(|c| [c[0], c[1], c[2], 255]));
    let mut s = Sprite::bare(w, h, ColorMode::Rgba, limits.side)?;
    s.begin("open");
    let result = (|| {
        let l = s.add_layer("Layer 1", None, 0)?;
        for (i, (rgba, ms)) in out.into_iter().enumerate() {
            if i > 0 {
                s.add_frame(i);
            }
            s.set_duration(i..=i, ms)?;
            s.put_cel(
                l,
                i,
                Image::from_bytes(w, h, ColorMode::Rgba, rgba)?,
                (0, 0),
                255,
            )?;
        }
        Ok::<(), Error>(())
    })();
    s.commit();
    result?;
    // Every frame drawn with one palette (the usual case) comes back indexed with it.
    let mut indexed = s.clone();
    if indexed.set_palette(palette).is_ok() && indexed.set_mode(ColorMode::Indexed).is_ok() {
        s = indexed;
    }
    s.clear_history();
    Ok(s)
}

/// Reads an FLI or FLC animation held in memory.
///
/// # Errors
///
/// See [`read_from`].
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Sprite> {
    read_from(&mut Cursor::new(bytes), limits)
}

fn chunk(kind: u16, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + 6);
    v.extend_from_slice(&((data.len() + 6) as u32).to_le_bytes());
    v.extend_from_slice(&kind.to_le_bytes());
    v.extend_from_slice(data);
    v
}

fn byte_run(px: &[u8], w: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for row in px.chunks(w) {
        let at = out.len();
        out.push(0);
        let mut packets = 0u8;
        let mut x = 0;
        while x < w {
            let mut n = 1;
            while x + n < w && n < 127 && row[x + n] == row[x] {
                n += 1;
            }
            if n >= 2 {
                out.push(n as u8);
                out.push(row[x]);
            } else {
                let mut k = 1;
                while x + k < w && k < 127 && (x + k + 1 >= w || row[x + k] != row[x + k + 1]) {
                    k += 1;
                }
                n = k;
                out.push((-(k as i8)) as u8);
                out.extend_from_slice(&row[x..x + k]);
            }
            x += n;
            packets = packets.saturating_add(1);
        }
        out[at] = packets;
    }
    out
}

/// Byte packets for the changed parts of one line: `(skip, bytes)` runs.
fn spans(prev: &[u8], cur: &[u8], step: usize) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut x = 0;
    while x + step <= cur.len() {
        if cur[x..x + step] == prev[x..x + step] {
            x += step;
            continue;
        }
        let start = x;
        // Close small gaps: a skip packet costs as much as two unchanged units.
        let mut end = x + step;
        while end + step <= cur.len() {
            let gap = (end..cur.len())
                .step_by(step)
                .take_while(|&i| cur[i..i + step] == prev[i..i + step])
                .count();
            if gap == 0 {
                end += step;
            } else if gap <= 2 && end + gap * step < cur.len() {
                end += gap * step;
            } else {
                break;
            }
        }
        v.push((start, end));
        x = end;
    }
    v
}

fn delta_fli(prev: &[u8], cur: &[u8], w: usize) -> Option<Vec<u8>> {
    let rows: Vec<usize> = (0..cur.len() / w)
        .filter(|&y| prev[y * w..y * w + w] != cur[y * w..y * w + w])
        .collect();
    let (&first, &last) = (rows.first()?, rows.last()?);
    let mut out = Vec::new();
    out.extend_from_slice(&(first as u16).to_le_bytes());
    out.extend_from_slice(&((last - first + 1) as u16).to_le_bytes());
    for y in first..=last {
        let (p, c) = (&prev[y * w..y * w + w], &cur[y * w..y * w + w]);
        let at = out.len();
        out.push(0);
        let mut packets = 0u8;
        let mut x = 0;
        for (s, e) in spans(p, c, 1) {
            let mut skip = s - x;
            while skip > 255 {
                out.extend_from_slice(&[255, 0]);
                packets = packets.checked_add(1)?;
                skip -= 255;
            }
            let mut first = true;
            for part in c[s..e].chunks(127) {
                out.push(if first { skip as u8 } else { 0 });
                out.push(part.len() as u8);
                out.extend_from_slice(part);
                packets = packets.checked_add(1)?;
                first = false;
            }
            x = e;
        }
        out[at] = packets;
    }
    Some(out)
}

fn delta_flc(prev: &[u8], cur: &[u8], w: usize) -> Option<Vec<u8>> {
    let mut out = vec![0, 0];
    let mut lines = 0u16;
    let mut skip = 0usize;
    let even = w & !1;
    for y in 0..cur.len() / w {
        let (p, c) = (&prev[y * w..y * w + w], &cur[y * w..y * w + w]);
        if p == c {
            skip += 1;
            continue;
        }
        if skip > 0 {
            out.extend_from_slice(&(-(skip as i16) as u16).to_le_bytes());
            skip = 0;
        }
        if w % 2 == 1 && p[w - 1] != c[w - 1] {
            out.extend_from_slice(&(0x8000 | u16::from(c[w - 1])).to_le_bytes());
        }
        let at = out.len();
        out.extend_from_slice(&[0, 0]);
        let mut packets = 0u16;
        let mut x = 0;
        for (s, e) in spans(&p[..even], &c[..even], 2) {
            // Columns move in pairs, so long skips go in even steps of 254.
            let mut gap = s - x;
            while gap > 254 {
                out.extend_from_slice(&[254, 0]);
                packets = packets.checked_add(1)?;
                gap -= 254;
            }
            let mut first = true;
            for part in c[s..e].chunks(127 * 2) {
                out.push(if first { gap as u8 } else { 0 });
                out.push((part.len() / 2) as u8);
                out.extend_from_slice(part);
                packets = packets.checked_add(1)?;
                first = false;
            }
            x = e;
        }
        out[at..at + 2].copy_from_slice(&packets.to_le_bytes());
        lines += 1;
    }
    out[..2].copy_from_slice(&lines.to_le_bytes());
    (lines > 0).then_some(out)
}

fn frame(chunks: &[Vec<u8>], delay: u16) -> Vec<u8> {
    let size: usize = 16 + chunks.iter().map(Vec::len).sum::<usize>();
    let mut v = Vec::with_capacity(size);
    v.extend_from_slice(&(size as u32).to_le_bytes());
    v.extend_from_slice(&FRAME.to_le_bytes());
    v.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    v.extend_from_slice(&delay.to_le_bytes());
    v.extend_from_slice(&[0; 6]);
    for c in chunks {
        v.extend_from_slice(c);
    }
    v
}

/// Notes on what could not be kept exactly: a sentence with `{0}`, `{1}` for the
/// numbers that follow it, so it can be translated where it is shown.
pub type Notes = Vec<(&'static str, Vec<u32>)>;

/// Writes every frame of `s` as an FLC (`flc` true) or FLI animation, with one palette
/// of at most 256 colors for the whole animation. Returns the bytes and notes about
/// what was rounded.
///
/// # Errors
///
/// The sprite is larger than the 65535 pixel sides the format allows, or has more
/// frames than it can count.
#[allow(clippy::too_many_lines)] // palette, frames, then the header, in one pass
pub fn write(s: &Sprite, flc: bool) -> Result<(Vec<u8>, Notes)> {
    let (w, h) = s.size();
    let n = s.frame_count();
    if w > 65535 || h > 65535 || n > 65535 {
        return Err(bad("too large for the format"));
    }
    let mut notes = Notes::new();
    let (frames, palette): (Vec<Image>, Palette) = if s.mode() == ColorMode::Indexed {
        (
            (0..n).map(|f| compose::frame_native(s, f)).collect(),
            s.palette().clone(),
        )
    } else {
        let rgba: Vec<Image> = (0..n).map(|f| compose::frame_image(s, f)).collect();
        let all: Vec<&Image> = rgba.iter().collect();
        convert(&all, &Palette::default(), ColorMode::Indexed)?
    };
    if palette.transparent().is_some() || s.mode() != ColorMode::Indexed {
        notes.push((
            "transparent pixels take the color of their palette entry",
            vec![],
        ));
    }
    let durations: Vec<u16> = s.frames().iter().map(|f| f.duration).collect();
    let mut colors = Vec::with_capacity(4 + 768);
    colors.extend_from_slice(&1u16.to_le_bytes());
    colors.extend_from_slice(&[0, 0]);
    for i in 0..256 {
        let c = if i < palette.len() {
            palette.get(i)
        } else {
            [0; 4]
        };
        if flc {
            colors.extend_from_slice(&c[..3]);
        } else {
            colors.extend_from_slice(&[c[0] >> 2, c[1] >> 2, c[2] >> 2]);
        }
    }
    let color_chunk = chunk(if flc { COLOR_256 } else { COLOR_64 }, &colors);
    let wu = w as usize;
    let speed = if flc {
        u32::from(most_common(&durations))
    } else {
        let jiffies = ((u32::from(durations[0]) * 70 + 500) / 1000).clamp(1, 65535);
        if durations.iter().any(|&d| d != durations[0]) {
            notes.push((
                "fli has one speed for all frames: every frame takes the first one's",
                vec![],
            ));
        }
        let back = ((jiffies * 1000 + 35) / 70) as u16;
        if back != durations[0] {
            notes.push((
                "fli counts time in 70ths of a second: {0} ms becomes {1} ms",
                vec![u32::from(durations[0]), u32::from(back)],
            ));
        }
        jiffies
    };
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    let mut prev: Option<&[u8]> = None;
    let sequence: Vec<usize> = (0..n).chain(flc.then_some(0)).collect();
    for (k, &f) in sequence.iter().enumerate() {
        let cur = frames[f].bytes();
        let mut options: Vec<Vec<u8>> = vec![chunk(BYTE_RUN, &byte_run(cur, wu)), chunk(COPY, cur)];
        let mut same = false;
        if let Some(p) = prev {
            same = p == cur;
            let delta = if flc {
                delta_flc(p, cur, wu)
            } else {
                delta_fli(p, cur, wu)
            };
            if let Some(d) = delta {
                options.push(chunk(if flc { DELTA_FLC } else { DELTA_FLI }, &d));
            }
        }
        let best = options.into_iter().min_by_key(Vec::len).unwrap_or_default();
        let mut chunks = Vec::new();
        if k == 0 {
            chunks.push(color_chunk.clone());
        }
        if !same {
            chunks.push(best);
        }
        let delay = if flc { durations[f] } else { 0 };
        offsets.push(128 + body.len());
        body.extend_from_slice(&frame(&chunks, delay));
        prev = Some(cur);
    }
    let mut head = vec![0u8; 128];
    head[0..4].copy_from_slice(&((128 + body.len()) as u32).to_le_bytes());
    head[4..6].copy_from_slice(&(if flc { FLC } else { FLI }).to_le_bytes());
    head[6..8].copy_from_slice(&(n as u16).to_le_bytes());
    head[8..10].copy_from_slice(&(w as u16).to_le_bytes());
    head[10..12].copy_from_slice(&(h as u16).to_le_bytes());
    head[12..14].copy_from_slice(&8u16.to_le_bytes());
    if flc {
        head[14..16].copy_from_slice(&3u16.to_le_bytes());
        head[16..20].copy_from_slice(&speed.to_le_bytes());
        head[80..84].copy_from_slice(&(offsets[0] as u32).to_le_bytes());
        head[84..88]
            .copy_from_slice(&(offsets.get(1).copied().unwrap_or(offsets[0]) as u32).to_le_bytes());
    } else {
        head[16..18].copy_from_slice(&(speed as u16).to_le_bytes());
    }
    head.extend_from_slice(&body);
    Ok((head, notes))
}

fn most_common(v: &[u16]) -> u16 {
    let mut best = (0usize, v.first().copied().unwrap_or(100));
    for &d in v {
        let c = v.iter().filter(|&&x| x == d).count();
        if c > best.0 {
            best = (c, d);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::pack;

    /// A gradient that moves one pixel per frame, with a varying duration.
    fn moving(w: u32, h: u32, frames: usize) -> Sprite {
        let mut s = Sprite::new(w, h, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        for f in 0..frames {
            if f > 0 {
                s.add_frame(f);
            }
            s.set_duration(f..=f, 40 + 10 * f as u16).unwrap();
            let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
            for y in 0..h {
                for x in 0..w {
                    let v = ((x + f as u32) * 255 / (w + frames as u32)) as u8;
                    img.put(x, y, pack([v, (y * 20) as u8, 255 - v, 255]));
                }
            }
            s.put_cel(l, f, img, (0, 0), 255).unwrap();
        }
        s.commit();
        s
    }

    fn same_frames(a: &Sprite, b: &Sprite) {
        assert_eq!(a.frame_count(), b.frame_count());
        for f in 0..a.frame_count() {
            assert_eq!(
                compose::frame_image(a, f).bytes(),
                compose::frame_image(b, f).bytes(),
                "frame {f}"
            );
        }
    }

    #[test]
    fn flc_round_trips_frame_by_frame_with_durations() {
        let s = moving(13, 5, 6);
        let (bytes, _) = write(&s, true).unwrap();
        assert!(is_fli(&bytes));
        let back = read(&bytes, &Limits::default()).unwrap();
        same_frames(&s, &back);
        let d: Vec<u16> = back.frames().iter().map(|f| f.duration).collect();
        assert_eq!(d, vec![40, 50, 60, 70, 80, 90]);
        assert_eq!(back.mode(), ColorMode::Indexed);
    }

    #[test]
    fn fli_round_trips_with_one_rounded_speed() {
        let s = moving(12, 4, 4);
        let (bytes, notes) = write(&s, false).unwrap();
        let back = read(&bytes, &Limits::default()).unwrap();
        // 64 color palette: 2 bits less per channel than the source.
        assert_eq!(back.frame_count(), 4);
        for f in 0..4 {
            let (a, b) = (compose::frame_image(&s, f), compose::frame_image(&back, f));
            for (p, q) in a.pixels().zip(b.pixels()) {
                let (p, q) = (xd_art_doc::color::unpack(p), xd_art_doc::color::unpack(q));
                for c in 0..3 {
                    assert!(p[c].abs_diff(q[c]) <= 3, "{p:?} {q:?}");
                }
            }
        }
        assert!(
            back.frames().iter().all(|f| f.duration == 43),
            "40 ms is 3/70 s"
        );
        assert!(notes.iter().any(|n| n.0.contains("one speed")));
    }

    #[test]
    fn deltas_are_smaller_than_full_frames() {
        // A 4x4 block moving over a flat background: each frame changes a few pixels.
        let (w, h, n) = (64u32, 32u32, 8usize);
        let mut s = Sprite::new(w, h, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        for f in 0..n {
            if f > 0 {
                s.add_frame(f);
            }
            let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
            img.fill(pack([20, 30, 40, 255]));
            for y in 10..14 {
                for x in 0..4 {
                    img.put(x + 3 * f as u32, y, pack([250, 200, 0, 255]));
                }
            }
            s.put_cel(l, f, img, (0, 0), 255).unwrap();
        }
        s.commit();
        let (flc, _) = write(&s, true).unwrap();
        let (fli, _) = write(&s, false).unwrap();
        let raw = (w * h) as usize * n;
        assert!(flc.len() < raw / 4, "flc {} of {raw}", flc.len());
        assert!(fli.len() < raw / 4, "fli {} of {raw}", fli.len());
        // The header and palette are most of it: the moving frames cost little each.
        let mut one = s.clone();
        for f in (1..n).rev() {
            one.remove_frame(f).unwrap();
        }
        let (first, _) = write(&one, true).unwrap();
        let per_frame = (flc.len() - first.len()) / (n - 1);
        assert!(per_frame < 120, "{per_frame} bytes per moving frame");
        same_frames(&s, &read(&flc, &Limits::default()).unwrap());
    }

    #[test]
    fn each_encoder_decodes_back() {
        let w = 9;
        let prev: Vec<u8> = (0..w * 4).map(|i| (i % 7) as u8).collect();
        let mut cur = prev.clone();
        for i in [0, 3, 4, 8, 17, 26, 27, 35] {
            cur[i] = 200;
        }
        let mut pal = [[0u8; 3]; 256];
        for (kind, data) in [
            (BYTE_RUN, byte_run(&cur, w)),
            (DELTA_FLI, delta_fli(&prev, &cur, w).unwrap()),
            (DELTA_FLC, delta_flc(&prev, &cur, w).unwrap()),
        ] {
            let mut px = prev.clone();
            apply(kind, &data, w, 4, &mut px, &mut pal).unwrap();
            assert_eq!(px, cur, "chunk {kind}");
        }
    }

    #[test]
    fn damaged_files_are_errors() {
        let (bytes, _) = write(&moving(6, 3, 3), true).unwrap();
        for n in 0..bytes.len() {
            let _ = read(&bytes[..n], &Limits::default());
        }
        let mut b = bytes.clone();
        for i in 0..b.len() {
            b[i] ^= 0x5a;
            let _ = read(&b, &Limits::default());
            b[i] ^= 0x5a;
        }
    }
}
