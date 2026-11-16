//! Generators that are programs: xd-art runs a program on the user's own machine and
//! reads the pixels it prints.
//!
//! The program is started as
//!
//! ```text
//! program [its own arguments] --width W --height H --seed S --NAME VALUE ...
//! ```
//!
//! with one `--NAME VALUE` pair per parameter, and must write exactly `W * H * 4` bytes
//! to its standard output: the pixels row by row, top to bottom, each as red, green,
//! blue and alpha. It exits with 0 when it worked; otherwise what it wrote to standard
//! error is reported. Nothing is sent anywhere else, and xd-art keeps no keys or
//! passwords for it: a program that needs them reads its own configuration.
//!
//! `examples/generators/stripes.rs` in the repository is a complete, harmless example.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Image;

use crate::generator::{Cancel, Generator, Param};
use crate::{Error, Result};

/// A program used as a generator.
#[derive(Clone, Debug, PartialEq)]
pub struct External {
    /// The name it is registered under.
    pub name: String,
    /// The program to run.
    pub program: PathBuf,
    /// Arguments given before the ones xd-art adds.
    pub args: Vec<String>,
    /// The parameters it takes.
    pub params: Vec<Param>,
}

impl External {
    /// The full argument list for one run.
    #[must_use]
    pub fn arguments(&self, size: (u32, u32), values: &[f64], seed: u64) -> Vec<String> {
        let mut a = self.args.clone();
        a.extend([
            "--width".into(),
            size.0.to_string(),
            "--height".into(),
            size.1.to_string(),
            "--seed".into(),
            seed.to_string(),
        ]);
        for (p, v) in self.params.iter().zip(values) {
            a.push(format!("--{}", p.name));
            a.push(v.to_string());
        }
        a
    }
}

/// The image in `bytes`, which must be exactly `w * h * 4` bytes of RGBA.
///
/// # Errors
///
/// The length is wrong.
pub fn read_pixels(size: (u32, u32), bytes: &[u8]) -> Result<Image> {
    let n = size.0 as usize * size.1 as usize * 4;
    if bytes.len() != n {
        return Err(Error::Invalid("program output length"));
    }
    let mut img = Image::new(size.0, size.1, ColorMode::Rgba)?;
    // An RGBA image keeps its pixels as red, green, blue, alpha bytes, as sent.
    img.bytes_mut().copy_from_slice(bytes);
    Ok(img)
}

impl Generator for External {
    fn name(&self) -> &str {
        &self.name
    }

    fn params(&self) -> Vec<Param> {
        self.params.clone()
    }

    fn generate(
        &self,
        size: (u32, u32),
        values: &[f64],
        seed: u64,
        cancel: &Cancel,
    ) -> Result<Image> {
        let mut child = Command::new(&self.program)
            .args(self.arguments(size, values, seed))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Program(format!("{}: {e}", self.program.display())))?;
        // Read both pipes on their own threads so a chatty program cannot block on a
        // full pipe while it is being waited for.
        let limit = u64::from(size.0) * u64::from(size.1) * 4 + 1;
        let out = child.stdout.take().map(|o| {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                o.take(limit).read_to_end(&mut b).ok();
                b
            })
        });
        let err = child.stderr.take().map(|e| {
            std::thread::spawn(move || {
                let mut s = String::new();
                e.take(4096).read_to_string(&mut s).ok();
                s
            })
        });
        let status = loop {
            if cancel.is_cancelled() {
                child.kill().ok();
                child.wait().ok();
                return Err(Error::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) => return Err(Error::Program(e.to_string())),
            }
        };
        let bytes = out.and_then(|t| t.join().ok()).unwrap_or_default();
        let msg = err.and_then(|t| t.join().ok()).unwrap_or_default();
        if !status.success() {
            return Err(Error::Program(format!("{status}: {}", msg.trim())));
        }
        read_pixels(size, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::pack;

    #[test]
    fn arguments_follow_the_documented_order() {
        let g = External {
            name: "stripes".into(),
            program: "stripes".into(),
            args: vec!["--fast".into()],
            params: vec![Param::new("band", 1.0, 64.0, 4.0)],
        };
        assert_eq!(
            g.arguments((8, 2), &[3.0], 9),
            [
                "--fast", "--width", "8", "--height", "2", "--seed", "9", "--band", "3"
            ]
        );
    }

    #[test]
    fn output_must_be_exactly_the_pixels() {
        let img = read_pixels((2, 1), &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        assert_eq!(img.get(1, 0), Some(pack([5, 6, 7, 8])));
        assert!(read_pixels((2, 1), &[1, 2, 3]).is_err());
        assert!(read_pixels((2, 1), &[0; 12]).is_err());
    }

    #[test]
    fn a_missing_program_is_an_error_not_a_panic() {
        let g = External {
            name: "none".into(),
            program: "this program does not exist".into(),
            args: Vec::new(),
            params: Vec::new(),
        };
        assert!(matches!(
            g.generate((1, 1), &[], 0, &Cancel::default()),
            Err(Error::Program(_))
        ));
    }
}
