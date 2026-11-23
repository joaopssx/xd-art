//! The list of built-in palettes: search by name, filter by how many colors, and a
//! click hands the palette to the load question. Only names, counts and sources are
//! read to draw the list; a palette is built when it is picked.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_core::palette::{BUILTINS, Builtin, builtin};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::field::Target;

/// How many colors the listed palettes may have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Count {
    /// Every palette.
    #[default]
    Any,
    /// At most this many.
    UpTo(u16),
    /// More than 64.
    Many,
}

impl Count {
    /// Every filter, as the buttons show them.
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::UpTo(4),
        Self::UpTo(16),
        Self::UpTo(64),
        Self::Many,
    ];

    fn label(self) -> String {
        match self {
            Self::Any => tr(mark("any")).to_owned(),
            Self::UpTo(n) => fill(tr("up to {0}"), &[&n]),
            Self::Many => tr(mark("more")).to_owned(),
        }
    }

    fn takes(self, n: u16) -> bool {
        match self {
            Self::Any => true,
            Self::UpTo(m) => n <= m,
            Self::Many => n > 64,
        }
    }
}

/// The list while it is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    /// Text the names must contain, any case.
    pub query: String,
    /// The color count filter.
    pub count: Count,
}

/// The built-in palettes that pass `query` and `count`, in menu order.
#[must_use]
pub fn listed(query: &str, count: Count) -> Vec<&'static Builtin> {
    let q = query.trim().to_lowercase();
    BUILTINS
        .iter()
        .filter(|b| count.takes(b.count) && b.name.contains(q.as_str()))
        .collect()
}

impl Studio {
    /// Opens the list of built-in palettes.
    pub(crate) fn open_builtins(&mut self, cx: &mut Context<Self>) {
        self.builtins = Some(Picker::default());
        self.open_field(Target::PaletteSearch, "", cx);
    }

    /// The search text, live while it is being typed.
    fn builtin_query(&self) -> String {
        match &self.field {
            Some(f) if f.target == Target::PaletteSearch => f.text.clone(),
            _ => self
                .builtins
                .as_ref()
                .map(|p| p.query.clone())
                .unwrap_or_default(),
        }
    }

    /// Closes the list and asks how to load `name`.
    fn pick_builtin(&mut self, name: &'static str, cx: &mut Context<Self>) {
        self.builtins = None;
        if self
            .field
            .as_ref()
            .is_some_and(|f| f.target == Target::PaletteSearch)
        {
            self.field = None;
        }
        if let Some(p) = builtin(name) {
            let colors = p.colors().iter().map(|c| [c[0], c[1], c[2], 255]);
            self.pal_load = Some((xd_art_doc::palette::Palette::new(colors), name.to_owned()));
        }
        cx.notify();
    }

    /// The list, when open.
    pub(crate) fn builtins_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pick = self.builtins.as_ref()?;
        let query = self.builtin_query();
        let search = self
            .field_view(Target::PaletteSearch, t)
            .unwrap_or_else(|| {
                let shown = query.clone();
                div()
                    .id("builtin-search")
                    .flex_1()
                    .px_1()
                    .h(px(18.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(t.border)
                    .text_color(if shown.is_empty() { t.muted } else { t.text })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_field(Target::PaletteSearch, &shown, cx);
                    }))
                    .child(if query.is_empty() {
                        tr(mark("search by name")).to_owned()
                    } else {
                        query.clone()
                    })
                    .into_any_element()
            });
        let counts = Count::ALL.map(|c| {
            let on = pick.count == c;
            div()
                .id((
                    "builtin-count",
                    Count::ALL.iter().position(|x| *x == c).unwrap_or(0),
                ))
                .px_1()
                .rounded(px(3.0))
                .when(on, |d| d.bg(t.elevated).text_color(t.text))
                .when(!on, |d| d.text_color(t.muted))
                .hover(|d| d.text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(p) = s.builtins.as_mut() {
                        p.count = c;
                    }
                    cx.notify();
                }))
                .child(c.label())
        });
        let rows: Vec<_> = listed(&query, pick.count)
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                let name = b.name;
                div()
                    .id(("builtin", i))
                    .flex()
                    .gap_2()
                    .px_1()
                    .rounded(px(3.0))
                    .hover(|d| d.bg(t.elevated))
                    .tooltip(Tooltip::text(b.source, None, t))
                    .on_click(cx.listener(move |s, _, _, cx| s.pick_builtin(name, cx)))
                    .child(div().flex_1().text_color(t.text).child(name))
                    .child(
                        div()
                            .font(theme::number_font())
                            .text_color(t.muted)
                            .child(b.count.to_string()),
                    )
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .text_color(t.muted)
                .child(tr(mark("no palette matches")).to_owned())
        });
        Some(
            div()
                .absolute()
                .top(px(80.0))
                .left_1_2()
                .ml(px(-170.0))
                .w(px(340.0))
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
                        .items_center()
                        .gap_2()
                        .child(tr(mark("built-in palettes")).to_owned())
                        .child(search),
                )
                .child(div().flex().flex_wrap().gap_1().children(counts))
                .child(
                    div()
                        .id("builtin-list")
                        .max_h(px(320.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows)
                        .children(empty),
                )
                .child(
                    div()
                        .id("builtin-close")
                        .px_2()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(t.border)
                        .hover(|d| d.border_color(t.accent))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.builtins = None;
                            if s.field
                                .as_ref()
                                .is_some_and(|f| f.target == Target::PaletteSearch)
                            {
                                s.field = None;
                            }
                            cx.notify();
                        }))
                        .child(tr("Cancel").to_owned()),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_count_narrow_the_list() {
        assert_eq!(listed("", Count::Any).len(), BUILTINS.len());
        let cga: Vec<_> = listed(" CGA ", Count::Any).iter().map(|b| b.name).collect();
        assert_eq!(cga, ["cga", "cga-0-high", "cga-1-high"]);
        assert_eq!(
            listed("cga", Count::UpTo(4))
                .iter()
                .map(|b| b.name)
                .collect::<Vec<_>>(),
            ["cga-0-high", "cga-1-high"]
        );
        assert!(listed("", Count::Many).iter().all(|b| b.count > 64));
        assert!(listed("", Count::UpTo(16)).iter().all(|b| b.count <= 16));
        assert!(listed("no such thing", Count::Any).is_empty());
    }
}
