//! The sprite properties dialog: what the document holds, in numbers, and a button to
//! duplicate it. Duplicates share their pixels with the original until either changes.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Stats;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// The name of a color mode.
#[must_use]
pub fn mode_name(m: ColorMode) -> &'static str {
    match m {
        ColorMode::Rgba => mark("RGBA"),
        ColorMode::Indexed => mark("indexed"),
        ColorMode::Gray => mark("gray"),
    }
}

/// The dialog's lines: a label and its value.
#[must_use]
pub fn lines(
    size: (u32, u32),
    mode: ColorMode,
    palette: usize,
    st: &Stats,
    history: usize,
    timing: &xd_art_doc::frame::Timing,
) -> Vec<(&'static str, String)> {
    let mib = |b: usize| format!("{:.2} MB", b as f64 / f64::from(1 << 20));
    vec![
        (mark("size"), format!("{} x {}", size.0, size.1)),
        (mark("color mode"), tr(mode_name(mode)).to_owned()),
        (mark("palette"), palette.to_string()),
        (mark("frames"), st.frames.to_string()),
        (mark("length"), fill(tr("{0} ms"), &[&st.duration_ms])),
        (
            mark("frame timing"),
            match timing.fps {
                Some(fps) => fill(tr("{0} ms each, {1} fps"), &[&timing.shortest, &fps]),
                None => fill(tr("{0} to {1} ms"), &[&timing.shortest, &timing.longest]),
            },
        ),
        (
            mark("layers"),
            fill(tr("{0}, in {1} groups"), &[&st.layers, &st.groups]),
        ),
        (
            mark("cels"),
            fill(tr("{0}, {1} distinct images"), &[&st.cels, &st.images]),
        ),
        (mark("colors drawn"), st.colors.to_string()),
        (mark("tags"), st.tags.to_string()),
        (mark("slices"), st.slices.to_string()),
        (mark("pixel memory"), mib(st.pixel_bytes)),
        (mark("undo memory"), mib(history)),
    ]
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_properties(&mut self, cx: &mut Context<Self>) {
        self.props_open = !self.props_open && self.doc().is_some();
        cx.notify();
    }

    /// Opens a copy of the document on screen as a new untitled document.
    pub(crate) fn duplicate_sprite(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let copy = doc.sprite.snapshot();
        let (title, frame) = (doc.title(), doc.frame);
        self.untitled += 1;
        let mut d = Session::new(copy, self.untitled);
        d.frame = frame.min(d.sprite.frame_count().saturating_sub(1));
        self.add(d, cx);
        self.notice = Some(fill(tr("a copy of {0}"), &[&title]).into());
        self.props_open = false;
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn properties_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.props_open {
            return None;
        }
        let doc = self.doc()?;
        let s = &doc.sprite;
        let rows = lines(
            s.size(),
            s.mode(),
            s.palette().len(),
            &s.stats(),
            s.history().bytes(),
            &s.timing(),
        )
        .into_iter()
        .map(|(label, value)| {
            div()
                .flex()
                .justify_between()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(div().text_color(t.text).child(value))
        });
        let button = |id: &'static str, text: &str| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text.to_owned())
        };
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-150.0))
                .w(px(300.0))
                .flex()
                .flex_col()
                .gap_1()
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
                        .child(div().text_size(theme::size::title()).child(doc.title()))
                        .child(
                            button("props-close", tr("close"))
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_properties(cx))),
                        ),
                )
                .children(rows)
                .child(
                    div().mt_2().flex().justify_end().child(
                        button("props-duplicate", tr("duplicate sprite"))
                            .on_click(cx.listener(|s, _, _, cx| s.duplicate_sprite(cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_cover_the_numbers() {
        let st = Stats {
            frames: 3,
            pixel_bytes: 1 << 20,
            ..Stats::default()
        };
        let t = xd_art_doc::frame::Timing {
            shortest: 100,
            longest: 100,
            total: 300,
            fps: Some(10.0),
        };
        let l = lines((16, 8), ColorMode::Indexed, 4, &st, 0, &t);
        assert!(l.iter().any(|(_, v)| v == "100 ms each, 10 fps"));
        assert_eq!(l[0].1, "16 x 8");
        assert!(l.iter().any(|(k, v)| *k == "frames" && v == "3"));
        assert!(l.iter().any(|(_, v)| v == "1.00 MB"));
    }
}
