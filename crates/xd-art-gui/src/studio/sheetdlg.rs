//! The sprite sheet dialog: pick a layout and the numbers, see the sheet and what it
//! costs as the settings change, then save the PNG and its JSON.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, Window, div, prelude::*, px};
use xd_art_fmt::sheet::{self, JsonStyle, Layout, Sheet, Stats};
use xd_art_fmt::split::{self, By, Export, Options};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;

/// Longest side of the preview, in logical pixels.
const PREVIEW: f32 = 300.0;

/// The layouts in the order the dialog lists them, with their labels.
pub const LAYOUTS: [(Layout, &str); 7] = [
    (Layout::Horizontal, mark("row")),
    (Layout::Vertical, mark("column")),
    (Layout::Grid(4), mark("grid")),
    (Layout::Rows(2), mark("rows")),
    (Layout::Square, mark("square")),
    (Layout::Packed, mark("shelves")),
    (Layout::MaxRects, mark("packed")),
];

/// A number the dialog steps with buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Number {
    /// Frames per row in a grid, or rows in a rows layout.
    Columns,
    /// Pixels between frames.
    Spacing,
    /// Pixels around the sheet.
    Margin,
    /// Transparent pixels around each frame.
    Padding,
    /// Edge pixels repeated around each frame.
    Extrude,
    /// Whole number scale.
    Scale,
}

/// The dialog's state.
pub struct SheetDialog {
    /// The settings.
    pub sheet: Sheet,
    /// How the sheet is split into files.
    pub split: Options,
    /// The numbers of the last layout, or why it failed.
    pub stats: Result<Stats, String>,
    preview: Option<Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
    /// What the preview was made from: document, history version, settings.
    key: Option<(usize, u64, Sheet)>,
}

/// Steps `n` of `sheet` by `by`, within sensible bounds.
pub fn step(sheet: &mut Sheet, n: Number, by: i32) {
    let bump = |v: u32, lo: u32, hi: u32| v.saturating_add_signed(by).clamp(lo, hi);
    match n {
        Number::Columns => match sheet.layout {
            Layout::Grid(c) => sheet.layout = Layout::Grid(bump(c, 1, 256)),
            Layout::Rows(c) => sheet.layout = Layout::Rows(bump(c, 1, 256)),
            _ => {}
        },
        Number::Spacing => sheet.spacing = bump(sheet.spacing, 0, 64),
        Number::Margin => sheet.margin = bump(sheet.margin, 0, 64),
        Number::Padding => sheet.padding = bump(sheet.padding, 0, 64),
        Number::Extrude => sheet.extrude = bump(sheet.extrude, 0, 16),
        Number::Scale => sheet.scale = bump(sheet.scale.max(1), 1, 16),
    }
}

/// The value shown for `n`.
#[must_use]
pub fn value(sheet: &Sheet, n: Number) -> u32 {
    match n {
        Number::Columns => match sheet.layout {
            Layout::Grid(c) | Layout::Rows(c) => c,
            _ => 0,
        },
        Number::Spacing => sheet.spacing,
        Number::Margin => sheet.margin,
        Number::Padding => sheet.padding,
        Number::Extrude => sheet.extrude,
        Number::Scale => sheet.scale.max(1),
    }
}

/// The stats as one line.
#[must_use]
pub fn describe(s: &Stats) -> String {
    fill(
        tr("{0} x {1} pixels, {2} frames, {3} stored, {4}% covered"),
        &[&s.size.0, &s.size.1, &s.frames, &s.stored, &s.used],
    )
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_sheet_dialog(&mut self, cx: &mut Context<Self>) {
        self.sheet_dlg = match self.sheet_dlg.take() {
            Some(d) => {
                self.recent_retired.extend(d.preview);
                None
            }
            // The settings this document was last exported with, if any.
            None if self.doc().is_some() => Some(SheetDialog {
                sheet: self
                    .doc()
                    .and_then(|d| {
                        d.sprite
                            .meta()
                            .iter()
                            .find(|(k, _)| k == sheet::META_KEY)
                            .map(|(_, v)| Sheet::from_text(v))
                    })
                    .unwrap_or_default(),
                split: self
                    .doc()
                    .and_then(|d| {
                        d.sprite
                            .meta()
                            .iter()
                            .find(|(k, _)| k == split::META_KEY)
                            .map(|(_, v)| Options::from_text(v))
                    })
                    .unwrap_or_default(),
                stats: Err(String::new()),
                preview: None,
                retired: Vec::new(),
                key: None,
            }),
            None => None,
        };
        cx.notify();
    }

    fn change_sheet(&mut self, f: impl FnOnce(&mut Sheet), cx: &mut Context<Self>) {
        if let Some(d) = self.sheet_dlg.as_mut() {
            f(&mut d.sheet);
        }
        cx.notify();
    }

    /// Lays the sheet out again when the document or the settings changed.
    fn refresh_sheet(&mut self) {
        let (index, dpr) = (self.active, self.dpr);
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        let Some(d) = self.sheet_dlg.as_mut() else {
            return;
        };
        let key = (index, doc.sprite.history().version(), d.sheet.clone());
        if d.key.as_ref() == Some(&key) {
            return;
        }
        d.key = Some(key);
        let made = sheet::plan(&doc.sprite, &d.sheet)
            .and_then(|p| Ok((p.stats, p.image()?)))
            .map_err(|e| e.to_string());
        match made {
            Ok((stats, img)) => {
                let side = (PREVIEW * dpr) as u32;
                let k = (side as f32 / img.width().max(img.height()) as f32).min(8.0 * dpr);
                let size = (
                    ((img.width() as f32 * k) as u32).max(1),
                    ((img.height() as f32 * k) as u32).max(1),
                );
                let rgba = super::anim::sample(&img, size, [[40, 42, 48], [52, 55, 62]]);
                let fresh = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
                d.retired.extend(d.preview.replace(fresh));
                d.stats = Ok(stats);
            }
            Err(e) => d.stats = Err(e),
        }
    }

    fn save_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let Some(d) = self.sheet_dlg.as_ref() else {
            return;
        };
        let dir = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let stem = doc.title();
        let stem = stem.trim_end_matches(".xda").to_owned();
        let (index, settings) = (self.active, d.sheet.clone());
        let handle = window.window_handle();
        if d.split.by != By::Nothing {
            // Several files: ask for the folder they go in.
            let options = d.split.clone();
            let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(tr("Save sheets here").into()),
            });
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(paths))) = pick.await else {
                    return;
                };
                let Some(folder) = paths.into_iter().next() else {
                    return;
                };
                handle
                    .update(cx, |_, _, cx| {
                        this.update(cx, |s, cx| {
                            let e = Export {
                                sheet: settings,
                                split: options,
                                target: folder,
                            };
                            s.start_export(index, e, cx);
                        })
                        .ok();
                    })
                    .ok();
            })
            .detach();
            return;
        }
        let pick = cx.prompt_for_new_path(&dir, Some(&format!("{stem} sheet.png")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            path.set_extension("png");
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| {
                        let e = Export {
                            sheet: settings,
                            split: Options::default(),
                            target: path,
                        };
                        s.start_export(index, e, cx);
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    /// Starts `e` on document `index` in the background; the status bar shows how far
    /// it is and can stop it. The settings are kept in the document's metadata and the
    /// export is remembered for "export again".
    pub(crate) fn start_export(&mut self, index: usize, e: Export, cx: &mut Context<Self>) {
        if self.exporting.is_some() {
            self.notice = Some(tr("an export is already running").into());
            cx.notify();
            return;
        }
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        for (key, text) in [
            (sheet::META_KEY, e.sheet.to_text()),
            (split::META_KEY, e.split.to_text()),
        ] {
            if doc
                .sprite
                .meta()
                .iter()
                .all(|(k, v)| k != key || *v != text)
            {
                doc.sprite.set_meta(key, &text);
            }
        }
        // The version after the settings were kept, so the export is not out of date
        // right away.
        doc.last_export = Some((e.clone(), doc.sprite.history().version()));
        let sprite = doc.sprite.snapshot();
        let title = doc.title();
        let progress = Arc::new(split::Progress::default());
        self.exporting = Some(progress.clone());
        cx.spawn(async move |this, cx| {
            let target = e.target.clone();
            let result = cx
                .background_executor()
                .spawn(async move { split::run(&sprite, &title, &e, &progress) })
                .await;
            this.update(cx, |s, cx| {
                s.exporting = None;
                s.notice = Some(
                    match result {
                        Ok(files) if files.len() == 1 => {
                            fill(tr("saved {0}"), &[&files[0].display()])
                        }
                        Ok(files) => fill(
                            tr("saved {0} sheets in {1}"),
                            &[&files.len(), &target.display()],
                        ),
                        Err(e) if e == "cancelled" => tr("export stopped").to_owned(),
                        Err(e) => fill(tr("could not save {0}: {1}"), &[&target.display(), &e]),
                    }
                    .into(),
                );
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Runs the active document's last export again, without the dialog.
    pub(crate) fn export_again(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        match self.docs.get(index).and_then(|d| d.last_export.clone()) {
            Some((e, _)) => self.start_export(index, e, cx),
            None => {
                self.notice = Some(tr("nothing exported yet: open the sheet dialog first").into());
                cx.notify();
            }
        }
    }

    /// Stops the running export before its next part.
    pub(crate) fn stop_export(&mut self) {
        if let Some(p) = &self.exporting {
            p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The dialog.
    pub(crate) fn sheet_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.refresh_sheet();
        let d = self.sheet_dlg.as_mut()?;
        let retired = std::mem::take(&mut d.retired);
        let d = self.sheet_dlg.as_ref()?;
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
        let layouts = LAYOUTS.iter().enumerate().map(|(i, &(l, label))| {
            let on = std::mem::discriminant(&l) == std::mem::discriminant(&d.sheet.layout);
            button(("sheet-layout", i), tr(label), on).on_click(cx.listener(move |s, _, _, cx| {
                s.change_sheet(
                    |sh| {
                        if std::mem::discriminant(&sh.layout) != std::mem::discriminant(&l) {
                            sh.layout = l;
                        }
                    },
                    cx,
                );
            }))
        });
        let count_label = if matches!(d.sheet.layout, Layout::Rows(_)) {
            mark("rows")
        } else {
            mark("per row")
        };
        let numbers = [
            (Number::Columns, count_label),
            (Number::Spacing, mark("spacing")),
            (Number::Margin, mark("margin")),
            (Number::Padding, mark("padding")),
            (Number::Extrude, mark("extrude edges")),
            (Number::Scale, mark("scale")),
        ]
        .into_iter()
        .enumerate()
        .filter(|(_, (n, _))| {
            *n != Number::Columns || matches!(d.sheet.layout, Layout::Grid(_) | Layout::Rows(_))
        })
        .map(|(i, (n, label))| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(button(("sheet-less", i), "-", false).on_click(
                    cx.listener(move |s, _, _, cx| s.change_sheet(|sh| step(sh, n, -1), cx)),
                ))
                .child(div().min_w(px(20.0)).child(value(&d.sheet, n).to_string()))
                .child(button(("sheet-more", i), "+", false).on_click(
                    cx.listener(move |s, _, _, cx| s.change_sheet(|sh| step(sh, n, 1), cx)),
                ))
        });
        let packed = d.sheet.layout == Layout::MaxRects;
        let toggles = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .when(packed, |el| {
                el.child(
                    button(
                        ("sheet-rotate", 0),
                        tr("turn frames to fit"),
                        d.sheet.rotate,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.change_sheet(|sh| sh.rotate = !sh.rotate, cx);
                    })),
                )
            })
            .child(
                button(
                    ("sheet-pow2", 0),
                    tr("power of two sides"),
                    d.sheet.power_of_two,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.change_sheet(|sh| sh.power_of_two = !sh.power_of_two, cx);
                })),
            )
            .child(
                button(
                    ("sheet-merge", 0),
                    tr("store repeated frames once"),
                    d.sheet.merge,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.change_sheet(|sh| sh.merge = !sh.merge, cx);
                })),
            );
        let styles = JsonStyle::ALL.into_iter().enumerate().map(|(i, j)| {
            button(("sheet-json", i), j.name(), d.sheet.json == j)
                .on_click(cx.listener(move |s, _, _, cx| s.change_sheet(|sh| sh.json = j, cx)))
        });
        let styles = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("json").to_owned()))
            .children(styles);
        let by_labels = [
            mark("one sheet"),
            mark("by layer"),
            mark("by tag"),
            mark("by layer and tag"),
        ];
        let splits = By::ALL
            .into_iter()
            .zip(by_labels)
            .enumerate()
            .map(|(i, (b, label))| {
                button(("sheet-split", i), tr(label), d.split.by == b).on_click(cx.listener(
                    move |s, _, _, cx| {
                        if let Some(d) = s.sheet_dlg.as_mut() {
                            d.split.by = b;
                        }
                        cx.notify();
                    },
                ))
            });
        let split_on = d.split.by != By::Nothing;
        // What will be written, from the names alone: cheap enough for every frame.
        let names_line = self
            .doc()
            .filter(|_| split_on)
            .map(|doc| {
                let names = split::names(&doc.sprite, &doc.title(), &d.split);
                let shown: Vec<&str> = names.iter().take(4).map(String::as_str).collect();
                let more = names.len().saturating_sub(shown.len());
                let list = if more > 0 {
                    fill(tr("{0} and {1} more"), &[&shown.join(", "), &more])
                } else {
                    shown.join(", ")
                };
                fill(tr("{0} files: {1}"), &[&names.len(), &list])
            })
            .unwrap_or_default();
        let template = if d.split.template.is_empty() {
            d.split.by.default_template().to_owned()
        } else {
            d.split.template.clone()
        };
        let flag = |id: &'static str, label: &str, on: bool, f: fn(&mut Options)| {
            button((id, 0), label, on).on_click(cx.listener(move |s, _, _, cx| {
                if let Some(d) = s.sheet_dlg.as_mut() {
                    f(&mut d.split);
                }
                cx.notify();
            }))
        };
        let parts_row = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().flex().flex_wrap().gap_1().children(splits))
            .when(split_on, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_color(t.muted).child(tr("names").to_owned()))
                        .child(
                            self.field_view(Target::SheetTemplate, t)
                                .unwrap_or_else(|| {
                                    button(("sheet-template", 0), &template, false)
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            let text = s
                                                .sheet_dlg
                                                .as_ref()
                                                .map(|d| d.split.template.clone())
                                                .unwrap_or_default();
                                            s.open_field(Target::SheetTemplate, &text, cx);
                                        }))
                                        .into_any_element()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(flag(
                            "sheet-visible",
                            tr("visible layers only"),
                            d.split.visible_only,
                            |o| o.visible_only = !o.visible_only,
                        ))
                        .child(flag(
                            "sheet-empty",
                            tr("skip empty parts"),
                            d.split.skip_empty,
                            |o| o.skip_empty = !o.skip_empty,
                        )),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("fields: {name} {layer} {tag} {frame} {index}").to_owned()),
                )
                .child(div().text_color(t.muted).child(names_line))
            });
        let stats = match &d.stats {
            Ok(s) => div().text_color(t.muted).child(describe(s)),
            Err(e) => div().text_color(t.danger).child(e.clone()),
        };
        let preview = div()
            .w_full()
            .h(px(PREVIEW))
            .rounded(px(3.0))
            .bg(t.canvas)
            .when_some(d.preview.clone(), |el, img| {
                el.child(super::anim::picture(img, retired))
            });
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
                                .child(tr("Sprite sheet").to_owned()),
                        )
                        .child(
                            button(("sheet-close", 0), tr("close"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_sheet_dialog(cx))),
                        ),
                )
                .child(div().flex().flex_wrap().gap_1().children(layouts))
                .child(div().flex().flex_wrap().gap_3().children(numbers))
                .child(toggles)
                .child(styles)
                .child(parts_row)
                .child(preview)
                .child(stats)
                .child(
                    div().flex().justify_end().child(
                        button(("sheet-save", 0), tr("Save sheet"), true)
                            .on_click(cx.listener(|s, _, window, cx| s.save_sheet(window, cx))),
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
    fn steps_stay_in_bounds() {
        let mut s = Sheet {
            layout: Layout::Grid(1),
            ..Sheet::default()
        };
        step(&mut s, Number::Columns, -1);
        assert_eq!(value(&s, Number::Columns), 1);
        step(&mut s, Number::Columns, 3);
        assert_eq!(s.layout, Layout::Grid(4));
        step(&mut s, Number::Spacing, -1);
        assert_eq!(s.spacing, 0);
        for _ in 0..20 {
            step(&mut s, Number::Extrude, 1);
        }
        assert_eq!(value(&s, Number::Extrude), 16);
        step(&mut s, Number::Padding, 2);
        assert_eq!(s.padding, 2);
        for _ in 0..40 {
            step(&mut s, Number::Scale, 1);
        }
        assert_eq!(value(&s, Number::Scale), 16);
        let mut rows = Sheet {
            layout: Layout::Rows(2),
            ..Sheet::default()
        };
        step(&mut rows, Number::Columns, 1);
        assert_eq!(rows.layout, Layout::Rows(3));
        let mut row = Sheet::default();
        step(&mut row, Number::Columns, 1);
        assert_eq!(row.layout, Layout::Horizontal, "only grids have columns");
    }

    #[test]
    fn the_dialog_line_reads_well() {
        let sp = xd_art_doc::sprite::Sprite::new(4, 4, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let p = sheet::plan(&sp, &Sheet::default()).unwrap();
        assert!(describe(&p.stats).starts_with("4 x 4 pixels, 1 frames"));
    }
}
