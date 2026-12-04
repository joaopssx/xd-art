//! Studio's preferences, kept inside the app's config file as one block of bytes.
//!
//! ```text
//! version: u8 (1)
//! preset: u8 (0 draw, 1 animate, 2 generate, 3 the user's own)
//! layout: the current dock layout (dock::Layout::encode)
//! has own: u8, then the user's own layout if 1
//! shortcuts (may be missing in older files): u8 count, then for each the action
//!   index (u8), a length (u8) and that many bytes of keys
//! settings (may be missing in older files): settings::Settings::encode
//! recent documents (may be missing): u8 count, then for each a length (u16, little
//!   endian) and that many bytes of the path in UTF-8
//! flags (may be missing): u8, bit 0 keeps undone steps as branches, bit 1 the wheel
//!   scrolls, bit 2 zoom from the middle, bit 3 invert the wheel, bit 4 smooth zoom,
//!   bit 5 sprite pixels on whole device pixels (set means off, so older files have it)
//! overlays (may be missing): overlays::Overlays::encode
//! checkerboard (may be missing): checker::Checker::encode
//! scroll speed (may be missing): u8
//! tool bar (may be missing): toolbar::Toolbar::encode
//! modes (may be missing): u8, bit 0 advanced options shown
//! text scale (may be missing): u8, percent
//! theme file (may be missing): u8 length, then the name of the theme file in UTF-8,
//!   empty for a built-in theme
//! language file (may be missing): the same, for the language file in use
//! quick actions (may be missing): quick::Quick::encode
//! color window (may be missing): colorwin::Window::encode
//! line angles (may be missing): u8 count, then each angle in thousandths of a degree
//!   (u32, little endian); missing means the default angles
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
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// The preset the layout came from.
    pub preset: Preset,
    /// The layout as it is now.
    pub layout: Layout,
    /// The user's own layout, once saved.
    pub own: Option<Layout>,
    /// Shortcuts the user changed.
    pub keys: Vec<super::keys::Override>,
    /// Behavior, input and memory settings.
    pub settings: super::settings::Settings,
    /// Documents opened or saved last, most recent first.
    pub recents: Vec<std::path::PathBuf>,
    /// What is drawn over the sprite.
    pub overlays: super::overlays::Overlays,
    /// The checkerboard behind transparent pixels.
    pub checker: super::checker::Checker,
    /// Where the tool bar is and how big.
    pub toolbar: super::toolbar::Toolbar,
    /// Show the options beginners do not need: blend modes, inks, brush slots,
    /// smoothing. On unless turned off.
    pub advanced: bool,
    /// The theme file in use, by name, or `None` for the app's built-in theme.
    pub theme_file: Option<String>,
    /// The language file in use, by name, or `None` for a built-in language.
    pub lang_file: Option<String>,
    /// The quick actions bar.
    pub quick: super::quick::Quick,
    /// The color window.
    pub colorwin: super::colorwin::Window,
    /// The angles Shift locks lines to.
    pub line_angles: Vec<f64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            preset: Preset::default(),
            layout: Layout::default(),
            own: None,
            keys: Vec::new(),
            settings: super::settings::Settings::default(),
            recents: Vec::new(),
            overlays: super::overlays::Overlays::default(),
            checker: super::checker::Checker::default(),
            toolbar: super::toolbar::Toolbar::default(),
            advanced: true,
            theme_file: None,
            lang_file: None,
            quick: super::quick::Quick::default(),
            colorwin: super::colorwin::Window::default(),
            line_angles: xd_art_paint::line::ANGLES.to_vec(),
        }
    }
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
        let keys: Vec<_> = self
            .keys
            .iter()
            .filter(|(_, k)| k.len() < 256)
            .take(255)
            .collect();
        b.push(keys.len() as u8);
        for (i, k) in keys {
            b.push(*i);
            b.push(k.len() as u8);
            b.extend(k.as_bytes());
        }
        b.extend(self.settings.encode());
        let recents: Vec<&str> = self
            .recents
            .iter()
            .filter_map(|p| p.to_str())
            .filter(|p| p.len() <= usize::from(u16::MAX))
            .take(usize::from(u8::MAX))
            .collect();
        b.push(recents.len() as u8);
        for p in recents {
            b.extend((p.len() as u16).to_le_bytes());
            b.extend(p.as_bytes());
        }
        let s = &self.settings;
        b.push(
            u8::from(s.history_tree)
                | u8::from(s.wheel_scrolls) << 1
                | u8::from(s.zoom_from_middle) << 2
                | u8::from(s.invert_wheel) << 3
                | u8::from(s.smooth_zoom) << 4
                | u8::from(!s.device_pixels) << 5,
        );
        b.extend(self.overlays.encode());
        b.extend(self.checker.encode());
        b.push(self.settings.scroll_speed);
        b.extend(self.toolbar.encode());
        b.push(u8::from(self.advanced));
        b.push(self.settings.text_scale);
        let name = self
            .theme_file
            .as_deref()
            .filter(|n| n.len() < 256)
            .unwrap_or_default();
        b.push(name.len() as u8);
        b.extend(name.as_bytes());
        let lang = self
            .lang_file
            .as_deref()
            .filter(|n| n.len() < 256)
            .unwrap_or_default();
        b.push(lang.len() as u8);
        b.extend(lang.as_bytes());
        b.extend(self.quick.encode());
        b.extend(self.colorwin.encode());
        let angles: Vec<u32> = self
            .line_angles
            .iter()
            .take(255)
            .map(|a| (a.clamp(0.0, 90.0) * 1000.0).round() as u32)
            .collect();
        b.push(angles.len() as u8);
        for a in angles {
            b.extend(a.to_le_bytes());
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
        let (mut layout, n) = Layout::decode(b.get(2..)?)?;
        layout.ensure_added();
        let rest = b.get(2 + n..)?;
        let (own, used) = match rest.first()? {
            1 => {
                let (l, n) = Layout::decode(&rest[1..])?;
                (Some(l), 1 + n)
            }
            _ => (None, 1),
        };
        // Older files end here, or after the shortcuts.
        let (keys, n) = rest.get(used..).map(read_keys).unwrap_or_default();
        let mut settings = rest
            .get(used + n..)
            .and_then(super::settings::Settings::decode)
            .unwrap_or_default();
        let (recents, after) = rest
            .get(used + n + super::settings::Settings::BYTES..)
            .map(read_recents)
            .unwrap_or_default();
        if let Some(flags) = after.first() {
            settings.history_tree = flags & 1 != 0;
            settings.wheel_scrolls = flags & 2 != 0;
            settings.zoom_from_middle = flags & 4 != 0;
            settings.invert_wheel = flags & 8 != 0;
            settings.smooth_zoom = flags & 16 != 0;
            settings.device_pixels = flags & 32 == 0;
        }
        if let Some(&speed) = after.get(13) {
            settings.scroll_speed = speed.clamp(1, 4);
        }
        let toolbar = after
            .get(14..)
            .and_then(super::toolbar::Toolbar::decode)
            .unwrap_or_default();
        let advanced = after.get(20).is_none_or(|m| m & 1 != 0);
        if let Some(&p) = after.get(21)
            && xd_art_ui::theme::size::SCALES.contains(&u32::from(p))
        {
            settings.text_scale = p;
        }
        let name_at = |at: usize| {
            after.get(at).and_then(|&n| {
                let bytes = after.get(at + 1..at + 1 + usize::from(n))?;
                std::str::from_utf8(bytes)
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
        };
        let theme_file = name_at(22);
        let theme_len = after.get(22).map_or(0, |&n| usize::from(n));
        let lang_file = name_at(23 + theme_len);
        let lang_len = after.get(23 + theme_len).map_or(0, |&n| usize::from(n));
        let quick_at = 24 + theme_len + lang_len;
        let quick = after
            .get(quick_at..)
            .and_then(super::quick::Quick::decode)
            .unwrap_or_default();
        let colorwin_at = quick_at + 1 + super::quick::SLOTS;
        let colorwin = after
            .get(colorwin_at..)
            .and_then(super::colorwin::Window::decode)
            .unwrap_or_default();
        let line_angles = after
            .get(colorwin_at + super::colorwin::Window::BYTES..)
            .and_then(|b| {
                let n = usize::from(*b.first()?);
                let list = b.get(1..1 + 4 * n)?;
                Some(
                    list.chunks(4)
                        .map(|c| f64::from(u32::from_le_bytes([c[0], c[1], c[2], c[3]])) / 1000.0)
                        .filter(|a| *a <= 90.0)
                        .collect(),
                )
            })
            .unwrap_or_else(|| xd_art_paint::line::ANGLES.to_vec());
        let overlays = after
            .get(1..)
            .and_then(super::overlays::Overlays::decode)
            .unwrap_or_default();
        let checker = after
            .get(5..)
            .and_then(super::checker::Checker::decode)
            .unwrap_or_default();
        Some(Self {
            preset,
            layout,
            own,
            keys,
            settings,
            recents,
            overlays,
            checker,
            toolbar,
            advanced,
            theme_file,
            lang_file,
            quick,
            colorwin,
            line_angles,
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

/// The recent paths at the start of `b`, and what follows them.
fn read_recents(b: &[u8]) -> (Vec<std::path::PathBuf>, &[u8]) {
    let mut out = Vec::new();
    let Some((&n, mut rest)) = b.split_first() else {
        return (out, &[]);
    };
    for _ in 0..n {
        let Some(len) = rest
            .get(..2)
            .map(|l| usize::from(u16::from_le_bytes([l[0], l[1]])))
        else {
            break;
        };
        let Some(bytes) = rest.get(2..2 + len) else {
            break;
        };
        if let Ok(p) = std::str::from_utf8(bytes) {
            out.push(p.into());
        }
        rest = &rest[2 + len..];
    }
    (out, rest)
}

/// The shortcuts block and how many bytes it took.
fn read_keys(b: &[u8]) -> (Vec<super::keys::Override>, usize) {
    let mut out = Vec::new();
    let Some((&n, mut rest)) = b.split_first() else {
        return (out, 0);
    };
    let mut used = 1;
    for _ in 0..n {
        let (Some(&i), Some(&len)) = (rest.first(), rest.get(1)) else {
            break;
        };
        let Some(bytes) = rest.get(2..2 + usize::from(len)) else {
            break;
        };
        if let Ok(k) = std::str::from_utf8(bytes) {
            out.push((i, k.to_owned()));
        }
        rest = &rest[2 + usize::from(len)..];
        used += 2 + usize::from(len);
    }
    (out, used)
}

/// Docks a preset leaves open, for tests and the menu.
pub fn open_docks(l: &Layout) -> Vec<Side> {
    Side::ALL.into_iter().filter(|s| l.dock(*s).open).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line angles block the default preferences end with.
    const ANGLES_BYTES: usize = 1 + 4 * xd_art_paint::line::ANGLES.len();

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
    fn shortcuts_are_kept_and_older_files_still_read() {
        let p = Prefs {
            keys: vec![(3, "ctrl-alt-q".into()), (5, String::new())],
            ..Prefs::default()
        };
        let b = p.encode();
        assert_eq!(Prefs::decode(&b).keys, p.keys);
        // A file from before shortcuts ends right after the layouts.
        // After the shortcuts: settings, the recents count, flags, overlays, checker.
        let after = super::super::settings::Settings::BYTES
            + 1
            + 1
            + 4
            + 8
            + 1
            + 6
            + 1
            + 1
            + 1
            + 1
            + 6
            + 8
            + ANGLES_BYTES;
        let old = &b[..b.len() - (1 + 2 + 10 + 2) - after];
        let back = Prefs::decode(old);
        assert!(back.keys.is_empty());
        assert_eq!(back.layout, p.layout);
    }

    #[test]
    fn settings_are_kept_after_the_shortcuts() {
        let p = Prefs {
            keys: vec![(1, "ctrl-q".into())],
            settings: super::super::settings::Settings {
                undo_steps: 70,
                ..Default::default()
            },
            ..Prefs::default()
        };
        let back = Prefs::decode(&p.encode());
        assert_eq!(back.settings.undo_steps, 70);
        let mut tree = Prefs::default();
        tree.settings.history_tree = true;
        assert!(
            Prefs::decode(&tree.encode()).settings.history_tree,
            "the flags byte"
        );
        assert_eq!(back.keys, p.keys);
        // Without the settings block the defaults apply.
        let b = p.encode();
        let cut = Prefs::decode(
            &b[..b.len()
                - super::super::settings::Settings::BYTES
                - 1
                - 4
                - 8
                - 1
                - 6
                - 1
                - 1
                - 1
                - 1
                - 8
                - ANGLES_BYTES],
        );
        assert_eq!(cut.settings, super::super::settings::Settings::default());
    }

    #[test]
    fn older_layouts_get_new_panels() {
        let mut l = Layout::default();
        l.right.stacks[1].tabs.retain(|&p| p != Panel::Slices);
        let p = Prefs {
            layout: l,
            ..Prefs::default()
        };
        let back = Prefs::decode(&p.encode());
        assert!(back.layout.right.stacks[1].tabs.contains(&Panel::Slices));
    }

    #[test]
    fn overlays_are_kept_and_older_files_get_the_defaults() {
        let mut p = Prefs::default();
        p.overlays.toggle(super::super::overlays::Overlay::Rulers);
        p.overlays.hide_all();
        let b = p.encode();
        assert_eq!(Prefs::decode(&b).overlays, p.overlays);
        let older =
            Prefs::decode(&b[..b.len() - ANGLES_BYTES - 4 - 8 - 1 - 6 - 1 - 1 - 1 - 1 - 6 - 8]);
        assert_eq!(older.overlays, super::super::overlays::Overlays::default());
        assert_eq!(older.recents, p.recents);
    }

    #[test]
    fn line_angles_are_kept_and_older_files_get_the_defaults() {
        let p = Prefs {
            line_angles: vec![0.0, 26.565, 30.0, 90.0],
            ..Prefs::default()
        };
        let b = p.encode();
        assert_eq!(Prefs::decode(&b).line_angles, p.line_angles);
        let older = Prefs::decode(&b[..b.len() - 1 - 4 * 4]);
        assert_eq!(older.line_angles, xd_art_paint::line::ANGLES.to_vec());
        assert_eq!(older.colorwin, p.colorwin);
    }

    /// Whatever the bytes, reading gives preferences that write and read back the same.
    fn sound(b: &[u8]) {
        let p = Prefs::decode(b);
        assert_eq!(Prefs::decode(&p.encode()), p);
    }

    #[test]
    fn a_corrupted_file_gives_working_preferences() {
        let p = Prefs {
            keys: vec![(2, "ctrl-alt-q".into())],
            recents: vec!["C:/a.xda".into()],
            toolbar: super::super::toolbar::Toolbar {
                side: super::super::toolbar::Side::Top,
                ..Default::default()
            },
            ..Prefs::default()
        };
        let good = p.encode();
        for n in 0..=good.len() {
            sound(&good[..n]);
        }
        for i in 0..good.len() {
            for v in [0u8, 1, 0x7f, 0xff] {
                let mut b = good.clone();
                b[i] = v;
                sound(&b);
            }
        }
        let mut other = good.clone();
        other[0] = VERSION.wrapping_add(1);
        assert_eq!(
            Prefs::decode(&other),
            Prefs::default(),
            "another version gives the defaults"
        );
        sound(&[]);
    }

    proptest::proptest! {
        #[test]
        fn random_bytes_never_break_the_preferences(b in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..400)) {
            sound(&b);
            let mut v = b.clone();
            v.insert(0, VERSION);
            sound(&v);
        }
    }

    #[test]
    fn the_advanced_options_switch_is_kept_and_on_for_older_files() {
        let mut p = Prefs::default();
        assert!(p.advanced);
        p.advanced = false;
        let b = p.encode();
        assert!(!Prefs::decode(&b).advanced);
        assert!(
            Prefs::decode(&b[..b.len() - 10 - 8 - ANGLES_BYTES]).advanced,
            "older files show everything"
        );
    }

    #[test]
    fn the_theme_file_is_kept_by_name() {
        let p = Prefs {
            theme_file: Some("Ember".into()),
            ..Prefs::default()
        };
        let back = Prefs::decode(&p.encode());
        assert_eq!(back.theme_file.as_deref(), Some("Ember"));
        assert_eq!(Prefs::decode(&Prefs::default().encode()).theme_file, None);
        let both = Prefs {
            theme_file: Some("Ember".into()),
            lang_file: Some("es".into()),
            ..Prefs::default()
        };
        let back = Prefs::decode(&both.encode());
        assert_eq!(
            (back.theme_file.as_deref(), back.lang_file.as_deref()),
            (Some("Ember"), Some("es"))
        );
    }

    #[test]
    fn wheel_settings_are_kept() {
        let mut p = Prefs::default();
        p.settings.wheel_scrolls = true;
        p.settings.invert_wheel = true;
        p.settings.scroll_speed = 3;
        let back = Prefs::decode(&p.encode());
        assert_eq!(back.settings, p.settings);
        let older = Prefs::decode(
            &p.encode()[..p.encode().len() - 1 - 6 - 1 - 1 - 1 - 1 - 6 - 8 - ANGLES_BYTES],
        );
        assert_eq!(
            older.settings.scroll_speed, 1,
            "a file from before has the default"
        );
        assert!(older.settings.wheel_scrolls);
    }

    #[test]
    fn recent_documents_are_kept() {
        let p = Prefs {
            recents: vec!["C:/a/b.xda".into(), "d/é.xda".into()],
            ..Prefs::default()
        };
        let b = p.encode();
        assert_eq!(Prefs::decode(&b).recents, p.recents);
        assert!(
            Prefs::decode(&b[..b.len() - 3 - 4 - 8 - 1 - 6 - 1 - 1 - 1 - 1 - 6 - 8 - ANGLES_BYTES])
                .recents
                .len()
                < 2,
            "cut short"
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
