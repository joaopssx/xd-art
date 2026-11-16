//! A generator program for xd-art: diagonal stripes in two colors.
//!
//! It follows the protocol in `crates/xd-art-gen/src/external.rs`: it reads
//! `--width`, `--height`, `--seed` and its own `--band` from the command line and
//! prints width * height * 4 bytes of RGBA. It reads no files and opens no
//! connections. Build and try it with:
//!
//! ```text
//! cargo build -p xd-art-gen --example stripes
//! target/debug/examples/stripes --width 8 --height 2 --seed 1 --band 2 > out.rgba
//! ```

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |name: &str, default: u64| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(default, |v| v as u64)
    };
    let (w, h) = (get("--width", 16), get("--height", 16));
    let band = get("--band", 4).max(1);
    let seed = get("--seed", 0);
    // The seed picks the two colors, so the same seed always gives the same stripes.
    let a = [(seed * 53 % 256) as u8, (seed * 97 % 256) as u8, 160, 255];
    let b = [30, 30, (seed * 31 % 256) as u8, 255];
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            out.extend_from_slice(if (x + y) / band % 2 == 0 { &a } else { &b });
        }
    }
    if std::io::stdout().write_all(&out).is_err() {
        std::process::exit(1);
    }
}
