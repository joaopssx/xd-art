//! The palette panel: one swatch per palette color, sized with minus and plus. A click
//! takes the color as foreground, a right click opens its menu (background, duplicate,
//! remove), and hovering shows the
//! hex value and how many pixels use it. Shift and click marks a ramp, the range the
//! shading ink and gradients use. Swatches can be dragged to a new place, and the
//! palette sorted (see `xd_art_paint::palette_sort`), keeping the picture or not. Palette
//! files (GIMP, hex lists, JASC-PAL and PNG) can be imported, exported, or dropped on
//! the panel; an indexed sprite's pixels take the closest new color.

use gpui::{AnyElement, Context, MouseButton, Rgba, Window, div, prelude::*, px};
use xd_art_doc::color::Rgba as Color;
use xd_art_doc::sprite::Sprite;
use xd_art_paint::palette_sort::{SortKey, order};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::picker::hex;

/// Smallest and largest swatch side.
pub const SIZES: (f32, f32) = (12.0, 40.0);

/// The swatch side after a step up or down.
#[must_use]
pub fn resize(size: f32, up: bool) -> f32 {
    let s = if up { size + 4.0 } else { size - 4.0 };
    s.clamp(SIZES.0, SIZES.1)
}

/// Space between swatches.
pub const GAP: f32 = 2.0;

/// The largest whole swatch side, within [`SIZES`], at which `count` swatches with
/// [`GAP`] between them fit in an area `w` by `h`; the smallest side when none does
/// (the panel then scrolls).
#[must_use]
pub fn fit(count: usize, w: f32, h: f32) -> f32 {
    if count == 0 || w <= 0.0 || h <= 0.0 {
        return SIZES.1;
    }
    let mut side = SIZES.1;
    while side > SIZES.0 {
        let cols = ((w + GAP) / (side + GAP)).floor().max(1.0) as usize;
        let rows = count.div_ceil(cols);
        if rows as f32 * (side + GAP) - GAP <= h {
            return side;
        }
        side -= 1.0;
    }
    SIZES.0
}

/// A sort key's name on its button.
fn key_name(k: SortKey) -> &'static str {
    match k {
        SortKey::Hue => mark("hue"),
        SortKey::Saturation => mark("saturation"),
        SortKey::Lightness => mark("lightness"),
        SortKey::Rgb => mark("rgb"),
        SortKey::Use => mark("most used"),
        SortKey::Whiteness => mark("whiteness"),
    }
}

/// `n` colors from `a` to `b`, both ends included, as one undo step at the end of the
/// palette. Returns the range they take.
///
/// # Errors
///
/// The palette has no room for them.
pub fn make_ramp(s: &mut Sprite, a: Color, b: Color, n: usize) -> Result<(u8, u8), String> {
    let n = n.max(2);
    if s.palette().len() + n > 256 {
        return Err("the palette is full".into());
    }
    s.begin("make ramp");
    let start = s.palette().len();
    for i in 0..n {
        let f = i as f32 / (n - 1) as f32;
        let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8;
        let c = [
            mix(a[0], b[0]),
            mix(a[1], b[1]),
            mix(a[2], b[2]),
            mix(a[3], b[3]),
        ];
        if let Err(e) = s.palette_insert(start + i, c) {
            s.rollback();
            return Err(e.to_string());
        }
    }
    s.commit();
    Ok((start as u8, (start + n - 1) as u8))
}

/// Recolors the entries strictly between `a` and `b` as an even blend from entry `a`
/// to entry `b`, as one undo step; the two ends stay. In an indexed sprite the pixels
/// using those entries change with them. Returns how many entries changed.
pub fn blend_between(s: &mut Sprite, a: u8, b: u8) -> usize {
    let (lo, hi) = (usize::from(a.min(b)), usize::from(a.max(b)));
    if hi >= s.palette().len() || hi - lo < 2 {
        return 0;
    }
    let (from, to) = (s.palette().get(lo), s.palette().get(hi));
    s.begin("blend colors");
    for k in lo + 1..hi {
        let f = (k - lo) as f32 / (hi - lo) as f32;
        let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8;
        s.set_palette_color(k, [0, 1, 2, 3].map(|i| mix(from[i], to[i])));
    }
    s.commit();
    hi - lo - 1
}

/// Replaces the document's palette with the one in `path`.
///
/// # Errors
///
/// The file is not a palette, cannot be read, or the sprite refuses it.
pub fn import(s: &mut Sprite, path: &std::path::Path) -> Result<usize, String> {
    let p = xd_art_fmt::palette::load(path, &xd_art_fmt::container::Limits::default())
        .map_err(|e| e.to_string())?;
    let n = p.len();
    s.set_palette(p).map_err(|e| e.to_string())?;
    Ok(n)
}

/// How a palette file is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Load {
    /// It replaces the palette; indexed pixels take its closest colors.
    KeepColors,
    /// It replaces the palette; indexed pixels keep their numbers and take its colors.
    KeepNumbers,
    /// Its colors are added at the end, as far as there is room.
    Append,
    /// Only its colors the palette does not have yet are added at the end.
    Merge,
}

/// Loads palette `p` into `s` as `how` says, as one undo step. Returns how many colors
/// went in.
///
/// # Errors
///
/// The sprite refuses the palette (an empty one, or no opaque color for an indexed
/// sprite with pixels).
pub fn load_palette(
    s: &mut Sprite,
    p: xd_art_doc::palette::Palette,
    how: Load,
) -> Result<usize, String> {
    let n = p.len();
    match how {
        Load::KeepColors => s.set_palette(p).map(|()| n).map_err(|e| e.to_string()),
        Load::KeepNumbers => s
            .set_palette_as_is(p)
            .map(|()| n)
            .map_err(|e| e.to_string()),
        Load::Append | Load::Merge => {
            s.begin("add colors");
            let mut added = 0;
            let mut have: std::collections::HashSet<_> = s.palette().colors().collect();
            for c in p.colors() {
                if how == Load::Merge && !have.insert(c) {
                    continue;
                }
                if s.palette_insert(s.palette().len(), c).is_err() {
                    break;
                }
                added += 1;
            }
            s.commit();
            Ok(added)
        }
    }
}

/// Where the palette for new sprites is kept: next to the config file.
#[must_use]
pub fn default_palette_path() -> Option<std::path::PathBuf> {
    crate::config::path().map(|p| p.with_file_name("new-sprite-palette.gpl"))
}

/// The palette new indexed sprites start with, when one was set.
#[must_use]
pub fn default_palette() -> Option<xd_art_doc::palette::Palette> {
    let path = default_palette_path()?;
    xd_art_fmt::palette::load(&path, &xd_art_fmt::container::Limits::default())
        .ok()
        .filter(|p| !p.is_empty())
}

/// A swatch being dragged.
#[derive(Clone, Debug)]
pub struct SwatchDrag {
    from: usize,
    color: Color,
}

impl Render for SwatchDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.color;
        div().size(px(16.0)).bg(Rgba {
            r: f32::from(c[0]) / 255.0,
            g: f32::from(c[1]) / 255.0,
            b: f32::from(c[2]) / 255.0,
            a: 1.0,
        })
    }
}

/// The line under the swatches: how many colors, and how many are used.
#[must_use]
pub fn summary(usage: &[u64]) -> String {
    let used = usage.iter().filter(|&&n| n > 0).count();
    fill(tr("{0} colors, {1} used"), &[&usage.len(), &used])
}

/// How the sort buttons sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortChoice {
    /// The order the other way round.
    pub down: bool,
    /// Indexed pixels follow their colors, so the picture stays the same.
    pub remap: bool,
    /// Only the marked range moves, when one is marked.
    pub marked: bool,
}

impl Default for SortChoice {
    fn default() -> Self {
        Self {
            down: false,
            remap: true,
            marked: false,
        }
    }
}

/// The palette's new order for `choice`, with `ramp` the marked range if any.
#[must_use]
pub fn sort_order(
    colors: &[Color],
    usage: &[u64],
    key: SortKey,
    choice: SortChoice,
    ramp: Option<(u8, u8)>,
) -> Vec<usize> {
    let range = ramp
        .filter(|_| choice.marked)
        .map(|(a, b)| (usize::from(a), usize::from(b)));
    order(colors, usage, key, choice.down, range)
}

impl Studio {
    /// Sorts the active document's palette by `key` as one undo step.
    fn sort_palette(&mut self, key: SortKey) {
        let (choice, ramp) = (self.sort, self.tools.ramp);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let colors: Vec<Color> = doc.sprite.palette().colors().collect();
        let o = sort_order(&colors, &doc.usage(), key, choice, ramp);
        if let Err(e) = doc.sprite.palette_reorder(&o, choice.remap) {
            self.notice = Some(tr(&e.to_string()).to_owned().into());
        }
        doc.refresh();
    }

    /// Reads a palette file and asks how to load it into the active document.
    pub(crate) fn palette_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self.doc().is_none() {
            return;
        }
        match xd_art_fmt::palette::load(path, &xd_art_fmt::container::Limits::default()) {
            Ok(p) => self.pal_load = Some((p, path.display().to_string())),
            Err(e) => {
                self.notice =
                    Some(fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into());
            }
        }
        cx.notify();
    }

    /// Loads the palette waiting in the dialog as `how` says.
    fn finish_palette_load(&mut self, how: Option<Load>, cx: &mut Context<Self>) {
        let Some((p, name)) = self.pal_load.take() else {
            return;
        };
        if let (Some(how), Some(doc)) = (how, self.docs.get_mut(self.active)) {
            self.notice = Some(
                match load_palette(&mut doc.sprite, p, how) {
                    Ok(n) => {
                        doc.refresh();
                        fill(tr("palette of {0} colors from {1}"), &[&n, &name])
                    }
                    Err(e) => fill(tr("could not open {0}: {1}"), &[&name, &e]),
                }
                .into(),
            );
        }
        cx.notify();
    }

    /// The question asked when a palette file is opened.
    pub(crate) fn palette_load_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (p, name) = self.pal_load.as_ref()?;
        let choice = |id: &'static str, label: &'static str, how: Option<Load>| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .hover(|d| d.border_color(t.accent))
                .on_click(cx.listener(move |s, _, _, cx| s.finish_palette_load(how, cx)))
                .child(tr(label).to_owned())
        };
        Some(
            div()
                .absolute()
                .top(px(80.0))
                .left_1_2()
                .ml(px(-190.0))
                .w(px(380.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(fill(tr("{0} colors in {1}. Load them:"), &[&p.len(), name]))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(choice(
                            "pal-colors",
                            mark("replacing, pixels keep their colors"),
                            Some(Load::KeepColors),
                        ))
                        .child(choice(
                            "pal-numbers",
                            mark("replacing, pixels keep their numbers"),
                            Some(Load::KeepNumbers),
                        ))
                        .child(choice(
                            "pal-append",
                            mark("added at the end"),
                            Some(Load::Append),
                        ))
                        .child(choice(
                            "pal-merge",
                            mark("merged, without duplicates"),
                            Some(Load::Merge),
                        ))
                        .child(choice("pal-cancel", mark("Cancel"), None)),
                )
                .into_any_element(),
        )
    }

    /// Keeps the active palette for new indexed sprites.
    fn keep_for_new_sprites(&mut self, cx: &mut Context<Self>) {
        let (Some(doc), Some(path)) = (self.doc(), default_palette_path()) else {
            return;
        };
        let p = doc.sprite.palette().clone();
        let done = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| xd_art_fmt::palette::save(&p, &path).map_err(|e| e.to_string()));
        self.notice = Some(match done {
            Ok(()) => tr("new indexed sprites start with this palette")
                .to_owned()
                .into(),
            Err(e) => e.into(),
        });
        cx.notify();
    }

    fn import_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| {
                        if let Some(p) = paths.first() {
                            s.palette_file(p, cx);
                        }
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    fn export_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let pal = doc.sprite.palette().clone();
        let dir = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
        let pick = cx.prompt_for_new_path(&dir, Some("palette.gpl"));
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("gpl");
            }
            let done = xd_art_fmt::palette::save(&pal, &path);
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| {
                        s.notice = Some(
                            match done {
                                Ok(()) => fill(tr("saved {0}"), &[&path.display()]),
                                Err(e) => {
                                    fill(tr("could not save {0}: {1}"), &[&path.display(), &e])
                                }
                            }
                            .into(),
                        );
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    /// The palette panel.
    pub(crate) fn palette_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let pal = doc.sprite.palette();
        let usage = doc.usage();
        // With fitting on, the size the whole palette fits at in the area seen last.
        let size = if self.swatch_fit {
            let b = self.swatch_bounds.get();
            // The area's padding on each side.
            fit(
                pal.len(),
                f32::from(b.size.width) - 8.0,
                f32::from(b.size.height) - 8.0,
            )
        } else {
            self.swatch_size
        };
        let fg = self.tools.fg;
        let ramp = self.tools.ramp;
        let swatches: Vec<_> = pal
            .colors()
            .enumerate()
            .map(|(i, c)| {
                let used = usage.get(i).copied().unwrap_or(0);
                let tip = format!(
                    "{i}: {} {}",
                    hex([c[0], c[1], c[2]]),
                    fill(tr("{0} px"), &[&used])
                );
                div()
                    .id(("swatch", i))
                    .size(px(size))
                    .border_1()
                    .border_color(if c == fg { t.accent } else { t.border })
                    .bg(Rgba {
                        r: f32::from(c[0]) / 255.0,
                        g: f32::from(c[1]) / 255.0,
                        b: f32::from(c[2]) / 255.0,
                        a: f32::from(c[3]) / 255.0,
                    })
                    .when(used == 0, |d| d.opacity(0.6))
                    .when(
                        ramp.is_some_and(|(a, b)| (usize::from(a)..=usize::from(b)).contains(&i)),
                        |d| d.border_b_2().border_color(t.selection),
                    )
                    .tooltip(Tooltip::text(tip, None, t))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                            if e.modifiers.shift {
                                let a = s.swatch_anchor.unwrap_or(i);
                                let r = (a.min(i) as u8, a.max(i) as u8);
                                s.tools.ramp = Some(r);
                                s.tools.inks.ramp = r;
                            } else {
                                s.tools.fg = c;
                                s.swatch_anchor = Some(i);
                            }
                            cx.notify();
                        }),
                    )
                    .on_drag(SwatchDrag { from: i, color: c }, |d, _, _, cx| {
                        cx.new(|_| d.clone())
                    })
                    .drag_over::<SwatchDrag>(move |st, _, _, _| st.border_color(t.accent))
                    .on_drop(cx.listener(move |s, d: &SwatchDrag, _, cx| {
                        if let Some(doc) = s.docs.get_mut(s.active)
                            && d.from != i
                        {
                            doc.sprite.palette_move(d.from, i);
                            doc.refresh();
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                            s.open_menu(e.position, super::menu::for_color(i, c), cx);
                        }),
                    )
            })
            .collect();
        let step = |id: &'static str, up: bool| {
            div()
                .id(id)
                .w(px(18.0))
                .flex()
                .justify_center()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.swatch_size = resize(s.swatch_size, up);
                    s.swatch_fit = false;
                    cx.notify();
                }))
                .child(if up { "+" } else { "-" })
        };
        let sorts = SortKey::ALL.map(|key| {
            div()
                .id(("sort", key as usize))
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.sort_palette(key);
                    cx.notify();
                }))
                .child(tr(key_name(key)).to_owned())
        });
        let toggle = |id: &'static str, on: bool, label: &'static str, tip: &'static str| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .when(on, |d| d.bg(t.elevated).text_color(t.text))
                .when(!on, |d| d.text_color(t.muted))
                .hover(|d| d.text_color(t.text))
                .tooltip(Tooltip::text(tr(tip), None, t))
                .child(tr(label).to_owned())
        };
        let sort_down = toggle(
            "sort-down",
            self.sort.down,
            mark("reverse"),
            mark("the order the other way round"),
        )
        .on_click(cx.listener(|s, _, _, cx| {
            s.sort.down = !s.sort.down;
            cx.notify();
        }));
        let sort_remap = toggle(
            "sort-remap",
            self.sort.remap,
            mark("keep the picture"),
            mark("pixels follow their colors; off, they keep their numbers"),
        )
        .on_click(cx.listener(|s, _, _, cx| {
            s.sort.remap = !s.sort.remap;
            cx.notify();
        }));
        let sort_marked = self.tools.ramp.filter(|(a, b)| a != b).map(|_| {
            toggle(
                "sort-marked",
                self.sort.marked,
                mark("marked only"),
                mark("sort only the marked range"),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.sort.marked = !s.sort.marked;
                cx.notify();
            }))
        });
        let ramp_button = div()
            .id("make-ramp")
            .px_1()
            .rounded(px(3.0))
            .text_color(t.muted)
            .hover(|d| d.bg(t.elevated).text_color(t.text))
            .tooltip(Tooltip::text(
                tr("six colors from foreground to background"),
                None,
                t,
            ))
            .on_click(cx.listener(|s, _, _, cx| {
                let (fg, bg) = (s.tools.fg, s.tools.bg);
                if let Some(doc) = s.docs.get_mut(s.active) {
                    match make_ramp(&mut doc.sprite, fg, bg, 6) {
                        Ok(r) => {
                            s.tools.ramp = Some(r);
                            s.tools.inks.ramp = r;
                            doc.refresh();
                        }
                        Err(e) => s.notice = Some(tr(&e).to_owned().into()),
                    }
                }
                cx.notify();
            }))
            .child(tr("ramp").to_owned());
        let blend = self
            .tools
            .ramp
            .filter(|(a, b)| a.abs_diff(*b) >= 2)
            .map(|_| {
                div()
                    .id("blend-range")
                    .px_1()
                    .rounded(px(3.0))
                    .text_color(t.muted)
                    .hover(|d| d.bg(t.elevated).text_color(t.text))
                    .tooltip(Tooltip::text(
                        tr("recolor the colors inside the marked range as a blend of its ends"),
                        None,
                        t,
                    ))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let (Some((a, b)), Some(doc)) = (s.tools.ramp, s.docs.get_mut(s.active))
                        {
                            blend_between(&mut doc.sprite, a, b);
                            doc.refresh();
                        }
                        cx.notify();
                    }))
                    .child(tr("blend").to_owned())
            });
        let file_button = |id: &'static str, label: &'static str, export: bool| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, window, cx| {
                    if export {
                        s.export_palette(window, cx);
                    } else {
                        s.import_palette(window, cx);
                    }
                }))
                .child(tr(label).to_owned())
        };
        div()
            .id("palette-panel")
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, _, cx| {
                cx.stop_propagation();
                if let Some(p) = paths.paths().first() {
                    s.palette_file(p, cx);
                }
            }))
            .drag_over::<gpui::ExternalPaths>(move |st, _, _, _| {
                st.border_2().border_color(t.accent)
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().text_color(t.muted).child(tr("sort").to_owned()))
                    .children(sorts)
                    .child(sort_down)
                    .child(sort_remap)
                    .children(sort_marked)
                    .child(div().flex_1())
                    .child(ramp_button)
                    .children(blend)
                    .child(
                        div()
                            .id("palette-default")
                            .px_1()
                            .rounded(px(3.0))
                            .text_color(t.muted)
                            .hover(|d| d.bg(t.elevated).text_color(t.text))
                            .on_click(cx.listener(|s, _, _, cx| s.keep_for_new_sprites(cx)))
                            .child(tr("for new sprites").to_owned()),
                    )
                    .child(
                        div()
                            .id("palette-builtins")
                            .px_1()
                            .rounded(px(3.0))
                            .text_color(t.muted)
                            .hover(|d| d.bg(t.elevated).text_color(t.text))
                            .on_click(cx.listener(|s, _, _, cx| s.open_builtins(cx)))
                            .child(tr(mark("built in")).to_owned()),
                    )
                    .child(file_button("palette-import", mark("import"), false))
                    .child(file_button("palette-export", mark("export"), true)),
            )
            .child(
                div()
                    .id("swatches")
                    .flex_1()
                    .p_1()
                    .overflow_y_scroll()
                    .child(div().flex().flex_wrap().gap(px(GAP)).children(swatches))
                    .child({
                        // Records the area, for fitting.
                        let seen = self.swatch_bounds.clone();
                        gpui::canvas(move |b, _, _| seen.set(b), |_, (), _, _| {})
                            .absolute()
                            .size_full()
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .border_t_1()
                    .border_color(t.border)
                    .child(div().flex_1().text_color(t.muted).child(summary(&usage)))
                    .child(div().text_color(t.muted).child(tr(mark("size")).to_owned()))
                    .child(step("swatch-smaller", false))
                    .child(step("swatch-bigger", true))
                    .child(
                        div()
                            .id("swatch-fit")
                            .px_1()
                            .rounded(px(3.0))
                            .text_color(if self.swatch_fit { t.text } else { t.muted })
                            .when(self.swatch_fit, |d| d.bg(t.elevated))
                            .hover(|d| d.bg(t.elevated).text_color(t.text))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.swatch_fit = !s.swatch_fit;
                                cx.notify();
                            }))
                            .child(tr("fit").to_owned()),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn palettes_load_three_ways() {
        use xd_art_doc::image::Rect;
        use xd_art_doc::palette::Palette;
        let fresh = || {
            let mut s = Sprite::new(2, 1, xd_art_doc::color::ColorMode::Indexed).unwrap();
            s.set_palette(Palette::new([[0, 0, 0, 255], [250, 250, 250, 255]]))
                .unwrap();
            let l = s.image_layers()[0];
            s.begin("x");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, 2, 1)).unwrap();
            s.edit(id, Rect::new(0, 0, 2, 1)).unwrap().set(1, 0, 1);
            s.commit();
            (s, l)
        };
        let new = Palette::new([[255, 255, 255, 255], [10, 10, 10, 255]]);
        let seen = |s: &Sprite, l| -> Vec<Color> {
            s.cel_image(l, 0)
                .unwrap()
                .pixels()
                .map(|v| s.rgba(v))
                .collect()
        };
        let (mut s, l) = fresh();
        load_palette(&mut s, new.clone(), Load::KeepColors).unwrap();
        assert_eq!(
            seen(&s, l),
            [[10, 10, 10, 255], [255, 255, 255, 255]],
            "closest colors"
        );
        let (mut s, l) = fresh();
        load_palette(&mut s, new.clone(), Load::KeepNumbers).unwrap();
        assert_eq!(
            seen(&s, l),
            [[255, 255, 255, 255], [10, 10, 10, 255]],
            "same numbers"
        );
        let (mut s, _) = fresh();
        let before = s.palette().len();
        let mut again = new.clone();
        again.push(s.palette().get(0));
        assert_eq!(
            load_palette(&mut s, again, Load::Merge).unwrap(),
            2,
            "the duplicate is left out"
        );
        assert_eq!(s.palette().len(), before + 2);
        let (mut s, _) = fresh();
        assert_eq!(load_palette(&mut s, new, Load::Append).unwrap(), 2);
        assert_eq!(s.palette().len(), 4);
        assert_eq!(s.history().done().last(), Some("add colors"), "one step");
    }

    #[test]
    fn fitting_picks_the_largest_size_that_holds_them_all() {
        // 16 swatches in 100 x 100: at 23 px, 4 columns of 25 and 4 rows, 98 px tall;
        // at 24 px only 3 columns fit and 6 rows do not.
        assert!((fit(16, 100.0, 100.0) - 23.0).abs() < f32::EPSILON);
        // A big palette in a small area falls back on the smallest size.
        assert!((fit(256, 60.0, 60.0) - SIZES.0).abs() < f32::EPSILON);
        // Few colors stop at the largest size.
        assert!((fit(2, 500.0, 500.0) - SIZES.1).abs() < f32::EPSILON);
        // Whatever the area, the answer holds them all or is the smallest.
        for (n, w, h) in [(37, 180.0, 90.0), (256, 300.0, 400.0), (5, 41.0, 300.0)] {
            let s = fit(n, w, h);
            let cols = ((w + GAP) / (s + GAP)).floor() as usize;
            let rows = n.div_ceil(cols.max(1));
            assert!(
                s == SIZES.0 || rows as f32 * (s + GAP) - GAP <= h,
                "{n} in {w}x{h}: {s}"
            );
        }
    }

    #[test]
    fn blending_recolors_only_the_inside_of_the_range() {
        let mut s = Sprite::new(2, 2, xd_art_doc::color::ColorMode::Indexed).unwrap();
        s.set_palette(xd_art_doc::palette::Palette::new([
            [0, 0, 0, 255],
            [9, 9, 9, 255],
            [9, 9, 9, 255],
            [9, 9, 9, 255],
            [200, 100, 40, 255],
            [7, 7, 7, 255],
        ]))
        .unwrap();
        assert_eq!(blend_between(&mut s, 4, 0), 3, "either order");
        let p = s.palette();
        assert_eq!(p.get(2), [100, 50, 20, 255]);
        assert_eq!(
            (p.get(0), p.get(4), p.get(5)),
            ([0, 0, 0, 255], [200, 100, 40, 255], [7, 7, 7, 255])
        );
        assert_eq!(s.history().done().last(), Some("blend colors"));
        assert_eq!(blend_between(&mut s, 1, 2), 0, "nothing inside");
        assert_eq!(blend_between(&mut s, 0, 40), 0, "past the end");
    }
    use super::*;

    #[test]
    fn sizes_stay_in_range() {
        assert_eq!(resize(SIZES.1, true), SIZES.1);
        assert_eq!(resize(SIZES.0, false), SIZES.0);
        assert_eq!(resize(20.0, true), 24.0);
    }

    use xd_art_doc::color::ColorMode;
    use xd_art_doc::image::Rect;
    use xd_art_doc::palette::Palette as Pal;

    fn indexed() -> Sprite {
        let mut s = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Pal::new([
            [200, 200, 200, 255],
            [0, 0, 255, 255],
            [255, 0, 0, 255],
            [0, 255, 0, 255],
        ]))
        .unwrap();
        let l = s.image_layers()[0];
        s.begin("dots");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 3, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 3, 1)).unwrap();
        img.set(0, 0, 1);
        img.set(1, 0, 2);
        img.set(2, 0, 3);
        s.commit();
        s
    }

    fn seen(s: &Sprite) -> Vec<Color> {
        let (_, _, c) = s.cels().next().unwrap();
        let img = s.image(c.image).unwrap();
        (0..3).map(|x| s.rgba(img.get(x, 0).unwrap())).collect()
    }

    #[test]
    fn sorting_keeps_what_pixels_show_unless_asked() {
        let mut s = indexed();
        let before = seen(&s);
        let colors: Vec<Color> = s.palette().colors().collect();
        let choice = SortChoice::default();
        let o = sort_order(&colors, &[], SortKey::Hue, choice, Some((1, 3)));
        // Gray, then red (0), green (120), blue (240).
        assert_eq!(o, vec![0, 2, 3, 1]);
        s.palette_reorder(&o, true).unwrap();
        assert_eq!(s.palette().get(1), [255, 0, 0, 255]);
        assert_eq!(seen(&s), before);
        s.undo();
        let marked = SortChoice {
            marked: true,
            down: true,
            ..choice
        };
        let o = sort_order(&colors, &[], SortKey::Hue, marked, Some((2, 3)));
        assert_eq!(o, vec![0, 1, 3, 2], "only 2 and 3, other way round");
        s.palette_reorder(&o, false).unwrap();
        assert_ne!(seen(&s), before, "pixels kept their numbers");
    }

    #[test]
    fn ramps_fill_the_end_of_the_palette() {
        let mut s = indexed();
        let r = make_ramp(&mut s, [0, 0, 0, 255], [250, 100, 0, 255], 6).unwrap();
        assert_eq!(r, (4, 9));
        assert_eq!(s.palette().get(4), [0, 0, 0, 255]);
        assert_eq!(s.palette().get(9), [250, 100, 0, 255]);
        assert_eq!(s.palette().get(5), [50, 20, 0, 255]);
        assert!(make_ramp(&mut s, [0; 4], [1; 4], 250).is_err());
    }

    #[test]
    fn palette_files_round_trip_into_a_sprite() {
        let dir = std::env::temp_dir().join(format!("xd-art-swatches-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.gpl");
        let mut s = indexed();
        let before = seen(&s);
        xd_art_fmt::palette::save(s.palette(), &path).unwrap();
        let mut other = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        assert_eq!(import(&mut other, &path).unwrap(), 4);
        assert_eq!(other.palette().get(3), [0, 255, 0, 255]);
        // Reversing the order through a file keeps what indexed pixels show.
        let mut rev = s.palette().clone();
        let colors: Vec<Color> = rev.colors().collect();
        rev = Pal::new(colors.into_iter().rev());
        xd_art_fmt::palette::save(&rev, &path).unwrap();
        import(&mut s, &path).unwrap();
        assert_eq!(seen(&s), before);
        assert!(import(&mut s, &dir.join("missing.gpl")).is_err());
        assert!(import(&mut s, &dir.join("p.txt")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_summary_counts_used_colors() {
        assert_eq!(summary(&[0, 3, 0, 9]), "4 colors, 2 used");
    }
}
