//! Builds a small sprite, saves it, and prints what the files look like inside: the
//! `.xda` header and chunk list, and the JSON of a sprite sheet. The output is what
//! `docs/studio/format-xda.md` shows.
//!
//! `cargo run -p xd-art-fmt --example anatomy`

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::Sprite;
use xd_art_doc::tag::{Direction, Tag};
use xd_art_fmt::container::{self, Limits};
use xd_art_fmt::sheet::{self, Layout, Sheet};
use xd_art_fmt::xda;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = Sprite::new(8, 8, ColorMode::Indexed)?;
    let mut p = Palette::new([[0, 0, 0, 0], [34, 32, 52, 255], [217, 87, 99, 255]]);
    p.set_transparent(Some(0));
    p.rename(2, "red");
    s.set_palette(p)?;
    let body = s.image_layers()[0];
    s.add_frame(1);
    for (f, r) in [(0, Rect::new(2, 2, 4, 4)), (1, Rect::new(3, 2, 4, 4))] {
        s.begin("draw");
        let id = s.ensure_cel(body, f, r)?;
        let at = s.cel(body, f).map(|c| (c.x, c.y)).unwrap_or_default();
        if let Some(img) = s.edit(id, r.shift(-at.0, -at.1)) {
            img.fill(2);
        }
        s.commit();
    }
    s.add_tag(Tag {
        name: "idle".into(),
        from: 0,
        to: 1,
        color: [217, 87, 99],
        direction: Direction::PingPong,
        repeat: 0,
    })?;

    let bytes = xda::save(&s);
    println!("{} bytes", bytes.len());
    let head: Vec<String> = bytes[..12].iter().map(|b| format!("{b:02x}")).collect();
    println!("header: {}", head.join(" "));
    let mut at = 12;
    while at + 9 <= bytes.len() {
        let kind = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        let flags = bytes[at + 4];
        let len = u32::from_le_bytes([bytes[at + 5], bytes[at + 6], bytes[at + 7], bytes[at + 8]])
            as usize;
        println!(
            "{:>4}  {}  {}  {len} bytes",
            at,
            container::name(kind),
            if flags & container::COMPRESSED != 0 {
                "zlib"
            } else {
                "raw "
            }
        );
        at += 9 + len + 4;
    }
    let back = xda::load(&bytes, &Limits::default())?;
    println!(
        "loads back: {}x{}, {} frames",
        back.size().0,
        back.size().1,
        back.frame_count()
    );

    let out = sheet::export(
        &s,
        &Sheet {
            layout: Layout::Horizontal,
            spacing: 1,
            ..Sheet::default()
        },
        "idle.png",
    )?;
    print!("{}", out.json);
    Ok(())
}
