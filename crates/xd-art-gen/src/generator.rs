//! The generator trait, cancellation, and the registry generators are found in.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use xd_art_doc::image::Image;

use crate::{Error, Result};

/// A number a generator takes, with its range and default.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// Short name, used on the command line and in recipes.
    pub name: String,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// Value when none is given.
    pub default: f64,
}

impl Param {
    /// A parameter from `min` to `max` starting at `default`.
    #[must_use]
    pub fn new(name: &str, min: f64, max: f64, default: f64) -> Self {
        Self {
            name: name.to_owned(),
            min,
            max,
            default,
        }
    }
}

/// A flag a long run checks now and then, so it can be stopped from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Asks the run to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether stopping was asked for.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// `Err(Cancelled)` once stopping was asked for.
    ///
    /// # Errors
    ///
    /// Stopping was asked for.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Something that makes an image from numbers.
///
/// A generator is given the size wanted, one value per [`Generator::params`] entry (in
/// that order, each within its range) and a seed. The same inputs give the same image.
/// It returns an RGBA image of exactly that size.
///
/// ```
/// use xd_art_doc::color::{ColorMode, pack};
/// use xd_art_doc::image::Image;
/// use xd_art_gen::generator::{Cancel, Generator, Param};
///
/// /// Fills everything with one gray.
/// struct Flat;
///
/// impl Generator for Flat {
///     fn name(&self) -> &str {
///         "flat"
///     }
///     fn params(&self) -> Vec<Param> {
///         vec![Param::new("gray", 0.0, 255.0, 128.0)]
///     }
///     fn generate(&self, size: (u32, u32), v: &[f64], _: u64, _: &Cancel) -> xd_art_gen::Result<Image> {
///         let mut img = Image::new(size.0, size.1, ColorMode::Rgba)?;
///         let g = v[0] as u8;
///         img.fill(pack([g, g, g, 255]));
///         Ok(img)
///     }
/// }
///
/// let img = Flat.generate((4, 2), &[10.0], 0, &Cancel::default())?;
/// assert_eq!(img.get(3, 1), Some(pack([10, 10, 10, 255])));
/// # Ok::<(), xd_art_gen::Error>(())
/// ```
pub trait Generator: Send + Sync {
    /// Short name, unique in a registry.
    fn name(&self) -> &str;

    /// The numbers it takes.
    fn params(&self) -> Vec<Param>;

    /// Makes the image.
    ///
    /// # Errors
    ///
    /// A value out of range, a size the document refuses, cancellation, or a failure of
    /// the generator itself.
    fn generate(
        &self,
        size: (u32, u32),
        values: &[f64],
        seed: u64,
        cancel: &Cancel,
    ) -> Result<Image>;
}

/// `values` filled in with defaults and checked against `params`.
///
/// # Errors
///
/// More values than parameters, or a value outside its range.
pub fn values(params: &[Param], given: &[f64]) -> Result<Vec<f64>> {
    if given.len() > params.len() {
        return Err(Error::Invalid("too many values"));
    }
    params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let v = given.get(i).copied().unwrap_or(p.default);
            if v.is_finite() && v >= p.min && v <= p.max {
                Ok(v)
            } else {
                Err(Error::Invalid("value out of range"))
            }
        })
        .collect()
}

/// Generators by name.
#[derive(Default)]
pub struct Registry {
    list: Vec<Box<dyn Generator>>,
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `g`, replacing one with the same name.
    pub fn register(&mut self, g: Box<dyn Generator>) {
        self.list.retain(|o| o.name() != g.name());
        self.list.push(g);
    }

    /// The generator called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&dyn Generator> {
        self.list
            .iter()
            .find(|g| g.name() == name)
            .map(AsRef::as_ref)
    }

    /// Every name, in the order they were added.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|g| g.name())
    }

    /// Runs generator `name` with `given` values (missing ones take their defaults).
    ///
    /// # Errors
    ///
    /// No such generator, a bad value, or the generator failed.
    pub fn run(
        &self,
        name: &str,
        size: (u32, u32),
        given: &[f64],
        seed: u64,
        cancel: &Cancel,
    ) -> Result<Image> {
        let g = self.get(name).ok_or(Error::Invalid("generator name"))?;
        let v = values(&g.params(), given)?;
        cancel.check()?;
        let img = g.generate(size, &v, seed, cancel)?;
        if (img.width(), img.height()) != size || img.mode() != xd_art_doc::color::ColorMode::Rgba {
            return Err(Error::Invalid("generator result size or mode"));
        }
        Ok(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    struct Fill(&'static str, u8);

    impl Generator for Fill {
        fn name(&self) -> &str {
            self.0
        }
        fn params(&self) -> Vec<Param> {
            vec![Param::new("alpha", 0.0, 255.0, 255.0)]
        }
        fn generate(&self, size: (u32, u32), v: &[f64], _: u64, cancel: &Cancel) -> Result<Image> {
            cancel.check()?;
            let mut img = Image::new(size.0, size.1, ColorMode::Rgba)?;
            let a = if v[0] >= 255.0 { 255 } else { 0 };
            img.fill(pack([self.1, 0, 0, a]));
            Ok(img)
        }
    }

    #[test]
    fn the_registry_finds_runs_and_replaces() {
        let mut r = Registry::new();
        r.register(Box::new(Fill("red", 200)));
        r.register(Box::new(Fill("dark", 20)));
        r.register(Box::new(Fill("red", 255)));
        assert_eq!(r.names().collect::<Vec<_>>(), ["dark", "red"]);
        let img = r.run("red", (2, 2), &[], 0, &Cancel::default()).unwrap();
        assert_eq!(img.get(1, 1), Some(pack([255, 0, 0, 255])));
        assert!(r.run("blue", (2, 2), &[], 0, &Cancel::default()).is_err());
        assert!(
            r.run("red", (2, 2), &[300.0], 0, &Cancel::default())
                .is_err()
        );
        assert!(
            r.run("red", (2, 2), &[1.0, 2.0], 0, &Cancel::default())
                .is_err()
        );
    }

    #[test]
    fn cancelling_stops_a_run() {
        let mut r = Registry::new();
        r.register(Box::new(Fill("red", 1)));
        let c = Cancel::default();
        let other = c.clone();
        other.cancel();
        assert!(matches!(
            r.run("red", (2, 2), &[], 0, &c),
            Err(Error::Cancelled)
        ));
    }
}
