//! Studio's actions and their default shortcuts, in one table.
//!
//! Studio binds its keys in its own key context, so the same keys can mean something
//! else in Convert (Ctrl+S exports there and saves here).

use std::rc::Rc;

use gpui::{Action, App, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate, actions};
use xd_art_text::mark;

/// The key context of the Studio view.
pub const CONTEXT: &str = "studio";

actions!(
    studio,
    [
        /// A new sprite.
        NewSprite,
        /// Open a sprite or an image.
        OpenSprite,
        /// Save the sprite.
        SaveSprite,
        /// Save the sprite under a new name.
        SaveSpriteAs,
        /// Close the sprite.
        CloseSprite,
        /// Undo.
        StudioUndo,
        /// Redo.
        StudioRedo,
        /// Fit the sprite in the view.
        FitView,
        /// Show the sprite at 100%.
        ActualView,
        /// Zoom in.
        ZoomInView,
        /// Zoom out.
        ZoomOutView,
        /// Show or hide the pixel grid.
        GridView,
        /// Next canvas background: checkerboard, flat, custom color.
        BackgroundView,
        /// Show the sprite repeated around itself.
        TiledView,
        /// Show a second document, or the same one whole, next to the canvas.
        SplitView,
        /// Select everything.
        SelectAll,
        /// Select nothing.
        Deselect,
        /// Select what is not selected.
        InvertSelection,
        /// Copy the selected pixels of the layer.
        CopyPixels,
        /// Copy the selected pixels as they are seen, all layers together.
        CopyMerged,
        /// Copy the selected pixels and clear them.
        CutPixels,
        /// Paste on a new layer.
        PastePixels,
        /// Paste onto the active layer.
        PasteInPlace,
        /// Paste as a new sprite.
        PasteAsSprite,
        /// Show or hide the rulers.
        RulersView,
        /// Snap to guides or not.
        SnapView,
    ]
);

/// `(keys on Windows and Linux, keys on macOS, what it does)`, in the order of
/// [`command`].
pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("ctrl-n", "cmd-n", mark("new sprite")),
    ("ctrl-o", "cmd-o", mark("open a sprite or image")),
    ("ctrl-s", "cmd-s", mark("save")),
    ("ctrl-shift-s", "cmd-shift-s", mark("save as")),
    ("ctrl-w", "cmd-w", mark("close the sprite")),
    ("ctrl-z", "cmd-z", mark("undo")),
    ("ctrl-shift-z", "cmd-shift-z", mark("redo")),
    ("ctrl-0", "cmd-0", mark("fit the sprite in the view")),
    ("ctrl-1", "cmd-1", mark("show the sprite at 100%")),
    ("ctrl-=", "cmd-=", mark("zoom in")),
    ("ctrl--", "cmd--", mark("zoom out")),
    ("ctrl-g", "cmd-g", mark("show or hide the pixel grid")),
    (
        "ctrl-b",
        "cmd-b",
        mark("canvas background: checkerboard, flat, custom"),
    ),
    (
        "ctrl-shift-w",
        "cmd-shift-w",
        mark("tiled preview on or off"),
    ),
    ("ctrl-alt-v", "cmd-alt-v", mark("split view on or off")),
    ("ctrl-a", "cmd-a", mark("select everything")),
    ("ctrl-d", "cmd-d", mark("select nothing")),
    ("ctrl-shift-i", "cmd-shift-i", mark("invert the selection")),
    ("ctrl-c", "cmd-c", mark("copy")),
    (
        "ctrl-shift-c",
        "cmd-shift-c",
        mark("copy what is seen, all layers"),
    ),
    ("ctrl-x", "cmd-x", mark("cut")),
    ("ctrl-v", "cmd-v", mark("paste on a new layer")),
    ("ctrl-shift-v", "cmd-shift-v", mark("paste onto the layer")),
    ("ctrl-alt-n", "cmd-alt-n", mark("paste as a new sprite")),
    ("ctrl-r", "cmd-r", mark("show or hide the rulers")),
    (
        "ctrl-shift-r",
        "cmd-shift-r",
        mark("snap to guides on or off"),
    ),
];

/// The action of [`SHORTCUTS`] entry `i`.
pub fn command(i: usize) -> Option<Box<dyn Action>> {
    Some(match i {
        0 => Box::new(NewSprite),
        1 => Box::new(OpenSprite),
        2 => Box::new(SaveSprite),
        3 => Box::new(SaveSpriteAs),
        4 => Box::new(CloseSprite),
        5 => Box::new(StudioUndo),
        6 => Box::new(StudioRedo),
        7 => Box::new(FitView),
        8 => Box::new(ActualView),
        9 => Box::new(ZoomInView),
        10 => Box::new(ZoomOutView),
        11 => Box::new(GridView),
        12 => Box::new(BackgroundView),
        13 => Box::new(TiledView),
        14 => Box::new(SplitView),
        15 => Box::new(SelectAll),
        16 => Box::new(Deselect),
        17 => Box::new(InvertSelection),
        18 => Box::new(CopyPixels),
        19 => Box::new(CopyMerged),
        20 => Box::new(CutPixels),
        21 => Box::new(PastePixels),
        22 => Box::new(PasteInPlace),
        23 => Box::new(PasteAsSprite),
        24 => Box::new(RulersView),
        25 => Box::new(SnapView),
        _ => return None,
    })
}

/// Binds every Studio shortcut.
pub fn bind(cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    let Ok(context) = KeyBindingContextPredicate::parse(CONTEXT) else {
        return;
    };
    let context: Rc<KeyBindingContextPredicate> = context.into();
    let bindings = SHORTCUTS.iter().enumerate().filter_map(|(i, (pc, m, _))| {
        let keys = if mac { m } else { pc };
        KeyBinding::load(
            keys,
            command(i)?,
            Some(context.clone()),
            false,
            None,
            &DummyKeyboardMapper,
        )
        .ok()
    });
    cx.bind_keys(bindings.collect::<Vec<_>>());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_has_an_action() {
        for (i, s) in SHORTCUTS.iter().enumerate() {
            assert!(command(i).is_some(), "{}", s.2);
        }
        assert!(command(SHORTCUTS.len()).is_none());
    }
}
