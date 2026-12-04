# Shortcuts

Made from the shortcut table in `crates/xd-art-gui/src/studio/keys.rs` by
`scripts/gen-shortcuts.sh`; a test fails when this page and the table differ.
Every action can be given other keys in Studio's shortcut editor, and the
command palette (Ctrl+K) runs any of them, with or without keys.

## Actions

| action | Windows and Linux | macOS |
|---|---|---|
| new sprite | `ctrl-n` | `cmd-n` |
| open a sprite or image | `ctrl-o` | `cmd-o` |
| save | `ctrl-s` | `cmd-s` |
| save as | `ctrl-shift-s` | `cmd-shift-s` |
| close the sprite | `ctrl-w` | `cmd-w` |
| undo | `ctrl-z` | `cmd-z` |
| redo | `ctrl-shift-z` | `cmd-shift-z` |
| fit the sprite in the view | `ctrl-0` | `cmd-0` |
| show the sprite at 100% | `ctrl-1` | `cmd-1` |
| zoom in | `ctrl-=` | `cmd-=` |
| zoom out | `ctrl--` | `cmd--` |
| show or hide the pixel grid | `ctrl-g` | `cmd-g` |
| canvas background: checkerboard, flat, custom | `ctrl-b` | `cmd-b` |
| next tiled mode: across, down, both, off | `ctrl-shift-w` | `cmd-shift-w` |
| split view on or off | `ctrl-alt-v` | `cmd-alt-v` |
| select everything | `ctrl-a` | `cmd-a` |
| select nothing | `ctrl-d` | `cmd-d` |
| invert the selection | `ctrl-shift-i` | `cmd-shift-i` |
| copy | `ctrl-c` | `cmd-c` |
| copy what is seen, all layers | `ctrl-shift-c` | `cmd-shift-c` |
| cut | `ctrl-x` | `cmd-x` |
| paste on a new layer | `ctrl-v` | `cmd-v` |
| paste onto the layer | `ctrl-shift-v` | `cmd-shift-v` |
| paste as a new sprite | `ctrl-alt-n` | `cmd-alt-n` |
| show or hide the rulers | `ctrl-r` | `cmd-r` |
| snap to guides and grid on or off | `ctrl-shift-r` | `cmd-shift-r` |
| change shortcuts | `ctrl-alt-k` | `cmd-alt-k` |
| command palette | `ctrl-k` | `cmd-k` |
| preferences | `ctrl-,` | `cmd-,` |
| focus mode on or off | `ctrl-shift-f` | `cmd-shift-f` |
| canvas size, crop, turn and scale | `ctrl-alt-c` | `cmd-alt-c` |
| generate from image | `ctrl-alt-g` | `cmd-alt-g` |
| close every document | `ctrl-alt-w` | `cmd-alt-w` |
| save a copy | `ctrl-alt-s` | `cmd-alt-s` |
| copy the file path | none | none |
| show the file in its folder | none | none |
| open the folder of format scripts | none | none |
| manage extensions | none | none |
| export a sprite sheet | `ctrl-alt-e` | `cmd-alt-e` |
| export the sprite sheet again | `ctrl-alt-shift-e` | `cmd-alt-shift-e` |
| import a sheet by grid | none | none |
| draw text | `ctrl-alt-t` | `cmd-alt-t` |
| shift the layer's pixels left | `ctrl-alt-left` | `cmd-alt-left` |
| shift the layer's pixels right | `ctrl-alt-right` | `cmd-alt-right` |
| shift the layer's pixels up | `ctrl-alt-up` | `cmd-alt-up` |
| shift the layer's pixels down | `ctrl-alt-down` | `cmd-alt-down` |
| shift the layer's pixels left by 8 | `ctrl-alt-shift-left` | `cmd-alt-shift-left` |
| shift the layer's pixels right by 8 | `ctrl-alt-shift-right` | `cmd-alt-shift-right` |
| shift the layer's pixels up by 8 | `ctrl-alt-shift-up` | `cmd-alt-shift-up` |
| shift the layer's pixels down by 8 | `ctrl-alt-shift-down` | `cmd-alt-shift-down` |
| rotate by any angle | `ctrl-alt-r` | `cmd-alt-r` |
| new sprite from the selection, every frame | none | none |
| sprite properties | `ctrl-alt-p` | `cmd-alt-p` |
| duplicate sprite | none | none |
| change the color mode | none | none |
| make the active layer the background, or not | none | none |
| use the current color as the background color | none | none |
| next layer up, skipping hidden and locked | `alt-up` | `alt-up` |
| next layer down, skipping hidden and locked | `alt-down` | `alt-down` |
| the layer under the pointer | `alt-l` | `alt-l` |
| marked frames at 12 frames per second | none | none |
| marked frames at 24 frames per second | none | none |
| marked frames at 30 frames per second | none | none |
| round every duration to 10 ms | none | none |
| ping-pong the marked frames into the timeline | none | none |
| next frame | `.` | `.` |
| previous frame | `,` | `,` |
| first frame | `home` | `home` |
| last frame | `end` | `end` |
| go to frame | `ctrl-j` | `cmd-j` |
| next frame in the tag | `alt-.` | `alt-.` |
| previous frame in the tag | `alt-,` | `alt-,` |
| loop the marked frames, or stop | none | none |
| select an area by numbers | `ctrl-alt-a` | `cmd-alt-a` |
| select again | `ctrl-shift-d` | `cmd-shift-d` |
| select by color | `ctrl-alt-o` | `cmd-alt-o` |
| grow the selection | none | none |
| shrink the selection | none | none |
| keep the selection's border | none | none |
| save the selection as a picture | none | none |
| load a selection from a picture | none | none |
| set the pivot | none | none |
| clear the selected pixels | `delete` | `delete` |
| still selection outline | none | none |
| selection outline width | none | none |
| transform by numbers | `ctrl-alt-shift-t` | `cmd-alt-shift-t` |
| swap foreground and background | `alt-x` | `alt-x` |
| default foreground and background | `alt-d` | `alt-d` |
| replace color filter | none | none |
| invert filter | `ctrl-alt-i` | `cmd-alt-i` |
| curves filter | none | none |
| convolution filter | none | none |
| despeckle filter | none | none |
| center the sprite | `alt-c` | `alt-c` |
| work grid settings | none | none |
| export a tiled preview | none | none |
| advanced options on or off | none | none |
| full screen on or off | `f11` | `cmd-ctrl-f` |
| reload the theme | none | none |
| run a script | none | none |
| stop the running script | none | none |
| script permissions | none | none |
| scripts | none | none |
| rescan the scripts folder | none | none |
| open the scripts folder | none | none |
| install a script | none | none |
| script console | none | none |
| color window | `alt-w` | `alt-w` |
| color window: value down | `left` | `left` |
| color window: value up | `right` | `right` |
| color window: value down a lot | `shift-left` | `shift-left` |
| color window: value up a lot | `shift-right` | `shift-right` |
| color window: previous value | `up` | `up` |
| color window: next value | `down` | `down` |
| color window: reset the value | `ctrl-backspace` | `cmd-backspace` |
| hue and saturation filter | none | none |
| noise generator | none | none |
| normal map | none | none |
| lab blend | none | none |
| color plot | none | none |
| color profile | none | none |
| alpha and masks | none | none |
| color adjust filter | none | none |
| reduce colors | none | none |
| lab invert filter | none | none |
| lch noise filter | none | none |
| split, join and interlace | none | none |
| gradient editor | none | none |
| gradient fill | none | none |
| gradient map | none | none |
| gradient outline | none | none |
| time gradient | none | none |
| palette subsets and sharing | none | none |
| coverage and dither mixes | none | none |
| palette from pictures | none | none |
| ramp brush | none | none |
| line angles | none | none |
| perspective guides | none | none |
| isometric mode | none | none |
| linked outline | none | none |
| bake the linked outline | none | none |
| cast shadow | none | none |
| jaggies | none | none |
| repeated regions | none | none |
| swap ramps | none | none |
| hue shifted ramp | none | none |

## Tools

A tool's letter picks it, without modifiers.

| tool | key |
|---|---|
| pencil | `p` |
| eraser | `x` |
| spray | `y` |
| smudge | `j` |
| line | `l` |
| rectangle | `r` |
| ellipse | `o` |
| polygon | `n` |
| filled outline | `h` |
| curve | `c` |
| fill | `f` |
| gradient | `d` |
| color picker | `k` |
| select box | `s` |
| select ellipse | `a` |
| lasso | `q` |
| magic wand | `w` |
| move | `g` |

## Keys Studio reads itself

These cannot be given to an action.

| key | does |
|---|---|
| `\` | the tool wheel, held |
| `space` | move the view, held |
| `escape` | cancel |
| `enter` | finish the shape |
