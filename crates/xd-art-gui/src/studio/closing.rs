//! Closing documents and quitting, with one question for all unsaved work; saving a
//! copy; and sharing a file (its path, or its folder).

use std::path::PathBuf;

use gpui::{Context, PromptLevel, Window};
use xd_art_text::{fill, mark, tr};

use super::Studio;

/// What happens once the unsaved documents are dealt with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    /// Close the documents asked about.
    Close,
    /// Quit the program.
    Quit,
}

/// The text of the question for these unsaved documents: one line per document, so the
/// user sees what would be lost.
#[must_use]
pub fn question(titles: &[String]) -> (String, String) {
    let head = if titles.len() == 1 {
        fill(tr("{0} has unsaved changes."), &[&titles[0]])
    } else {
        fill(tr("{0} documents have unsaved changes:"), &[&titles.len()])
    };
    let body = if titles.len() == 1 {
        tr("Save it before closing?").to_owned()
    } else {
        titles.join("\n")
    };
    (head, body)
}

impl Studio {
    /// Closes the document on screen, asking first when it has unsaved changes.
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc().is_some() {
            self.close_these(vec![self.active], After::Close, window, cx);
        }
    }

    /// Closes every document, asking once about all the unsaved ones.
    pub(crate) fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = (0..self.docs.len()).collect();
        self.close_these(all, After::Close, window, cx);
    }

    /// Quits, asking once about all the unsaved documents.
    pub(crate) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = (0..self.docs.len()).collect();
        self.close_these(all, After::Quit, window, cx);
    }

    fn close_these(
        &mut self,
        which: Vec<usize>,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dirty: Vec<usize> = which
            .iter()
            .copied()
            .filter(|&i| self.docs.get(i).is_some_and(super::session::Session::dirty))
            .collect();
        if dirty.is_empty() {
            self.finish(&which, after, cx);
            return;
        }
        let titles: Vec<String> = dirty.iter().map(|&i| self.docs[i].title()).collect();
        let (head, body) = question(&titles);
        let answer = window.prompt(
            PromptLevel::Warning,
            &head,
            Some(&body),
            &[tr("Save"), tr("Don't save"), tr("Cancel")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let choice = answer.await;
            this.update(cx, |s, cx| match choice {
                Ok(0) if s.save_each(&dirty, cx) => s.finish(&which, after, cx),
                Ok(1) => s.finish(&which, after, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    /// Saves documents `which` to their files. Documents that were never saved have no
    /// file to go to: the first one is shown with a note and nothing is closed.
    fn save_each(&mut self, which: &[usize], cx: &mut Context<Self>) -> bool {
        if let Some(&i) = which.iter().find(|&&i| self.docs[i].path.is_none()) {
            self.active = i;
            self.notice = Some(
                fill(
                    tr("{0} has no file yet: save it with save as first"),
                    &[&self.docs[i].title()],
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        for &i in which {
            let doc = &mut self.docs[i];
            let Some(path) = doc.path.clone() else {
                continue;
            };
            if let Err(e) = doc.save_to(&path) {
                self.active = i;
                self.notice =
                    Some(fill(tr("could not save {0}: {1}"), &[&path.display(), &e]).into());
                cx.notify();
                return false;
            }
            self.drop_backup(i);
        }
        true
    }

    fn finish(&mut self, which: &[usize], after: After, cx: &mut Context<Self>) {
        match after {
            After::Quit => {
                for i in 0..self.docs.len() {
                    self.drop_backup(i);
                }
                cx.quit();
            }
            After::Close => {
                let mut sorted = which.to_vec();
                sorted.sort_unstable();
                for &i in sorted.iter().rev() {
                    self.remove(i, cx);
                }
            }
        }
    }

    /// Asks where to save a tiled preview of the frame on screen, three copies each
    /// way the tiled mode repeats (three by three when it is off), and writes it as a
    /// PNG.
    pub(crate) fn export_tiled(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let dir = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let stem = doc.title();
        let stem = stem.trim_end_matches(".xda").to_owned();
        let copy = doc.sprite.snapshot();
        let (frame, wrap) = (doc.frame, self.tools.wrap);
        let pick = cx.prompt_for_new_path(&dir, Some(&format!("{stem} tiled.png")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("png");
            }
            let done = cx
                .background_executor()
                .spawn(async move {
                    let png = xd_art_fmt::png::tiled(&copy, frame, 3, wrap, 1)
                        .map_err(|e| e.to_string())?;
                    std::fs::write(&path, png).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                s.notice = Some(match done {
                    Ok(()) => tr("tiled preview saved").to_owned().into(),
                    Err(e) => e.into(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks where to save a copy of the document on screen and writes it there, in the
    /// format of the extension chosen.
    pub(crate) fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let dir = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let stem = doc.title();
        let stem = stem.trim_end_matches(".xda");
        let pick = cx.prompt_for_new_path(&dir, Some(&format!("{stem} copy.xda")));
        let index = self.active;
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("xda");
            }
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| s.ask_copy_settings(index, path, window, cx))
                        .ok();
                })
                .ok();
        })
        .detach();
    }

    /// Writes the copy, asking first when the format cannot hold everything: one frame
    /// only, no transparency, layers flattened.
    pub(crate) fn write_copy(
        &mut self,
        index: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use xd_art_fmt::formats::kind::{Kind, losses};
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        let kind = Kind::of_path(&path);
        let lost = kind.map(|k| losses(k, &doc.sprite)).unwrap_or_default();
        if lost.is_empty() {
            self.finish_copy(index, &path, false, cx);
            return;
        }
        let frames = kind.is_some_and(|k| !k.caps().frames) && doc.sprite.frame_count() > 1;
        let detail = lost.iter().map(|l| tr(l)).collect::<Vec<_>>().join("\n");
        let buttons: &[&str] = if frames {
            &[tr("This frame"), tr("Every frame, numbered"), tr("Cancel")]
        } else {
            &[tr("Save anyway"), tr("Cancel")]
        };
        let answer = window.prompt(
            PromptLevel::Info,
            tr("The copy cannot hold everything:"),
            Some(&detail),
            buttons,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let choice = answer.await;
            this.update(cx, |s, cx| match (choice, frames) {
                (Ok(0), _) => s.finish_copy(index, &path, false, cx),
                (Ok(1), true) => s.finish_copy(index, &path, true, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    fn finish_copy(
        &mut self,
        index: usize,
        path: &std::path::Path,
        numbered: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        self.notice = Some(match doc.save_copy(path, numbered) {
            Ok(notes) if notes.is_empty() => {
                fill(tr("saved a copy as {0}"), &[&path.display()]).into()
            }
            Ok(notes) => format!(
                "{} ({})",
                fill(tr("saved a copy as {0}"), &[&path.display()]),
                notes.join("; ")
            )
            .into(),
            Err(e) => fill(tr("could not save {0}: {1}"), &[&path.display(), &e]).into(),
        });
        cx.notify();
    }

    /// Puts the file path of the document on screen on the clipboard.
    pub(crate) fn copy_path(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.doc().and_then(|d| d.path.clone()) else {
            self.notice = Some(tr(mark("the document has no file yet")).to_owned().into());
            cx.notify();
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.display().to_string()));
        self.notice = Some(fill(tr("copied {0}"), &[&path.display()]).into());
        cx.notify();
    }

    /// Shows the file of the document on screen in the system's file manager.
    pub(crate) fn show_in_folder(&mut self, cx: &mut Context<Self>) {
        match self.doc().and_then(|d| d.path.clone()) {
            Some(path) => cx.reveal_path(&path),
            None => {
                self.notice = Some(tr("the document has no file yet").to_owned().into());
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_names_every_unsaved_document() {
        let (head, body) = question(&["a.xda".into()]);
        assert!(head.contains("a.xda"));
        assert!(!body.is_empty());
        let (head, body) = question(&["a.xda".into(), "untitled 2".into()]);
        assert!(head.contains('2'));
        assert_eq!(body, "a.xda\nuntitled 2");
    }
}
