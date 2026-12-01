//! `noise`: seeded gradient noise for document scripts, the same noise Studio's noise
//! generator makes.
//!
//! - `noise.sample(seed, x, y [, z [, w]])` is the raw noise at a point, -1 to 1;
//! - `noise.image{...}` makes an RGBA image from the generator's settings (`width`,
//!   `height`, `seed`, `scale`, `radius`, `origin = {x, y, z}`, `octaves`,
//!   `lacunarity`, `gain`, `levels`, `tile`, `low` and `high` colors) and, with
//!   `frames` (the loop's length), `frame` (which one) and `speed`, one frame of a
//!   loop.

use mlua::{Lua, Table, Value};
use xd_art_core::cancel::Cancel;
use xd_art_doc::color::unpack;
use xd_art_gen::noise::field::{Field, Kind, Motion};
use xd_art_gen::noise::fractal::Compose;
use xd_art_gen::noise::simplex::Simplex;

use super::image::LImage;
use super::{Shared, fail};

fn number(t: &Table, k: &str, default: f64, lo: f64, hi: f64) -> mlua::Result<f64> {
    match t.get::<Value>(k)? {
        Value::Nil => Ok(default),
        v => {
            let x = match v {
                Value::Integer(i) => i as f64,
                Value::Number(n) => n,
                _ => return Err(fail(format!("{k} must be a number"))),
            };
            if x.is_finite() && (lo..=hi).contains(&x) {
                Ok(x)
            } else {
                Err(fail(format!("{k} runs from {lo} to {hi}")))
            }
        }
    }
}

fn rgb(t: &Table, k: &str, default: [u8; 3]) -> mlua::Result<[u8; 3]> {
    Ok(match t.get::<Option<i64>>(k)? {
        Some(c) => {
            let [r, g, b, _] =
                unpack(u32::try_from(c).map_err(|_| fail(format!("{k} is not a color")))?);
            [r, g, b]
        }
        None => default,
    })
}

/// Puts the `noise` table in `lua`.
pub fn install(lua: &Lua, ctx: &Shared) -> mlua::Result<()> {
    let t = lua.create_table()?;
    t.set(
        "sample",
        lua.create_function(
            |_, (seed, x, y, z, w): (u64, f64, f64, Option<f64>, Option<f64>)| {
                let n = Simplex::new(seed);
                Ok(match (z, w) {
                    (None, _) => n.noise2(x, y),
                    (Some(z), None) => n.noise3(x, y, z),
                    (Some(z), Some(w)) => n.noise4(x, y, z, w),
                })
            },
        )?,
    )?;
    let c = ctx.clone();
    t.set(
        "image",
        lua.create_function(move |_, o: Table| {
            let mut f = Field {
                seed: number(&o, "seed", 0.0, 0.0, 4_294_967_295.0)? as u64,
                scale: number(&o, "scale", 32.0, 1.0, 512.0)?,
                radius: number(&o, "radius", 1.0, 0.1, 16.0)?,
                levels: number(&o, "levels", 0.0, 0.0, 32.0)? as u32,
                tile: o.get::<Option<bool>>("tile")?.unwrap_or(false),
                ..Field::default()
            };
            f.octaves.count = number(&o, "octaves", 4.0, 1.0, 16.0)? as u32;
            f.octaves.lacunarity = number(&o, "lacunarity", 2.0, 1.0, 4.0)?;
            f.octaves.gain = number(&o, "gain", 0.5, 0.0, 1.0)?;
            f.kind = match o.get::<Option<String>>("kind")?.as_deref() {
                None | Some("simplex") => Kind::Simplex,
                Some("grid") => Kind::Perlin,
                Some(_) => return Err(fail("kind is simplex or grid")),
            };
            let compose = o.get::<Option<String>>("compose")?;
            f.compose = match compose.as_deref() {
                None => Compose::Sum,
                Some(k) => Compose::ALL
                    .into_iter()
                    .find(|c| c.name() == k)
                    .ok_or_else(|| fail("compose is sum, folded or turbulence"))?,
            };
            f.stretch = number(&o, "stretch", 1.0, 1.0, 8.0)?;
            f.angle = number(&o, "angle", 0.0, 0.0, 180.0)?;
            f.contrast = number(&o, "contrast", 1.0, 0.0, 4.0)?;
            f.brightness = number(&o, "brightness", 0.0, -1.0, 1.0)?;
            f.loop_time = o.get::<Option<bool>>("loop")?.unwrap_or(false);
            // `repeat` is a word Lua keeps for itself, so the period is called `period`.
            if let Some(r) = o.get::<Option<Table>>("period")? {
                f.repeat = [
                    number(&r, "x", 0.0, 0.0, 4096.0)? as u32,
                    number(&r, "y", 0.0, 0.0, 4096.0)? as u32,
                ];
            }
            if let Some(origin) = o.get::<Option<Table>>("origin")? {
                for (i, k) in ["x", "y", "z"].into_iter().enumerate() {
                    f.origin[i] = number(&origin, k, 0.0, -10_000.0, 10_000.0)?;
                }
            }
            let size = (
                number(&o, "width", 64.0, 1.0, 4096.0)? as u32,
                number(&o, "height", 64.0, 1.0, 4096.0)? as u32,
            );
            let colors = (rgb(&o, "low", [0; 3])?, rgb(&o, "high", [255; 3])?);
            let frames = number(&o, "frames", 0.0, 0.0, f64::from(Motion::MOST))? as u32;
            let img = if frames > 0 {
                let frame = number(&o, "frame", 0.0, 0.0, f64::from(frames - 1))? as u32;
                let speed = number(&o, "speed", 2.0, 0.1, 20.0)?;
                let time = f64::from(frame) / f64::from(frames);
                f.render_moment(size, colors, (time, speed), &Cancel::new())
            } else {
                f.render(size, colors, &Cancel::new())
            }
            .map_err(|e| fail(e.to_string()))?;
            Ok(LImage::new(&c, img))
        })?,
    )?;
    lua.globals().set("noise", t)
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn scripts_sample_noise_and_make_images() {
        let o = go(r"
            local a = noise.sample(7, 1.5, 2.25)
            assert(a == noise.sample(7, 1.5, 2.25) and a >= -1 and a <= 1)
            assert(noise.sample(7, 0.5, 0.5, 0.5, 0.5) ~= nil)
            local img = noise.image{ width = 8, height = 4, seed = 3, levels = 2,
                low = color.rgba(0, 0, 0), high = color.rgba(255, 255, 255) }
            assert(img.width == 8 and img.height == 4)
            local seen = {}
            for y = 0, 3 do for x = 0, 7 do seen[img:get(x, y)] = true end end
            local n = 0
            for _ in pairs(seen) do n = n + 1 end
            print(n <= 2)
            local f0 = noise.image{ width = 4, height = 4, frames = 4, frame = 0 }
            local f4 = noise.image{ width = 4, height = 4, frames = 4, frame = 3 }
            print(f0.width)
        ")
        .unwrap();
        assert_eq!(o.log, ["true", "4"]);
        go("assert(noise.image{ width = 4, height = 4, kind = 'grid', compose = 'folded', period = { x = 4 } }.width == 4)")
            .unwrap();
        let f = go("noise.image{ compose = 'max' }").unwrap_err();
        assert!(f.message.contains("compose is"), "{}", f.message);
        let f = go("noise.image{ octaves = 99 }").unwrap_err();
        assert!(
            f.message.contains("octaves runs from 1 to 16"),
            "{}",
            f.message
        );
    }
}
