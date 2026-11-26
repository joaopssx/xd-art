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
- Performance: threads for conversions.
- Experimental, set apart in its own color: keeping undone steps as history branches.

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
