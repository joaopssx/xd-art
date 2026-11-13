//! Palette files in every format must refuse bad input and never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use xd_art_fmt::container::Limits;
use xd_art_fmt::palette::{Format, read};

fuzz_target!(|data: &[u8]| {
    let limits = Limits { bytes: 16 << 20, chunks: 4096, side: 1024 };
    for f in [Format::Gpl, Format::Hex, Format::Pal, Format::Png] {
        let _ = read(data, f, &limits);
    }
});
