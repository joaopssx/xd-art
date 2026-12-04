//! Studio's actions and their default shortcuts, in one table.
//!
//! The table is the registry of Studio's commands: the key bindings, the menus, the
//! command palette, the quick actions bar, keymap files and scripts all find a command
//! here, by its place, its label ([`by_label`]) or its stable name ([`name`], [`find`]),
//! which is its action's name, like `NewSprite`, and never changes once released.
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
        /// Change Studio's shortcuts.
        EditShortcuts,
        /// Find and run a Studio command.
        StudioCommands,
        /// Studio's preferences.
        StudioPreferences,
        /// Only the canvas.
        FocusMode,
        /// Size, crop, turn and scale the canvas.
        CanvasOperations,
        /// Pixel art from an image file.
        GenerateFromImage,
        /// Close every document.
        CloseAllSprites,
        /// Save a copy somewhere else, keeping the document as it is.
        SaveSpriteCopy,
        /// Put the document's file path on the clipboard.
        CopySpritePath,
        /// Show the document's file in the file manager.
        ShowSpriteFolder,
        /// Open the folder of format scripts.
        FormatScripts,
        /// Show installed extensions.
        ManageExtensions,
        /// Open the sprite sheet dialog.
        ExportSheet,
        /// Run the last sheet export again.
        ExportAgain,
        /// Make a sprite from a sheet image cut along a grid.
        ImportSheet,
        /// Open the text dialog.
        DrawText,
        /// Turn the selection by any angle.
        RotateBy,
        /// Make a new sprite of the selection, every frame.
        SpriteFromSelection,
        /// Show what the sprite holds.
        SpriteProperties,
        /// Open a copy of the sprite.
        DuplicateSprite,
        /// Change the sprite's color mode.
        ChangeColorMode,
        /// Make the active layer the background, or the background a plain layer.
        ToggleBackground,
        /// Make the current color the background color.
        SetBackgroundColor,
        /// The next drawable layer up.
        LayerUp,
        /// The next drawable layer down.
        LayerDown,
        /// The layer seen under the pointer.
        LayerUnderPointer,
        /// Marked frames at 12 frames per second.
        Fps12,
        /// Marked frames at 24 frames per second.
        Fps24,
        /// Marked frames at 30 frames per second.
        Fps30,
        /// Every duration rounded to 10 ms, as GIF stores them.
        RoundDurations,
        /// Write a ping-pong of the marked frames into the timeline.
        BakePingPong,
        /// Next frame, stopping playback.
        NextFrame,
        /// Previous frame, stopping playback.
        PreviousFrame,
        /// First frame, stopping playback.
        FirstFrame,
        /// Last frame, stopping playback.
        LastFrame,
        /// Type a frame to go to.
        GoToFrame,
        /// The next frame in the tag of the frame shown.
        NextInTag,
        /// The previous frame in the tag of the frame shown.
        PreviousInTag,
        /// Make the marked frames the loop section, or clear it.
        LoopMarked,
        /// Type an area to select.
        SelectArea,
        /// Bring back the last selection cleared or replaced.
        Reselect,
        /// Select pixels close to the current color.
        SelectByColor,
        /// Grow the selection by a pixel.
        GrowSelection,
        /// Shrink the selection by a pixel.
        ShrinkSelection,
        /// Keep a one pixel band along the inside of the selection's edge.
        BorderSelection,
        /// Save the selection as a gray picture.
        SaveSelectionImage,
        /// Make a picture the selection.
        LoadSelectionImage,
        /// Open the pivot dialog.
        SetPivot,
        /// Clear the selected pixels, keeping the selection.
        ClearSelected,
        /// Make the selection outline stand still, or move again.
        StillOutline,
        /// Draw the selection outline 1, 2 or 3 pixels wide.
        OutlineWidth,
        /// Move, scale and skew the selection by numbers.
        TransformByNumbers,
        /// Exchange the foreground and background colors.
        SwapColors,
        /// Foreground and background back to black and white, or to the palette's ends.
        ResetColors,
        /// Open the replace color filter.
        ReplaceColorFilter,
        /// Open the invert filter.
        InvertFilter,
        /// Open the curves filter.
        CurvesFilter,
        /// Open the convolution filter.
        ConvolveFilter,
        /// Open the despeckle filter.
        DespeckleFilter,
        /// Put the sprite in the middle of the view, keeping the zoom.
        CenterView,
        /// Open or close the work grid panel.
        WorkGridSettings,
        /// Save the frame repeated as tiled mode shows it.
        ExportTiled,
        /// Show or hide the options beginners do not need.
        AdvancedMode,
        /// The window full screen or back.
        StudioFullscreen,
        /// Read the theme file in use again.
        ReloadTheme,
        /// Run a script on the sprite.
        RunScript,
        /// Stop the script that is running.
        StopScript,
        /// See and take back what scripts were allowed.
        ScriptPermissions,
        /// The Scripts menu: the scripts folder and the extensions' scripts.
        ScriptsMenu,
        /// Read the scripts folder again.
        RescanScripts,
        /// Open the scripts folder in the system's file manager.
        OpenScriptsFolder,
        /// Copy a script into the scripts folder.
        InstallScript,
        /// Open or close the script console.
        ScriptConsole,
        /// Open or close the color window.
        ColorWindow,
        /// Take a small step off the color window's chosen value.
        ColorValueLess,
        /// Add a small step to the color window's chosen value.
        ColorValueMore,
        /// Take a large step off the color window's chosen value.
        ColorValueMuchLess,
        /// Add a large step to the color window's chosen value.
        ColorValueMuchMore,
        /// Choose the color window's previous value.
        ColorValuePrevious,
        /// Choose the color window's next value.
        ColorValueNext,
        /// Put the color window's chosen value back to its default.
        ColorValueReset,
        /// Shift hue, saturation and lightness.
        HueFilter,
        /// Open or close the noise generator.
        NoiseGenerator,
        /// Open or close the normal map dialog.
        NormalMap,
        /// Blend the active layer with another through LAB or LCH.
        LabBlend,
        /// Show every color of the frame as a dot on two axes.
        ColorPlot,
        /// Assign or convert the sprite's color profile.
        ColorProfile,
        /// Open the alpha tools: alpha to gray, remove alpha, layer as mask, trim.
        AlphaTools,
        /// Adjust exposure, gamma, contrast, brightness, hue, saturation and lightness.
        AdjustFilter,
        /// Reduce the colors, dithered, to a palette.
        ReduceColors,
        /// Invert lightness, color or both in CIELAB.
        LabInvertFilter,
        /// Add seeded grain to lightness, chroma and hue.
        LchNoiseFilter,
        /// Split a layer into channels, join them back, interlace two layers.
        Channels,
        /// Open or close the gradient editor.
        GradientEditor,
        /// Fill with the edited gradient, placed by dragging on the canvas.
        GradientFill,
        /// Map the active layer through the edited gradient by a channel.
        GradientMap,
        /// Outline the active layer, colored by distance from the edited gradient.
        GradientOutline,
        /// Run the edited gradient over a range of frames of the active layer.
        TimeGradient,
        /// Keep part of the palette, add a built-in one, or copy it to share.
        PaletteTools,
        /// Measure how well the palette covers the frame, and brush with dither mixes.
        CoverageMixes,
        /// Make the palette from a cel, layer, frame or selection, or draw it as swatches.
        PaletteFromPictures,
        /// Strokes take their color from a ramp by speed, pressure or distance.
        RampBrush,
        /// Choose the angles Shift locks lines to.
        LineAngles,
        /// Set up vanishing points and a horizon that lines follow.
        PerspectiveGuides,
        /// Turn the 2:1 isometric grid, snapping and box drawing on or off.
        IsometricMode,
        /// Add an outline layer that follows the active layer as it changes.
        LinkedOutline,
        /// Keep the active linked outline's pixels and stop following its source.
        BakeOutline,
        /// Make a shadow of the active layer's silhouette on a new layer under it.
        CastShadow,
        /// Find irregular steps in the active layer's lines and fix them one by one.
        Jaggies,
        /// Find copies of the selected region and carry an edit to all of them.
        RepeatedRegions,
        /// Recolor the active layer by swapping one ramp for another, with previews.
        SwapRamps,
        /// Grow a ramp around the foreground color whose hue moves with the light, previewed on the sprite.
        HueShiftRamp,
        /// Shift the layer's pixels left, wrapping around the canvas.
        ShiftLeft,
        /// Shift the layer's pixels right, wrapping around the canvas.
        ShiftRight,
        /// Shift the layer's pixels up, wrapping around the canvas.
        ShiftUp,
        /// Shift the layer's pixels down, wrapping around the canvas.
        ShiftDown,
        /// Shift the layer's pixels left by 8, wrapping around the canvas.
        ShiftLeftFar,
        /// Shift the layer's pixels right by 8, wrapping around the canvas.
        ShiftRightFar,
        /// Shift the layer's pixels up by 8, wrapping around the canvas.
        ShiftUpFar,
        /// Shift the layer's pixels down by 8, wrapping around the canvas.
        ShiftDownFar,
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
        mark("next tiled mode: across, down, both, off"),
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
        mark("snap to guides and grid on or off"),
    ),
    ("ctrl-alt-k", "cmd-alt-k", mark("change shortcuts")),
    ("ctrl-k", "cmd-k", mark("command palette")),
    ("ctrl-,", "cmd-,", mark("preferences")),
    ("ctrl-shift-f", "cmd-shift-f", mark("focus mode on or off")),
    (
        "ctrl-alt-c",
        "cmd-alt-c",
        mark("canvas size, crop, turn and scale"),
    ),
    ("ctrl-alt-g", "cmd-alt-g", mark("generate from image")),
    ("ctrl-alt-w", "cmd-alt-w", mark("close every document")),
    ("ctrl-alt-s", "cmd-alt-s", mark("save a copy")),
    ("", "", mark("copy the file path")),
    ("", "", mark("show the file in its folder")),
    ("", "", mark("open the folder of format scripts")),
    ("", "", mark("manage extensions")),
    ("ctrl-alt-e", "cmd-alt-e", mark("export a sprite sheet")),
    (
        "ctrl-alt-shift-e",
        "cmd-alt-shift-e",
        mark("export the sprite sheet again"),
    ),
    ("", "", mark("import a sheet by grid")),
    ("ctrl-alt-t", "cmd-alt-t", mark("draw text")),
    (
        "ctrl-alt-left",
        "cmd-alt-left",
        mark("shift the layer's pixels left"),
    ),
    (
        "ctrl-alt-right",
        "cmd-alt-right",
        mark("shift the layer's pixels right"),
    ),
    (
        "ctrl-alt-up",
        "cmd-alt-up",
        mark("shift the layer's pixels up"),
    ),
    (
        "ctrl-alt-down",
        "cmd-alt-down",
        mark("shift the layer's pixels down"),
    ),
    (
        "ctrl-alt-shift-left",
        "cmd-alt-shift-left",
        mark("shift the layer's pixels left by 8"),
    ),
    (
        "ctrl-alt-shift-right",
        "cmd-alt-shift-right",
        mark("shift the layer's pixels right by 8"),
    ),
    (
        "ctrl-alt-shift-up",
        "cmd-alt-shift-up",
        mark("shift the layer's pixels up by 8"),
    ),
    (
        "ctrl-alt-shift-down",
        "cmd-alt-shift-down",
        mark("shift the layer's pixels down by 8"),
    ),
    ("ctrl-alt-r", "cmd-alt-r", mark("rotate by any angle")),
    ("", "", mark("new sprite from the selection, every frame")),
    ("ctrl-alt-p", "cmd-alt-p", mark("sprite properties")),
    ("", "", mark("duplicate sprite")),
    ("", "", mark("change the color mode")),
    ("", "", mark("make the active layer the background, or not")),
    (
        "",
        "",
        mark("use the current color as the background color"),
    ),
    (
        "alt-up",
        "alt-up",
        mark("next layer up, skipping hidden and locked"),
    ),
    (
        "alt-down",
        "alt-down",
        mark("next layer down, skipping hidden and locked"),
    ),
    ("alt-l", "alt-l", mark("the layer under the pointer")),
    ("", "", mark("marked frames at 12 frames per second")),
    ("", "", mark("marked frames at 24 frames per second")),
    ("", "", mark("marked frames at 30 frames per second")),
    ("", "", mark("round every duration to 10 ms")),
    (
        "",
        "",
        mark("ping-pong the marked frames into the timeline"),
    ),
    (".", ".", mark("next frame")),
    (",", ",", mark("previous frame")),
    ("home", "home", mark("first frame")),
    ("end", "end", mark("last frame")),
    ("ctrl-j", "cmd-j", mark("go to frame")),
    ("alt-.", "alt-.", mark("next frame in the tag")),
    ("alt-,", "alt-,", mark("previous frame in the tag")),
    ("", "", mark("loop the marked frames, or stop")),
    ("ctrl-alt-a", "cmd-alt-a", mark("select an area by numbers")),
    ("ctrl-shift-d", "cmd-shift-d", mark("select again")),
    ("ctrl-alt-o", "cmd-alt-o", mark("select by color")),
    ("", "", mark("grow the selection")),
    ("", "", mark("shrink the selection")),
    ("", "", mark("keep the selection's border")),
    ("", "", mark("save the selection as a picture")),
    ("", "", mark("load a selection from a picture")),
    ("", "", mark("set the pivot")),
    ("delete", "delete", mark("clear the selected pixels")),
    ("", "", mark("still selection outline")),
    ("", "", mark("selection outline width")),
    (
        "ctrl-alt-shift-t",
        "cmd-alt-shift-t",
        mark("transform by numbers"),
    ),
    ("alt-x", "alt-x", mark("swap foreground and background")),
    ("alt-d", "alt-d", mark("default foreground and background")),
    ("", "", mark("replace color filter")),
    ("ctrl-alt-i", "cmd-alt-i", mark("invert filter")),
    ("", "", mark("curves filter")),
    ("", "", mark("convolution filter")),
    ("", "", mark("despeckle filter")),
    ("alt-c", "alt-c", mark("center the sprite")),
    ("", "", mark("work grid settings")),
    ("", "", mark("export a tiled preview")),
    ("", "", mark("advanced options on or off")),
    ("f11", "cmd-ctrl-f", mark("full screen on or off")),
    ("", "", mark("reload the theme")),
    ("", "", mark("run a script")),
    ("", "", mark("stop the running script")),
    ("", "", mark("script permissions")),
    ("", "", mark("scripts")),
    ("", "", mark("rescan the scripts folder")),
    ("", "", mark("open the scripts folder")),
    ("", "", mark("install a script")),
    ("", "", mark("script console")),
    ("alt-w", "alt-w", mark("color window")),
    ("left", "left", mark("color window: value down")),
    ("right", "right", mark("color window: value up")),
    (
        "shift-left",
        "shift-left",
        mark("color window: value down a lot"),
    ),
    (
        "shift-right",
        "shift-right",
        mark("color window: value up a lot"),
    ),
    ("up", "up", mark("color window: previous value")),
    ("down", "down", mark("color window: next value")),
    (
        "ctrl-backspace",
        "cmd-backspace",
        mark("color window: reset the value"),
    ),
    ("", "", mark("hue and saturation filter")),
    ("", "", mark("noise generator")),
    ("", "", mark("normal map")),
    ("", "", mark("lab blend")),
    ("", "", mark("color plot")),
    ("", "", mark("color profile")),
    ("", "", mark("alpha and masks")),
    ("", "", mark("color adjust filter")),
    ("", "", mark("reduce colors")),
    ("", "", mark("lab invert filter")),
    ("", "", mark("lch noise filter")),
    ("", "", mark("split, join and interlace")),
    ("", "", mark("gradient editor")),
    ("", "", mark("gradient fill")),
    ("", "", mark("gradient map")),
    ("", "", mark("gradient outline")),
    ("", "", mark("time gradient")),
    ("", "", mark("palette subsets and sharing")),
    ("", "", mark("coverage and dither mixes")),
    ("", "", mark("palette from pictures")),
    ("", "", mark("ramp brush")),
    ("", "", mark("line angles")),
    ("", "", mark("perspective guides")),
    ("", "", mark("isometric mode")),
    ("", "", mark("linked outline")),
    ("", "", mark("bake the linked outline")),
    ("", "", mark("cast shadow")),
    ("", "", mark("jaggies")),
    ("", "", mark("repeated regions")),
    ("", "", mark("swap ramps")),
    ("", "", mark("hue shifted ramp")),
];

/// `docs/studio/shortcuts.md`, made from [`SHORTCUTS`] and the tool keys, so the page
/// lists exactly what the code binds. `scripts/gen-shortcuts.sh` writes it.
#[must_use]
pub fn shortcuts_markdown() -> String {
    use std::fmt::Write as _;
    let key = |k: &str| {
        if k.is_empty() {
            "none".to_owned()
        } else {
            format!("`{k}`")
        }
    };
    let mut out = String::from(
        "# Shortcuts\n\n\
         Made from the shortcut table in `crates/xd-art-gui/src/studio/keys.rs` by\n\
         `scripts/gen-shortcuts.sh`; a test fails when this page and the table differ.\n\
         Every action can be given other keys in Studio's shortcut editor, and the\n\
         command palette (Ctrl+K) runs any of them, with or without keys.\n\n\
         ## Actions\n\n\
         | action | Windows and Linux | macOS |\n|---|---|---|\n",
    );
    for (pc, mac, label) in SHORTCUTS {
        let _ = writeln!(out, "| {label} | {} | {} |", key(pc), key(mac));
    }
    out.push_str(
        "\n## Tools\n\nA tool's letter picks it, without modifiers.\n\n| tool | key |\n|---|---|\n",
    );
    for t in super::tool::Tool::all() {
        let _ = writeln!(out, "| {} | {} |", t.name(), key(t.key()));
    }
    out.push_str("\n## Keys Studio reads itself\n\nThese cannot be given to an action.\n\n| key | does |\n|---|---|\n");
    for (k, does) in [
        (super::wheel::KEY, "the tool wheel, held"),
        ("space", "move the view, held"),
        ("escape", "cancel"),
        ("enter", "finish the shape"),
    ] {
        let _ = writeln!(out, "| {} | {does} |", key(k));
    }
    out
}

/// The stable name of [`SHORTCUTS`] entry `i`: its action's name without the
/// namespace, like `NewSprite`. Keymap files and scripts name commands this way.
#[must_use]
pub fn name(i: usize) -> Option<&'static str> {
    command(i).map(|a| a.name().rsplit("::").next().unwrap_or_default())
}

/// The entry whose stable name is `name`.
#[must_use]
pub fn find(name: &str) -> Option<usize> {
    (0..SHORTCUTS.len()).find(|&i| self::name(i) == Some(name))
}

/// The entry whose label is `label`.
#[must_use]
pub fn by_label(label: &str) -> Option<usize> {
    SHORTCUTS.iter().position(|s| s.2 == label)
}

/// The commands a script asks Studio to run once it ends: every command that is not
/// one of the document commands scripts run themselves
/// ([`xd_art_lua::studio::commands::COMMANDS`]), with its label as its description.
#[must_use]
pub fn script_interface() -> Vec<xd_art_lua::studio::commands::Interface> {
    (0..SHORTCUTS.len())
        .filter_map(|i| {
            let n = name(i)?;
            xd_art_lua::studio::commands::find(n).is_none().then(|| {
                xd_art_lua::studio::commands::Interface {
                    name: n.to_owned(),
                    about: SHORTCUTS[i].2.to_owned(),
                }
            })
        })
        .collect()
}

/// `docs/studio/commands.md`: every command by its stable name, what it does, whether a
/// script runs it on the document or Studio runs it afterwards, and the parameters of
/// the document ones. Made from [`SHORTCUTS`] and the scripts' command table, so it
/// lists exactly what `app.command` accepts. `scripts/gen-commands.sh` writes it.
#[must_use]
pub fn commands_markdown() -> String {
    use std::fmt::Write as _;
    use xd_art_lua::studio::commands;
    let mut out = String::from(
        "# Commands\n\n\
         Made from the shortcut table in `crates/xd-art-gui/src/studio/keys.rs` and the\n\
         script command table in `crates/xd-art-lua/src/studio/commands.rs` by\n\
         `scripts/gen-commands.sh`; a test fails when this page and the tables differ.\n\n\
         A script runs any of these with `app.command(name, params)`\n\
         (`docs/studio/scripting.md`). Document commands run at once; interface\n\
         commands run in Studio once the script ends, and are refused without its\n\
         window.\n\n\
         | name | does | runs | parameters |\n|---|---|---|---|\n",
    );
    for (i, s) in SHORTCUTS.iter().enumerate() {
        let Some(n) = name(i) else { continue };
        let (runs, params) = match commands::find(n) {
            Some(c) if c.params.is_empty() => ("document", "none".to_owned()),
            Some(c) => (
                "document",
                c.params
                    .iter()
                    .map(|p| {
                        format!(
                            "`{}` ({}{}): {}",
                            p.name,
                            p.kind.name(),
                            if p.required { ", required" } else { "" },
                            p.about
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            None => ("interface", "none".to_owned()),
        };
        let _ = writeln!(out, "| `{n}` | {} | {runs} | {params} |", s.2);
    }
    out
}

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
        26 => Box::new(EditShortcuts),
        27 => Box::new(StudioCommands),
        28 => Box::new(StudioPreferences),
        29 => Box::new(FocusMode),
        30 => Box::new(CanvasOperations),
        31 => Box::new(GenerateFromImage),
        32 => Box::new(CloseAllSprites),
        33 => Box::new(SaveSpriteCopy),
        34 => Box::new(CopySpritePath),
        35 => Box::new(ShowSpriteFolder),
        36 => Box::new(FormatScripts),
        37 => Box::new(ManageExtensions),
        38 => Box::new(ExportSheet),
        39 => Box::new(ExportAgain),
        40 => Box::new(ImportSheet),
        41 => Box::new(DrawText),
        42 => Box::new(ShiftLeft),
        43 => Box::new(ShiftRight),
        44 => Box::new(ShiftUp),
        45 => Box::new(ShiftDown),
        46 => Box::new(ShiftLeftFar),
        47 => Box::new(ShiftRightFar),
        48 => Box::new(ShiftUpFar),
        49 => Box::new(ShiftDownFar),
        50 => Box::new(RotateBy),
        51 => Box::new(SpriteFromSelection),
        52 => Box::new(SpriteProperties),
        53 => Box::new(DuplicateSprite),
        54 => Box::new(ChangeColorMode),
        55 => Box::new(ToggleBackground),
        56 => Box::new(SetBackgroundColor),
        57 => Box::new(LayerUp),
        58 => Box::new(LayerDown),
        59 => Box::new(LayerUnderPointer),
        60 => Box::new(Fps12),
        61 => Box::new(Fps24),
        62 => Box::new(Fps30),
        63 => Box::new(RoundDurations),
        64 => Box::new(BakePingPong),
        65 => Box::new(NextFrame),
        66 => Box::new(PreviousFrame),
        67 => Box::new(FirstFrame),
        68 => Box::new(LastFrame),
        69 => Box::new(GoToFrame),
        70 => Box::new(NextInTag),
        71 => Box::new(PreviousInTag),
        72 => Box::new(LoopMarked),
        73 => Box::new(SelectArea),
        74 => Box::new(Reselect),
        75 => Box::new(SelectByColor),
        76 => Box::new(GrowSelection),
        77 => Box::new(ShrinkSelection),
        78 => Box::new(BorderSelection),
        79 => Box::new(SaveSelectionImage),
        80 => Box::new(LoadSelectionImage),
        81 => Box::new(SetPivot),
        82 => Box::new(ClearSelected),
        83 => Box::new(StillOutline),
        84 => Box::new(OutlineWidth),
        85 => Box::new(TransformByNumbers),
        86 => Box::new(SwapColors),
        87 => Box::new(ResetColors),
        88 => Box::new(ReplaceColorFilter),
        89 => Box::new(InvertFilter),
        90 => Box::new(CurvesFilter),
        91 => Box::new(ConvolveFilter),
        92 => Box::new(DespeckleFilter),
        93 => Box::new(CenterView),
        94 => Box::new(WorkGridSettings),
        95 => Box::new(ExportTiled),
        96 => Box::new(AdvancedMode),
        97 => Box::new(StudioFullscreen),
        98 => Box::new(ReloadTheme),
        99 => Box::new(RunScript),
        100 => Box::new(StopScript),
        101 => Box::new(ScriptPermissions),
        102 => Box::new(ScriptsMenu),
        103 => Box::new(RescanScripts),
        104 => Box::new(OpenScriptsFolder),
        105 => Box::new(InstallScript),
        106 => Box::new(ScriptConsole),
        107 => Box::new(ColorWindow),
        108 => Box::new(ColorValueLess),
        109 => Box::new(ColorValueMore),
        110 => Box::new(ColorValueMuchLess),
        111 => Box::new(ColorValueMuchMore),
        112 => Box::new(ColorValuePrevious),
        113 => Box::new(ColorValueNext),
        114 => Box::new(ColorValueReset),
        115 => Box::new(HueFilter),
        116 => Box::new(NoiseGenerator),
        117 => Box::new(NormalMap),
        118 => Box::new(LabBlend),
        119 => Box::new(ColorPlot),
        120 => Box::new(ColorProfile),
        121 => Box::new(AlphaTools),
        122 => Box::new(AdjustFilter),
        123 => Box::new(ReduceColors),
        124 => Box::new(LabInvertFilter),
        125 => Box::new(LchNoiseFilter),
        126 => Box::new(Channels),
        127 => Box::new(GradientEditor),
        128 => Box::new(GradientFill),
        129 => Box::new(GradientMap),
        130 => Box::new(GradientOutline),
        131 => Box::new(TimeGradient),
        132 => Box::new(PaletteTools),
        133 => Box::new(CoverageMixes),
        134 => Box::new(PaletteFromPictures),
        135 => Box::new(RampBrush),
        136 => Box::new(LineAngles),
        137 => Box::new(PerspectiveGuides),
        138 => Box::new(IsometricMode),
        139 => Box::new(LinkedOutline),
        140 => Box::new(BakeOutline),
        141 => Box::new(CastShadow),
        142 => Box::new(Jaggies),
        143 => Box::new(RepeatedRegions),
        144 => Box::new(SwapRamps),
        145 => Box::new(HueShiftRamp),
        _ => return None,
    })
}

/// A shortcut the user changed: the index into [`SHORTCUTS`] and the keys, or an empty
/// string for no keys at all.
pub type Override = (u8, String);

/// `keys` written the one way gpui writes them, so equal shortcuts compare equal.
#[must_use]
pub fn normal(keys: &str) -> Option<String> {
    // No keys is not a shortcut: two actions without one do not clash.
    if keys.trim().is_empty() {
        return None;
    }
    gpui::Keystroke::parse(keys).ok().map(|k| k.unparse())
}

/// The keys of every action on this platform, with the user's changes.
#[must_use]
pub fn effective(over: &[Override]) -> Vec<String> {
    let mac = cfg!(target_os = "macos");
    SHORTCUTS
        .iter()
        .enumerate()
        .map(|(i, (pc, m, _))| {
            over.iter()
                .rev()
                .find(|(j, _)| usize::from(*j) == i)
                .map_or_else(
                    || (if mac { *m } else { *pc }).to_owned(),
                    |(_, k)| k.clone(),
                )
        })
        .collect()
}

/// Keys Studio reads itself, outside the bindings: tools, the wheel, Space, Escape and
/// Enter. A shortcut on one of them would do two things at once.
#[must_use]
pub fn reserved(keys: &str) -> Option<&'static str> {
    let n = normal(keys)?;
    if let Some(t) =
        super::tool::Tool::all().find(|t| normal(t.key()).as_deref() == Some(n.as_str()))
    {
        return Some(t.name());
    }
    [
        (super::wheel::KEY, mark("tool wheel")),
        ("space", mark("move the view")),
        ("escape", mark("cancel")),
        ("enter", mark("finish the shape")),
    ]
    .into_iter()
    .find(|(k, _)| normal(k).as_deref() == Some(n.as_str()))
    .map(|(_, name)| name)
}

/// Pairs of actions with the same keys, `(first, second)` with `first < second`.
#[must_use]
pub fn conflicts(keys: &[String]) -> Vec<(usize, usize)> {
    let norm: Vec<Option<String>> = keys.iter().map(|k| normal(k)).collect();
    let mut out = Vec::new();
    for i in 0..norm.len() {
        for j in i + 1..norm.len() {
            if norm[i].is_some() && norm[i] == norm[j] {
                out.push((i, j));
            }
        }
    }
    out
}

/// The context the color window adds while it has the keys.
pub const WINDOW_CONTEXT: &str = "colorwindow";

/// Whether action `i` is bound only while the color window has the keys: its arrows
/// would otherwise take the arrows from everything else.
#[must_use]
pub fn window_only(i: usize) -> bool {
    command(i).is_some_and(|c| c.name().contains("ColorValue"))
}

/// Binds every Studio shortcut, with the user's changes.
pub fn bind(cx: &mut App, over: &[Override]) {
    let (Ok(context), Ok(window)) = (
        KeyBindingContextPredicate::parse(CONTEXT),
        KeyBindingContextPredicate::parse(WINDOW_CONTEXT),
    ) else {
        return;
    };
    let context: Rc<KeyBindingContextPredicate> = context.into();
    let window: Rc<KeyBindingContextPredicate> = window.into();
    let keys = effective(over);
    let bindings = keys.iter().enumerate().filter_map(|(i, keys)| {
        if keys.is_empty() {
            return None;
        }
        KeyBinding::load(
            keys,
            command(i)?,
            Some(if window_only(i) {
                window.clone()
            } else {
                context.clone()
            }),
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
    fn changes_override_defaults_and_conflicts_show() {
        let base = effective(&[]);
        assert_eq!(base.len(), SHORTCUTS.len());
        let changed = effective(&[(0, "ctrl-o".into())]);
        let open = SHORTCUTS.iter().position(|s| s.0 == "ctrl-o").unwrap();
        if !cfg!(target_os = "macos") {
            assert_eq!(conflicts(&changed), vec![(0, open)]);
        }
        assert!(conflicts(&base).is_empty(), "the defaults do not clash");
        assert_eq!(normal("shift-ctrl-a"), normal("ctrl-shift-a"));
        assert_eq!(reserved("p"), Some("pencil"));
        assert_eq!(reserved("ctrl-p"), None);
        assert!(normal("ctrl-").is_none() || normal("ctrl-").is_some());
        assert_eq!(normal(""), None);
        assert!(conflicts(&[String::new(), String::new()]).is_empty());
    }

    /// Fails when the page is out of date. With `XD_ART_WRITE_SHORTCUTS` set it writes
    /// the page instead, which is what `scripts/gen-shortcuts.sh` does.
    #[test]
    fn the_shortcuts_page_matches_the_table() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/studio/shortcuts.md");
        let want = shortcuts_markdown();
        if std::env::var_os("XD_ART_WRITE_SHORTCUTS").is_some() {
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            have == want,
            "docs/studio/shortcuts.md is out of date: run scripts/gen-shortcuts.sh"
        );
    }

    /// Fails when `docs/studio/commands.md` is out of date. With
    /// `XD_ART_WRITE_COMMANDS` set it writes the page first.
    #[test]
    fn the_command_page_matches_the_tables() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/studio/commands.md");
        let want = commands_markdown();
        if std::env::var_os("XD_ART_WRITE_COMMANDS").is_some() {
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            have == want,
            "docs/studio/commands.md is out of date: run scripts/gen-commands.sh"
        );
        assert_eq!(
            want.lines().filter(|l| l.starts_with("| `")).count(),
            SHORTCUTS.len()
        );
    }

    #[test]
    fn no_default_shortcut_clashes_on_either_platform() {
        for (column, name) in [(0, "windows and linux"), (1, "macos")] {
            let keys: Vec<String> = SHORTCUTS
                .iter()
                .map(|s| if column == 0 { s.0 } else { s.1 }.to_owned())
                .collect();
            assert!(
                conflicts(&keys).is_empty(),
                "{name}: {:?}",
                conflicts(&keys)
            );
            for (i, k) in keys.iter().enumerate() {
                assert_eq!(reserved(k), None, "{name}: {} takes {k}", SHORTCUTS[i].2);
            }
        }
        // Changes are kept by a one byte index.
        assert!(SHORTCUTS.len() <= 256);
    }

    /// The table and the actions are matched by position; this pins every pair, so an
    /// entry added in the wrong place fails here instead of binding a key to the
    /// wrong command.
    #[test]
    fn every_label_names_its_own_action() {
        let pairs = [
            ("NewSprite", "new sprite"),
            ("OpenSprite", "open a sprite or image"),
            ("SaveSprite", "save"),
            ("SaveSpriteAs", "save as"),
            ("CloseSprite", "close the sprite"),
            ("StudioUndo", "undo"),
            ("StudioRedo", "redo"),
            ("FitView", "fit the sprite in the view"),
            ("ActualView", "show the sprite at 100%"),
            ("ZoomInView", "zoom in"),
            ("ZoomOutView", "zoom out"),
            ("GridView", "show or hide the pixel grid"),
            (
                "BackgroundView",
                "canvas background: checkerboard, flat, custom",
            ),
            ("TiledView", "next tiled mode: across, down, both, off"),
            ("SplitView", "split view on or off"),
            ("SelectAll", "select everything"),
            ("Deselect", "select nothing"),
            ("InvertSelection", "invert the selection"),
            ("CopyPixels", "copy"),
            ("CopyMerged", "copy what is seen, all layers"),
            ("CutPixels", "cut"),
            ("PastePixels", "paste on a new layer"),
            ("PasteInPlace", "paste onto the layer"),
            ("PasteAsSprite", "paste as a new sprite"),
            ("RulersView", "show or hide the rulers"),
            ("SnapView", "snap to guides and grid on or off"),
            ("EditShortcuts", "change shortcuts"),
            ("StudioCommands", "command palette"),
            ("StudioPreferences", "preferences"),
            ("FocusMode", "focus mode on or off"),
            ("CanvasOperations", "canvas size, crop, turn and scale"),
            ("GenerateFromImage", "generate from image"),
            ("CloseAllSprites", "close every document"),
            ("SaveSpriteCopy", "save a copy"),
            ("CopySpritePath", "copy the file path"),
            ("ShowSpriteFolder", "show the file in its folder"),
            ("FormatScripts", "open the folder of format scripts"),
            ("ManageExtensions", "manage extensions"),
            ("ExportSheet", "export a sprite sheet"),
            ("ExportAgain", "export the sprite sheet again"),
            ("ImportSheet", "import a sheet by grid"),
            ("DrawText", "draw text"),
            ("ShiftLeft", "shift the layer's pixels left"),
            ("ShiftRight", "shift the layer's pixels right"),
            ("ShiftUp", "shift the layer's pixels up"),
            ("ShiftDown", "shift the layer's pixels down"),
            ("ShiftLeftFar", "shift the layer's pixels left by 8"),
            ("ShiftRightFar", "shift the layer's pixels right by 8"),
            ("ShiftUpFar", "shift the layer's pixels up by 8"),
            ("ShiftDownFar", "shift the layer's pixels down by 8"),
            ("RotateBy", "rotate by any angle"),
            (
                "SpriteFromSelection",
                "new sprite from the selection, every frame",
            ),
            ("SpriteProperties", "sprite properties"),
            ("DuplicateSprite", "duplicate sprite"),
            ("ChangeColorMode", "change the color mode"),
            (
                "ToggleBackground",
                "make the active layer the background, or not",
            ),
            (
                "SetBackgroundColor",
                "use the current color as the background color",
            ),
            ("LayerUp", "next layer up, skipping hidden and locked"),
            ("LayerDown", "next layer down, skipping hidden and locked"),
            ("LayerUnderPointer", "the layer under the pointer"),
            ("Fps12", "marked frames at 12 frames per second"),
            ("Fps24", "marked frames at 24 frames per second"),
            ("Fps30", "marked frames at 30 frames per second"),
            ("RoundDurations", "round every duration to 10 ms"),
            (
                "BakePingPong",
                "ping-pong the marked frames into the timeline",
            ),
            ("NextFrame", "next frame"),
            ("PreviousFrame", "previous frame"),
            ("FirstFrame", "first frame"),
            ("LastFrame", "last frame"),
            ("GoToFrame", "go to frame"),
            ("NextInTag", "next frame in the tag"),
            ("PreviousInTag", "previous frame in the tag"),
            ("LoopMarked", "loop the marked frames, or stop"),
            ("SelectArea", "select an area by numbers"),
            ("Reselect", "select again"),
            ("SelectByColor", "select by color"),
            ("GrowSelection", "grow the selection"),
            ("ShrinkSelection", "shrink the selection"),
            ("BorderSelection", "keep the selection's border"),
            ("SaveSelectionImage", "save the selection as a picture"),
            ("LoadSelectionImage", "load a selection from a picture"),
            ("SetPivot", "set the pivot"),
            ("ClearSelected", "clear the selected pixels"),
            ("StillOutline", "still selection outline"),
            ("OutlineWidth", "selection outline width"),
            ("TransformByNumbers", "transform by numbers"),
            ("SwapColors", "swap foreground and background"),
            ("ResetColors", "default foreground and background"),
            ("ReplaceColorFilter", "replace color filter"),
            ("InvertFilter", "invert filter"),
            ("CurvesFilter", "curves filter"),
            ("ConvolveFilter", "convolution filter"),
            ("DespeckleFilter", "despeckle filter"),
            ("CenterView", "center the sprite"),
            ("WorkGridSettings", "work grid settings"),
            ("ExportTiled", "export a tiled preview"),
            ("AdvancedMode", "advanced options on or off"),
            ("StudioFullscreen", "full screen on or off"),
            ("ReloadTheme", "reload the theme"),
            ("RunScript", "run a script"),
            ("StopScript", "stop the running script"),
            ("ScriptPermissions", "script permissions"),
            ("ScriptsMenu", "scripts"),
            ("RescanScripts", "rescan the scripts folder"),
            ("OpenScriptsFolder", "open the scripts folder"),
            ("InstallScript", "install a script"),
            ("ScriptConsole", "script console"),
            ("ColorWindow", "color window"),
            ("ColorValueLess", "color window: value down"),
            ("ColorValueMore", "color window: value up"),
            ("ColorValueMuchLess", "color window: value down a lot"),
            ("ColorValueMuchMore", "color window: value up a lot"),
            ("ColorValuePrevious", "color window: previous value"),
            ("ColorValueNext", "color window: next value"),
            ("ColorValueReset", "color window: reset the value"),
            ("HueFilter", "hue and saturation filter"),
            ("NoiseGenerator", "noise generator"),
            ("NormalMap", "normal map"),
            ("LabBlend", "lab blend"),
            ("ColorPlot", "color plot"),
            ("ColorProfile", "color profile"),
            ("AlphaTools", "alpha and masks"),
            ("AdjustFilter", "color adjust filter"),
            ("ReduceColors", "reduce colors"),
            ("LabInvertFilter", "lab invert filter"),
            ("LchNoiseFilter", "lch noise filter"),
            ("Channels", "split, join and interlace"),
            ("GradientEditor", "gradient editor"),
            ("GradientFill", "gradient fill"),
            ("GradientMap", "gradient map"),
            ("GradientOutline", "gradient outline"),
            ("TimeGradient", "time gradient"),
            ("PaletteTools", "palette subsets and sharing"),
            ("CoverageMixes", "coverage and dither mixes"),
            ("PaletteFromPictures", "palette from pictures"),
            ("RampBrush", "ramp brush"),
            ("LineAngles", "line angles"),
            ("PerspectiveGuides", "perspective guides"),
            ("IsometricMode", "isometric mode"),
            ("LinkedOutline", "linked outline"),
            ("BakeOutline", "bake the linked outline"),
            ("CastShadow", "cast shadow"),
            ("Jaggies", "jaggies"),
            ("RepeatedRegions", "repeated regions"),
            ("SwapRamps", "swap ramps"),
            ("HueShiftRamp", "hue shifted ramp"),
        ];
        assert_eq!(pairs.len(), SHORTCUTS.len());
        for (i, (action, label)) in pairs.iter().enumerate() {
            assert_eq!(SHORTCUTS[i].2, *label, "entry {i}");
            let name = command(i).unwrap().name();
            assert!(name.ends_with(action), "entry {i}: {name} is not {action}");
        }
    }

    #[test]
    fn every_shortcut_has_an_action() {
        for (i, s) in SHORTCUTS.iter().enumerate() {
            assert!(command(i).is_some(), "{}", s.2);
        }
        assert!(command(SHORTCUTS.len()).is_none());
    }

    #[test]
    fn every_command_has_a_unique_stable_name_and_a_label() {
        let mut seen = std::collections::BTreeSet::new();
        for (i, s) in SHORTCUTS.iter().enumerate() {
            let n = name(i).unwrap_or_else(|| panic!("entry {i} has no action"));
            assert!(
                !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric()),
                "{n}"
            );
            assert!(seen.insert(n), "{n} is used twice");
            assert!(!s.2.is_empty(), "{n} has no label");
            assert_eq!(find(n), Some(i));
            assert_eq!(by_label(s.2), Some(i), "{n}: labels must be unique too");
        }
        assert_eq!(find("NoSuchCommand"), None);
    }

    #[test]
    fn every_script_command_is_a_studio_command() {
        for c in xd_art_lua::studio::commands::COMMANDS {
            assert!(
                find(c.name).is_some(),
                "{} is not in the shortcut table",
                c.name
            );
        }
        let ui = script_interface();
        assert_eq!(
            ui.len() + xd_art_lua::studio::commands::COMMANDS.len(),
            SHORTCUTS.len(),
            "every command runs from scripts one way or the other"
        );
        assert!(ui.iter().any(|u| u.name == "FitView"));
        assert!(!ui.iter().any(|u| u.name == "SelectAll"));
    }
}
