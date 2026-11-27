//! The script console: what scripts print, warn and fail with, in one place.
//!
//! Every line has the time since Studio started, the script it came from and its level.
//! The console keeps the newest [`KEPT`] lines whether it is open or not (a short list of
//! strings); drawing it, and anything else it does, happens only while it is open. With
//! `XD_ART_TRACE` set it also shows Studio's own trace lines, such as startup times.
//! An error shows the script's line it names, with that line of code under it.

use std::collections::VecDeque;
use std::time::Instant;

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_text::tr;
use xd_art_ui::form;
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// How many lines the console keeps.
pub const KEPT: usize = 1000;

/// How serious a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// `print` and `console.log`.
    Log,
    /// `console.warn`.
    Warn,
    /// `console.error`, and scripts that failed.
    Error,
    /// Studio's own trace lines.
    Trace,
}

impl Level {
    /// Every level, in the order the filter shows them.
    pub const ALL: [Self; 4] = [Self::Log, Self::Warn, Self::Error, Self::Trace];

    /// Its name, as the filter shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Log => "log",
            Self::Warn => "warnings",
            Self::Error => "errors",
            Self::Trace => "trace",
        }
    }
}

/// One line of the console.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds since Studio started.
    pub secs: f32,
    /// The script it came from.
    pub script: String,
    /// Its level.
    pub level: Level,
    /// What it says.
    pub text: String,
}

/// The console's lines and what it shows.
#[derive(Debug)]
pub struct Console {
    /// The lines, oldest first.
    pub lines: VecDeque<Line>,
    /// Which levels are shown, in [`Level::ALL`] order.
    pub shown: [bool; 4],
    /// Whether the console is open.
    pub open: bool,
    started: Instant,
    /// How many trace lines were taken.
    traced: usize,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            shown: [true; 4],
            open: false,
            started: Instant::now(),
            traced: 0,
        }
    }
}

/// The level of a log line and its text: `console.warn` and `console.error` lines start
/// with `warning: ` and `error: `.
#[must_use]
pub fn level_of(line: &str) -> (Level, &str) {
    if let Some(t) = line.strip_prefix("warning: ") {
        (Level::Warn, t)
    } else if let Some(t) = line.strip_prefix("error: ") {
        (Level::Error, t)
    } else {
        (Level::Log, line)
    }
}

/// An error made short: its first line, and under it the line of `code` it names
/// (`name:12:`), numbered.
#[must_use]
pub fn short_error(message: &str, name: &str, code: &str) -> String {
    let first = message.lines().next().unwrap_or_default().to_owned();
    let mine = format!("{name}:");
    let line = first
        .find(&mine)
        .and_then(|i| first[i + mine.len()..].split(':').next())
        .and_then(|n| n.trim().parse::<usize>().ok());
    match line.and_then(|n| code.lines().nth(n.wrapping_sub(1)).map(|l| (n, l))) {
        Some((n, l)) => format!("{first}\n{n:>5} | {}", l.trim_end()),
        None => first,
    }
}

impl Console {
    /// Adds a line from `script`.
    pub fn push(&mut self, script: &str, level: Level, text: &str) {
        self.lines.push_back(Line {
            secs: self.started.elapsed().as_secs_f32(),
            script: script.to_owned(),
            level,
            text: text.to_owned(),
        });
        while self.lines.len() > KEPT {
            self.lines.pop_front();
        }
    }

    /// Adds a script's log lines, each at the level it was written with.
    pub fn push_log(&mut self, script: &str, log: &[String]) {
        for l in log {
            let (level, text) = level_of(l);
            self.push(script, level, text);
        }
    }

    /// Takes the trace lines written since the last call.
    pub fn take_trace(&mut self) {
        let all = crate::trace::recent();
        for l in all.iter().skip(self.traced) {
            self.push("xd-art", Level::Trace, l);
        }
        self.traced = all.len();
    }

    /// The lines its filter shows.
    pub fn visible(&self) -> impl Iterator<Item = &Line> {
        self.lines
            .iter()
            .filter(|l| self.shown[Level::ALL.iter().position(|&x| x == l.level).unwrap_or(0)])
    }
}

impl Studio {
    /// Opens or closes the console.
    pub(crate) fn toggle_console(&mut self, cx: &mut Context<Self>) {
        self.console.open = !self.console.open;
        if self.console.open {
            self.console.take_trace();
        }
        cx.notify();
    }

    /// The console, when open.
    pub(crate) fn console_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.console.open {
            return None;
        }
        self.console.take_trace();
        let c = &self.console;
        let filters = Level::ALL.iter().enumerate().map(|(i, l)| {
            form::chip(("console-level", i), tr(l.name()).to_owned(), c.shown[i], t).on_click(
                cx.listener(move |s, _, _, cx| {
                    s.console.shown[i] = !s.console.shown[i];
                    cx.notify();
                }),
            )
        });
        let lines: Vec<&Line> = c.visible().collect();
        let start = lines.len().saturating_sub(300);
        let rows = lines[start..].iter().map(|l| {
            let color = match l.level {
                Level::Log => t.text,
                Level::Warn => t.accent,
                Level::Error => t.danger,
                Level::Trace => t.muted,
            };
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(56.0))
                        .flex_none()
                        .text_color(t.muted)
                        .child(format!("{:>7.1}", l.secs)),
                )
                .child(
                    div()
                        .w(px(110.0))
                        .flex_none()
                        .overflow_hidden()
                        .text_color(t.muted)
                        .child(l.script.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .text_color(color)
                        .children(l.text.lines().map(|x| div().child(x.to_owned()))),
                )
        });
        Some(
            div()
                .id("console")
                .absolute()
                .bottom(px(40.0))
                .left(px(60.0))
                .right(px(60.0))
                .h(px(260.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(form::label(tr("script console").to_owned(), t))
                        .children(filters)
                        .child(div().flex_1())
                        .child(
                            form::button("console-clear", tr("clear").to_owned(), t).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.console.lines.clear();
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            form::button("console-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_console(cx))),
                        ),
                )
                .child(
                    div()
                        .id("console-lines")
                        .flex_1()
                        .overflow_y_scroll()
                        .font(theme::number_font())
                        .flex()
                        .flex_col()
                        .children(rows),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_their_level_and_the_filter_hides_some() {
        let mut c = Console::default();
        c.push_log(
            "a.lua",
            &[
                "hello".into(),
                "warning: careful".into(),
                "error: broken".into(),
            ],
        );
        assert_eq!(
            c.lines.iter().map(|l| l.level).collect::<Vec<_>>(),
            [Level::Log, Level::Warn, Level::Error]
        );
        assert_eq!(c.lines[1].text, "careful");
        c.shown[0] = false;
        assert_eq!(c.visible().count(), 2);
        for i in 0..KEPT + 5 {
            c.push("b.lua", Level::Log, &i.to_string());
        }
        assert_eq!(c.lines.len(), KEPT, "the oldest go first");
    }

    #[test]
    fn an_error_shows_the_line_it_names() {
        let code = "print(1)\nlocal x = nil\nx.y = 1\n";
        let e = short_error(
            "t.lua:3: attempt to index a nil value\nstack traceback:\n\t...",
            "t.lua",
            code,
        );
        assert_eq!(e, "t.lua:3: attempt to index a nil value\n    3 | x.y = 1");
        assert_eq!(short_error("no place here", "t.lua", code), "no place here");
    }
}
