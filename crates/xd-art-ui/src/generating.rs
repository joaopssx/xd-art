//! What every generator dialog shares: a preview that only shows the latest settings,
//! made after they settle; a job that can be stopped; and the dialog's frame.
//!
//! A dialog asks [`Latest`] for a number each time its settings change, waits
//! [`SETTLE`], makes its preview off the interface thread and shows it only if no
//! newer one was asked for meanwhile. A long job takes a [`Cancel`] from [`Making`],
//! which stops the one before; the job checks it as it goes.

use std::time::Duration;

use gpui::{Div, SharedString, Stateful, div, prelude::*, px};
use xd_art_core::cancel::Cancel;

use crate::theme::{self, Palette};

/// How long a preview waits after the last change before it is made, so dragging
/// through values does not start one for each.
pub const SETTLE: Duration = Duration::from_millis(150);

/// Counts the previews asked for, so a late one is dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latest {
    asked: u64,
}

impl Latest {
    /// Asks for a new preview and returns its number.
    pub fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Whether preview `n` is still the latest asked for.
    #[must_use]
    pub fn current(&self, n: u64) -> bool {
        n == self.asked
    }
}

/// The long job a dialog runs, if any.
#[derive(Debug, Default)]
pub struct Making {
    cancel: Option<Cancel>,
}

impl Making {
    /// Starts a job, stopping the one before, and returns the token it checks.
    pub fn start(&mut self) -> Cancel {
        self.stop();
        let c = Cancel::new();
        self.cancel = Some(c.clone());
        c
    }

    /// Stops the job, if one runs.
    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
    }

    /// The job ended by itself.
    pub fn done(&mut self) {
        self.cancel = None;
    }

    /// Whether a job runs.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.cancel.is_some()
    }
}

/// A generator dialog's frame: a panel near the top left of the canvas, `width`
/// logical pixels wide, scrolling when tall, with its title on top.
pub fn panel(
    id: &'static str,
    title: impl Into<SharedString>,
    width: f32,
    t: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(px(48.0))
        .left(px(12.0))
        .w(px(width))
        .max_h(px(640.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(6.0))
        .bg(t.panel)
        .border_1()
        .border_color(t.border)
        .text_size(theme::size::small())
        .child(div().text_color(t.text).child(title.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_preview_counts() {
        let mut l = Latest::default();
        let a = l.ask();
        let b = l.ask();
        assert!(!l.current(a) && l.current(b));
    }

    #[test]
    fn a_new_job_stops_the_old_one() {
        let mut m = Making::default();
        assert!(!m.busy());
        let first = m.start();
        let second = m.start();
        assert!(first.is_cancelled() && !second.is_cancelled() && m.busy());
        m.stop();
        assert!(second.is_cancelled() && !m.busy());
        let third = m.start();
        m.done();
        assert!(!third.is_cancelled() && !m.busy());
    }
}
