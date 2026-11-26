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
- Performance: threads for conversions.
- Experimental, set apart in its own color: keeping undone steps as history branches.

Studio's own preferences are kept in a small binary block of the app's config file,
with a version and a layout described in `prefs.rs`; every later addition goes at the
end, so files from older builds still read and give the defaults for what they lack.
A test checks that every preference is listed once, shows a value at its default and
stays readable after stepping either way.
