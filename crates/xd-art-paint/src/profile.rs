//! A sprite's color profile: kept in its metadata under [`KEY`], assigned (the numbers
//! stay, their meaning changes) or converted to (the numbers change, the look stays).

use std::collections::HashSet;

use xd_art_core::profile::{Profile, convert};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::sprite::Sprite;

use crate::Result;

/// The metadata key the profile is kept under.
pub const KEY: &str = "color-profile";

/// The sprite's profile: sRGB when none was ever set, and "none" for a name this
/// version does not know.
#[must_use]
pub fn profile(s: &Sprite) -> Profile {
    s.meta()
        .iter()
        .find(|(k, _)| k == KEY)
        .map_or(Profile::Srgb, |(_, v)| {
            Profile::from_name(v).unwrap_or(Profile::None)
        })
}

/// Says the sprite's numbers are in `p`, without changing them, as one undo step.
pub fn assign(s: &mut Sprite, p: Profile) {
    s.set_meta(KEY, p.name());
}

/// Changes every pixel (or, in an indexed sprite, every palette color) so the sprite
/// looks the same in `to` as it did in its profile, and assigns `to`, as one undo step.
/// Returns how many pixels or palette colors changed.
///
/// # Errors
///
/// The sprite refused a change; nothing changes then.
pub fn convert_to(s: &mut Sprite, to: Profile) -> Result<usize> {
    let from = profile(s);
    s.begin("convert color profile");
    let mut changed = 0;
    if s.mode() == ColorMode::Indexed {
        for i in 0..s.palette().len() {
            let c = s.palette().get(i);
            let n = convert(c, from, to);
            if n != c {
                s.set_palette_color(i, n);
                changed += 1;
            }
        }
    } else {
        let mut seen = HashSet::new();
        let cels: Vec<_> = s
            .image_layers()
            .into_iter()
            .flat_map(|l| (0..s.frame_count()).map(move |f| (l, f)))
            .filter_map(|(l, f)| s.cel(l, f).map(|c| c.image))
            .filter(|id| seen.insert(*id))
            .collect();
        for id in cels {
            let Some(img) = s.image(id) else {
                continue;
            };
            let (w, h) = (img.width(), img.height());
            let new: Vec<(i32, i32, u32)> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .filter_map(|(x, y)| {
                    let v = img.get(x, y)?;
                    let c = s.rgba(v);
                    let n = s.value(convert(c, from, to));
                    (n != v).then_some((x, y, n))
                })
                .collect();
            changed += new.len();
            if let Some(target) = s.edit(id, Rect::new(0, 0, w, h)) {
                for (x, y, v) in new {
                    target.set(x, y, v);
                }
            }
        }
    }
    s.set_meta(KEY, to.name());
    s.commit();
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{pack, unpack};

    fn sprite() -> Sprite {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let all = Rect::new(0, 0, 2, 1);
        let id = s.ensure_cel(l, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        img.set(0, 0, pack([200, 120, 40, 255]));
        img.set(1, 0, pack([30, 60, 90, 128]));
        s.clear_history();
        s
    }

    fn pixels(s: &Sprite) -> Vec<[u8; 4]> {
        let l = s.image_layers()[0];
        let img = s.cel_image(l, 0).unwrap();
        (0..2).map(|x| unpack(img.at(x, 0))).collect()
    }

    #[test]
    fn a_new_sprite_is_srgb_and_assigning_keeps_the_pixels() {
        let mut s = sprite();
        assert_eq!(profile(&s), Profile::Srgb);
        let before = pixels(&s);
        assign(&mut s, Profile::DisplayP3);
        assert_eq!(profile(&s), Profile::DisplayP3);
        assert_eq!(pixels(&s), before);
        s.set_meta(KEY, "something-else");
        assert_eq!(profile(&s), Profile::None);
    }

    #[test]
    fn converting_there_and_back_comes_close_and_is_one_step() {
        let mut s = sprite();
        let before = pixels(&s);
        assert_eq!(convert_to(&mut s, Profile::LinearSrgb).unwrap(), 2);
        assert_eq!(profile(&s), Profile::LinearSrgb);
        assert_ne!(pixels(&s), before);
        assert_eq!(
            s.history().done().collect::<Vec<_>>(),
            ["convert color profile"]
        );
        convert_to(&mut s, Profile::Srgb).unwrap();
        for (a, b) in pixels(&s).iter().zip(&before) {
            assert!((0..4).all(|i| a[i].abs_diff(b[i]) <= 4), "{a:?} {b:?}");
        }
        s.undo();
        s.undo();
        assert_eq!(pixels(&s), before);
    }
}
