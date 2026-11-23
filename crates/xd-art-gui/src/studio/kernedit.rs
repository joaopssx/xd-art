//! The kernel editor of the convolution filter: the weights as a grid of numbers, a
//! side from 3 to 9, the divisor and the bias. A click on a number opens it for typing.
//! Library kernels wider than 9 (the separable blurs) are shown but not edited; editing
//! any other turns it into a grid of its own.
//!
//! Kernels of one's own are kept in `kernels.txt` next to the settings, each as a line
//! `[name]`, a line `side divisor bias`, and the weights row by row.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_paint::filter::Filter;
use xd_art_paint::filter::convolve::{Convolution, Kernel, MAX_GRID};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;

/// A number as the editor shows it: no trailing zeros.
#[must_use]
pub fn show(v: f32) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `c` as a grid kernel of `side`, cut or padded with zeros around the middle. `None`
/// when `c` is wider than [`MAX_GRID`] or `side` is not odd and in range.
#[must_use]
pub fn with_side(c: &Convolution, side: u32) -> Option<Convolution> {
    let (w, h, weights) = c.kernel.as_grid();
    if w > MAX_GRID || h > MAX_GRID {
        return None;
    }
    let n = side as i32;
    let (cx, cy) = (w as i32 / 2, h as i32 / 2);
    let mid = n / 2;
    let grid: Vec<f32> = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .map(|(x, y)| {
            let (sx, sy) = (x - mid + cx, y - mid + cy);
            if (0..w as i32).contains(&sx) && (0..h as i32).contains(&sy) {
                weights[(sy * w as i32 + sx) as usize]
            } else {
                0.0
            }
        })
        .collect();
    Some(Convolution {
        kernel: Kernel::grid(side, grid)?,
        ..c.clone()
    })
}

/// `c` with weight `i` of its grid set to `v`. `None` when `c` cannot be edited as a
/// grid.
#[must_use]
pub fn with_weight(c: &Convolution, i: usize, v: f32) -> Option<Convolution> {
    let (w, _, _) = c.kernel.as_grid();
    let mut g = with_side(c, w)?;
    if let Kernel::Grid { weights, .. } = &mut g.kernel {
        *weights.get_mut(i)? = v;
    }
    Some(g)
}

/// Saved kernels as text.
#[must_use]
pub fn write_saved(saved: &[(String, Convolution)]) -> String {
    let mut out = String::new();
    for (name, c) in saved {
        let (side, _, w) = c.kernel.as_grid();
        out.push_str(&format!("[{name}]\n{side} {} {}\n", c.divisor, c.bias));
        for row in w.chunks(side as usize) {
            let line: Vec<String> = row.iter().map(|v| v.to_string()).collect();
            out.push_str(&line.join(" "));
            out.push('\n');
        }
    }
    out
}

/// Saved kernels read back from [`write_saved`]'s text. A section that does not read
/// is left out.
#[must_use]
pub fn read_saved(text: &str) -> Vec<(String, Convolution)> {
    let mut out = Vec::new();
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    while let Some(head) = lines.next() {
        let Some(name) = head.strip_prefix('[').and_then(|r| r.strip_suffix(']')) else {
            continue;
        };
        let mut numbers: Vec<f32> = Vec::new();
        while let Some(l) = lines.peek() {
            if l.starts_with('[') {
                break;
            }
            numbers.extend(l.split_whitespace().filter_map(|w| w.parse::<f32>().ok()));
            lines.next();
        }
        let Some((&side, rest)) = numbers.split_first() else {
            continue;
        };
        let Some((&divisor, rest)) = rest.split_first() else {
            continue;
        };
        let Some((&bias, weights)) = rest.split_first() else {
            continue;
        };
        if side.fract() != 0.0 || side < 1.0 {
            continue;
        }
        if let Some(k) = Kernel::grid(side as u32, weights.to_vec()) {
            out.push((
                name.to_owned(),
                Convolution {
                    divisor,
                    bias,
                    ..Convolution::new(k)
                },
            ));
        }
    }
    out
}

/// Where saved kernels are kept.
#[must_use]
pub fn saved_path() -> Option<std::path::PathBuf> {
    crate::config::path().map(|p| p.with_file_name("kernels.txt"))
}

/// The kernels saved so far.
#[must_use]
pub fn load_saved() -> Vec<(String, Convolution)> {
    saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| read_saved(&t))
        .unwrap_or_default()
}

/// Keeps `c` as `name`, replacing one saved under the same name.
///
/// # Errors
///
/// The kernel is wider than a grid can be, or the file could not be written.
pub fn save(name: &str, c: &Convolution) -> Result<(), String> {
    let grid = with_side(c, c.kernel.as_grid().0).ok_or("too wide to keep as a grid")?;
    let path = saved_path().ok_or("no settings folder")?;
    let mut all = load_saved();
    all.retain(|(n, _)| n != name);
    all.push((name.to_owned(), grid));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, write_saved(&all)).map_err(|e| e.to_string())
}

impl Studio {
    /// Changes the dialog's convolution with `f`, when it gives one, and asks for a new
    /// preview.
    pub(crate) fn edit_kernel(
        &mut self,
        f: impl FnOnce(&Convolution) -> Option<Convolution>,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.filter_dlg.as_mut() else {
            return;
        };
        if let Filter::Convolve(c) = &mut d.filter
            && let Some(n) = f(c)
        {
            *c = n;
        }
        self.preview_filter(cx);
    }

    /// Takes a typed number for `target`.
    pub(crate) fn kernel_typed(&mut self, target: &Target, text: &str, cx: &mut Context<Self>) {
        let Ok(v) = text.trim().replace(',', ".").parse::<f32>() else {
            self.notice = Some(tr("not a number").to_owned().into());
            return;
        };
        match *target {
            Target::KernelWeight(i) => self.edit_kernel(|c| with_weight(c, i, v), cx),
            Target::KernelDivisor => self.edit_kernel(
                |c| {
                    Some(Convolution {
                        divisor: v,
                        ..c.clone()
                    })
                },
                cx,
            ),
            Target::KernelBias => self.edit_kernel(
                |c| {
                    Some(Convolution {
                        bias: v,
                        ..c.clone()
                    })
                },
                cx,
            ),
            _ => {}
        }
    }

    /// Keeps the dialog's kernel under `name`.
    pub(crate) fn save_kernel(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(d) = self.filter_dlg.as_mut() else {
            return;
        };
        let Filter::Convolve(c) = &d.filter else {
            return;
        };
        if name.is_empty() {
            return;
        }
        match save(name, c) {
            Ok(()) => {
                d.kernels.retain(|(n, _)| n != name);
                d.kernels.push((name.to_owned(), c.clone()));
            }
            Err(e) => self.notice = Some(tr(&e).to_owned().into()),
        }
        cx.notify();
    }

    /// A number that opens for typing when clicked.
    fn kernel_number(
        &self,
        id: (&'static str, usize),
        target: Target,
        v: f32,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(f) = self.field_view(target, t) {
            return div().w(px(34.0)).child(f).into_any_element();
        }
        let text = show(v);
        div()
            .id(id)
            .w(px(34.0))
            .h(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(2.0))
            .bg(t.base)
            .font(theme::number_font())
            .text_color(if v == 0.0 { t.muted } else { t.text })
            .hover(|d| d.bg(t.elevated))
            .on_click(cx.listener(move |s, _, _, cx| s.open_field(target, &text, cx)))
            .child(show(v))
            .into_any_element()
    }

    /// The editor for the dialog's convolution.
    pub(crate) fn kernel_editor(
        &self,
        c: &Convolution,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (w, h, weights) = c.kernel.as_grid();
        let mut out = Vec::new();
        if w > MAX_GRID || h > MAX_GRID {
            out.push(
                div()
                    .w_full()
                    .text_color(t.muted)
                    .child(tr(mark("this kernel is too wide to edit as a grid")).to_owned())
                    .into_any_element(),
            );
            return out;
        }
        for side in [3u32, 5, 7, 9] {
            let on = w == side;
            out.push(
                div()
                    .id(("kernel-side", side as usize))
                    .px_2()
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(if on { t.accent } else { t.border })
                    .text_color(if on { t.text } else { t.muted })
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.edit_kernel(|c| with_side(c, side), cx)),
                    )
                    .child(format!("{side}x{side}"))
                    .into_any_element(),
            );
        }
        let rows = weights.chunks(w as usize).enumerate().map(|(y, row)| {
            div()
                .flex()
                .gap(px(2.0))
                .children(row.iter().enumerate().map(|(x, &v)| {
                    let i = y * w as usize + x;
                    self.kernel_number(("kernel-weight", i), Target::KernelWeight(i), v, t, cx)
                }))
        });
        out.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(rows)
                .into_any_element(),
        );
        let labelled = |label: &'static str, n: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(n)
                .into_any_element()
        };
        out.push(labelled(
            mark("divide by"),
            self.kernel_number(
                ("kernel-divisor", 0),
                Target::KernelDivisor,
                c.divisor,
                t,
                cx,
            ),
        ));
        out.push(labelled(
            mark("then add"),
            self.kernel_number(("kernel-bias", 0), Target::KernelBias, c.bias, t, cx),
        ));
        out.push(
            div()
                .w_full()
                .text_color(t.muted)
                .child(tr(mark("divide by 0 means by the sum of the weights")).to_owned())
                .into_any_element(),
        );
        out.push(self.field_view(Target::KernelName, t).unwrap_or_else(|| {
            div()
                .id("kernel-save")
                .px_2()
                .h(px(22.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.muted)
                .hover(|d| d.text_color(t.text))
                .on_click(cx.listener(|s, _, _, cx| s.open_field(Target::KernelName, "", cx)))
                .child(tr(mark("keep this kernel as")).to_owned())
                .into_any_element()
        }));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_paint::filter::kernels;

    #[test]
    fn numbers_show_without_trailing_zeros() {
        assert_eq!(show(1.0), "1");
        assert_eq!(show(-0.25), "-0.25");
        assert_eq!(show(0.1234), "0.123");
    }

    #[test]
    fn resizing_keeps_the_middle() {
        let sharpen = kernels::sharpen(1.0);
        let five = with_side(&sharpen, 5).unwrap();
        let (_, _, w) = five.kernel.as_grid();
        assert_eq!(w[12], 5.0, "the middle stays in the middle");
        assert_eq!(w[7], -1.0);
        assert_eq!(w.iter().filter(|&&v| v != 0.0).count(), 5);
        let back = with_side(&five, 3).unwrap();
        assert_eq!(back.kernel, sharpen.kernel);
        assert!(with_side(&kernels::gaussian(8), 3).is_none(), "17 wide");
        assert!(with_side(&sharpen, 4).is_none());
        // A separable library kernel that fits becomes a grid.
        assert!(matches!(
            with_side(&kernels::box_blur(3), 3).unwrap().kernel,
            Kernel::Grid { .. }
        ));
    }

    #[test]
    fn a_weight_is_set_in_place() {
        let c = with_weight(&kernels::laplacian(false), 0, 2.5).unwrap();
        assert_eq!(c.kernel.as_grid().2[0], 2.5);
        assert!(with_weight(&kernels::laplacian(false), 9, 1.0).is_none());
    }

    #[test]
    fn saved_kernels_round_trip() {
        let mine = Convolution {
            divisor: 3.0,
            bias: -10.5,
            ..with_side(&kernels::emboss(135.0), 3).unwrap()
        };
        let saved = vec![
            ("relief".to_owned(), mine),
            ("edges".to_owned(), kernels::laplacian(true)),
        ];
        let back = read_saved(&write_saved(&saved));
        assert_eq!(back.len(), 2);
        for ((n, a), (m, b)) in saved.iter().zip(&back) {
            assert_eq!(n, m);
            assert_eq!(a.kernel.as_grid(), b.kernel.as_grid());
            assert_eq!((a.divisor, a.bias), (b.divisor, b.bias));
        }
        assert!(
            read_saved("[x]\n4 1 0\n1 2 3 4\n").is_empty(),
            "an even side"
        );
        assert!(read_saved("[x]\n3 1\n").is_empty(), "too short");
    }
}
