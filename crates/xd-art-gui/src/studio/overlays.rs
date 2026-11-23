//! What is drawn over the sprite besides its pixels: each overlay on or off by itself,
//! and all of them hidden at once and brought back as they were.
//!
//! Overlays only change what the canvas shows. The composited frame, exports and the
//! saved file are the same whatever is shown.

use xd_art_text::mark;

/// One thing drawn over the sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    /// The outline of the active layer's cel.
    LayerEdges,
    /// The marching outline of the selection.
    SelectionEdges,
    /// The lines between pixels when zoomed in.
    PixelGrid,
    /// The outline of the brush under the pointer.
    BrushPreview,
    /// The rulers along the canvas.
    Rulers,
    /// The guides.
    Guides,
    /// The pivot mark.
    Pivot,
    /// The work grid, when the sprite has one.
    WorkGrid,
}

impl Overlay {
    /// Every overlay, in menu order.
    /// New ones go at the end: the preferences keep them by position.
    pub const ALL: [Self; 8] = [
        Self::LayerEdges,
        Self::SelectionEdges,
        Self::PixelGrid,
        Self::BrushPreview,
        Self::Rulers,
        Self::Guides,
        Self::Pivot,
        Self::WorkGrid,
    ];

    /// Its name in the menu.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::LayerEdges => mark("layer edges"),
            Self::SelectionEdges => mark("selection edges"),
            Self::PixelGrid => mark("pixel grid"),
            Self::BrushPreview => mark("brush preview"),
            Self::Rulers => mark("rulers"),
            Self::Guides => mark("guides"),
            Self::Pivot => mark("pivot"),
            Self::WorkGrid => mark("work grid"),
        }
    }

    fn bit(self) -> u16 {
        1 << Self::ALL.iter().position(|&o| o == self).unwrap_or(0)
    }
}

/// Which overlays are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overlays {
    on: u16,
    /// While everything is hidden, what was on before.
    hidden: Option<u16>,
}

impl Default for Overlays {
    /// Everything but the layer edges.
    fn default() -> Self {
        Self {
            on: Overlay::ALL
                .iter()
                .filter(|&&o| o != Overlay::LayerEdges)
                .fold(0, |b, o| b | o.bit()),
            hidden: None,
        }
    }
}

impl Overlays {
    /// Whether `o` is drawn.
    #[must_use]
    pub fn shows(&self, o: Overlay) -> bool {
        self.on & o.bit() != 0
    }

    /// Whether everything is hidden by [`Overlays::hide_all`].
    #[must_use]
    pub fn all_hidden(&self) -> bool {
        self.hidden.is_some()
    }

    /// Turns `o` on or off. While everything is hidden, the others come back first.
    pub fn toggle(&mut self, o: Overlay) {
        if let Some(was) = self.hidden.take() {
            self.on = was;
        }
        self.on ^= o.bit();
    }

    /// Hides everything, or brings back what was on before it was hidden.
    pub fn hide_all(&mut self) {
        match self.hidden.take() {
            Some(was) => self.on = was,
            None => {
                self.hidden = Some(self.on);
                self.on = 0;
            }
        }
    }

    /// Four bytes for the preferences: what is on, and what was on before hiding
    /// everything (`0xffff` when nothing is hidden).
    #[must_use]
    pub fn encode(&self) -> [u8; 4] {
        let [a, b] = self.on.to_le_bytes();
        let [c, d] = self.hidden.unwrap_or(u16::MAX).to_le_bytes();
        [a, b, c, d]
    }

    /// Overlays from [`Overlays::encode`]'s bytes. Unknown bits are dropped.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let all = Overlay::ALL.iter().fold(0, |m, o| m | o.bit());
        let on = u16::from_le_bytes([*b.first()?, *b.get(1)?]) & all;
        let hidden = u16::from_le_bytes([*b.get(2)?, *b.get(3)?]);
        Some(Self {
            on,
            hidden: (hidden != u16::MAX).then_some(hidden & all),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_overlay_turns_on_and_off_by_itself() {
        let mut o = Overlays::default();
        assert!(!o.shows(Overlay::LayerEdges));
        assert!(o.shows(Overlay::PixelGrid) && o.shows(Overlay::Rulers));
        o.toggle(Overlay::PixelGrid);
        assert!(!o.shows(Overlay::PixelGrid));
        assert!(o.shows(Overlay::Rulers), "the others stay");
        o.toggle(Overlay::LayerEdges);
        assert!(o.shows(Overlay::LayerEdges));
    }

    #[test]
    fn hiding_everything_remembers_what_was_on() {
        let mut o = Overlays::default();
        o.toggle(Overlay::Guides);
        let before = o;
        o.hide_all();
        assert!(o.all_hidden());
        assert!(Overlay::ALL.iter().all(|&x| !o.shows(x)));
        o.hide_all();
        assert_eq!(o, before);
        // Turning one on while hidden brings the rest back too.
        o.hide_all();
        o.toggle(Overlay::Guides);
        assert!(o.shows(Overlay::Guides) && o.shows(Overlay::Rulers) && !o.all_hidden());
    }

    #[test]
    fn overlays_persist_and_restore() {
        let mut o = Overlays::default();
        o.toggle(Overlay::Pivot);
        assert_eq!(Overlays::decode(&o.encode()), Some(o));
        o.hide_all();
        let back = Overlays::decode(&o.encode()).unwrap();
        assert_eq!(back, o);
        let mut back = back;
        back.hide_all();
        assert!(back.shows(Overlay::Rulers) && !back.shows(Overlay::Pivot));
        assert_eq!(Overlays::decode(&[1, 2, 3]), None);
        assert_eq!(
            Overlays::decode(&[0xff, 0xff, 0xff, 0xff]).map(|o| o.all_hidden()),
            Some(false)
        );
    }
}
