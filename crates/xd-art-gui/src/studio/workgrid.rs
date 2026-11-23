//! The work grid: drawing it over the sprite, and the panel that sets it up.
//!
//! The grid belongs to the sprite (`xd_art_doc::guide::Grid`). Its lines run through
//! the offset and every cell from it, over the sprite only. Their opacity is the alpha
//! of the grid's color; with automatic opacity they fade out as cells get small on
//! screen, from fully shown at 24 screen pixels a cell to gone below 6, so a zoomed out
//! view is not covered in lines.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::guide::Grid;
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::canvas::Camera;

/// How opaque the grid's lines are at `zoom`, from 0 to 1.
#[must_use]
pub fn opacity(g: &Grid, zoom: f32) -> f32 {
    let base = f32::from(g.color[3]) / 255.0;
    if !g.auto {
        return base;
    }
    let side = g.cell.0.min(g.cell.1) as f32 * zoom;
    base * ((side - 6.0) / 18.0).clamp(0.0, 1.0)
}

/// The grid's lines over a `w` by `h` sprite seen through `cam` in a view of `bounds`,
/// as rectangles `(x, y, w, h)` in view coordinates.
#[must_use]
pub fn lines(
    cam: &Camera,
    (w, h): (u32, u32),
    g: &Grid,
    bounds: (f32, f32),
) -> Vec<(f32, f32, f32, f32)> {
    let mut out = Vec::new();
    let (x0, y0) = cam.to_canvas((0.0, 0.0));
    let (x1, y1) = cam.to_canvas((w as f32, h as f32));
    let (top, bottom) = (y0.max(0.0), y1.min(bounds.1));
    let (left, right) = (x0.max(0.0), x1.min(bounds.0));
    if top >= bottom || left >= right {
        return out;
    }
    // The first line at or after 0 on each axis.
    let first = |offset: i32, cell: u32| offset.rem_euclid(cell as i32);
    let mut x = first(g.offset.0, g.cell.0);
    while x <= w as i32 {
        let sx = cam.to_canvas((x as f32, 0.0)).0;
        if (0.0..=bounds.0).contains(&sx) {
            out.push((sx, top, 1.0, bottom - top));
        }
        x += g.cell.0 as i32;
    }
    let mut y = first(g.offset.1, g.cell.1);
    while y <= h as i32 {
        let sy = cam.to_canvas((0.0, y as f32)).1;
        if (0.0..=bounds.1).contains(&sy) {
            out.push((left, sy, right - left, 1.0));
        }
        y += g.cell.1 as i32;
    }
    out
}

impl Studio {
    /// Opens or closes the grid panel.
    pub(crate) fn toggle_grid_panel(&mut self, cx: &mut Context<Self>) {
        self.grid_panel = !self.grid_panel;
        cx.notify();
    }

    /// Changes the active sprite's grid with `f`, making one first when there is none.
    fn edit_grid(&mut self, f: impl FnOnce(&mut Grid, &Studio), cx: &mut Context<Self>) {
        let mut g = self.doc().and_then(|d| d.sprite.grid()).unwrap_or_default();
        f(&mut g, self);
        if let Some(d) = self.docs.get_mut(self.active) {
            d.sprite.set_grid(Some(g));
        }
        cx.notify();
    }

    /// The grid panel, when open.
    pub(crate) fn grid_panel_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.grid_panel {
            return None;
        }
        let doc = self.doc()?;
        let g = doc.sprite.grid();
        let shown = g.unwrap_or_default();
        let step = |id: &'static str, label: &'static str, value: String, f: fn(&mut Grid, i32)| {
            let button = |sign: i32, text: &'static str| {
                div()
                    .id((id, (sign + 1) as usize))
                    .w(px(18.0))
                    .flex()
                    .justify_center()
                    .rounded(px(3.0))
                    .text_color(t.muted)
                    .hover(|d| d.bg(t.elevated).text_color(t.text))
                    .on_click(cx.listener(move |s, _, _, cx| s.edit_grid(|g, _| f(g, sign), cx)))
                    .child(text)
            };
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(px(90.0))
                        .text_color(t.muted)
                        .child(tr(label).to_owned()),
                )
                .child(button(-1, "-"))
                .child(
                    div()
                        .min_w(px(32.0))
                        .flex()
                        .justify_center()
                        .font(theme::number_font())
                        .child(value),
                )
                .child(button(1, "+"))
        };
        let action = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_2()
                .h(px(22.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.muted)
                .hover(|d| d.text_color(t.text).border_color(t.accent))
                .child(tr(label).to_owned())
        };
        let sel = doc
            .sprite
            .selection()
            .and_then(xd_art_doc::selection::Mask::bounds);
        Some(
            div()
                .id("grid-panel")
                .absolute()
                .top(px(48.0))
                .right(px(12.0))
                .w(px(260.0))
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
                        .text_color(t.text)
                        .child(tr(mark("work grid")).to_owned()),
                )
                .children(g.is_none().then(|| {
                    div().text_color(t.muted).child(
                        tr(mark("this sprite has no grid yet; any change makes one")).to_owned(),
                    )
                }))
                .child(step(
                    "grid-w",
                    mark("cell width"),
                    shown.cell.0.to_string(),
                    |g, d| g.cell.0 = (g.cell.0 as i32 + d).clamp(1, 4096) as u32,
                ))
                .child(step(
                    "grid-h",
                    mark("cell height"),
                    shown.cell.1.to_string(),
                    |g, d| g.cell.1 = (g.cell.1 as i32 + d).clamp(1, 4096) as u32,
                ))
                .child(step(
                    "grid-x",
                    mark("offset x"),
                    shown.offset.0.to_string(),
                    |g, d| g.offset.0 += d,
                ))
                .child(step(
                    "grid-y",
                    mark("offset y"),
                    shown.offset.1.to_string(),
                    |g, d| g.offset.1 += d,
                ))
                .child(step(
                    "grid-alpha",
                    mark("opacity"),
                    format!("{}%", u32::from(shown.color[3]) * 100 / 255),
                    |g, d| {
                        g.color[3] = (i32::from(g.color[3]) + d * 16).clamp(16, 255) as u8;
                    },
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            action(
                                "grid-auto",
                                if shown.auto {
                                    mark("automatic opacity: on")
                                } else {
                                    mark("automatic opacity: off")
                                },
                            )
                            .on_click(
                                cx.listener(|s, _, _, cx| s.edit_grid(|g, _| g.auto = !g.auto, cx)),
                            ),
                        )
                        .child(
                            action("grid-color", mark("use the foreground color")).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.edit_grid(
                                        |g, s| {
                                            let a = g.color[3];
                                            g.color =
                                                [s.tools.fg[0], s.tools.fg[1], s.tools.fg[2], a];
                                        },
                                        cx,
                                    );
                                }),
                            ),
                        )
                        .children(sel.map(|r| {
                            action("grid-from-selection", mark("from the selection")).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.edit_grid(
                                        |g, _| {
                                            g.cell = (r.w, r.h);
                                            g.offset = (r.x, r.y);
                                        },
                                        cx,
                                    );
                                }),
                            )
                        }))
                        .children(g.is_some().then(|| {
                            action("grid-remove", mark("remove the grid")).on_click(cx.listener(
                                |s, _, _, cx| {
                                    if let Some(d) = s.docs.get_mut(s.active) {
                                        d.sprite.set_grid(None);
                                    }
                                    cx.notify();
                                },
                            ))
                        }))
                        .child(
                            action("grid-close", mark("close"))
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_grid_panel(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(cell: (u32, u32), offset: (i32, i32)) -> Grid {
        Grid {
            cell,
            offset,
            ..Grid::default()
        }
    }

    #[test]
    fn lines_run_through_the_offset_over_the_sprite_only() {
        let cam = Camera {
            zoom: 2.0,
            origin: (10.0, 20.0),
        };
        let l = lines(&cam, (16, 8), &grid((8, 4), (3, -1)), (1000.0, 1000.0));
        let xs: Vec<f32> = l.iter().filter(|r| r.2 == 1.0).map(|r| r.0).collect();
        let ys: Vec<f32> = l.iter().filter(|r| r.3 == 1.0).map(|r| r.1).collect();
        // x lines at 3 and 11 (19 is past 16), y lines at 3 and 7 (-1 is above).
        assert_eq!(xs, [16.0, 32.0]);
        assert_eq!(ys, [26.0, 34.0]);
        assert!(
            l.iter().all(|r| r.0 >= 10.0 && r.1 >= 20.0),
            "inside the sprite"
        );
        let away = Camera {
            zoom: 2.0,
            origin: (2000.0, 0.0),
        };
        assert!(lines(&away, (16, 8), &grid((8, 4), (0, 0)), (100.0, 100.0)).is_empty());
    }

    #[test]
    fn automatic_opacity_fades_small_cells() {
        let mut g = grid((16, 16), (0, 0));
        g.color[3] = 255;
        assert_eq!(opacity(&g, 2.0), 1.0, "32 screen pixels a cell");
        assert_eq!(opacity(&g, 0.25), 0.0, "4 screen pixels a cell");
        let mid = opacity(&g, 1.0);
        assert!(mid > 0.0 && mid < 1.0);
        g.auto = false;
        assert_eq!(opacity(&g, 0.25), 1.0);
        g.color[3] = 51;
        assert!((opacity(&g, 0.25) - 0.2).abs() < 1e-6);
    }
}
