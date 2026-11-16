//! Conversions that follow a user changing settings, as Convert's preview does.
//!
//! One engine pipeline is kept between runs, so a change late in the chain (the
//! dithering) does not redo the early stages (sampling). Each new request cancels the
//! one running and gets a ticket; a result is used only if its ticket is still the
//! newest, so an older result never replaces a newer one.

use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use xd_art_core::pipeline::Pipeline;
use xd_art_core::settings::{Settings, Size};
use xd_art_doc::image::Image;

use crate::convert::{from_engine, to_engine};
use crate::generator::Cancel;
use crate::{Error, Result};

/// One request: the work to do and how to tell whether it still matters.
#[derive(Clone)]
pub struct Ticket {
    /// Increases with every request.
    pub number: u64,
    /// Stops this request.
    pub cancel: Cancel,
    pipeline: Arc<Mutex<Pipeline>>,
}

/// The requests of one preview.
#[derive(Default)]
pub struct Live {
    pipeline: Arc<Mutex<Pipeline>>,
    number: u64,
    cancel: Option<Cancel>,
}

impl Live {
    /// A new request; the one before it is cancelled.
    pub fn request(&mut self) -> Ticket {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.number += 1;
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        Ticket {
            number: self.number,
            cancel,
            pipeline: self.pipeline.clone(),
        }
    }

    /// Whether `t` is the newest request, so its result may be shown.
    #[must_use]
    pub fn is_current(&self, t: &Ticket) -> bool {
        t.number == self.number
    }

    /// Cancels whatever runs.
    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
    }
}

/// A number for the source image, so the pipeline knows when it changed.
fn id(img: &Image) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (img.width(), img.height(), img.bytes()).hash(&mut h);
    h.finish()
}

impl Ticket {
    /// Converts `src` to `size` with `settings` on the shared pipeline. Meant to run
    /// off the interface thread; it waits for an earlier run still holding the
    /// pipeline, which stops soon since it was cancelled.
    ///
    /// # Errors
    ///
    /// The run was cancelled, or the engine failed.
    pub fn run(&self, src: &Image, settings: &Settings, size: (u32, u32)) -> Result<Image> {
        let mut s = settings.clone();
        s.sample.size = Size::Absolute {
            width: size.0,
            height: size.1,
            keep_aspect: false,
        };
        let engine = to_engine(src)?;
        let mut p = self.pipeline.lock().unwrap_or_else(PoisonError::into_inner);
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        p.run(&engine, id(src), &s, &self.cancel)?;
        from_engine(
            p.output()
                .ok_or(Error::Invalid("conversion without output"))?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::settings::DitherMode;
    use xd_art_doc::color::{ColorMode, pack};

    fn source() -> Image {
        let mut img = Image::new(32, 32, ColorMode::Rgba).unwrap();
        for y in 0..32 {
            for x in 0..32 {
                img.put(
                    x,
                    y,
                    pack([
                        u8::try_from(x * 8).unwrap(),
                        u8::try_from(y * 8).unwrap(),
                        60,
                        255,
                    ]),
                );
            }
        }
        img
    }

    #[test]
    fn a_newer_request_makes_the_older_stale_and_cancelled() {
        let mut live = Live::default();
        let a = live.request();
        let b = live.request();
        assert!(!live.is_current(&a));
        assert!(live.is_current(&b));
        assert!(a.cancel.is_cancelled());
        assert!(matches!(
            a.run(&source(), &Settings::default(), (8, 8)),
            Err(Error::Cancelled)
        ));
        assert_eq!(
            b.run(&source(), &Settings::default(), (8, 8))
                .unwrap()
                .width(),
            8
        );
    }

    #[test]
    fn the_shared_pipeline_gives_the_same_pixels_as_a_fresh_one() {
        let mut live = Live::default();
        let src = source();
        let mut s = Settings::default();
        live.request().run(&src, &s, (8, 8)).unwrap();
        s.dither.mode = DitherMode::Bayer4;
        let cached = live.request().run(&src, &s, (8, 8)).unwrap();
        let fresh = crate::convert::convert(&src, &s, (8, 8), &Cancel::new()).unwrap();
        assert_eq!(cached, fresh);
    }
}
