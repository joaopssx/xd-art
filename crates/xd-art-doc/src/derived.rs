//! Derived layers: a layer whose pixels are worked out from another one, here an
//! outline around a source layer's drawing. The link is part of the document; the
//! derived pixels are kept up to date by the editor as the source changes
//! (`xd_art_paint::derived`) and are not undo steps of their own: they follow whatever
//! the source shows after any change, undo or redo.

use crate::color::Rgba;
use crate::layer::LayerId;
use crate::sprite::Sprite;

/// An outline layer linked to the layer it outlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    /// The derived layer.
    pub layer: LayerId,
    /// The layer it is worked out from.
    pub source: LayerId,
    /// The outline color.
    pub color: Rgba,
    /// Its width in pixels, 1 to 8.
    pub width: u8,
    /// Diagonal neighbours count (square corners) instead of only across and down.
    pub eight: bool,
}

impl Sprite {
    /// The derived layers' links.
    #[must_use]
    pub fn links(&self) -> &[Link] {
        &self.s.links
    }

    /// Replaces the links, as one undo step; links whose layers are gone are dropped.
    pub fn set_links(&mut self, links: Vec<Link>) {
        let links: Vec<Link> = links
            .into_iter()
            .filter(|l| {
                l.layer != l.source
                    && self.layer(l.layer).is_some()
                    && self.layer(l.source).is_some()
            })
            .collect();
        if links != self.s.links {
            self.change("linked layers", |this| this.s.links = links);
        }
    }

    /// The link that derives `layer`, if any.
    #[must_use]
    pub fn link_of(&self, layer: LayerId) -> Option<Link> {
        self.s.links.iter().copied().find(|l| l.layer == layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn links_are_an_undo_step_and_need_both_layers() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let src = s.image_layers()[0];
        let out = s.add_layer("outline", None, 1).unwrap();
        let link = Link {
            layer: out,
            source: src,
            color: [0, 0, 0, 255],
            width: 1,
            eight: false,
        };
        s.set_links(vec![
            link,
            Link {
                source: LayerId(999),
                ..link
            },
            Link {
                source: out,
                ..link
            },
        ]);
        assert_eq!(
            s.links(),
            [link],
            "only the link whose layers exist and differ"
        );
        assert_eq!(s.link_of(out), Some(link));
        s.undo();
        assert!(s.links().is_empty());
    }
}
