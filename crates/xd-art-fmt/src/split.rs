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

/// `name` made safe as a file name: path and reserved characters become `_`, spaces at
/// the ends go, and an empty name becomes `untitled`.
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
        "untitled".to_owned()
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

/// The parts `s` splits into. `doc` is the document's name, for `{name}`.
#[must_use]
pub fn parts(s: &Sprite, doc: &str, o: &Options) -> Vec<Part> {
    let template = if o.template.trim().is_empty() {
        o.by.default_template()
    } else {
        o.template.as_str()
    };
    let doc = doc.rsplit_once('.').map_or(doc, |(a, _)| a);
    let layers: Vec<Option<(LayerId, String)>> = if o.by.layers() {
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
    let all: Vec<usize> = (0..s.frame_count()).collect();
    let tags: Vec<(String, Vec<usize>)> = if o.by.tags() {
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
        vec![(String::new(), all)]
    };
    let mut out: Vec<Part> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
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
            let index = out.len().to_string();
            let first = frames[0].to_string();
            let base = safe_name(&fill_template(
                template,
                &[
                    ("name", doc),
                    ("layer", layer_name),
                    ("tag", tag),
                    ("frame", &first),
                    ("index", &index),
                ],
            ));
            let mut name = base.clone();
            let mut n = 2;
            while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
                name = format!("{base} {n}");
                n += 1;
            }
            taken.push(name.clone());
            out.push(Part {
                name,
                sprite: sprite.clone(),
                frames: frames.clone(),
            });
        }
    }
    out
}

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
    fn names_are_safe() {
        assert_eq!(safe_name(" a/b\\c:d*e?. "), "a_b_c_d_e_");
        assert_eq!(safe_name("..."), "untitled");
        assert_eq!(safe_name(""), "untitled");
        assert_eq!(
            fill_template("{name}-{name}{nope}", &[("name", "n")]),
            "n-n{nope}"
        );
    }
}
