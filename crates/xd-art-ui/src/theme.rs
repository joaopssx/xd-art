//! Every color, size and font of the interface.
//!
//! All four themes are dark. `Dark` uses the base tokens; the others shift them: `Darker`
//! toward black, `Midnight` toward blue, `Plum` toward purple. The accent and the state
//! colors stay recognizable in all of them.

use std::sync::Arc;

use gpui::{App, Font, FontFeatures, FontWeight, Global, Hsla, Pixels, Rgba, px, rgb};
use xd_art_text::mark;

/// One theme's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Window background, behind the image.
    pub base: Rgba,
    /// Side panels and bars.
    pub panel: Rgba,
    /// Controls and popovers on top of panels.
    pub elevated: Rgba,
    /// Lines between areas and around controls.
    pub border: Rgba,
    /// Main text.
    pub text: Rgba,
    /// Labels, hints, the footer.
    pub muted: Rgba,
    /// Selection, focus, active controls, links on hover.
    pub accent: Rgba,
    /// Errors.
    pub danger: Rgba,
    /// Finished, saved.
    pub success: Rgba,
    /// Studio: the area around the sprite.
    pub canvas: Rgba,
    /// Studio: the two squares of the checkerboard behind transparent pixels.
    pub checker: [Rgba; 2],
    /// Studio: pixel grid lines.
    pub grid: Rgba,
    /// Studio: the selection outline, drawn alternating with `base`.
    pub selection: Rgba,
    /// Studio: background of the active layer's row.
    pub active_layer: Rgba,
    /// Studio: guides and their marks on the rulers.
    pub guide: Rgba,
}

/// The theme variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Variant {
    /// The base tokens.
    #[default]
    Dark,
    /// Closer to black, for dim rooms.
    Darker,
    /// Blue tinted.
    Midnight,
    /// Purple tinted.
    Plum,
}

impl Variant {
    /// Every variant, in menu order.
    pub const ALL: [Self; 4] = [Self::Dark, Self::Darker, Self::Midnight, Self::Plum];

    /// Name for menus and the config file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => mark("dark"),
            Self::Darker => mark("darker"),
            Self::Midnight => mark("midnight"),
            Self::Plum => mark("plum"),
        }
    }

    /// The variant's index, stored in the config file.
    pub fn index(self) -> u8 {
        Self::ALL.iter().position(|v| *v == self).unwrap_or(0) as u8
    }

    /// The variant at `i`, falling back to the default.
    pub fn from_index(i: u8) -> Self {
        Self::ALL.get(usize::from(i)).copied().unwrap_or_default()
    }

    /// The colors.
    pub fn palette(self) -> Palette {
        let shared = |base, panel, elevated, border, canvas, active| Palette {
            base: rgb(base),
            panel: rgb(panel),
            elevated: rgb(elevated),
            border: rgb(border),
            text: rgb(0x00df_e2ec),
            muted: rgb(0x008b_91a5),
            accent: rgb(0x008b_7cf6),
            danger: rgb(0x00e5_626f),
            success: rgb(0x005e_c28f),
            canvas: rgb(canvas),
            checker: [rgb(0x001e_2028), rgb(0x0016_181f)],
            grid: rgb(0x0030_3442),
            selection: rgb(0x00e8_e9f0),
            active_layer: rgb(active),
            guide: rgb(0x0046_c8d8),
        };
        match self {
            Self::Dark => shared(
                0x000e_0f14,
                0x0014_161d,
                0x001a_1d26,
                0x0026_2a36,
                0x000a_0b0f,
                0x0026_2245,
            ),
            Self::Darker => shared(
                0x0007_0809,
                0x000c_0d11,
                0x0012_141a,
                0x001c_1f28,
                0x0004_0506,
                0x001f_1b3b,
            ),
            Self::Midnight => shared(
                0x000a_0f1c,
                0x000f_1526,
                0x0015_1d33,
                0x0021_2c4a,
                0x0007_0b15,
                0x0022_2350,
            ),
            Self::Plum => shared(
                0x0011_0d17,
                0x0018_1220,
                0x0020_182b,
                0x0030_2540,
                0x000c_0911,
                0x002e_2148,
            ),
        }
    }
}

/// Text sizes. Four, and nothing in between, all times the text scale.
pub mod size {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::{Pixels, px};

    /// The text scales offered, in percent.
    pub const SCALES: [u32; 4] = [100, 125, 150, 200];

    static SCALE: AtomicU32 = AtomicU32::new(100);

    /// Sets the text scale, in percent; values not offered fall back to 100.
    pub fn set_scale(percent: u32) {
        let p = if SCALES.contains(&percent) {
            percent
        } else {
            100
        };
        SCALE.store(p, Ordering::Relaxed);
    }

    /// The text scale, in percent.
    #[must_use]
    pub fn scale() -> u32 {
        SCALE.load(Ordering::Relaxed)
    }

    /// `base` logical pixels times the text scale.
    #[must_use]
    pub fn scaled(base: f32) -> Pixels {
        px(base * scale() as f32 / 100.0)
    }

    /// Footer, status bar, hints.
    pub fn small() -> Pixels {
        scaled(11.0)
    }
    /// Labels and values.
    pub fn body() -> Pixels {
        scaled(12.5)
    }
    /// Panel titles.
    pub fn title() -> Pixels {
        scaled(13.5)
    }
    /// The empty state.
    pub fn large() -> Pixels {
        scaled(17.0)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn text_follows_the_scale_and_unknown_scales_fall_back() {
            set_scale(150);
            assert_eq!(body(), px(18.75));
            set_scale(133);
            assert_eq!(scale(), 100);
            assert_eq!(small(), px(11.0));
        }
    }
}

/// A font family chosen by a theme of one's own, in place of the platform's.
static FAMILY: std::sync::RwLock<Option<gpui::SharedString>> = std::sync::RwLock::new(None);

/// Uses `family` for the interface, or the platform's UI font again with `None`. A
/// family that is not installed falls back to gpui's fallback fonts.
pub fn set_ui_family(family: Option<&str>) {
    if let Ok(mut f) = FAMILY.write() {
        *f = family.map(|s| gpui::SharedString::from(s.to_owned()));
    }
}

fn family() -> gpui::SharedString {
    FAMILY
        .read()
        .ok()
        .and_then(|f| f.clone())
        .unwrap_or_else(|| UI_FAMILY.into())
}

/// The interface font: the platform's own UI font, or a theme's. See
/// `docs/decisions.md` for why no font is embedded.
pub fn ui_font() -> Font {
    gpui::font(family())
}

/// The UI font with tabular figures, so numbers in fields do not jump around as they
/// change.
pub fn number_font() -> Font {
    Font {
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        weight: FontWeight::NORMAL,
        ..gpui::font(family())
    }
}

#[cfg(target_os = "windows")]
const UI_FAMILY: &str = "Segoe UI";
#[cfg(target_os = "macos")]
const UI_FAMILY: &str = ".SystemUIFont";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const UI_FAMILY: &str = "Noto Sans";

/// The current theme, as a gpui global.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Which variant.
    pub variant: Variant,
    /// Its colors.
    pub c: Palette,
    /// The colors of a theme of one's own, before any accent taken from an image.
    pub custom: Option<Palette>,
}

impl Global for Theme {}

impl Theme {
    /// Installs `variant` as the current theme.
    pub fn set(variant: Variant, cx: &mut App) {
        cx.set_global(Theme {
            variant,
            c: variant.palette(),
            custom: None,
        });
    }

    /// Installs `variant` with `accent` in place of its own accent color.
    /// A theme of one's own in use keeps its colors, with only the accent changed.
    pub fn set_accent(variant: Variant, accent: Option<Rgba>, cx: &mut App) {
        let custom = Self::get(cx).custom;
        let mut c = custom.unwrap_or_else(|| variant.palette());
        if let Some(a) = accent {
            c.accent = a;
        }
        cx.set_global(Theme { variant, c, custom });
    }

    /// Installs colors of one's own, `variant` being the built-in theme they came from.
    pub fn set_custom(variant: Variant, c: Palette, cx: &mut App) {
        cx.set_global(Theme {
            variant,
            c,
            custom: Some(c),
        });
    }

    /// The current theme.
    pub fn get(cx: &App) -> Theme {
        cx.try_global::<Theme>().copied().unwrap_or(Theme {
            variant: Variant::Dark,
            c: Variant::Dark.palette(),
            custom: None,
        })
    }
}

/// Relative luminance, as WCAG defines it.
pub fn luminance(c: Rgba) -> f32 {
    let lin = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio between two colors.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// An accent color taken from `colors`: the most saturated one that still has 4.5:1
/// contrast with every surface of `p`. `None` when no color qualifies, which keeps the
/// theme's own accent.
pub fn accent_from(colors: &[[u8; 3]], p: &Palette) -> Option<Rgba> {
    colors
        .iter()
        .map(|c| rgb(u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])))
        .filter(|c| {
            [p.base, p.panel, p.elevated]
                .iter()
                .all(|bg| contrast(*c, *bg) >= 4.5)
        })
        .map(|c| {
            let max = c.r.max(c.g).max(c.b);
            let min = c.r.min(c.g).min(c.b);
            (max - min, c)
        })
        .filter(|(sat, _)| *sat > 0.25)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

/// `color` with alpha `a`, for hover and pressed states.
pub fn alpha(color: Rgba, a: f32) -> Hsla {
    let mut h: Hsla = color.into();
    h.a = a;
    h
}

/// Whether the system asks for fewer animations. On Windows that is "Show animations in
/// Windows" turned off (`SPI_GETCLIENTAREAANIMATION`); elsewhere gpui does not expose
/// the setting, so only the app's own switch (Ctrl+Shift+M) applies. Read once.
pub fn system_reduced_motion() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(read_system_reduced_motion)
}

#[cfg(windows)]
fn read_system_reduced_motion() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, ini: u32) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut on: i32 = 1;
    // SAFETY: for this action the third argument must point to a BOOL (an i32) that the
    // call writes; `on` is one and lives across the call.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &raw mut on, 0) };
    ok != 0 && on == 0
}

#[cfg(not(windows))]
fn read_system_reduced_motion() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Rgba) -> f32 {
        let lin = |v: f32| {
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_meets_wcag_aa_on_every_surface() {
        for v in Variant::ALL {
            let p = v.palette();
            for bg in [p.base, p.panel, p.elevated] {
                assert!(
                    contrast(p.text, bg) >= 4.5,
                    "{v:?} text {}",
                    contrast(p.text, bg)
                );
                assert!(
                    contrast(p.muted, bg) >= 4.5,
                    "{v:?} muted {}",
                    contrast(p.muted, bg)
                );
                assert!(
                    contrast(p.accent, bg) >= 4.5,
                    "{v:?} accent {}",
                    contrast(p.accent, bg)
                );
                assert!(
                    contrast(p.danger, bg) >= 4.5,
                    "{v:?} danger {}",
                    contrast(p.danger, bg)
                );
            }
        }
    }

    #[test]
    fn studio_tokens_stay_dark() {
        for v in Variant::ALL {
            let p = v.palette();
            for c in [p.canvas, p.checker[0], p.checker[1], p.grid, p.active_layer] {
                assert!(luminance(c) < 0.05, "{v:?} {c:?}");
            }
            // The active row is still readable and the selection stands out.
            assert!(contrast(p.text, p.active_layer) >= 4.5, "{v:?}");
            assert!(contrast(p.selection, p.canvas) >= 7.0, "{v:?}");
        }
    }

    #[test]
    fn accent_from_palette_respects_contrast() {
        let p = Variant::Dark.palette();
        // Dark navy fails the contrast check; the bright orange wins over the gray.
        let picked = accent_from(
            &[[0x1d, 0x2b, 0x53], [0xc2, 0xc3, 0xc7], [0xff, 0xa3, 0x00]],
            &p,
        )
        .unwrap();
        assert_eq!(picked, rgb(0x00ff_a300));
        assert!(accent_from(&[[0x10, 0x10, 0x10], [0x80, 0x80, 0x80]], &p).is_none());
    }

    #[test]
    fn variants_round_trip_by_index() {
        for v in Variant::ALL {
            assert_eq!(Variant::from_index(v.index()), v);
        }
        assert_eq!(Variant::from_index(200), Variant::Dark);
    }

    #[test]
    fn system_motion_setting_can_be_read() {
        // The answer depends on the machine; the call must work and stay the same.
        assert_eq!(system_reduced_motion(), system_reduced_motion());
    }
}
