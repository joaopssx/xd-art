//! Where the panels are: three docks (left, right, bottom) around the canvas.
//!
//! A dock is a column (or, at the bottom, a row) of stacks; a stack shows one panel at a
//! time with tabs for the others. Dock sizes are in logical pixels; stacks inside a dock
//! share its length by weight. Everything here is plain data, so layouts can be
//! compared, saved in the config file and tested without a window.

use xd_art_text::mark;

/// A panel that can sit in a dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    /// Layer tree.
    Layers,
    /// Palette swatches.
    Palette,
    /// Color picker.
    Color,
    /// Undo history.
    History,
    /// Frames and cels.
    Timeline,
    /// Small animated preview.
    Preview,
    /// The whole sprite with the view rectangle.
    Minimap,
    /// Generators and conversion.
    Generate,
    /// Named rectangles with pivots.
    Slices,
}

impl Panel {
    /// Every panel.
    pub const ALL: [Self; 9] = [
        Self::Layers,
        Self::Palette,
        Self::Color,
        Self::History,
        Self::Timeline,
        Self::Preview,
        Self::Minimap,
        Self::Generate,
        Self::Slices,
    ];

    /// Tab title.
    pub fn name(self) -> &'static str {
        match self {
            Self::Layers => mark("Layers"),
            Self::Palette => mark("Palette"),
            Self::Color => mark("Color"),
            Self::History => mark("History"),
            Self::Timeline => mark("Timeline"),
            Self::Preview => mark("Preview"),
            Self::Minimap => mark("Map"),
            Self::Generate => mark("Generate"),
            Self::Slices => mark("Slices"),
        }
    }

    fn code(self) -> u8 {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0) as u8
    }

    fn from_code(c: u8) -> Option<Self> {
        Self::ALL.get(usize::from(c)).copied()
    }
}

/// Which dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Left of the canvas.
    Left,
    /// Right of the canvas.
    Right,
    /// Under the canvas.
    Bottom,
}

impl Side {
    /// Every dock.
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Bottom];

    /// Smallest and largest size.
    pub fn limits(self) -> (f32, f32) {
        match self {
            Self::Left | Self::Right => (160.0, 520.0),
            Self::Bottom => (90.0, 480.0),
        }
    }
}

/// Panels sharing one place, one shown at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    /// The panels, in tab order.
    pub tabs: Vec<Panel>,
    /// The one shown.
    pub active: usize,
    /// Share of the dock's length.
    pub weight: f32,
}

impl Stack {
    fn of(tabs: &[Panel]) -> Self {
        Self {
            tabs: tabs.to_vec(),
            active: 0,
            weight: 1.0,
        }
    }

    /// The panel shown.
    pub fn shown(&self) -> Option<Panel> {
        self.tabs.get(self.active).or(self.tabs.first()).copied()
    }
}

/// One dock.
#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    /// Width, or height for the bottom dock.
    pub size: f32,
    /// Whether it is shown.
    pub open: bool,
    /// Its stacks, top to bottom (left to right at the bottom).
    pub stacks: Vec<Stack>,
}

/// The three docks.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Left dock.
    pub left: Dock,
    /// Right dock.
    pub right: Dock,
    /// Bottom dock.
    pub bottom: Dock,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            left: Dock {
                size: 220.0,
                open: true,
                stacks: vec![Stack::of(&[Panel::Color]), Stack::of(&[Panel::Palette])],
            },
            right: Dock {
                size: 240.0,
                open: true,
                stacks: vec![
                    Stack::of(&[Panel::Layers, Panel::History]),
                    Stack::of(&[Panel::Minimap, Panel::Preview, Panel::Slices]),
                ],
            },
            bottom: Dock {
                size: 150.0,
                open: true,
                stacks: vec![Stack::of(&[Panel::Timeline])],
            },
        }
    }
}

impl Layout {
    /// Panels that came after layouts were first saved. A saved layout without one
    /// gets it in the last stack of the right dock, so it can be reached.
    pub const ADDED: [Panel; 1] = [Panel::Slices];

    /// Puts every panel of [`Layout::ADDED`] somewhere if the layout has none of it.
    pub fn ensure_added(&mut self) {
        for p in Self::ADDED {
            let has = Side::ALL
                .iter()
                .any(|&s| self.dock(s).stacks.iter().any(|st| st.tabs.contains(&p)));
            if !has {
                match self.right.stacks.last_mut() {
                    Some(st) => st.tabs.push(p),
                    None => self.right.stacks.push(Stack::of(&[p])),
                }
            }
        }
    }

    /// A dock.
    pub fn dock(&self, side: Side) -> &Dock {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
        }
    }

    /// A dock, writable.
    pub fn dock_mut(&mut self, side: Side) -> &mut Dock {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
        }
    }

    /// Grows or shrinks a dock by `delta`, within its limits.
    pub fn resize(&mut self, side: Side, delta: f32) {
        let (lo, hi) = side.limits();
        let d = self.dock_mut(side);
        d.size = (d.size + delta).clamp(lo, hi);
    }

    /// Moves the border between stacks `i` and `i + 1` of a dock by `delta` of the
    /// dock's `length`. No stack gets smaller than a tenth.
    pub fn resize_stacks(&mut self, side: Side, i: usize, delta: f32, length: f32) {
        let d = self.dock_mut(side);
        if i + 1 >= d.stacks.len() || length <= 0.0 {
            return;
        }
        let total: f32 = d.stacks.iter().map(|s| s.weight).sum();
        let shift = delta / length * total;
        let min = total * 0.1;
        let (a, b) = (d.stacks[i].weight, d.stacks[i + 1].weight);
        let shift = shift.clamp(min - a, b - min);
        d.stacks[i].weight += shift;
        d.stacks[i + 1].weight -= shift;
    }

    /// Where a panel is: dock, stack and tab.
    pub fn find(&self, p: Panel) -> Option<(Side, usize, usize)> {
        Side::ALL.into_iter().find_map(|side| {
            self.dock(side)
                .stacks
                .iter()
                .enumerate()
                .find_map(|(i, s)| s.tabs.iter().position(|t| *t == p).map(|j| (side, i, j)))
        })
    }

    /// Shows panel `p`: opens its dock and makes it the active tab of its stack.
    /// Returns whether the panel is in the layout at all.
    pub fn show(&mut self, p: Panel) -> bool {
        let Some((side, i, j)) = self.find(p) else {
            return false;
        };
        let d = self.dock_mut(side);
        d.open = true;
        d.stacks[i].active = j;
        true
    }

    /// Moves panel `p` into stack `stack` of `side` (a new stack at the end when past
    /// the last one). Empty stacks left behind are removed.
    pub fn move_panel(&mut self, p: Panel, side: Side, stack: usize) {
        for s in Side::ALL {
            for st in &mut self.dock_mut(s).stacks {
                st.tabs.retain(|t| *t != p);
                st.active = st.active.min(st.tabs.len().saturating_sub(1));
            }
            self.dock_mut(s).stacks.retain(|st| !st.tabs.is_empty());
        }
        let d = self.dock_mut(side);
        match d.stacks.get_mut(stack) {
            Some(st) => {
                st.tabs.push(p);
                st.active = st.tabs.len() - 1;
            }
            None => d.stacks.push(Stack::of(&[p])),
        }
        d.open = true;
    }

    /// The layout as bytes for the config file.
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        for side in Side::ALL {
            let d = self.dock(side);
            b.extend_from_slice(&d.size.to_le_bytes());
            b.push(u8::from(d.open));
            b.push(d.stacks.len() as u8);
            for s in &d.stacks {
                b.extend_from_slice(&s.weight.to_le_bytes());
                b.push(s.active as u8);
                b.push(s.tabs.len() as u8);
                b.extend(s.tabs.iter().map(|t| t.code()));
            }
        }
        b
    }

    /// A layout from [`Layout::encode`] bytes; `None` for anything damaged. Returns the
    /// layout and how many bytes it took.
    pub fn decode(b: &[u8]) -> Option<(Self, usize)> {
        let mut at = 0;
        let mut take = |n: usize| {
            let s = b.get(at..at + n)?;
            at += n;
            Some(s)
        };
        let mut docks = Vec::new();
        for side in Side::ALL {
            let (lo, hi) = side.limits();
            let size = f32::from_le_bytes(take(4)?.try_into().ok()?);
            let open = take(1)?[0] != 0;
            let n = take(1)?[0];
            let mut stacks = Vec::new();
            for _ in 0..n {
                let weight = f32::from_le_bytes(take(4)?.try_into().ok()?);
                let active = usize::from(take(1)?[0]);
                let count = usize::from(take(1)?[0]);
                let tabs = take(count)?
                    .iter()
                    .map(|&c| Panel::from_code(c))
                    .collect::<Option<Vec<_>>>()?;
                if !tabs.is_empty() && weight.is_finite() && weight > 0.0 {
                    stacks.push(Stack {
                        tabs,
                        active,
                        weight,
                    });
                }
            }
            if !size.is_finite() {
                return None;
            }
            docks.push(Dock {
                size: size.clamp(lo, hi),
                open,
                stacks,
            });
        }
        let mut it = docks.into_iter();
        let layout = Self {
            left: it.next()?,
            right: it.next()?,
            bottom: it.next()?,
        };
        Some((layout, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docks_resize_within_limits() {
        let mut l = Layout::default();
        l.resize(Side::Left, 10_000.0);
        assert_eq!(l.left.size, 520.0);
        l.resize(Side::Bottom, -10_000.0);
        assert_eq!(l.bottom.size, 90.0);
    }

    #[test]
    fn stack_borders_move_and_keep_a_minimum() {
        let mut l = Layout::default();
        l.resize_stacks(Side::Right, 0, 50.0, 500.0);
        assert!((l.right.stacks[0].weight - 1.2).abs() < 1e-6);
        l.resize_stacks(Side::Right, 0, 10_000.0, 500.0);
        assert!((l.right.stacks[1].weight - 0.2).abs() < 1e-6);
        l.resize_stacks(Side::Right, 5, 1.0, 500.0);
    }

    #[test]
    fn panels_move_and_show() {
        let mut l = Layout::default();
        l.move_panel(Panel::History, Side::Bottom, 9);
        assert_eq!(l.find(Panel::History), Some((Side::Bottom, 1, 0)));
        assert_eq!(l.right.stacks[0].tabs, [Panel::Layers]);
        l.move_panel(Panel::Color, Side::Right, 0);
        assert_eq!(l.left.stacks.len(), 1, "the empty stack went away");
        l.right.open = false;
        assert!(l.show(Panel::Color));
        assert!(l.right.open);
        assert_eq!(l.right.stacks[0].shown(), Some(Panel::Color));
        assert!(!l.show(Panel::Generate));
    }

    #[test]
    fn layouts_round_trip_as_bytes() {
        let mut l = Layout::default();
        l.move_panel(Panel::Generate, Side::Left, 0);
        l.resize(Side::Right, 33.0);
        let b = l.encode();
        assert_eq!(Layout::decode(&b), Some((l, b.len())));
        for cut in 0..b.len() {
            assert!(Layout::decode(&b[..cut]).is_none());
        }
    }
}
