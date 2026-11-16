//! The history panel: every undo step, oldest first, then the steps that can be
//! redone. A click goes back or forward to that point. Steps that can be redone are
//! dimmed and struck through: drawing anything new now would lose them.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_text::tr;
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The step's label, or `None` for the line standing for the start.
    pub label: Option<String>,
    /// How many steps are done when this line is the current one.
    pub done: usize,
    /// It is where the document is now.
    pub current: bool,
    /// It can only be redone, and a new change would drop it.
    pub ahead: bool,
}

/// The lines of the panel, the start first.
#[must_use]
pub fn lines(doc: &Session) -> Vec<Line> {
    let h = doc.sprite.history();
    let done: Vec<&str> = h.done().collect();
    let n = done.len();
    let mut out = vec![Line {
        label: None,
        done: 0,
        current: n == 0,
        ahead: false,
    }];
    out.extend(done.iter().enumerate().map(|(i, l)| Line {
        label: Some((*l).to_owned()),
        done: i + 1,
        current: i + 1 == n,
        ahead: false,
    }));
    out.extend(h.undone().enumerate().map(|(i, l)| Line {
        label: Some(l.to_owned()),
        done: n + i + 1,
        current: false,
        ahead: true,
    }));
    out
}

impl Studio {
    /// Goes back or forward to `done` steps.
    pub(crate) fn go_to_step(&mut self, done: usize, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            if doc.sprite.undo_to(done) {
                doc.refresh();
            }
        }
        cx.notify();
    }

    /// The history panel.
    pub(crate) fn history_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let rows = lines(doc).into_iter().enumerate().map(|(i, l)| {
            let done = l.done;
            let text = match &l.label {
                Some(s) => tr(s).to_owned(),
                None => tr("start").to_owned(),
            };
            div()
                .id(("step", i))
                .h(px(20.0))
                .px_2()
                .flex()
                .items_center()
                .when(l.current, |d| d.bg(t.elevated).text_color(t.text))
                .when(!l.current, |d| d.text_color(t.muted))
                .when(l.ahead, |d| d.line_through().opacity(0.6))
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| s.go_to_step(done, cx)))
                .child(text)
        });
        div()
            .id("steps")
            .size_full()
            .overflow_y_scroll()
            .text_size(theme::size::small())
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    #[test]
    fn lines_show_done_and_redoable_steps() {
        let mut d = Session::blank(4, 4, ColorMode::Rgba, 1).unwrap();
        assert_eq!(lines(&d).len(), 1);
        assert!(lines(&d)[0].current);
        d.sprite.add_frame(1);
        d.sprite.add_frame(1);
        d.sprite.add_frame(1);
        d.sprite.undo_to(1);
        let l = lines(&d);
        assert_eq!(l.len(), 4);
        assert!(l[1].current);
        assert!(!l[1].ahead && l[2].ahead && l[3].ahead);
        assert_eq!(l.iter().map(|l| l.done).collect::<Vec<_>>(), [0, 1, 2, 3]);
        // Going to the last line redoes everything.
        d.sprite.undo_to(l[3].done);
        assert!(lines(&d)[3].current);
        assert!(lines(&d).iter().all(|l| !l.ahead));
    }
}
