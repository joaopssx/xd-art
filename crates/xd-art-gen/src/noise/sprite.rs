//! Noise pictures put into documents.

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;

use crate::Result;

/// A new RGBA sprite with one frame per picture of `frames` (all the same size), each
/// lasting `ms` milliseconds, its history empty.
///
/// # Errors
///
/// There are no frames, or the sprite refuses their size.
pub fn new_sprite(frames: &[Image], ms: u32) -> Result<Sprite> {
    let first = frames.first().ok_or(crate::Error::Invalid("frame count"))?;
    let (w, h) = (first.width(), first.height());
    let mut s = Sprite::new(w, h, ColorMode::Rgba)?;
    let l = s.image_layers()[0];
    let all = Rect::new(0, 0, w, h);
    for (i, img) in frames.iter().enumerate() {
        if i > 0 {
            s.add_frame(i);
        }
        let id = s.ensure_cel(l, i, all)?;
        if let Some(target) = s.edit(id, all) {
            target.blit(img, 0, 0);
        }
    }
    let ms = u16::try_from(ms.max(1)).unwrap_or(u16::MAX);
    s.set_duration(0..=frames.len() - 1, ms)?;
    s.clear_history();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::field::{Field, Motion};
    use xd_art_core::cancel::Cancel;

    #[test]
    fn every_frame_becomes_a_frame_of_the_sprite() {
        let m = Motion {
            frames: 3,
            fps: 10.0,
            ..Motion::default()
        };
        let frames = Field::default()
            .render_frames((8, 6), ([0; 3], [255; 3]), &m, &Cancel::new())
            .unwrap();
        let s = new_sprite(&frames, m.duration_ms()).unwrap();
        assert_eq!(s.size(), (8, 6));
        assert_eq!(s.frame_count(), 3);
        assert!(s.frames().iter().all(|x| x.duration == 100));
        let l = s.image_layers()[0];
        assert_eq!(s.cel_image(l, 2).unwrap().at(3, 3), frames[2].at(3, 3));
        assert_eq!(s.history().done().count(), 0);
        assert!(new_sprite(&[], 10).is_err());
    }
}
