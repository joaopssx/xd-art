# Commands

Made from the shortcut table in `crates/xd-art-gui/src/studio/keys.rs` and the
script command table in `crates/xd-art-lua/src/studio/commands.rs` by
`scripts/gen-commands.sh`; a test fails when this page and the tables differ.

A script runs any of these with `app.command(name, params)`
(`docs/studio/scripting.md`). Document commands run at once; interface
commands run in Studio once the script ends, and are refused without its
window.

| name | does | runs | parameters |
|---|---|---|---|
| `NewSprite` | new sprite | document | `width` (number, required): width in pixels; `height` (number, required): height in pixels; `mode` (text): rgba, indexed or gray; rgba by default |
| `OpenSprite` | open a sprite or image | document | `path` (text, required): the file |
| `SaveSprite` | save | document | none |
| `SaveSpriteAs` | save as | document | `path` (text, required): the file; its extension picks the format |
| `CloseSprite` | close the sprite | interface | none |
| `StudioUndo` | undo | interface | none |
| `StudioRedo` | redo | interface | none |
| `FitView` | fit the sprite in the view | interface | none |
| `ActualView` | show the sprite at 100% | interface | none |
| `ZoomInView` | zoom in | interface | none |
| `ZoomOutView` | zoom out | interface | none |
| `GridView` | show or hide the pixel grid | interface | none |
| `BackgroundView` | canvas background: checkerboard, flat, custom | interface | none |
| `TiledView` | next tiled mode: across, down, both, off | interface | none |
| `SplitView` | split view on or off | interface | none |
| `SelectAll` | select everything | document | none |
| `Deselect` | select nothing | document | none |
| `InvertSelection` | invert the selection | document | none |
| `CopyPixels` | copy | interface | none |
| `CopyMerged` | copy what is seen, all layers | interface | none |
| `CutPixels` | cut | interface | none |
| `PastePixels` | paste on a new layer | interface | none |
| `PasteInPlace` | paste onto the layer | interface | none |
| `PasteAsSprite` | paste as a new sprite | interface | none |
| `RulersView` | show or hide the rulers | interface | none |
| `SnapView` | snap to guides and grid on or off | interface | none |
| `EditShortcuts` | change shortcuts | interface | none |
| `StudioCommands` | command palette | interface | none |
| `StudioPreferences` | preferences | interface | none |
| `FocusMode` | focus mode on or off | interface | none |
| `CanvasOperations` | canvas size, crop, turn and scale | interface | none |
| `GenerateFromImage` | generate from image | interface | none |
| `CloseAllSprites` | close every document | interface | none |
| `SaveSpriteCopy` | save a copy | document | `path` (text, required): the file; its extension picks the format; `scale` (number): whole number scale, 1 to 16 |
| `CopySpritePath` | copy the file path | interface | none |
| `ShowSpriteFolder` | show the file in its folder | interface | none |
| `FormatScripts` | open the folder of format scripts | interface | none |
| `ManageExtensions` | manage extensions | interface | none |
| `ExportSheet` | export a sprite sheet | interface | none |
| `ExportAgain` | export the sprite sheet again | interface | none |
| `ImportSheet` | import a sheet by grid | interface | none |
| `DrawText` | draw text | interface | none |
| `ShiftLeft` | shift the layer's pixels left | interface | none |
| `ShiftRight` | shift the layer's pixels right | interface | none |
| `ShiftUp` | shift the layer's pixels up | interface | none |
| `ShiftDown` | shift the layer's pixels down | interface | none |
| `ShiftLeftFar` | shift the layer's pixels left by 8 | interface | none |
| `ShiftRightFar` | shift the layer's pixels right by 8 | interface | none |
| `ShiftUpFar` | shift the layer's pixels up by 8 | interface | none |
| `ShiftDownFar` | shift the layer's pixels down by 8 | interface | none |
| `RotateBy` | rotate by any angle | document | `degrees` (number, required): clockwise; `method` (text): pixelart (the default, keeps thin lines whole) or nearest; `all` (bool): every frame instead of the one shown |
| `SpriteFromSelection` | new sprite from the selection, every frame | interface | none |
| `SpriteProperties` | sprite properties | interface | none |
| `DuplicateSprite` | duplicate sprite | document | none |
| `ChangeColorMode` | change the color mode | document | `mode` (text, required): rgba, indexed or gray; `dither` (number): 0 to 100, when becoming indexed |
| `ToggleBackground` | make the active layer the background, or not | interface | none |
| `SetBackgroundColor` | use the current color as the background color | document | none |
| `LayerUp` | next layer up, skipping hidden and locked | document | none |
| `LayerDown` | next layer down, skipping hidden and locked | document | none |
| `LayerUnderPointer` | the layer under the pointer | interface | none |
| `Fps12` | marked frames at 12 frames per second | interface | none |
| `Fps24` | marked frames at 24 frames per second | interface | none |
| `Fps30` | marked frames at 30 frames per second | interface | none |
| `RoundDurations` | round every duration to 10 ms | document | `step` (number): milliseconds, 10 by default |
| `BakePingPong` | ping-pong the marked frames into the timeline | document | `from` (number): first frame, from 1; the first by default; `to` (number): last frame; the last by default |
| `NextFrame` | next frame | document | none |
| `PreviousFrame` | previous frame | document | none |
| `FirstFrame` | first frame | document | none |
| `LastFrame` | last frame | document | none |
| `GoToFrame` | go to frame | document | `frame` (number, required): the frame, from 1 |
| `NextInTag` | next frame in the tag | interface | none |
| `PreviousInTag` | previous frame in the tag | interface | none |
| `LoopMarked` | loop the marked frames, or stop | interface | none |
| `SelectArea` | select an area by numbers | interface | none |
| `Reselect` | select again | document | none |
| `SelectByColor` | select by color | document | `color` (text, required): the color, like ff0000; `tolerance` (number): 0 to 255 (degrees up to 180 by hue), 0 by default; `by` (text): channels (the default), hue or lab; `x` (number): with y: only the pixels joined to this one; `y` (number): with x; `op` (text): replace (the default), add, subtract or intersect |
| `GrowSelection` | grow the selection | document | `pixels` (number): how far, 1 by default |
| `ShrinkSelection` | shrink the selection | document | `pixels` (number): how far, 1 by default |
| `BorderSelection` | keep the selection's border | document | `pixels` (number): how far, 1 by default |
| `SaveSelectionImage` | save the selection as a picture | interface | none |
| `LoadSelectionImage` | load a selection from a picture | interface | none |
| `SetPivot` | set the pivot | interface | none |
| `ClearSelected` | clear the selected pixels | interface | none |
| `StillOutline` | still selection outline | interface | none |
| `OutlineWidth` | selection outline width | interface | none |
| `TransformByNumbers` | transform by numbers | interface | none |
| `SwapColors` | swap foreground and background | document | none |
| `ResetColors` | default foreground and background | document | none |
| `ReplaceColorFilter` | replace color filter | document | `from` (text, required): the color to look for, like ff0000; `to` (text, required): the color it becomes; `tolerance` (number): 0 to 255, 0 by default; `distance` (text): rgb (the default) or lab; `keepAlpha` (bool): matching pixels keep their alpha; `keepLightness` (bool): matching pixels keep their lightness |
| `InvertFilter` | invert filter | document | `lightness` (bool): invert lightness only, keeping hues |
| `CurvesFilter` | curves filter | interface | none |
| `ConvolveFilter` | convolution filter | interface | none |
| `DespeckleFilter` | despeckle filter | document | `radius` (number): 1 to 8, 1 by default; `threshold` (number): 0 to 255, 0 by default |
| `CenterView` | center the sprite | interface | none |
| `WorkGridSettings` | work grid settings | interface | none |
| `ExportTiled` | export a tiled preview | interface | none |
| `AdvancedMode` | advanced options on or off | interface | none |
| `StudioFullscreen` | full screen on or off | interface | none |
| `ReloadTheme` | reload the theme | interface | none |
| `RunScript` | run a script | interface | none |
| `StopScript` | stop the running script | interface | none |
| `ScriptPermissions` | script permissions | interface | none |
| `ScriptsMenu` | scripts | interface | none |
| `RescanScripts` | rescan the scripts folder | interface | none |
| `OpenScriptsFolder` | open the scripts folder | interface | none |
| `InstallScript` | install a script | interface | none |
| `ScriptConsole` | script console | interface | none |
| `ColorWindow` | color window | interface | none |
| `ColorValueLess` | color window: value down | interface | none |
| `ColorValueMore` | color window: value up | interface | none |
| `ColorValueMuchLess` | color window: value down a lot | interface | none |
| `ColorValueMuchMore` | color window: value up a lot | interface | none |
| `ColorValuePrevious` | color window: previous value | interface | none |
| `ColorValueNext` | color window: next value | interface | none |
| `ColorValueReset` | color window: reset the value | interface | none |
| `HueFilter` | hue and saturation filter | document | `hue` (number): degrees to turn, -180 to 180; `saturation` (number): points to add, -100 to 100; `lightness` (number): points to add, -100 to 100; `space` (text): hsl (the default) or hsv; `grays` (text): ignore (the default), cool, warm or desaturate; `strength` (number): of cooling or warming, 0 to 100, 50 by default; `palette` (bool): change the palette only |
| `NoiseGenerator` | noise generator | interface | none |
| `NormalMap` | normal map | document | `strength` (number): 0 to 16, 2 by default; `height` (text): lightness (the default), red or alpha; `edges` (text): clamp (the default), wrap or mirror; `flip` (bool): green points down; `all` (bool): every frame instead of the one shown; `smooth` (number): 0 to 4 pixels of smoothing, 0 by default |
| `LabBlend` | lab blend | interface | none |
| `ColorPlot` | color plot | interface | none |
| `ColorProfile` | color profile | interface | none |
| `AlphaTools` | alpha and masks | interface | none |
| `AdjustFilter` | color adjust filter | interface | none |
| `ReduceColors` | reduce colors | interface | none |
| `LabInvertFilter` | lab invert filter | interface | none |
| `LchNoiseFilter` | lch noise filter | interface | none |
| `Channels` | split, join and interlace | interface | none |
| `GradientEditor` | gradient editor | interface | none |
| `GradientFill` | gradient fill | interface | none |
| `GradientMap` | gradient map | interface | none |
| `GradientOutline` | gradient outline | interface | none |
| `TimeGradient` | time gradient | interface | none |
| `PaletteTools` | palette subsets and sharing | interface | none |
| `CoverageMixes` | coverage and dither mixes | interface | none |
| `PaletteFromPictures` | palette from pictures | interface | none |
| `RampBrush` | ramp brush | interface | none |
| `LineAngles` | line angles | interface | none |
| `PerspectiveGuides` | perspective guides | interface | none |
| `IsometricMode` | isometric mode | interface | none |
| `LinkedOutline` | linked outline | interface | none |
| `BakeOutline` | bake the linked outline | interface | none |
| `CastShadow` | cast shadow | interface | none |
| `Jaggies` | jaggies | interface | none |
| `RepeatedRegions` | repeated regions | interface | none |
| `SwapRamps` | swap ramps | interface | none |
| `HueShiftRamp` | hue shifted ramp | interface | none |
