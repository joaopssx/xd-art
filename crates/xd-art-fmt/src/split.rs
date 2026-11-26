//! Exporting a sprite in parts: one file per layer, per tag, or per layer and tag.
//!
//! A layer part is the sprite with only that image layer shown, so it is drawn with the
//! opacity and blend of the groups around it, as it looks in the document. A tag part
//! is the tag's frames. File names come from a template:
//!
//! | field | value |
//! |---|---|
//! | `{name}` | the document's name, without extension |
//! | `{layer}` | the layer's name (empty when not split by layer) |
//! | `{tag}` | the tag's name (empty when not split by tag) |
//! | `{frame}` | the part's first frame, from 0 |
//! | `{index}` | the part's number, from 0 |
//!
//! Characters that cannot be in a file name become `_`, and a name that repeats gets
//! ` 2`, ` 3` and so on, so no part overwrites another.

use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;
use xd_art_paint::compose;

/// What to split by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum By {
    /// One part: the whole sprite.
    #[default]
    Nothing,
    /// One part per image layer.
    Layers,
    /// One part per tag.
    Tags,
    /// One part per image layer and tag.
    Both,
}

impl By {
    /// Every choice, in the order the dialog lists them.
    pub const ALL: [Self; 4] = [Self::Nothing, Self::Layers, Self::Tags, Self::Both];

    fn layers(self) -> bool {
        matches!(self, Self::Layers | Self::Both)
    }

    fn tags(self) -> bool {
        matches!(self, Self::Tags | Self::Both)
    }

    /// The template used when none is given.
    #[must_use]
    pub fn default_template(self) -> &'static str {
        match self {
            Self::Nothing => "{name}",
            Self::Layers => "{name} {layer}",
            Self::Tags => "{name} {tag}",
            Self::Both => "{name} {layer} {tag}",
        }
    }
}

/// How to split.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// What to split by.
    pub by: By,
    /// The file name template, without extension; empty for [`By::default_template`].
    pub template: String,
    /// Leave out layers hidden in the document (themselves or a group around them).
    pub visible_only: bool,
    /// Leave out parts with no pixel drawn in any of their frames.
    pub skip_empty: bool,
}

/// One part to export.
#[derive(Clone, Debug)]
pub struct Part {
    /// File name, without extension.
    pub name: String,
    /// The sprite to export, with only the part's layer shown when split by layer.
    pub sprite: Sprite,
    /// The frames that belong to the part, in order.
    pub frames: Vec<usize>,
}

/// `template` with its fields replaced.
#[must_use]
pub fn fill_template(template: &str, fields: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (k, v) in fields {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// `name` made safe as a file name on every system: path and reserved characters
/// become `_`, spaces and dots at the end go, an empty name becomes `untitled`, and the
/// names Windows keeps for devices (`CON`, `NUL`, `COM1` and the like, also before an
/// extension) get a `_` in front.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    if clean.is_empty() {
        return "untitled".to_owned();
    }
    // Windows keeps these names for devices, with or without an extension.
    let stem = clean
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if device {
        format!("_{clean}")
    } else {
        clean.to_owned()
    }
}

/// `s` with only image layer `keep` shown, the groups around it made visible.
fn only(s: &Sprite, keep: LayerId) -> Sprite {
    let mut v = s.snapshot();
    for id in v.image_layers() {
        v.set_layer(id, Some(id == keep), None, None, None).ok();
    }
    let mut at = v.layer(keep).and_then(|l| l.parent);
    while let Some(g) = at {
        v.set_layer(g, Some(true), None, None, None).ok();
        at = v.layer(g).and_then(|l| l.parent);
    }
    v.clear_history();
    v
}

/// Whether every frame in `frames` is fully transparent.
fn empty(s: &Sprite, frames: &[usize]) -> bool {
    frames
        .iter()
        .all(|&f| compose::frame_image(s, f).content(0).is_none())
}

/// Names in use, case blind, and the next free variant of a name.
#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    fn claim(&mut self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut n = 2;
        while self.0.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
            name = format!("{base} {n}");
            n += 1;
        }
        self.0.push(name.clone());
        name
    }
}

/// The layers and tags a split goes through, in order.
#[allow(clippy::type_complexity, reason = "a private pair of lists")]
fn axes(s: &Sprite, o: &Options) -> (Vec<Option<(LayerId, String)>>, Vec<(String, Vec<usize>)>) {
    let layers = if o.by.layers() {
        // Top of the layers panel first, the way people read it.
        s.image_layers()
            .into_iter()
            .rev()
            .filter(|&id| !o.visible_only || s.is_shown(id))
            .filter_map(|id| s.layer(id).map(|l| Some((id, l.name.clone()))))
            .collect()
    } else {
        vec![None]
    };
    let tags = if o.by.tags() {
        s.tags()
            .iter()
            .map(|t| {
                (
                    t.name.clone(),
                    (t.from..=t.to.min(s.frame_count() - 1)).collect(),
                )
            })
            .collect()
    } else {
        vec![(String::new(), (0..s.frame_count()).collect())]
    };
    (layers, tags)
}

fn base_name(o: &Options, doc: &str, layer: &str, tag: &str, first: usize, index: usize) -> String {
    let template = if o.template.trim().is_empty() {
        o.by.default_template()
    } else {
        o.template.as_str()
    };
    let doc = doc.rsplit_once('.').map_or(doc, |(a, _)| a);
    safe_name(&fill_template(
        template,
        &[
            ("name", doc),
            ("layer", layer),
            ("tag", tag),
            ("frame", &first.to_string()),
            ("index", &index.to_string()),
        ],
    ))
}

/// The file names a split gives, without building the parts: quick enough to show
/// while the settings change. Empty parts are not looked for, so with
/// [`Options::skip_empty`] the export may write fewer.
#[must_use]
pub fn names(s: &Sprite, doc: &str, o: &Options) -> Vec<String> {
    let (layers, tags) = axes(s, o);
    let mut taken = Names::default();
    let mut out = Vec::new();
    for layer in &layers {
        let layer = layer.as_ref().map_or("", |(_, n)| n.as_str());
        for (tag, frames) in tags.iter().filter(|(_, f)| !f.is_empty()) {
            out.push(taken.claim(&base_name(o, doc, layer, tag, frames[0], out.len())));
        }
    }
    out
}

/// The parts `s` splits into. `doc` is the document's name, for `{name}`.
#[must_use]
pub fn parts(s: &Sprite, doc: &str, o: &Options) -> Vec<Part> {
    let (layers, tags) = axes(s, o);
    let mut out: Vec<Part> = Vec::new();
    let mut taken = Names::default();
    for layer in &layers {
        let sprite = match layer {
            Some((id, _)) => only(s, *id),
            None => s.snapshot(),
        };
        let layer_name = layer.as_ref().map_or("", |(_, n)| n.as_str());
        for (tag, frames) in &tags {
            if frames.is_empty() || (o.skip_empty && empty(&sprite, frames)) {
                continue;
            }
            let name = taken.claim(&base_name(o, doc, layer_name, tag, frames[0], out.len()));
            out.push(Part {
                name,
                sprite: sprite.clone(),
                frames: frames.clone(),
            });
        }
    }
    out
}

impl Options {
    /// The options as one line, for keeping in a document. The template comes last and
    /// takes the rest of the line, so it may hold any character.
    #[must_use]
    pub fn to_text(&self) -> String {
        let by = match self.by {
            By::Nothing => "none",
            By::Layers => "layers",
            By::Tags => "tags",
            By::Both => "both",
        };
        format!(
            "by={by};visible={};empty={};template={}",
            u8::from(self.visible_only),
            u8::from(self.skip_empty),
            self.template
        )
    }

    /// Options from [`Options::to_text`]; anything not understood is skipped.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut o = Self::default();
        let (head, template) = text.split_once("template=").unwrap_or((text, ""));
        o.template = template.chars().take(64).collect();
        for pair in head.split(';') {
            match pair.split_once('=') {
                Some(("by", v)) => {
                    o.by = match v {
                        "layers" => By::Layers,
                        "tags" => By::Tags,
                        "both" => By::Both,
                        _ => By::Nothing,
                    };
                }
                Some(("visible", v)) => o.visible_only = v == "1",
                Some(("empty", v)) => o.skip_empty = v == "1",
                _ => {}
            }
        }
        o
    }
}

/// An export to repeat: the sheet settings, how to split, and where it goes (the PNG's
/// path for one sheet, the folder for parts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    /// Layout and JSON settings.
    pub sheet: crate::sheet::Sheet,
    /// How to split.
    pub split: Options,
    /// The PNG for one sheet, or the folder parts go into.
    pub target: std::path::PathBuf,
}

/// How far an export is, shared with whoever shows it, and a way to stop it.
#[derive(Debug, Default)]
pub struct Progress {
    /// Parts written.
    pub done: std::sync::atomic::AtomicUsize,
    /// Parts in all, known once the parts are made.
    pub total: std::sync::atomic::AtomicUsize,
    /// Set to stop before the next part.
    pub cancel: std::sync::atomic::AtomicBool,
}

/// Runs `e` on `s` (named `doc`), writing each PNG and JSON whole or not at all.
/// Returns the PNG paths written. Checks `p.cancel` before each part; parts already
/// written stay.
///
/// # Errors
///
/// Cancelled, or a part could not be made or written.
pub fn run(
    s: &Sprite,
    doc: &str,
    e: &Export,
    p: &Progress,
) -> Result<Vec<std::path::PathBuf>, String> {
    use std::sync::atomic::Ordering;
    let one = e.split.by == By::Nothing;
    let parts = if one {
        vec![Part {
            name: e
                .target
                .file_stem()
                .map_or_else(|| "sheet".to_owned(), |n| n.to_string_lossy().into_owned()),
            sprite: s.snapshot(),
            frames: e.sheet.frames.clone(),
        }]
    } else {
        parts(s, doc, &e.split)
    };
    p.total.store(parts.len(), Ordering::Relaxed);
    let mut written = Vec::with_capacity(parts.len());
    for part in &parts {
        if p.cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let png = if one {
            e.target.with_extension("png")
        } else {
            e.target.join(format!("{}.png", part.name))
        };
        let name = png
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let settings = crate::sheet::Sheet {
            frames: part.frames.clone(),
            ..e.sheet.clone()
        };
        let out =
            crate::sheet::export(&part.sprite, &settings, &name).map_err(|err| err.to_string())?;
        crate::file::write(&png, &out.png)
            .and_then(|()| crate::file::write(&png.with_extension("json"), out.json.as_bytes()))
            .map_err(|err| format!("{}: {err}", png.display()))?;
        written.push(png);
        p.done.fetch_add(1, Ordering::Relaxed);
    }
    Ok(written)
}

/// The metadata key a document keeps its split options under.
pub const META_KEY: &str = "sheet-split";

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{self, ColorMode};
    use xd_art_doc::image::Rect;
    use xd_art_doc::tag::{Direction, Tag};

    /// Layers, top to bottom: "hat" in a hidden group, "body" in a half opaque group,
    /// "ground" at the top level. Three frames, tags "walk" (0-1) and "jump" (2).
    fn figure() -> (Sprite, [LayerId; 3]) {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let ground = s.image_layers()[0];
        s.rename_layer(ground, "ground").unwrap();
        let people = s.add_group("people", None, 1).unwrap();
        let body = s.add_layer("body", Some(people), 0).unwrap();
        let extras = s.add_group("extras", None, 2).unwrap();
        let hat = s.add_layer("hat", Some(extras), 0).unwrap();
        s.set_layer(people, None, None, Some(128), None).unwrap();
        s.set_layer(extras, Some(false), None, None, None).unwrap();
        s.add_frame(1);
        s.add_frame(2);
        for (l, x) in [(ground, 0), (body, 1), (hat, 2)] {
            for f in 0..2 {
                s.begin("x");
                let id = s.ensure_cel(l, f, Rect::new(x, 0, 1, 1)).unwrap();
                s.edit(id, Rect::new(0, 0, 1, 1))
                    .unwrap()
                    .fill(color::pack([200, 100, 50, 255]));
                s.commit();
            }
        }
        for (name, from, to) in [("walk", 0, 1), ("jump", 2, 2)] {
            s.add_tag(Tag {
                name: name.into(),
                from,
                to,
                color: [0; 3],
                direction: Direction::Forward,
                repeat: 0,
            })
            .unwrap();
        }
        (s, [ground, body, hat])
    }

    #[test]
    fn layers_in_nested_groups() {
        let (s, _) = figure();
        let o = Options {
            by: By::Layers,
            ..Options::default()
        };
        let p = parts(&s, "hero.xda", &o);
        let names: Vec<&str> = p.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["hero hat", "hero body", "hero ground"]);
        // The hat shows although its group is hidden in the document.
        let hat = compose::frame_image(&p[0].sprite, 0);
        assert_eq!(color::unpack(hat.at(2, 0))[3], 255);
        assert_eq!(color::unpack(hat.at(0, 0))[3], 0, "only the hat");
        // The body is drawn through its half opaque group.
        let body = compose::frame_image(&p[1].sprite, 0);
        assert!((120..=136).contains(&color::unpack(body.at(1, 0))[3]));
        // Hidden layers can be left out.
        let visible = parts(
            &s,
            "hero",
            &Options {
                visible_only: true,
                ..o.clone()
            },
        );
        assert_eq!(visible.len(), 2);
        // The document itself is untouched.
        assert!(!s.is_shown(s.image_layers()[2]));
    }

    #[test]
    fn tags_templates_and_empty_parts() {
        let (s, _) = figure();
        let both = parts(
            &s,
            "hero",
            &Options {
                by: By::Both,
                template: "{index}-{layer}/{tag}@{frame}".into(),
                skip_empty: true,
                ..Options::default()
            },
        );
        // "jump" (frame 2) has nothing drawn on any layer, so it is skipped everywhere.
        let names: Vec<&str> = both.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["0-hat_walk@0", "1-body_walk@0", "2-ground_walk@0"]);
        assert!(both.iter().all(|p| p.frames == [0, 1]));
        let tags = parts(
            &s,
            "hero",
            &Options {
                by: By::Tags,
                ..Options::default()
            },
        );
        assert_eq!(tags[1].name, "hero jump");
        assert_eq!(tags[1].frames, [2]);
        // Repeated names get numbers instead of overwriting each other.
        let same = parts(
            &s,
            "hero",
            &Options {
                by: By::Layers,
                template: "x".into(),
                ..Options::default()
            },
        );
        let names: Vec<&str> = same.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["x", "x 2", "x 3"]);
    }

    #[test]
    fn names_match_parts_and_options_survive() {
        let (s, _) = figure();
        for by in By::ALL {
            let o = Options {
                by,
                template: "{layer}-{tag}".into(),
                ..Options::default()
            };
            let made: Vec<String> = parts(&s, "hero", &o).into_iter().map(|p| p.name).collect();
            assert_eq!(names(&s, "hero", &o), made, "{by:?}");
            assert_eq!(Options::from_text(&o.to_text()), o);
        }
        let odd = Options {
            by: By::Both,
            template: "a;b=c template=x".into(),
            visible_only: true,
            skip_empty: true,
        };
        assert_eq!(Options::from_text(&odd.to_text()), odd);
        assert_eq!(Options::from_text("by=?;junk"), Options::default());
    }

    #[test]
    fn exports_run_report_and_stop() {
        use std::sync::atomic::Ordering;
        let (s, _) = figure();
        let dir = std::env::temp_dir().join(format!("xd-art-split-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let e = Export {
            sheet: crate::sheet::Sheet::default(),
            split: Options {
                by: By::Layers,
                ..Options::default()
            },
            target: dir.clone(),
        };
        let p = Progress::default();
        let files = run(&s, "hero", &e, &p).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(p.done.load(Ordering::Relaxed), 3);
        assert_eq!(p.total.load(Ordering::Relaxed), 3);
        assert!(dir.join("hero hat.json").is_file());
        // One sheet goes to the target path itself.
        let single = Export {
            split: Options::default(),
            target: dir.join("all.png"),
            ..e.clone()
        };
        assert_eq!(
            run(&s, "hero", &single, &Progress::default()).unwrap(),
            [dir.join("all.png")]
        );
        // Stopped before the first part: nothing more is written.
        let stop = Progress::default();
        stop.cancel.store(true, Ordering::Relaxed);
        let other = Export {
            target: dir.join("sub"),
            ..e
        };
        std::fs::create_dir_all(&other.target).unwrap();
        assert_eq!(run(&s, "hero", &other, &stop).unwrap_err(), "cancelled");
        assert_eq!(std::fs::read_dir(&other.target).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_are_safe() {
        assert_eq!(safe_name(" a/b\\c:d*e?. "), "a_b_c_d_e_");
        assert_eq!(safe_name("..."), "untitled");
        assert_eq!(safe_name(""), "untitled");
        assert_eq!(safe_name("con"), "_con");
        assert_eq!(safe_name("NUL.png"), "_NUL.png");
        assert_eq!(safe_name("com7"), "_com7");
        assert_eq!(safe_name("com0"), "com0");
        assert_eq!(safe_name("console"), "console");
        assert_eq!(safe_name("lpt1 walk"), "lpt1 walk");
        assert_eq!(
            fill_template("{name}-{name}{nope}", &[("name", "n")]),
            "n-n{nope}"
        );
    }
}
