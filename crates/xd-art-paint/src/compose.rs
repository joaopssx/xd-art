//! Compositing: turning a frame's layers into one RGBA image, and merging layers.
//!
//! Layers are drawn bottom to top, each blended onto what is below with its blend mode
//! and opacity times its cel's opacity. A group is composited on its own first, into a
//! transparent buffer, and the result is blended like a layer: a group with "multiply"
//! multiplies its whole content, not each child separately. The output is RGBA whatever
//! the sprite's mode, with transparent pixels where nothing is drawn; the view puts the
//! checkerboard under it.
//!
//! Indexed and gray sprites are shown the same way: indices become their palette
//! colors, grays become equal channels, and the result is RGBA. When a result has to go
//! back into the sprite's own mode (merging, flattening, exporting an indexed PNG):
//!
//! - Gray: every blend formula works per channel, so equal channels stay equal and the
//!   gray value comes back exactly.
//! - Indexed: where the pixel comes from one layer drawn plainly (normal mode, full
//!   opacity for the layer, its groups and its cel, and an opaque palette color), its
//!   index is kept as it is, even when the palette has the same color twice. Anywhere
//!   else the blended color takes the closest palette color, and a pixel with alpha
//!   under 128 becomes the transparent index.

use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Blend, Kind, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::blend::blend;
use crate::{Error, Result};

/// A transparent RGBA image the size of the sprite.
#[must_use]
pub fn canvas(s: &Sprite) -> Image {
    let (w, h) = s.size();
    // A sprite's size is valid, so this cannot fail.
    Image::new(w, h, ColorMode::Rgba).unwrap_or_else(|_| unreachable!())
}

/// Composites `frame` into `out`, an RGBA image the size of the sprite, inside `area`
/// only. Pixels of `out` outside `area` are left as they are.
pub fn frame(s: &Sprite, frame: usize, area: Rect, out: &mut Image) {
    let area = area.intersect(out.rect());
    if area.is_empty() {
        return;
    }
    clear(out, area);
    group(s, None, frame, area, out, (0, 0));
}

/// Composites `frame` inside `area` into a new RGBA image of the area's size, leaving
/// out layer `skip` when given (it may be a group). For reading a few pixels without a
/// whole frame.
#[must_use]
pub fn area(s: &Sprite, frame: usize, area: Rect, skip: Option<LayerId>) -> Image {
    let (w, h) = s.size();
    let area = area.intersect(Rect::new(0, 0, w, h));
    let Ok(mut out) = Image::new(area.w.max(1), area.h.max(1), ColorMode::Rgba) else {
        unreachable!("one pixel or a part of the sprite always fits")
    };
    if !area.is_empty() {
        group_faded(
            s,
            None,
            frame,
            area,
            &mut out,
            (-area.x, -area.y),
            255,
            skip,
        );
    }
    out
}

/// Composites only image layer `id` in `frame` into `out` inside `area`, with its
/// opacity and its cel's, in normal mode, whether it is shown or not.
pub fn one_layer(s: &Sprite, id: LayerId, frame: usize, area: Rect, out: &mut Image) {
    let area = area.intersect(out.rect());
    if area.is_empty() {
        return;
    }
    clear(out, area);
    let opacity = s.layer(id).map_or(255, |l| l.opacity);
    layer(s, id, frame, area, out, (0, 0), Blend::Normal, opacity);
}

/// The whole of `frame` as a new RGBA image.
#[must_use]
pub fn frame_image(s: &Sprite, f: usize) -> Image {
    let mut out = canvas(s);
    let all = out.rect();
    frame(s, f, all, &mut out);
    out
}

fn clear(out: &mut Image, area: Rect) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            out.set(x, y, 0);
        }
    }
}

/// Composites the children of `parent` onto `out`. `origin` is where sprite pixel
/// (0, 0) is in `out`, which differs for the scratch buffers of groups.
fn group(
    s: &Sprite,
    parent: Option<LayerId>,
    frame: usize,
    area: Rect,
    out: &mut Image,
    origin: (i32, i32),
) {
    group_faded(s, parent, frame, area, out, origin, 255, None);
}

/// [`group`] with every layer's opacity multiplied by `fade`, which is how a pass
/// through group's own opacity reaches its layers, and without layer `skip`.
#[allow(clippy::too_many_arguments, reason = "the recursion carries its state")]
fn group_faded(
    s: &Sprite,
    parent: Option<LayerId>,
    frame: usize,
    area: Rect,
    out: &mut Image,
    origin: (i32, i32),
    fade: u8,
    skip: Option<LayerId>,
) {
    for &id in s.children(parent) {
        let Some(l) = s.layer(id) else { continue };
        if !l.visible || skip == Some(id) {
            continue;
        }
        let opacity = mul(l.opacity, fade);
        match &l.kind {
            Kind::Image => layer(s, id, frame, area, out, origin, l.blend, opacity),
            // Its layers go straight onto what is below, each in its own mode.
            Kind::Group(_) if l.pass_through => {
                group_faded(s, Some(id), frame, area, out, origin, opacity, skip);
            }
            Kind::Group(_) => {
                let Ok(mut tmp) = Image::new(area.w, area.h, ColorMode::Rgba) else {
                    continue;
                };
                let local = (-area.x, -area.y);
                group_faded(s, Some(id), frame, area, &mut tmp, local, 255, skip);
                for y in 0..area.h as i32 {
                    for x in 0..area.w as i32 {
                        let src = color::unpack(tmp.at(x as u32, y as u32));
                        let (ox, oy) = (area.x + x + origin.0, area.y + y + origin.1);
                        let below = color::unpack(out.get(ox, oy).unwrap_or(0));
                        out.set(ox, oy, color::pack(blend(l.blend, below, src, opacity)));
                    }
                }
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one call site, all of it is needed"
)]
fn layer(
    s: &Sprite,
    id: LayerId,
    frame: usize,
    area: Rect,
    out: &mut Image,
    origin: (i32, i32),
    mode: Blend,
    opacity: u8,
) {
    let (Some(cel), Some(img)) = (s.cel(id, frame), s.cel_image(id, frame)) else {
        return;
    };
    let r = cel.rect(img).intersect(area);
    let opacity = mul(opacity, cel.opacity);
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            let src = s.rgba(img.at((x - cel.x) as u32, (y - cel.y) as u32));
            let (ox, oy) = (x + origin.0, y + origin.1);
            let v = if mode == Blend::Normal && opacity == 255 && src[3] == 255 {
                color::pack(src)
            } else {
                let below = color::unpack(out.get(ox, oy).unwrap_or(0));
                color::pack(blend(mode, below, src, opacity))
            };
            out.set(ox, oy, v);
        }
    }
}

/// Whether `id` is drawn plainly in `frame`: normal mode and full opacity for the layer,
/// every group around it and its cel.
fn plain(s: &Sprite, id: LayerId, frame: usize) -> bool {
    let cel_opaque = s.cel(id, frame).is_none_or(|c| c.opacity == 255);
    let mut at = s.layer(id);
    while let Some(l) = at {
        if l.blend != Blend::Normal || l.opacity != 255 {
            return false;
        }
        at = l.parent.and_then(|p| s.layer(p));
    }
    cel_opaque
}

/// Whether index `v` is an opaque color of the palette.
fn opaque_index(s: &Sprite, v: u32) -> bool {
    s.palette().transparent() != Some(v as u8) && s.rgba(v)[3] == 255
}

/// `frame` in the sprite's own color mode, following the rules in the module
/// documentation.
#[must_use]
pub fn frame_native(s: &Sprite, f: usize) -> Image {
    let rgba = frame_image(s, f);
    let (w, h) = s.size();
    let Ok(mut out) = Image::new(w, h, s.mode()) else {
        return rgba;
    };
    let layers: Vec<(LayerId, bool)> = s
        .image_layers()
        .into_iter()
        .rev()
        .filter(|&l| s.is_shown(l))
        .map(|l| (l, plain(s, l, f)))
        .collect();
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mixed = || s.value(color::unpack(rgba.at(x as u32, y as u32)));
            let v = if s.mode() == ColorMode::Indexed {
                indexed_pixel(s, &layers, f, x, y).unwrap_or_else(mixed)
            } else {
                mixed()
            };
            out.set(x, y, v);
        }
    }
    out
}

/// The index kept as it is at `(x, y)`, if the topmost layer drawn there is plain.
fn indexed_pixel(s: &Sprite, layers: &[(LayerId, bool)], f: usize, x: i32, y: i32) -> Option<u32> {
    for &(l, is_plain) in layers {
        let (Some(c), Some(img)) = (s.cel(l, f), s.cel_image(l, f)) else {
            continue;
        };
        let Some(v) = img.get(x - c.x, y - c.y) else {
            continue;
        };
        if s.rgba(v)[3] == 0 {
            continue;
        }
        return (is_plain && opaque_index(s, v)).then_some(v);
    }
    Some(s.clear())
}

/// `a * b / 255`, rounded.
#[must_use]
pub fn mul(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// Merges image layer `id` into the image layer right below it, frame by frame, as one
/// undo step. The result keeps the lower layer's name and settings; the merged layer's
/// blend mode and opacity are applied while merging. In indexed and gray sprites the
/// blended color is brought back to the sprite's mode (closest palette color, or
/// lightness).
///
/// # Errors
///
/// `id` is not an image layer, or there is no image layer right below it.
pub fn merge_down(s: &mut Sprite, id: LayerId) -> Result<LayerId> {
    let top = s
        .layer(id)
        .cloned()
        .ok_or(Error::Doc(xd_art_doc::Error::NoLayer(id.0)))?;
    let siblings = s.children(top.parent);
    let at = siblings.iter().position(|&c| c == id).unwrap_or(0);
    let below = at
        .checked_sub(1)
        .map(|i| siblings[i])
        .filter(|b| s.layer(*b).is_some_and(|l| l.kind == Kind::Image))
        .ok_or(Error::NotDrawable)?;
    if top.kind != Kind::Image {
        return Err(Error::NotDrawable);
    }
    s.begin("merge down");
    let result = (|| {
        for f in 0..s.frame_count() {
            let (Some(cel), Some(img)) = (s.cel(id, f).copied(), s.cel_image(id, f).cloned())
            else {
                continue;
            };
            let r = cel.rect(&img);
            let target = s.ensure_cel(below, f, r)?;
            let at = *s.cel(below, f).ok_or(Error::NotDrawable)?;
            let opacity = mul(top.opacity, cel.opacity);
            let keep = top.blend == Blend::Normal && opacity == 255;
            let px: Vec<(i32, i32, u32)> = (r.y..r.bottom())
                .flat_map(|y| (r.x..r.right()).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let lower = s
                        .cel_image(below, f)
                        .and_then(|i| i.get(x - at.x, y - at.y))
                        .unwrap_or(0);
                    let v = img.at((x - cel.x) as u32, (y - cel.y) as u32);
                    let src = s.rgba(v);
                    let out = if src[3] == 0 {
                        lower
                    } else if keep
                        && (s.mode() != ColorMode::Indexed || opaque_index(s, v))
                        && src[3] == 255
                    {
                        v
                    } else {
                        s.value(blend(top.blend, s.rgba(lower), src, opacity))
                    };
                    (x - at.x, y - at.y, out)
                })
                .collect();
            let area = r.shift(-at.x, -at.y);
            if let Some(dst) = s.edit(target, area) {
                for (x, y, v) in px {
                    dst.set(x, y, v);
                }
            }
        }
        s.remove_layer(id)?;
        Ok(below)
    })();
    match result {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    result
}

/// Replaces every layer with one image layer holding what is visible in each frame, as
/// one undo step. Hidden layers are dropped. Returns the new layer.
///
/// # Errors
///
/// Only if the document refuses the new layer, which does not happen for a valid
/// sprite.
pub fn flatten(s: &mut Sprite) -> Result<LayerId> {
    flatten_with(s, false)
}

/// Like [`flatten`], but layers hidden at the top level stay as they are, where they
/// were; the flattened layer takes the place of the lowest visible one. When the
/// background layer is flattened, the new layer is the background.
///
/// # Errors
///
/// See [`flatten`].
pub fn flatten_keep_hidden(s: &mut Sprite) -> Result<LayerId> {
    flatten_with(s, true)
}

fn flatten_with(s: &mut Sprite, keep_hidden: bool) -> Result<LayerId> {
    s.begin("flatten");
    let result = (|| {
        let frames: Vec<Image> = (0..s.frame_count()).map(|f| frame_native(s, f)).collect();
        let root: Vec<LayerId> = s.children(None).to_vec();
        let shown = |s: &Sprite, l: LayerId| s.layer(l).is_some_and(|x| x.visible);
        let old: Vec<LayerId> = if keep_hidden {
            root.iter().copied().filter(|&l| shown(s, l)).collect()
        } else {
            root.clone()
        };
        let was_background = s.background_layer().is_some_and(|b| old.contains(&b));
        // Where the lowest flattened layer was, so hidden layers keep their order.
        let at = root
            .iter()
            .position(|l| old.contains(l))
            .unwrap_or(root.len());
        if was_background {
            s.set_background_layer(None)?;
        }
        let flat = s.add_layer("Flattened", None, at)?;
        let (w, h) = s.size();
        let all = Rect::new(0, 0, w, h);
        let clear = s.clear();
        for (f, native) in frames.iter().enumerate() {
            if native.content(clear).is_none() {
                continue;
            }
            let id = s.ensure_cel(flat, f, all)?;
            if let Some(img) = s.edit(id, all) {
                img.blit(native, 0, 0);
            }
        }
        for l in old {
            s.remove_layer(l)?;
        }
        if was_background && s.children(None).first() == Some(&flat) {
            s.set_background_layer(Some(flat))?;
        }
        Ok(flat)
    })();
    match result {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(s: &mut Sprite, l: LayerId, r: Rect, c: [u8; 4]) {
        s.begin("fill");
        let id = s.ensure_cel(l, 0, r).unwrap();
        let at = *s.cel(l, 0).unwrap();
        let v = s.value(c);
        let local = r.shift(-at.x, -at.y);
        let img = s.edit(id, local).unwrap();
        for y in local.y..local.bottom() {
            for x in local.x..local.right() {
                img.set(x, y, v);
            }
        }
        s.commit();
    }

    fn px(img: &Image, x: i32, y: i32) -> [u8; 4] {
        color::unpack(img.get(x, y).unwrap())
    }

    #[test]
    fn layers_stack_with_their_modes() {
        let mut s = Sprite::new(4, 1, ColorMode::Rgba).unwrap();
        let bottom = s.image_layers()[0];
        fill(&mut s, bottom, Rect::new(0, 0, 3, 1), [200, 100, 50, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        fill(&mut s, top, Rect::new(1, 0, 3, 1), [100, 200, 50, 255]);
        s.set_layer(top, None, None, None, Some(Blend::Multiply))
            .unwrap();
        let out = frame_image(&s, 0);
        assert_eq!(px(&out, 0, 0), [200, 100, 50, 255]);
        assert_eq!(px(&out, 1, 0), [78, 78, 10, 255]);
        assert_eq!(px(&out, 3, 0), [100, 200, 50, 255]);
        s.set_layer(top, Some(false), None, None, None).unwrap();
        assert_eq!(px(&frame_image(&s, 0), 1, 0), [200, 100, 50, 255]);
    }

    #[test]
    fn pass_through_groups_blend_their_layers_onto_what_is_below() {
        // Blue base; in a group, a multiply layer of red. As one picture, the group is
        // plain red (multiply over nothing) and covers the blue; passing through, the
        // red multiplies the blue into black.
        let mut s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        fill(&mut s, base, Rect::new(0, 0, 1, 1), [0, 0, 255, 255]);
        let g = s.add_group("g", None, 1).unwrap();
        let a = s.add_layer("a", Some(g), 0).unwrap();
        fill(&mut s, a, Rect::new(0, 0, 1, 1), [255, 0, 0, 255]);
        s.set_layer(a, None, None, None, Some(Blend::Multiply))
            .unwrap();
        assert_eq!(px(&frame_image(&s, 0), 0, 0), [255, 0, 0, 255]);
        s.set_pass_through(g, true).unwrap();
        assert_eq!(px(&frame_image(&s, 0), 0, 0), [0, 0, 0, 255]);
        // Nested: an isolated group inside a pass through one still blends as one.
        let inner = s.add_group("inner", Some(g), 1).unwrap();
        let b = s.add_layer("b", Some(inner), 0).unwrap();
        fill(&mut s, b, Rect::new(0, 0, 1, 1), [0, 255, 0, 255]);
        s.set_layer(inner, None, None, Some(128), None).unwrap();
        let c = px(&frame_image(&s, 0), 0, 0);
        assert!((127..=129).contains(&c[1]) && c[0] == 0, "{c:?}");
        // The group's opacity reaches each of its layers.
        s.set_layer(inner, Some(false), None, None, None).unwrap();
        s.set_layer(g, None, None, Some(0), None).unwrap();
        assert_eq!(
            px(&frame_image(&s, 0), 0, 0),
            [0, 0, 255, 255],
            "faded out entirely"
        );
        assert!(s.set_pass_through(a, true).is_err(), "only groups");
    }

    #[test]
    fn groups_are_blended_as_a_whole() {
        let mut s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        fill(&mut s, base, Rect::new(0, 0, 1, 1), [0, 0, 255, 255]);
        let g = s.add_group("g", None, 1).unwrap();
        let a = s.add_layer("a", Some(g), 0).unwrap();
        let b = s.add_layer("b", Some(g), 1).unwrap();
        fill(&mut s, a, Rect::new(0, 0, 1, 1), [255, 0, 0, 255]);
        fill(&mut s, b, Rect::new(0, 0, 1, 1), [0, 255, 0, 255]);
        s.set_layer(b, None, None, Some(128), None).unwrap();
        s.set_layer(g, None, None, Some(128), None).unwrap();
        // Inside the group: green at half over red gives (127, 128, 0). The group at
        // half over blue: (64, 64, 127).
        assert_eq!(px(&frame_image(&s, 0), 0, 0), [64, 64, 127, 255]);
    }

    #[test]
    fn partial_areas_leave_the_rest() {
        let mut s = Sprite::new(4, 4, ColorMode::Gray).unwrap();
        let l = s.image_layers()[0];
        fill(&mut s, l, Rect::new(0, 0, 4, 4), [255, 255, 255, 255]);
        let mut out = canvas(&s);
        out.fill(color::pack([9, 9, 9, 9]));
        frame(&s, 0, Rect::new(1, 1, 2, 2), &mut out);
        assert_eq!(px(&out, 0, 0), [9, 9, 9, 9]);
        assert_eq!(px(&out, 1, 1), [255, 255, 255, 255]);
    }

    /// Merging a multiply layer at a third opacity into an opaque normal layer, and
    /// flattening groups with their own opacity and modes, leave every pixel as seen.
    #[test]
    fn merge_and_flatten_keep_the_picture_with_modes() {
        let mut s = Sprite::new(3, 1, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        fill(&mut s, base, Rect::new(0, 0, 3, 1), [200, 120, 40, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        fill(&mut s, top, Rect::new(1, 0, 2, 1), [90, 200, 250, 255]);
        s.set_layer(top, None, None, Some(85), Some(Blend::Multiply))
            .unwrap();
        let g = s.add_group("g", None, 2).unwrap();
        let inner = s.add_layer("inner", Some(g), 0).unwrap();
        fill(&mut s, inner, Rect::new(2, 0, 1, 1), [10, 250, 10, 255]);
        s.set_layer(g, None, None, Some(128), Some(Blend::Screen))
            .unwrap();
        let seen = frame_image(&s, 0);
        let mut merged = s.snapshot();
        merge_down(&mut merged, top).unwrap();
        // The group still blends over the merged result.
        let close = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1);
        for x in 0..3 {
            let (a, b) = (px(&frame_image(&merged, 0), x, 0), px(&seen, x, 0));
            assert!(close(a, b), "merge, pixel {x}: {a:?} vs {b:?}");
        }
        let mut flat = s.snapshot();
        flatten(&mut flat).unwrap();
        for x in 0..3 {
            let (a, b) = (px(&frame_image(&flat, 0), x, 0), px(&seen, x, 0));
            assert!(close(a, b), "flatten, pixel {x}: {a:?} vs {b:?}");
        }
        assert_eq!(flat.image_layers().len(), 1);
    }

    #[test]
    fn flatten_can_keep_hidden_layers_and_the_background() {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        fill(&mut s, base, Rect::new(0, 0, 2, 1), [255, 255, 255, 255]);
        s.set_background_layer(Some(base)).unwrap();
        let hidden = s.add_layer("sketch", None, 1).unwrap();
        fill(&mut s, hidden, Rect::new(0, 0, 1, 1), [0, 0, 0, 255]);
        s.set_layer(hidden, Some(false), None, None, None).unwrap();
        let ink = s.add_layer("ink", None, 2).unwrap();
        fill(&mut s, ink, Rect::new(1, 0, 1, 1), [255, 0, 0, 255]);
        let seen = frame_image(&s, 0);
        let flat = flatten_keep_hidden(&mut s).unwrap();
        assert_eq!(
            s.children(None),
            [flat, hidden],
            "the hidden sketch stays, above"
        );
        assert_eq!(
            s.background_layer(),
            Some(flat),
            "the flattened layer is the background"
        );
        assert_eq!(frame_image(&s, 0), seen);
        s.undo();
        assert_eq!(s.children(None).len(), 3, "one undo step");
    }

    #[test]
    fn merge_down_and_flatten_keep_what_is_seen() {
        let mut s = Sprite::new(3, 2, ColorMode::Rgba).unwrap();
        let bottom = s.image_layers()[0];
        fill(&mut s, bottom, Rect::new(0, 0, 2, 2), [200, 100, 50, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        fill(&mut s, top, Rect::new(1, 0, 2, 1), [100, 200, 50, 255]);
        s.set_layer(top, None, None, None, Some(Blend::Screen))
            .unwrap();
        let seen = frame_image(&s, 0);
        assert_eq!(merge_down(&mut s, top).unwrap(), bottom);
        assert_eq!(s.image_layers(), [bottom]);
        assert_eq!(frame_image(&s, 0), seen);
        assert!(merge_down(&mut s, bottom).is_err());
        s.undo();
        assert_eq!(s.image_layers().len(), 2);
        let flat = flatten(&mut s).unwrap();
        assert_eq!(s.image_layers(), [flat]);
        assert_eq!(frame_image(&s, 0), seen);
        s.undo();
        assert_eq!(s.image_layers().len(), 2);
    }

    #[test]
    fn indexed_frames_keep_plain_indices() {
        let mut s = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        // Colors 1 and 2 are the same red: a plain pixel keeps whichever was used.
        let mut p = xd_art_doc::palette::Palette::new([
            [0, 0, 0, 0],
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
            [128, 0, 128, 255],
        ]);
        p.set_transparent(Some(0));
        s.set_palette(p).unwrap();
        let bottom = s.image_layers()[0];
        fill(&mut s, bottom, Rect::new(0, 0, 2, 1), [0, 0, 255, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        s.begin("draw");
        let id = s.ensure_cel(top, 0, Rect::new(1, 0, 2, 1)).unwrap();
        s.edit(id, Rect::new(0, 0, 2, 1)).unwrap().set(0, 0, 2);
        s.edit(id, Rect::new(0, 0, 2, 1)).unwrap().set(1, 0, 2);
        s.commit();
        let px = |s: &Sprite| frame_native(s, 0).pixels().collect::<Vec<_>>();
        assert_eq!(px(&s), [3, 2, 2]);
        // At half opacity the red over blue mixes to the purple entry; alone over
        // nothing it stays half transparent red, closest to red 1.
        s.set_layer(top, None, None, Some(128), None).unwrap();
        assert_eq!(px(&s), [3, 4, 1]);
        s.set_layer(top, None, None, Some(255), None).unwrap();
        let flat = flatten(&mut s).unwrap();
        assert_eq!(
            s.cel_image(flat, 0).unwrap().pixels().collect::<Vec<_>>(),
            [3, 2, 2]
        );
    }

    #[test]
    fn gray_comes_back_exactly() {
        let mut s = Sprite::new(1, 1, ColorMode::Gray).unwrap();
        let bottom = s.image_layers()[0];
        fill(&mut s, bottom, Rect::new(0, 0, 1, 1), [200, 200, 200, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        fill(&mut s, top, Rect::new(0, 0, 1, 1), [100, 100, 100, 255]);
        s.set_layer(top, None, None, None, Some(Blend::Multiply))
            .unwrap();
        let v = frame_native(&s, 0).at(0, 0);
        assert_eq!(v, color::gray(78, 255));
    }

    #[test]
    fn indexed_merges_pick_palette_colors() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        let p = xd_art_doc::palette::Palette::new([
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [128, 128, 128, 255],
        ]);
        s.set_palette(p).unwrap();
        let bottom = s.image_layers()[0];
        fill(&mut s, bottom, Rect::new(0, 0, 1, 1), [0, 0, 0, 255]);
        let top = s.add_layer("top", None, 1).unwrap();
        fill(&mut s, top, Rect::new(0, 0, 1, 1), [255, 255, 255, 255]);
        s.set_layer(top, None, None, Some(128), None).unwrap();
        merge_down(&mut s, top).unwrap();
        assert_eq!(s.cel_image(bottom, 0).unwrap().at(0, 0), 2);
    }
}
