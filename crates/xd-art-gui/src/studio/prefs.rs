//! Studio's preferences, kept inside the app's config file as one block of bytes.
//!
//! ```text
//! version: u8 (1)
//! preset: u8 (0 draw, 1 animate, 2 generate, 3 the user's own)
//! layout: the current dock layout (dock::Layout::encode)
//! has own: u8, then the user's own layout if 1
//! ```
//!
//! Anything damaged or of another version gives the defaults, like the rest of the
//! config file.

use xd_art_text::mark;

use super::dock::{Layout, Panel, Side, Stack};

const VERSION: u8 = 1;

/// A named layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Color and palette at hand, layers, little else.
    #[default]
    Draw,
    /// A tall timeline and the preview.
    Animate,
    /// The generator panel up front.
    Generate,
    /// What the user saved.
    Own,
}

impl Preset {
    /// The built-in presets, in menu order.
    pub const BUILT_IN: [Self; 3] = [Self::Draw, Self::Animate, Self::Generate];

    /// Name for the menu.
    pub fn name(self) -> &'static str {
        match self {
            Self::Draw => mark("Draw"),
            Self::Animate => mark("Animate"),
            Self::Generate => mark("Generate"),
            Self::Own => mark("Mine"),
        }
    }

    /// The layout of a built-in preset.
    pub fn layout(self) -> Layout {
        let stack = |tabs: &[Panel], weight: f32| Stack {
            tabs: tabs.to_vec(),
            active: 0,
            weight,
        };
        let mut l = Layout::default();
        match self {
            Self::Draw | Self::Own => {}
            Self::Animate => {
                l.bottom.size = 260.0;
                l.left.open = false;
                l.right.stacks = vec![
                    stack(&[Panel::Preview], 1.0),
                    stack(&[Panel::Layers, Panel::Color], 1.5),
                    stack(&[Panel::Palette], 1.0),
                ];
            }
            Self::Generate => {
                l.left.stacks = vec![
                    stack(&[Panel::Generate], 2.0),
                    stack(&[Panel::Palette], 1.0),
                ];
                l.right.stacks = vec![
                    stack(&[Panel::Layers, Panel::History], 1.0),
                    stack(&[Panel::Color], 1.0),
                ];
                l.bottom.open = false;
            }
        }
        l
    }

    fn code(self) -> u8 {
        match self {
            Self::Draw => 0,
            Self::Animate => 1,
            Self::Generate => 2,
            Self::Own => 3,
        }
    }

    fn from_code(c: u8) -> Self {
        match c {
            1 => Self::Animate,
            2 => Self::Generate,
            3 => Self::Own,
            _ => Self::Draw,
        }
    }
}

/// Everything Studio keeps between runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prefs {
    /// The preset the layout came from.
    pub preset: Preset,
    /// The layout as it is now.
    pub layout: Layout,
    /// The user's own layout, once saved.
    pub own: Option<Layout>,
}

impl Prefs {
    /// The bytes for the config file.
    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![VERSION, self.preset.code()];
        b.extend(self.layout.encode());
        match &self.own {
            Some(l) => {
                b.push(1);
                b.extend(l.encode());
            }
            None => b.push(0),
        }
        b
    }

    /// Preferences from config bytes, or the defaults.
    pub fn decode(b: &[u8]) -> Self {
        Self::read(b).unwrap_or_default()
    }

    fn read(b: &[u8]) -> Option<Self> {
        if *b.first()? != VERSION {
            return None;
        }
        let preset = Preset::from_code(*b.get(1)?);
        let (layout, n) = Layout::decode(b.get(2..)?)?;
        let rest = b.get(2 + n..)?;
        let own = match rest.first()? {
            1 => Some(Layout::decode(&rest[1..])?.0),
            _ => None,
        };
        Some(Self {
            preset,
            layout,
            own,
        })
    }

    /// Switches to `p`: its layout, or the user's own for [`Preset::Own`].
    pub fn apply(&mut self, p: Preset) {
        let layout = match p {
            Preset::Own => self.own.clone(),
            other => Some(other.layout()),
        };
        if let Some(l) = layout {
            self.layout = l;
            self.preset = p;
        }
    }

    /// Keeps the current layout as the user's own.
    pub fn save_own(&mut self) {
        self.own = Some(self.layout.clone());
        self.preset = Preset::Own;
    }
}

/// Docks a preset leaves open, for tests and the menu.
pub fn open_docks(l: &Layout) -> Vec<Side> {
    Side::ALL.into_iter().filter(|s| l.dock(*s).open).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_differ() {
        assert_eq!(open_docks(&Preset::Draw.layout()).len(), 3);
        assert!(!open_docks(&Preset::Animate.layout()).contains(&Side::Left));
        assert_eq!(
            Preset::Generate.layout().find(Panel::Generate).map(|f| f.0),
            Some(Side::Left)
        );
    }

    #[test]
    fn prefs_round_trip_and_survive_damage() {
        let mut p = Prefs::default();
        p.apply(Preset::Animate);
        p.layout.resize(Side::Bottom, 40.0);
        p.save_own();
        p.apply(Preset::Draw);
        let b = p.encode();
        assert_eq!(Prefs::decode(&b), p);
        assert_eq!(Prefs::decode(&b[..b.len() / 2]), Prefs::default());
        assert_eq!(Prefs::decode(&[9]), Prefs::default());
        p.apply(Preset::Own);
        assert_eq!(p.layout.bottom.size, 300.0);
        let mut empty = Prefs::default();
        empty.apply(Preset::Own);
        assert_eq!(empty.preset, Preset::Draw, "nothing saved yet");
    }
}
