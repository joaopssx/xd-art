//! Image layers and groups, and the tree they form.
//!
//! Layers are listed bottom to top: the first child of a group is drawn first. A group
//! has no pixels of its own; its children are composited together and the result is
//! blended onto what is below with the group's opacity and blend mode. Merging layers
//! needs that compositing, so it lives in `xd-art-paint`.

use std::collections::HashMap;

use crate::sprite::Sprite;
use crate::{Error, Result};

/// Identifies a layer. Ids are never reused within a sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(pub u32);

/// How a layer's pixels combine with what is below. The formulas are in
/// `xd-art-paint`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    /// The layer covers what is below by its alpha.
    #[default]
    Normal,
    /// Darkens: channels multiplied.
    Multiply,
    /// Lightens: inverted channels multiplied.
    Screen,
    /// Multiply on dark, screen on light parts of what is below.
    Overlay,
    /// The darker of the two, per channel.
    Darken,
    /// The lighter of the two, per channel.
    Lighten,
    /// Channels added.
    Addition,
    /// The layer subtracted from what is below.
    Subtract,
    /// Absolute difference.
    Difference,
    /// Brightens what is below by the layer.
    ColorDodge,
    /// Darkens what is below by the layer.
    ColorBurn,
    /// Overlay with the two swapped: the layer decides multiply or screen.
    HardLight,
    /// A gentler hard light.
    SoftLight,
    /// Like difference, with less contrast.
    Exclusion,
    /// The layer's hue with the saturation and lightness below.
    Hue,
    /// The layer's saturation with the hue and lightness below.
    Saturation,
    /// The layer's hue and saturation with the lightness below.
    Color,
    /// The layer's lightness with the hue and saturation below.
    Luminosity,
}

impl Blend {
    /// Every mode, in menu order.
    pub const ALL: [Self; 18] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::Addition,
        Self::Subtract,
        Self::Difference,
        Self::ColorDodge,
        Self::ColorBurn,
        Self::HardLight,
        Self::SoftLight,
        Self::Exclusion,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
    ];

    /// Short name, as used in files and scripts.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::Addition => "addition",
            Self::Subtract => "subtract",
            Self::Difference => "difference",
            Self::ColorDodge => "color-dodge",
            Self::ColorBurn => "color-burn",
            Self::HardLight => "hard-light",
            Self::SoftLight => "soft-light",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
        }
    }

    /// The mode called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// What a layer holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pixels, one cel per frame.
    Image,
    /// Other layers, bottom to top.
    Group(Vec<LayerId>),
}

/// How deep groups may nest. Drawing, saving and the layers panel walk the tree
/// recursively; the limit keeps a file with absurd nesting from exhausting the stack.
pub const MAX_DEPTH: usize = 64;

/// One layer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches a layers panel shows one by one"
)]
pub struct Layer {
    /// Its id.
    pub id: LayerId,
    /// Name shown in the layers panel.
    pub name: String,
    /// What it holds.
    pub kind: Kind,
    /// The group it is in, `None` at the top level.
    pub parent: Option<LayerId>,
    /// Whether it is drawn.
    pub visible: bool,
    /// Whether tools refuse to change it.
    pub locked: bool,
    /// Opacity, 255 for opaque.
    pub opacity: u8,
    /// How it combines with what is below.
    pub blend: Blend,
    /// The background: the bottom layer of the sprite, where erasing paints the
    /// sprite's background color instead of leaving transparency.
    pub background: bool,
    /// For a group: its layers blend straight onto what is below the group, as if
    /// they were not in it, instead of the group being blended as one picture.
    pub pass_through: bool,
}

impl Layer {
    /// Whether it is a group.
    #[must_use]
    pub fn is_group(&self) -> bool {
        matches!(self.kind, Kind::Group(_))
    }
}

impl Sprite {
    /// The layer `id`.
    #[must_use]
    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.s.layers.get(&id)
    }

    pub(crate) fn layer_ref(&self, id: LayerId) -> Result<&Layer> {
        self.s.layers.get(&id).ok_or(Error::NoLayer(id.0))
    }

    fn layer_mut(&mut self, id: LayerId) -> Result<&mut Layer> {
        self.s.layers.get_mut(&id).ok_or(Error::NoLayer(id.0))
    }

    /// The layers directly inside `parent` (the top level for `None`), bottom to top.
    #[must_use]
    pub fn children(&self, parent: Option<LayerId>) -> &[LayerId] {
        let Some(p) = parent else {
            return &self.s.root;
        };
        match self.s.layers.get(&p).map(|l| &l.kind) {
            Some(Kind::Group(c)) => c,
            _ => &[],
        }
    }

    fn children_mut(&mut self, parent: Option<LayerId>) -> Result<&mut Vec<LayerId>> {
        match parent {
            None => Ok(&mut self.s.root),
            Some(p) => match &mut self.layer_mut(p)?.kind {
                Kind::Group(c) => Ok(c),
                Kind::Image => Err(Error::Invalid("parent is not a group")),
            },
        }
    }

    /// Every layer with its depth, top to bottom as a layers panel lists them.
    #[must_use]
    pub fn tree(&self) -> Vec<(LayerId, usize)> {
        fn walk(
            s: &Sprite,
            parent: Option<LayerId>,
            depth: usize,
            out: &mut Vec<(LayerId, usize)>,
        ) {
            for &id in s.children(parent).iter().rev() {
                out.push((id, depth));
                walk(s, Some(id), depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(self, None, 0, &mut out);
        out
    }

    /// Image layers in drawing order, bottom to top, groups flattened.
    #[must_use]
    pub fn image_layers(&self) -> Vec<LayerId> {
        let mut v: Vec<LayerId> = self
            .tree()
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| !self.s.layers[id].is_group())
            .collect();
        v.reverse();
        v
    }

    /// Whether `layer` is `ancestor` or somewhere inside it.
    #[must_use]
    pub fn is_inside(&self, layer: LayerId, ancestor: LayerId) -> bool {
        let mut at = Some(layer);
        while let Some(id) = at {
            if id == ancestor {
                return true;
            }
            at = self.s.layers.get(&id).and_then(|l| l.parent);
        }
        false
    }

    /// Whether `layer` and every group around it are visible.
    #[must_use]
    pub fn is_shown(&self, layer: LayerId) -> bool {
        let mut at = Some(layer);
        while let Some(id) = at {
            match self.s.layers.get(&id) {
                Some(l) if l.visible => at = l.parent,
                _ => return false,
            }
        }
        true
    }

    /// How many levels down a layer put in `parent` would be: 1 at the top level.
    fn depth_in(&self, parent: Option<LayerId>) -> usize {
        let mut n = 1;
        let mut at = parent;
        while let Some(id) = at {
            n += 1;
            at = self.s.layers.get(&id).and_then(|l| l.parent);
            if n > MAX_DEPTH + 1 {
                break;
            }
        }
        n
    }

    /// Levels in `id` and below it: 1 for an image layer or an empty group.
    fn height(&self, id: LayerId) -> usize {
        match self.s.layers.get(&id).map(|l| &l.kind) {
            Some(Kind::Group(children)) => {
                1 + children.iter().map(|&c| self.height(c)).max().unwrap_or(0)
            }
            _ => 1,
        }
    }

    /// The lowest place a layer can take in `parent`: above the background, if this is
    /// the top level and the sprite has one.
    fn floor(&self, parent: Option<LayerId>) -> usize {
        let bottom = self.s.root.first();
        usize::from(parent.is_none() && bottom.is_some_and(|b| self.s.layers[b].background))
    }

    fn insert_layer(
        &mut self,
        kind: Kind,
        name: &str,
        parent: Option<LayerId>,
        at: usize,
    ) -> Result<LayerId> {
        self.children_mut(parent)?;
        if self.depth_in(parent) > MAX_DEPTH {
            return Err(Error::Invalid("groups nested too deep"));
        }
        let id = LayerId(self.next_layer);
        self.next_layer += 1;
        let floor = self.floor(parent);
        let list = self.children_mut(parent)?;
        let at = at.clamp(floor, list.len());
        list.insert(at, id);
        self.s.layers.insert(
            id,
            Layer {
                id,
                name: name.to_owned(),
                kind,
                parent,
                visible: true,
                locked: false,
                opacity: 255,
                blend: Blend::Normal,
                background: false,
                pass_through: false,
            },
        );
        Ok(id)
    }

    /// Adds an image layer inside `parent` at position `at` (from the bottom, the top
    /// when past the end).
    ///
    /// # Errors
    ///
    /// `parent` does not exist or is not a group.
    pub fn add_layer(&mut self, name: &str, parent: Option<LayerId>, at: usize) -> Result<LayerId> {
        self.change("new layer", |this| {
            this.insert_layer(Kind::Image, name, parent, at)
        })
    }

    /// Adds an empty group, like [`Sprite::add_layer`].
    ///
    /// # Errors
    ///
    /// `parent` does not exist or is not a group.
    pub fn add_group(&mut self, name: &str, parent: Option<LayerId>, at: usize) -> Result<LayerId> {
        self.change("new group", |this| {
            this.insert_layer(Kind::Group(Vec::new()), name, parent, at)
        })
    }

    /// Renames a layer.
    ///
    /// # Errors
    ///
    /// No such layer.
    pub fn rename_layer(&mut self, id: LayerId, name: &str) -> Result<()> {
        self.change("rename layer", |this| {
            name.clone_into(&mut this.layer_mut(id)?.name);
            Ok(())
        })
    }

    /// Changes the visibility, lock, opacity and blend mode of a layer at once; `None`
    /// leaves that property as it is.
    ///
    /// # Errors
    ///
    /// No such layer.
    pub fn set_layer(
        &mut self,
        id: LayerId,
        visible: Option<bool>,
        locked: Option<bool>,
        opacity: Option<u8>,
        blend: Option<Blend>,
    ) -> Result<()> {
        self.layer_ref(id)?;
        self.change("layer properties", |this| {
            let l = this.layer_mut(id)?;
            l.visible = visible.unwrap_or(l.visible);
            l.locked = locked.unwrap_or(l.locked);
            l.opacity = opacity.unwrap_or(l.opacity);
            l.blend = blend.unwrap_or(l.blend);
            Ok(())
        })
    }

    /// Removes a layer, with everything inside it if it is a group, and their cels.
    ///
    /// # Errors
    ///
    /// No such layer.
    pub fn remove_layer(&mut self, id: LayerId) -> Result<()> {
        self.change("remove layer", |this| {
            let parent = this.layer_ref(id)?.parent;
            this.children_mut(parent)?.retain(|&c| c != id);
            let gone: Vec<LayerId> = this
                .s
                .layers
                .keys()
                .copied()
                .filter(|&l| this.is_inside(l, id))
                .collect();
            for l in &gone {
                this.s.layers.remove(l);
            }
            this.s.cels.retain(|(l, _), _| !gone.contains(l));
            Ok(())
        })
    }

    /// Moves a layer into `parent` at position `at`. A group cannot go inside itself.
    ///
    /// # Errors
    ///
    /// No such layer, `parent` is not a group, or it is the layer or inside it.
    pub fn move_layer(&mut self, id: LayerId, parent: Option<LayerId>, at: usize) -> Result<()> {
        self.change("move layer", |this| {
            let old = this.layer_ref(id)?.parent;
            if parent.is_some_and(|p| this.is_inside(p, id)) {
                return Err(Error::Invalid("group inside itself"));
            }
            if this.layer_ref(id)?.background {
                return Err(Error::Invalid("the background stays at the bottom"));
            }
            if this.depth_in(parent) + this.height(id) - 1 > MAX_DEPTH {
                return Err(Error::Invalid("groups nested too deep"));
            }
            this.children_mut(parent)?;
            this.children_mut(old)?.retain(|&c| c != id);
            let floor = this.floor(parent);
            let list = this.children_mut(parent)?;
            let at = at.clamp(floor, list.len());
            list.insert(at, id);
            this.layer_mut(id)?.parent = parent;
            Ok(())
        })
    }

    /// Makes image layer `id` the background, as one undo step: it moves to the bottom of
    /// the top level, every frame gets a cel covering the whole canvas, and its pixels
    /// are laid over the background color, so nothing in it stays transparent. A
    /// background the sprite already had becomes a plain layer first.
    ///
    /// # Errors
    ///
    /// No such layer, or a group.
    pub fn make_background(&mut self, id: LayerId) -> Result<()> {
        if self.layer_ref(id)?.is_group() {
            return Err(Error::Invalid("a group cannot be the background"));
        }
        self.change("background from layer", |this| {
            for x in this.s.layers.values_mut() {
                x.background = false;
            }
            this.move_layer(id, None, 0)?;
            let (w, h) = (this.s.width, this.s.height);
            let all = crate::image::Rect::new(0, 0, w, h);
            let paper = this.s.background;
            for f in 0..this.s.frames.len() {
                let img_id = this.ensure_cel(id, f, all)?;
                let cel = *this.cel(id, f).ok_or(Error::Invalid("cel"))?;
                let values: Vec<(i32, i32, u32)> = {
                    let img = this.image(img_id).ok_or(Error::Invalid("image"))?;
                    (0..h as i32)
                        .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                        .map(|(x, y)| {
                            let v = img.get(x - cel.x, y - cel.y).unwrap_or(0);
                            let c = this.rgba(v);
                            let a = u32::from(c[3]);
                            let mix = |i: usize| {
                                ((u32::from(c[i]) * a + u32::from(paper[i]) * (255 - a) + 127)
                                    / 255) as u8
                            };
                            (
                                x - cel.x,
                                y - cel.y,
                                this.value([mix(0), mix(1), mix(2), 255]),
                            )
                        })
                        .collect()
                };
                if let Some(img) = this.edit(img_id, all.shift(-cel.x, -cel.y)) {
                    for (x, y, v) in values {
                        img.set(x, y, v);
                    }
                }
            }
            this.layer_mut(id)?.background = true;
            Ok(())
        })
    }

    /// Sets whether group `id` passes its layers through (see [`Layer::pass_through`]),
    /// as one undo step.
    ///
    /// # Errors
    ///
    /// No such layer, or not a group.
    pub fn set_pass_through(&mut self, id: LayerId, on: bool) -> Result<()> {
        if !self.layer_ref(id)?.is_group() {
            return Err(Error::Invalid("only groups pass through"));
        }
        self.change("pass through", |this| {
            this.layer_mut(id)?.pass_through = on;
            Ok(())
        })
    }

    /// Copies a layer (and its children) right above it, with copies of its cels. Cels
    /// linked to each other inside the copy stay linked, to the copied image. Returns
    /// the copy's id.
    ///
    /// # Errors
    ///
    /// No such layer.
    pub fn duplicate_layer(&mut self, id: LayerId) -> Result<LayerId> {
        self.change("duplicate layer", |this| {
            let parent = this.layer_ref(id)?.parent;
            let at = this
                .children(parent)
                .iter()
                .position(|&c| c == id)
                .map_or(0, |p| p + 1);
            let mut images = HashMap::new();
            this.copy_layer(id, parent, at, &mut images)
        })
    }

    fn copy_layer(
        &mut self,
        id: LayerId,
        parent: Option<LayerId>,
        at: usize,
        images: &mut HashMap<crate::sprite::ImageId, crate::sprite::ImageId>,
    ) -> Result<LayerId> {
        let src = self.layer_ref(id)?.clone();
        let kind = match &src.kind {
            Kind::Image => Kind::Image,
            Kind::Group(_) => Kind::Group(Vec::new()),
        };
        let copy = self.insert_layer(kind, &src.name, parent, at)?;
        let l = self.layer_mut(copy)?;
        (l.visible, l.locked, l.opacity, l.blend) =
            (src.visible, src.locked, src.opacity, src.blend);
        let cels: Vec<_> = self
            .cels()
            .filter(|(l, _, _)| *l == id)
            .map(|(_, f, c)| (f, *c))
            .collect();
        for (f, mut cel) in cels {
            let new = match images.get(&cel.image) {
                Some(&done) => done,
                None => self.copy_image(cel.image),
            };
            images.insert(cel.image, new);
            cel.image = new;
            self.s.cels.insert((copy, f), cel);
        }
        if let Kind::Group(children) = src.kind {
            for (i, c) in children.into_iter().enumerate() {
                self.copy_layer(c, Some(copy), i, images)?;
            }
        }
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn every_blend_name_reads_back() {
        let mut names = std::collections::HashSet::new();
        for b in Blend::ALL {
            assert_eq!(Blend::from_name(b.name()), Some(b), "{b:?}");
            assert!(names.insert(b.name()), "{} twice", b.name());
        }
        assert_eq!(Blend::from_name("no such mode"), None);
    }

    #[test]
    fn groups_nest_up_to_the_limit() {
        let mut s = Sprite::new(2, 2, crate::color::ColorMode::Rgba).unwrap();
        let mut parent = None;
        for _ in 0..MAX_DEPTH - 1 {
            parent = Some(s.add_group("g", parent, 0).unwrap());
        }
        // Level 64 still takes a layer or a group; inside a group there, nothing fits.
        s.add_layer("deep", parent, 0).unwrap();
        let last = s.add_group("last", parent, 0).unwrap();
        let err = s.add_layer("too deep", Some(last), 0).unwrap_err();
        assert!(err.to_string().contains("too deep"), "{err}");
        assert!(s.add_group("too deep", Some(last), 0).is_err());
        // Moving a tall group under a deep one is refused too.
        let top = s.add_group("top", None, 1).unwrap();
        s.add_layer("x", Some(top), 0).unwrap();
        assert!(s.move_layer(top, parent, 0).is_err());
        let shallow = s.children(None)[0];
        s.move_layer(top, Some(shallow), 0).unwrap();
    }

    #[test]
    fn layer_to_background_and_back() {
        use crate::color::{ColorMode, pack, unpack};
        use crate::image::Rect;
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        let low = s.image_layers()[0];
        let art = s.add_layer("art", None, 1).unwrap();
        s.begin("x");
        let id = s.ensure_cel(art, 0, Rect::new(0, 0, 1, 1)).unwrap();
        s.edit(id, Rect::new(0, 0, 1, 1))
            .unwrap()
            .set(0, 0, pack([255, 0, 0, 128]));
        s.commit();
        s.set_background([0, 0, 255, 255]);
        s.make_background(art).unwrap();
        assert_eq!(s.children(None)[0], art, "moved to the bottom");
        assert_eq!(s.background_layer(), Some(art));
        let px = |s: &Sprite, x: i32| {
            let c = *s.cel(art, 0).unwrap();
            unpack(s.cel_image(art, 0).unwrap().get(x - c.x, -c.y).unwrap())
        };
        // Half red over blue, and plain blue where nothing was drawn.
        assert_eq!(px(&s, 0), [128, 0, 127, 255]);
        assert_eq!(px(&s, 1), [0, 0, 255, 255]);
        // And back to a plain layer: the pixels stay, opaque now.
        s.set_background_layer(None).unwrap();
        assert_eq!(s.background_layer(), None);
        assert_eq!(px(&s, 0), [128, 0, 127, 255]);
        s.undo();
        s.undo();
        assert_eq!(
            s.children(None)[1],
            art,
            "one step put it back where it was"
        );
        let g = s.add_group("g", None, 0).unwrap();
        assert!(s.make_background(g).is_err());
        let _ = low;
    }

    #[test]
    fn layer_properties_change_one_at_a_time_and_undo() {
        let mut s = Sprite::new(4, 4, crate::color::ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let start = s.layer(l).unwrap().clone();
        s.set_layer(l, None, None, Some(40), None).unwrap();
        s.set_layer(l, None, Some(true), None, Some(Blend::Multiply))
            .unwrap();
        s.set_layer(l, Some(false), None, None, None).unwrap();
        let x = s.layer(l).unwrap();
        assert_eq!(
            (x.visible, x.locked, x.opacity, x.blend),
            (false, true, 40, Blend::Multiply)
        );
        assert_eq!(x.name, start.name, "the name is not touched");
        s.undo();
        assert!(s.layer(l).unwrap().visible, "one step per change");
        s.undo();
        s.undo();
        assert_eq!(s.layer(l).unwrap(), &start);
        assert!(
            s.set_layer(LayerId(999), Some(true), None, None, None)
                .is_err()
        );
        let before = s.history().done().count();
        s.set_layer(l, None, None, None, None).unwrap();
        assert_eq!(s.history().done().count(), before, "no change, no step");
    }

    #[test]
    fn the_background_stays_at_the_bottom() {
        let mut s = Sprite::new(4, 4, crate::color::ColorMode::Rgba).unwrap();
        let bottom = s.image_layers()[0];
        let top = s.add_layer("top", None, 1).unwrap();
        assert!(
            s.set_background_layer(Some(top)).is_err(),
            "only the bottom layer"
        );
        s.set_background_layer(Some(bottom)).unwrap();
        assert_eq!(s.background_layer(), Some(bottom));
        // Nothing goes under it, and it does not move.
        let under = s.add_layer("under", None, 0).unwrap();
        assert_eq!(s.children(None)[0], bottom);
        s.move_layer(under, None, 0).unwrap();
        assert_eq!(s.children(None)[0], bottom);
        assert!(s.move_layer(bottom, None, 2).is_err());
        let g = s.add_group("g", None, 3).unwrap();
        assert!(s.set_background_layer(Some(g)).is_err(), "not a group");
        s.set_background_layer(None).unwrap();
        assert_eq!(s.background_layer(), None);
        s.move_layer(under, None, 0).unwrap();
        assert_eq!(
            s.children(None)[0],
            under,
            "a plain layer can go first again"
        );
        assert_eq!(s.background(), [255, 255, 255, 255], "white unless set");
        s.set_background([10, 20, 30, 255]);
        assert_eq!(s.background(), [10, 20, 30, 255]);
        s.undo();
        assert_eq!(s.background(), [255, 255, 255, 255]);
    }

    use super::*;
    use crate::color::ColorMode;
    use crate::image::Rect;

    fn names(s: &Sprite) -> Vec<String> {
        s.tree()
            .into_iter()
            .map(|(id, d)| format!("{}{}", " ".repeat(d), s.layer(id).unwrap().name))
            .collect()
    }

    #[test]
    fn layers_form_a_tree() {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        let g = s.add_group("g", None, 1).unwrap();
        let a = s.add_layer("a", Some(g), 0).unwrap();
        let b = s.add_layer("b", Some(g), 5).unwrap();
        assert_eq!(names(&s), ["g", " b", " a", "Layer 1"]);
        assert_eq!(s.image_layers(), [base, a, b]);
        s.move_layer(base, Some(g), 1).unwrap();
        assert_eq!(names(&s), ["g", " b", " Layer 1", " a"]);
        assert!(s.move_layer(g, Some(g), 0).is_err());
        let inner = s.add_group("inner", Some(g), 0).unwrap();
        assert!(s.move_layer(g, Some(inner), 0).is_err());
        assert!(s.add_layer("x", Some(a), 0).is_err());
        s.set_layer(g, Some(false), None, None, None).unwrap();
        assert!(!s.is_shown(a));
        s.remove_layer(g).unwrap();
        assert!(s.tree().is_empty());
        assert!(s.layer(a).is_none());
    }

    #[test]
    fn duplicates_copy_pixels() {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        let img = s.ensure_cel(l, 0, Rect::new(0, 0, 2, 2)).unwrap();
        let d = s.duplicate_layer(l).unwrap();
        assert_ne!(s.cel(d, 0).unwrap().image, img);
        assert_eq!(s.children(None), [l, d]);
    }

    #[test]
    fn blend_names_round_trip() {
        for b in Blend::ALL {
            assert_eq!(Blend::from_name(b.name()), Some(b));
        }
    }
}
