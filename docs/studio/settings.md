# Preferences

The preferences dialog (Ctrl+,) is drawn from one table (`settings::ITEMS`): each
preference has a section, a name, a line saying what it does, and what it changes, and
changes apply at once, with nothing to confirm. The sections:

- General: backups of changed documents, and how often.
- Undo: how many steps each document keeps and how much memory they may take.
- Editor: the wheel and the zoom (see `view.md`).
- Tools: the shortcut editor.
- Theme and language: language, theme (all dark) and animations, which Studio shares
  with Convert.
- Theme and language also has the text size: 100, 125, 150 or 200% for all of the
  interface's text, in Studio and Convert, at once. Panels, buttons and boxes keep
  their size, since xd-art sizes them in fixed logical pixels and the framework does
  not scale a window by itself (see `docs/decisions.md`).
- Theme and language also has a switch for each button of the color window
  (`ext-okhsl.md`): foreground, background, palette, picking from the canvas and
  ramps.
- Performance: threads for conversions.
- Experimental, set apart in its own color: keeping undone steps as history branches, and
  the automation server (`docs/studio/automation.md`), which is on for the session only
  and never when Studio starts.

The box at the top filters the list as it is typed, by name or explanation in either
language, any case. A preference that is not at its default has "default" next to it,
which puts it back; "reset all" asks once more and then puts every one of Studio's own
preferences back (theme, language and animations belong to the app and are left).

Studio's own preferences are kept in a small binary block of the app's config file,
with a version and a layout described in `prefs.rs`; every later addition goes at the
end, so files from older builds still read and give the defaults for what they lack.
Tests check that every preference is listed once, shows a value at its default, stays
readable after stepping either way and comes back to its default with "default", and
what the search finds.

A damaged or unknown config file never stops Studio: what cannot be read gives the
defaults, and what can is kept. Tests cut a real preferences block at every length,
change each of its bytes to four other values, and feed random bytes with and without
the right version byte, checking each time that the result reads without failing and
writes back to the same preferences; a block of another version gives the defaults.

## Themes of one's own

A theme is a small text file in the `themes` folder next to xd-art's settings (on
Windows `%APPDATA%\xd-art\themes`), its name the file's name without `.txt`. The theme
choice in the preferences goes through the four built-in themes and then these files,
which are only listed when it is pressed; the file picked is remembered, and at the
next start that one file is read, nothing else. One setting per line, `key = value`,
with `#` starting a comment:

```text
name = Ember
from = darker
base = #141012
accent = #e8834a
```

`from` is the built-in theme (`dark`, `darker`, `midnight`, `plum`) that gives every
color left out. The colors, each `#rrggbb`: `base` (behind the picture), `panel`,
`elevated` (controls on panels), `border`, `text`, `muted` (labels, the footer),
`accent`, `danger`, `success`, `canvas` (around the sprite), `checker-light`,
`checker-dark`, `grid`, `selection`, `active-layer` and `guide`. A line that does not
read refuses the file with its line number, and the theme in use stays.

xd-art keeps to dark themes, so a file is also refused, with the reason, when its
`base`, `panel` or `elevated` is lighter than a relative luminance of 0.08 (WCAG's
measure, 0 black to 1 white), when `text` has less than 7:1 contrast on `base` or 4.5:1
on `panel`, or when `muted` has less than 3:1 on `panel`. The four built-in themes and
the example pass; tests check that a light theme and two hard to read ones do not.
`examples/themes/ember.txt` is a complete example, which a test reads. Convert's
"accent from the image" keeps a theme of one's own and changes only its accent.

A theme can also set the interface font: `font = Fira Sans` uses that installed family,
and `font-file = C:\fonts\FiraSans-Regular.ttf` loads a font file first, for a family
that is not installed (`font` still names the family inside it). When the family cannot
be found, Studio says so and keeps the platform's interface font; the colors apply
either way. Back on a built-in theme the platform font returns. "Reload the theme"
(command palette) reads the theme file in use again and applies it at once, for working
on a theme with Studio open.
