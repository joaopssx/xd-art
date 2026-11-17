//! Importing a sheet by grid: pick a PNG, see the grid drawn over it, adjust the cell
//! size, spacing and margin (or take the guess), and make a sprite of its cells.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Image;
use xd_art_fmt::container::Limits;
use xd_art_fmt::grid::{self, Grid};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// Longest side of the preview, in logical pixels.
const PREVIEW: f32 = 320.0;

/// A grid setting the dialog steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Cell width.
    Width,
    /// Cell height.
    Height,
    /// Pixels between cells.
    Spacing,
    /// Pixels around the cells.
    Margin,
}

/// The dialog's state.
pub struct GridDialog {
    path: PathBuf,
    image: Image,
    /// How the sheet is cut.
    pub grid: Grid,
    /// Whether the grid is the guess, untouched.
    pub guessed: bool,
    preview: Option<(Grid, Arc<RenderImage>)>,
    retired: Vec<Arc<RenderImage>>,
}

/// Steps `s` of `g` by `by`; sizes stay from 1 to `limit`.
pub fn step(g: &mut Grid, s: Setting, by: i32, limit: u32) {
    let bump = |v: u32, lo: u32, hi: u32| v.saturating_add_signed(by).clamp(lo, hi);
    match s {
        Setting::Width => g.cell.0 = bump(g.cell.0, 1, limit),
        Setting::Height => g.cell.1 = bump(g.cell.1, 1, limit),
        Setting::Spacing => g.spacing = bump(g.spacing, 0, 256),
        Setting::Margin => g.margin = bump(g.margin, 0, 256),
    }
}

/// `img` scaled by `k` (nearest), over a dark checkerboard, with the cells of `g`
/// outlined: whole cells in `line`, partial ones (kept or not) in `muted`. Like
/// `anim::sample`, the bytes are blue, green, red, alpha, the order a `RenderImage`
/// takes.
#[must_use]
pub fn overlay(img: &Image, g: &Grid, k: u32, line: [u8; 3], muted: [u8; 3]) -> image::RgbaImage {
    let k = k.max(1);
    let (w, h) = (img.width() * k, img.height() * k);
    let mut out = super::anim::sample(img, (w, h), [[40, 42, 48], [52, 55, 62]]);
    let all = grid::cells(
        (img.width(), img.height()),
        &Grid {
            partial: true,
            ..*g
        },
    );
    for r in all {
        let whole = (r.w, r.h) == g.cell;
        let c = if whole { line } else { muted };
        let px = image::Rgba([c[2], c[1], c[0], 255]);
        let (x0, y0) = (r.x as u32 * k, r.y as u32 * k);
        let (x1, y1) = ((x0 + r.w * k).min(w) - 1, (y0 + r.h * k).min(h) - 1);
        for x in x0..=x1 {
            out.put_pixel(x, y0, px);
            out.put_pixel(x, y1, px);
        }
        for y in y0..=y1 {
            out.put_pixel(x0, y, px);
            out.put_pixel(x1, y, px);
        }
    }
    out
}

/// What the grid gives, as a line: cells, and frames once empty ones are dropped.
#[must_use]
pub fn describe(img: &Image, g: &Grid) -> String {
    let n = grid::cells((img.width(), img.height()), g).len();
    fill(tr("{0} cells of {1} x {2}"), &[&n, &g.cell.0, &g.cell.1])
}

impl Studio {
    /// Asks for a sheet image and opens the dialog on it.
    pub(crate) fn pick_sheet(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            // Decoding and guessing happen off the interface thread.
            let read = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { read_sheet(&path) }
                })
                .await;
            this.update(cx, |s, cx| {
                match read {
                    Ok((image, guess)) => {
                        s.grid_dlg = Some(GridDialog {
                            path,
                            guessed: guess.is_some(),
                            grid: guess.unwrap_or_default(),
                            image,
                            preview: None,
                            retired: Vec::new(),
                        });
                    }
                    Err(e) => {
                        s.notice = Some(
                            fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn close_grid_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.grid_dlg.take() {
            self.recent_retired.extend(d.preview.map(|(_, img)| img));
            self.recent_retired.extend(d.retired);
        }
        cx.notify();
    }

    fn change_grid(&mut self, f: impl FnOnce(&mut Grid), cx: &mut Context<Self>) {
        if let Some(d) = self.grid_dlg.as_mut() {
            f(&mut d.grid);
            d.guessed = false;
        }
        cx.notify();
    }

    fn guess_grid(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.grid_dlg.as_mut() {
            match grid::detect(&d.image) {
                Some(g) => {
                    d.grid = Grid {
                        partial: d.grid.partial,
                        skip_empty: d.grid.skip_empty,
                        ..g
                    };
                    d.guessed = true;
                }
                None => {
                    self.notice =
                        Some(tr("no grid found: the drawings touch or there is only one").into())
                }
            }
        }
        cx.notify();
    }

    fn import_grid(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.grid_dlg.as_ref() else {
            return;
        };
        let limits = Limits::default();
        match grid::import(&d.image, &d.grid, &limits) {
            Ok(sprite) => {
                let name = d.path.display().to_string();
                let frames = sprite.frame_count();
                self.untitled += 1;
                let n = self.untitled;
                self.add(Session::new(sprite, n), cx);
                self.notice = Some(fill(tr("{0} frames from {1}"), &[&frames, &name]).into());
                self.close_grid_dialog(cx);
            }
            Err(e) => {
                self.notice = Some(tr(&e.to_string()).to_owned().into());
                cx.notify();
            }
        }
    }

    /// The dialog.
    pub(crate) fn grid_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dpr = self.dpr;
        let d = self.grid_dlg.as_mut()?;
        // The preview, drawn again only when the grid changed.
        if d.preview.as_ref().is_none_or(|(g, _)| *g != d.grid) {
            let side = PREVIEW * dpr;
            let k =
                ((side / d.image.width().max(d.image.height()) as f32).floor() as u32).clamp(1, 16);
            let to = |c: gpui::Rgba| {
                [
                    (c.r * 255.0) as u8,
                    (c.g * 255.0) as u8,
                    (c.b * 255.0) as u8,
                ]
            };
            let rgba = overlay(&d.image, &d.grid, k, to(t.accent), to(t.muted));
            let fresh = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
            if let Some((_, old)) = d.preview.replace((d.grid, fresh)) {
                d.retired.push(old);
            }
        }
        let retired = std::mem::take(&mut d.retired);
        let d = self.grid_dlg.as_ref()?;
        let limit = Limits::default().side;
        let button = |id: (&'static str, usize), text: &str, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text.to_owned())
        };
        let settings = [
            (Setting::Width, mark("cell width"), d.grid.cell.0),
            (Setting::Height, mark("cell height"), d.grid.cell.1),
            (Setting::Spacing, mark("spacing"), d.grid.spacing),
            (Setting::Margin, mark("margin"), d.grid.margin),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (s, label, v))| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(button(("grid-less", i), "-", false).on_click(
                    cx.listener(move |st, _, _, cx| st.change_grid(|g| step(g, s, -1, limit), cx)),
                ))
                .child(div().min_w(px(24.0)).child(v.to_string()))
                .child(button(("grid-more", i), "+", false).on_click(
                    cx.listener(move |st, _, _, cx| st.change_grid(|g| step(g, s, 1, limit), cx)),
                ))
        });
        let (w, h) = (d.image.width(), d.image.height());
        let title = d
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(
            div()
                .absolute()
                .top(px(40.0))
                .left_1_2()
                .ml(px(-200.0))
                .w(px(400.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr("Import a sheet").to_owned()),
                        )
                        .child(
                            button(("grid-close", 0), tr("close"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.close_grid_dialog(cx))),
                        ),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("{0}, {1} x {2} pixels"), &[&title, &w, &h])),
                )
                .child(div().flex().flex_wrap().gap_3().children(settings))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            button(("grid-guess", 0), tr("guess the grid"), d.guessed)
                                .on_click(cx.listener(|s, _, _, cx| s.guess_grid(cx))),
                        )
                        .child(
                            button(
                                ("grid-partial", 0),
                                tr("keep cells cut by the edge"),
                                d.grid.partial,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.change_grid(|g| g.partial = !g.partial, cx);
                            })),
                        )
                        .child(
                            button(("grid-empty", 0), tr("skip empty cells"), d.grid.skip_empty)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.change_grid(|g| g.skip_empty = !g.skip_empty, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(PREVIEW))
                        .rounded(px(3.0))
                        .bg(t.canvas)
                        .when_some(d.preview.as_ref().map(|(_, i)| i.clone()), |el, img| {
                            el.child(super::anim::picture(img, retired))
                        }),
                )
                .child(div().text_color(t.muted).child(describe(&d.image, &d.grid)))
                .child(
                    div().flex().justify_end().child(
                        button(("grid-import", 0), tr("Import"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.import_grid(cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// The sheet at `path` as RGBA, and a guess at its grid.
fn read_sheet(path: &std::path::Path) -> Result<(Image, Option<Grid>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let limits = Limits::default();
    let d = xd_art_fmt::png::decode(&bytes, &limits).map_err(|e| e.to_string())?;
    let rgba = xd_art_doc::sprite::convert(&[&d.image], &d.palette, ColorMode::Rgba)
        .map_err(|e| e.to_string())?
        .0
        .remove(0);
    let guess = grid::detect(&rgba);
    Ok((rgba, guess))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color;

    #[test]
    fn steps_and_overlay() {
        let mut g = Grid::default();
        step(&mut g, Setting::Width, -100, 64);
        assert_eq!(g.cell.0, 1);
        step(&mut g, Setting::Height, 100, 64);
        assert_eq!(g.cell.1, 64);
        let img = Image::new(10, 4, ColorMode::Rgba).unwrap();
        let g = Grid {
            cell: (4, 4),
            ..Grid::default()
        };
        let o = overlay(&img, &g, 2, [255, 0, 0], [0, 0, 255]);
        assert_eq!(o.dimensions(), (20, 8));
        // Blue first: red comes out as 0, 0, 255.
        assert_eq!(
            o.get_pixel(0, 0).0,
            [0, 0, 255, 255],
            "a whole cell's corner"
        );
        assert_eq!(
            o.get_pixel(19, 0).0,
            [255, 0, 0, 255],
            "the partial cell at the edge"
        );
        assert!(describe(&img, &g).starts_with("2 cells of 4 x 4"));
        assert_eq!(color::unpack(img.at(0, 0))[3], 0);
    }
}
