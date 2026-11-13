//! `.xda` loading must refuse bad input, never panic, and stay within its limits.
#![no_main]

use libfuzzer_sys::fuzz_target;
use xd_art_fmt::container::Limits;

fuzz_target!(|data: &[u8]| {
    let limits = Limits { bytes: 16 << 20, chunks: 4096, side: 1024 };
    let _ = xd_art_fmt::xda::load(data, &limits);
});
