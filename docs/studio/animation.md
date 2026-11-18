# Layers, frames and animation

## Layers panel

Each row has an eye (shown or hidden) and a lock, then the name; double click the name
to rename it. Rows can be dragged: a line shows where the layer will go, inside a group
when dropped on one. The background layer is marked (`sprite.md`).

- **Alt+click on the eye** shows that layer alone (and opens the groups around it so it
  can be seen); Alt+click again shows every layer.
- **Alt+click on the lock** locks every other image layer, so only that one can be drawn
  on; Alt+click again unlocks them all.

Both are one undo step. The panel draws every row; it stays quick for the few hundred
layers a sprite has, and is not virtualized.

## Merging and flattening

**Merge down** puts the active image layer into the image layer right below it, frame
by frame, applying its blend mode and opacity while merging; the result keeps the lower
layer's name and settings. **Flatten** replaces every layer with one holding what is
seen in each frame, and drops hidden layers. **Flatten, keep hidden layers** flattens
only what is shown at the top level: hidden layers stay as they were, where they were,
and the flattened layer takes the place of the lowest shown one. When the background
layer is flattened, the new layer is the background.

Tests merge a multiply layer at a third opacity into an opaque layer under a screen
group at half, flatten the same sprite, and check every pixel looks as before (within
one level of rounding); and that keeping hidden layers keeps them and the background.
Merging into a lower layer that is itself not opaque or not normal can change what is
seen, since the merged pixels then take that layer's settings too.

The layers panel menu has "merge down", "flatten" and "flatten, keep hidden layers".

## Background from a layer, and back

`Sprite::make_background` turns any image layer into the background, as one undo step:
it moves to the bottom of the top level, every frame gets a cel covering the canvas,
and its pixels are laid over the background color, so nothing in it stays transparent
(a half transparent red over blue becomes the purple between them). A background the
sprite had becomes a plain layer first. Making it a plain layer again only takes the
mark away; the pixels stay as they are, now opaque. A test goes there and back and
checks the pixels, the place in the stack and the undo step.

## Groups

A group normally becomes one picture first (its layers blended among themselves), and
that picture is blended onto what is below with the group's mode and opacity. A
**pass through** group (`Sprite::set_pass_through`) is not made into a picture: each of
its layers blends straight onto what is below, in its own mode, as if it were not in the
group, and the group's opacity is multiplied into each of them (the group's own mode is
not used). A multiply layer in an ordinary group multiplies only the group's layers
under it; in a pass through group it multiplies everything below. Groups inside a pass
through group keep their own way. A test checks a multiply layer both ways, a nested
ordinary group inside a pass through one, and the opacity.

Groups nest at most 64 levels deep; adding or moving a layer deeper is refused, and so
is a file that asks for it (`docs/decisions.md` has why).

In the layers panel menu, "group: pass layers through, or not" switches the active
group, or the group the active layer is in; such groups are marked "pass through".

## Moving between layers

`layers::next_layer` gives the image layer above or below the active one that can be
drawn on: shown (with every group around it) and not locked; hidden and locked layers
are stepped over, and the top and bottom of the stack are ends, not wrapped.
`layers::layer_at` gives the topmost shown image layer with a pixel that is not fully
transparent at a point, locked or not, which is the layer one sees there. A layer, a
group it is in, or its cel at opacity 0 cannot be seen and is passed over; before, such
a layer could be picked though nothing of it showed.

In Studio, Alt+Up and Alt+Down go to the next drawable layer up or down, and Alt+L
makes the layer seen under the pointer the active one; the status bar names the layer,
or says there is none.

## Frames

Adding, duplicating, removing, moving and reversing frames moves tags, slice keys and
cels with them. A property test runs random sequences of up to 40 edits (frames, layers,
links, tags, palette, canvas changes) and checks after every edit, and after undoing
each, that every tag runs forward over frames that exist, every slice key and cel is on
an existing frame, and every cel shows an image the sprite has.

In the timeline, a frame number can be dragged onto another; a line shows where it
will land. Dragging a frame that is part of the marked range moves the whole range,
keeping its order, as one undo step, and the dragged label says how many frames move.

## Linked cels

Cels that show the same pixels are linked: drawing on one changes all of them. The
timeline marks a linked cel with a ring, and fills the rings of every cel linked to the
current cel (the active layer at the shown frame), so one can see where else a stroke
will show. "unlink" gives each marked cel its own copy of the pixels, as one undo step;
undoing links them again.

## Timing

- `Sprite::set_fps` gives frames the duration of one frame at a number of frames per
  second, rounded to whole milliseconds: 12 fps is 83 ms, 24 is 42, 30 is 33.
- `Sprite::round_durations` rounds every duration to the nearest multiple of a step,
  never below one step; with 10 ms the timing is exactly what a GIF stores.
- `Sprite::timing` gives the shortest and longest frame, the total, and the frames per
  second when every frame lasts the same.

In Studio the command palette has "marked frames at 12 / 24 / 30 frames per second"
(on the marked frames, or the shown one) and "round every duration to 10 ms"; the
status bar says what changed. The properties dialog shows the frame timing: "83 ms
each, 12.05 fps" when every frame lasts the same, else the shortest and longest.

## Reverse and ping-pong

Reversing the marked frames turns their order around with their cels and durations; a
test checks that doing it twice changes nothing. A tag can play ping-pong when the
format keeps tags (`.xda`, sprite sheet JSON). For formats that keep only the frames,
such as GIF, `Sprite::bake_ping_pong` writes it into the timeline: after the last frame
of the range, the frames from the one before it back to the second come again (a, b,
c, d becomes a, b, c, d, c, b), linked to the originals and with their durations, as
one undo step.

In Studio, "ping-pong the marked frames into the timeline" does it for the marked
frames (at least three).

## Moving between frames

"." and "," go to the next and previous frame, wrapping around at the ends; Home and End
go to the first and last. Each stops playback first. (`timeline::step` does the
wrapping; a test checks both ends.)

The playback bar has buttons for the same four moves around "play": `|<`, `<`, `>`, `>|`.

Ctrl+J (Cmd+J on macOS) opens a "go to frame" field in the status bar: type a frame
number from 1, or `+3` / `-2` to move from the frame shown (wrapping around), and Enter.
A number outside the frames, or text that is not one, is refused with a message saying
what is allowed; Escape leaves the frame as it was.

## Inside a tag

Alt+. and Alt+, go to the next and previous frame inside the tag of the frame shown,
wrapping at the tag's ends; outside every tag they move over all frames. When tags
overlap, the shortest one holding the frame counts. The status bar shows the tag and
the frame's place in it, such as "walk 2/4".

## Copying cels

"copy cels" keeps the marked cels of the active layer; "paste cels" puts them from the
frame shown on, adding frames when needed. Cels that were linked to each other come out
linked to each other (not to the originals): the first gets its own copy and the rest
link to it. A cel dragged to another cell moves there; with Alt held when it is dropped
it is copied and the original stays. Each is one undo step.

## Tag repeats

A tag has a repeat count (`Tag::repeat`): playing that tag stops after so many rounds,
whether the player loops or not (a ping-pong round goes there and back once); 0 plays
it over and over, as before. It is saved in the `.xda` (see `format-xda.md`, `TREP`).

In the timeline, clicking a tag's band picks the tag, marks its frames and shows its
first frame. The tag bar then has - and + for the repeat count ("plays 3 times", or
"plays over and over" at 0, up to 99) next to its direction.

## Playback timing

Playback keeps to the frames' durations at the chosen speed (0.25x to 4x) with a clock
that counts from when playback started (`anim::Clock`): each frame is due a fixed time
after the one before, so the time spent drawing a frame is taken out of the next wait
instead of piling up. When playback falls more than a quarter of a second behind (the
window was hidden, a frame took long to draw), it starts counting again from then
rather than rushing through the frames it missed. A test plays the clock with
simulated times.

## Loop section

A sprite can have a loop section (`Sprite::set_loop_section`): the frames playback goes
through when no tag is picked to play. It moves with frames added before it and shrinks
with frames removed inside it, like a tag, and is saved in the `.xda` (`LOOP`).

In Studio, "loop the marked frames, or stop" (command palette) makes the marked frames
the loop section, or clears it when it already is that; the frame ruler underlines the
section. The section is set from the marked frames: there is no handle to drag on the
ruler itself.

## Preview

The preview and the minimap keep the pictures of recent frames of the current document
version (`anim::FrameCache`), up to 64 MB of pixels, oldest first out, so playing a tag
or the loop section composites each frame once and later rounds only show what is kept.
Any change to the document, or a new preview size, empties it. Playback follows the
picked tag, else the loop section, else every frame.

The playback bar's "loop" switch plays once when off; "rewind on stop" makes stopping
by hand go back to the frame playback started from (stopping at the end of a single
play leaves the last frame). A test walks the player through stopped, playing, ended,
playing again and stopped with and without rewinding.

## Onion skin

Onion skin shows neighbouring frames faintly under the current one: how many before
and after, how visible the nearest is, and whether they are tinted. Frames before are
tinted one color and frames after another (red and blue unless set), halfway between
their own color and the tint, so the shape stays readable and the direction is clear.
Further frames fade either **evenly** (the same amount each step, so with three
frames the farthest is a third as visible as the nearest) or by **halving** (each one
half as visible as the one nearer).

In the timeline's onion row, "halving" switches the fade, and "tints from the colors"
tints the frames before with the current color and the frames after with the
background color (click again for red and blue).

**Outline** draws each skin as the edge of its drawing only (a drawn pixel next to an
empty one), in its tint, or its own color when untinted, so skins never cover the
shapes of the current frame. A test checks the edge of a square, the empty middle,
and that drawing the area in strips gives the same edges as all at once.

The onion row has an "outline" switch for it.

**Inside the tag** shows only frames of the tag around the current frame (the shortest
one holding it), so the last frames of a walk do not show over the first frames of a
jump; outside every tag all frames count. The onion row's "inside the tag" switches it.

**This layer only** builds the skins from the active layer alone (with its opacity, in
normal mode, shown or not), while the current frame still shows every layer; it
follows the active layer as it changes. The onion row's "this layer only" switches it.
Skins are not kept between frames: they are composited for the area being redrawn, so
their cost follows the dirty area and the number of skins, and no extra memory is held
for them per layer.

**In front** draws the skins over the current frame instead of under it, to see where
the next pose goes while the current one is drawn; "in front" in the onion row.

## Cel details

Hovering a cell of the timeline tells what its cel holds: the size of its picture,
where it sits in the sprite, its opacity when not full, and how many other cels share
its picture. This takes the place of a small picture per cell (see `docs/decisions.md`).
