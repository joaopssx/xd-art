//! Backups of changed documents, and getting them back after a crash.
//!
//! Every few minutes (see the preferences) each document with unsaved changes since
//! its last backup is copied without its undo history, written as `.xda` in the
//! background to a `backup` folder next to the config file, first under a temporary
//! name and then renamed, so a crash mid-write never leaves half a backup. A text file
//! beside it holds the document's title, the path of its own file (if it has one) and
//! when the backup was made, one per line; backups from before held the title only.
//! The user's own file is never written.
//!
//! Saving or closing a document removes its backup. So any backup still there when
//! Studio starts is work that was not saved: the welcome screen offers to open it (as
//! an untitled document, so saving asks where) or to throw it away.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_fmt::xda;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// The backup folder, next to the config file.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::data_path().map(|d| d.join("backup"))
}

/// Where earlier builds kept backups, next to the settings; still read, so nothing they
/// left is lost.
#[must_use]
pub fn old_dir() -> Option<PathBuf> {
    crate::config::path()
        .and_then(|p| p.parent().map(|d| d.join("backup")))
        .filter(|d| Some(d) != dir().as_ref())
}

/// A backup found on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The `.xda` file.
    pub file: PathBuf,
    /// The document's title when it was backed up.
    pub title: String,
    /// The document's own file, if it had one.
    pub path: Option<PathBuf>,
    /// When the backup was made, in seconds since 1970.
    pub made: Option<u64>,
    /// How it stands against the document's file, looked at when the list was read.
    pub against: Against,
}

/// How a backup stands against the document's own file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Against {
    /// The document had no file, or the backup does not say.
    NoFile,
    /// The file is gone.
    Missing,
    /// The file was saved before the backup: the backup has newer work.
    Older,
    /// The file was saved after the backup, by this or another program.
    Newer,
}

/// Seconds since 1970 of `t`.
fn secs(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// How `f` stands against its document's file.
#[must_use]
pub fn against(f: &Found) -> Against {
    let (Some(path), Some(made)) = (&f.path, f.made) else {
        return Against::NoFile;
    };
    match std::fs::metadata(path).and_then(|m| m.modified()) {
        Err(_) => Against::Missing,
        Ok(t) if secs(t) > made => Against::Newer,
        Ok(_) => Against::Older,
    }
}

/// Writes `sprite` as backup `id` in `dir`, titled `title`.
///
/// # Errors
///
/// The folder or the files could not be written.
pub fn write(
    dir: &Path,
    id: u64,
    sprite: &Sprite,
    title: &str,
    path: Option<&Path>,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // Written whole and flushed to the disk before it takes the name, like a save.
    xd_art_fmt::file::write(&dir.join(format!("{id}.xda")), &xda::save(sprite))?;
    let note = format!(
        "{}\n{}\n{}\n",
        title.replace('\n', " "),
        path.map(|p| p.display().to_string()).unwrap_or_default(),
        secs(std::time::SystemTime::now())
    );
    xd_art_fmt::file::write(&dir.join(format!("{id}.txt")), note.as_bytes())
}

/// The title, path and time in a backup's text file.
fn note(text: &str) -> (String, Option<PathBuf>, Option<u64>) {
    let mut lines = text.lines();
    let title = lines.next().unwrap_or_default().to_owned();
    let path = lines
        .next()
        .filter(|l| !l.trim().is_empty())
        .map(PathBuf::from);
    let made = lines.next().and_then(|l| l.trim().parse().ok());
    (title, path, made)
}

/// Removes backup `id` from `dir`, if there is one.
pub fn remove(dir: &Path, id: u64) {
    std::fs::remove_file(dir.join(format!("{id}.xda"))).ok();
    std::fs::remove_file(dir.join(format!("{id}.txt"))).ok();
}

/// The backups in `dir`. Unfinished writes are left out.
#[must_use]
pub fn list(dir: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Found> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "xda"))
        .map(|file| {
            let text = std::fs::read_to_string(file.with_extension("txt")).unwrap_or_default();
            let (title, path, made) = note(&text);
            let mut f = Found {
                file,
                title,
                path,
                made,
                against: Against::NoFile,
            };
            f.against = against(&f);
            f
        })
        .collect();
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// Reads a backup.
///
/// # Errors
///
/// The file is missing or damaged.
pub fn read(f: &Found) -> xd_art_fmt::Result<Sprite> {
    xda::load_file(&f.file, &Limits::default())
}

/// Seconds since 1970, now.
fn now_secs() -> u64 {
    secs(std::time::SystemTime::now())
}

/// How long ago `secs` seconds is, roughly.
#[must_use]
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => tr("backed up just now").to_owned(),
        60..3600 => fill(tr("backed up {0} min ago"), &[&(secs / 60)]),
        3600..86_400 => fill(tr("backed up {0} h ago"), &[&(secs / 3600)]),
        _ => fill(tr("backed up {0} days ago"), &[&(secs / 86_400)]),
    }
}

/// A backup name for a new document: the time, so names from different runs differ.
#[must_use]
pub fn new_id(n: usize) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    now * 1000 + (n as u64 % 1000)
}

impl Studio {
    /// Starts the backup loop and reads what an earlier run left behind.
    pub(crate) fn start_autosave(&mut self, cx: &mut Context<Self>) {
        self.backups = [dir(), old_dir()]
            .into_iter()
            .flatten()
            .flat_map(|d| list(&d))
            .collect();
        self._autosave = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(20))
                    .await;
                let jobs = this.update(cx, |s, _| s.due_backups());
                let Ok(jobs) = jobs else { break };
                if jobs.is_empty() {
                    continue;
                }
                let Some(d) = dir() else { continue };
                cx.background_executor()
                    .spawn(async move {
                        for (id, sprite, title, path) in jobs {
                            write(&d, id, &sprite, &title, path.as_deref()).ok();
                        }
                    })
                    .await;
            }
        }));
    }

    /// Copies of the documents whose backup is out of date, marked as backed up.
    fn due_backups(&mut self) -> Vec<(u64, Sprite, String, Option<PathBuf>)> {
        let s = self.prefs.settings;
        let every = Duration::from_secs(u64::from(s.autosave_minutes) * 60);
        if !s.autosave {
            return Vec::new();
        }
        let now = Instant::now();
        let mut out = Vec::new();
        for (n, d) in self.docs.iter_mut().enumerate() {
            let v = d.sprite.history().version();
            let due = d.dirty()
                && d.backup.version != Some(v)
                && d.backup.at.is_none_or(|t| now.duration_since(t) >= every);
            if due {
                let id = *d.backup.id.get_or_insert_with(|| new_id(n));
                d.backup.version = Some(v);
                d.backup.at = Some(now);
                out.push((id, d.sprite.snapshot(), d.title(), d.path.clone()));
            }
        }
        out
    }

    /// Forgets the backup of a document that was saved or closed.
    pub(crate) fn drop_backup(&mut self, index: usize) {
        if let (Some(d), Some(dir)) = (self.docs.get_mut(index), dir())
            && let Some(id) = d.backup.id.take()
        {
            remove(&dir, id);
            d.backup.version = None;
        }
    }

    fn recover(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(f) = self.backups.get(i).cloned() else {
            return;
        };
        match read(&f) {
            Ok(sprite) => {
                self.untitled += 1;
                let mut doc = super::session::Session::new(sprite, self.untitled);
                // Changed, so closing it asks; saving asks where.
                doc.recovered = Some(f.title.clone());
                self.add(doc, cx);
                std::fs::remove_file(&f.file).ok();
                std::fs::remove_file(f.file.with_extension("txt")).ok();
                self.backups.remove(i);
            }
            Err(e) => {
                self.notice =
                    Some(fill(tr("could not open {0}: {1}"), &[&f.file.display(), &e]).into());
            }
        }
        cx.notify();
    }

    fn discard(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.backups.get(i) {
            std::fs::remove_file(&f.file).ok();
            std::fs::remove_file(f.file.with_extension("txt")).ok();
            self.backups.remove(i);
        }
        cx.notify();
    }

    /// The recovered work on the welcome screen.
    pub(crate) fn recovery_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.backups.is_empty() {
            return None;
        }
        let info = self.recent_info.clone().unwrap_or_default();
        let rows = self.backups.iter().enumerate().map(|(i, f)| {
            let (line, thumb) = info.get(&f.file).cloned().unwrap_or_default();
            let when = f.made.map(|m| ago(now_secs().saturating_sub(m)));
            let state = match f.against {
                Against::NoFile => tr("never saved to a file").to_owned(),
                Against::Missing => tr("its file is gone").to_owned(),
                Against::Older => tr("newer than its saved file").to_owned(),
                Against::Newer => tr("its file was saved after this backup").to_owned(),
            };
            let detail = [Some(line), when, Some(state)]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let button = |id: (&'static str, usize), text: &'static str| {
                div()
                    .id(id)
                    .px_2()
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(t.border)
                    .text_color(t.text)
                    .hover(|d| d.bg(t.elevated))
                    .child(tr(text).to_owned())
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .size(px(40.0))
                        .flex_none()
                        .rounded(px(3.0))
                        .bg(t.panel)
                        .when_some(thumb, |d, img| {
                            d.child(super::anim::picture(img, Vec::new()))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().text_color(t.text).child(if f.title.is_empty() {
                            tr("untitled").to_owned()
                        } else {
                            f.title.clone()
                        }))
                        .child(
                            div()
                                .text_color(if f.against == Against::Newer {
                                    t.danger
                                } else {
                                    t.muted
                                })
                                .child(detail),
                        ),
                )
                .child(
                    button(("recover", i), "open")
                        .on_click(cx.listener(move |s, _, _, cx| s.recover(i, cx))),
                )
                .child(
                    button(("discard", i), "discard")
                        .on_click(cx.listener(move |s, _, _, cx| s.discard(i, cx))),
                )
        });
        Some(
            div()
                .min_w(px(360.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(5.0))
                .border_1()
                .border_color(t.accent)
                .text_size(theme::size::small())
                .child(
                    div()
                        .text_size(theme::size::title())
                        .text_color(t.text)
                        .child(tr("Unsaved work from last time").to_owned()),
                )
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::image::Rect;

    #[test]
    fn a_crash_leaves_backups_that_come_back() {
        let dir = std::env::temp_dir().join(format!("xd-art-backup-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        // A session with a drawing and unsaved changes...
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("pencil");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 8, 8)).unwrap();
        s.edit(id, Rect::new(3, 3, 1, 1))
            .unwrap()
            .set(3, 3, 0xff12_3456);
        s.commit();
        write(&dir, 7, &s.snapshot(), "walk.xda", None).unwrap();
        // ...and a write cut short by the crash.
        std::fs::write(dir.join("8.xda.part"), b"half").unwrap();
        // The process ends here without cleaning up. The next start finds:
        let found = list(&dir);
        assert_eq!(found.len(), 1, "the unfinished write is not offered");
        assert_eq!(found[0].title, "walk.xda");
        let back = read(&found[0]).unwrap();
        let (_, _, cel) = back.cels().next().unwrap();
        assert_eq!(back.image(cel.image).unwrap().get(3, 3), Some(0xff12_3456));
        remove(&dir, 7);
        assert!(list(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn backups_know_their_file_and_how_it_stands() {
        let dir = std::env::temp_dir().join(format!("xd-art-against-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let own = dir.join("walk.xda");
        std::fs::write(&own, b"saved").unwrap();
        let s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        write(&dir.join("b"), 1, &s, "walk.xda", Some(&own)).unwrap();
        let f = list(&dir.join("b")).remove(0);
        assert_eq!(f.path.as_deref(), Some(own.as_path()));
        assert!(f.made.is_some());
        // Saved an hour before the backup: the backup has the newer work.
        let at = |secs: u64| std::time::UNIX_EPOCH + Duration::from_secs(secs);
        let made = f.made.unwrap();
        let file = std::fs::File::options().write(true).open(&own).unwrap();
        file.set_modified(at(made - 3600)).unwrap();
        assert_eq!(against(&f), Against::Older);
        assert_eq!(
            list(&dir.join("b"))[0].against,
            Against::Older,
            "read with the list"
        );
        file.set_modified(at(made + 3600)).unwrap();
        assert_eq!(against(&f), Against::Newer);
        drop(file);
        std::fs::remove_file(&own).unwrap();
        assert_eq!(against(&f), Against::Missing);
        // A backup from before held the title only.
        std::fs::write(dir.join("b/1.txt"), "old title").unwrap();
        let old = list(&dir.join("b")).remove(0);
        assert_eq!(
            (old.title.as_str(), old.path.as_ref(), old.made),
            ("old title", None, None)
        );
        assert_eq!(against(&old), Against::NoFile);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ages_read_well() {
        assert_eq!(ago(5), "backed up just now");
        assert_eq!(ago(120), "backed up 2 min ago");
        assert_eq!(ago(7200), "backed up 2 h ago");
        assert_eq!(ago(3 * 86_400), "backed up 3 days ago");
    }

    #[test]
    fn ids_differ_between_documents() {
        assert_ne!(new_id(1), new_id(2));
    }
}
