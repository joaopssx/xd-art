# Files

## Open, save, save as, save a copy

Ctrl+O opens a `.xda` document or an image; Ctrl+S saves the document to its file,
asking for a name the first time; Ctrl+Shift+S saves it under a new name, and from then
on the document belongs to that file.

"Save a copy" writes the document somewhere else without changing anything about the
one that is open: it keeps its file name, and if it had unsaved changes it still has
them. The format follows the extension: `.xda` keeps everything, `.png` writes the frame
on screen with all visible layers, `.gif` writes every frame.

When saving fails (the folder is gone, no permission, a full disk) Studio says why in
the status bar and the document stays exactly as it was: same name, still marked as
unsaved, nothing lost.

## Closing and quitting

Ctrl+W closes the document on screen, Ctrl+Alt+W closes all of them, and Ctrl+Q quits.
If any of them has unsaved changes Studio asks once, naming every unsaved document:
save them, don't save, or cancel. Saving only works for documents that already have a
file; if one has never been saved, Studio stops, shows it, and asks to use save as
first, so nothing is closed by surprise.

## Sharing

"Copy the file path" puts the document's path on the clipboard and "show the file in its
folder" opens the file manager there. Neither has a default shortcut; both are in the
command palette (Ctrl+K) and can be given one in the shortcut editor.

## Recent files

The welcome screen lists recent documents right away, from the preferences in memory.
For `.xda` files it then reads, in the background, only the small chunks that hold the
size, frame and layer counts and a 64 pixel thumbnail of the first frame, and fills
them in next to each name; the pixels are not decoded. Files saved before thumbnails
existed show their size without a picture until they are saved again. A recent file
that no longer exists is taken off the list the first time it fails to open.

## Saving

Every file Studio writes (documents, palettes, exported images, recipes) is written to
a temporary file next to the target first, flushed to disk, and then renamed over the
target. If the disk is full, the folder is read-only or the program dies halfway, the
file that was there before is left exactly as it was, and no half written file remains.
The temporary file is named `.<name>.<process id>.part` and is removed when writing
fails.

The rename is atomic because the temporary file lives in the same folder as the target.
The code is `xd_art_fmt::file::write`.

## Backups and recovery

Every few minutes (the interval and an off switch are in the settings) each document
with unsaved changes since its last backup is copied, without its undo history, as an
`.xda` file in a `backup` folder in the machine's data folder (see `docs/gui.md`,
Files). Backups that earlier builds left next to the config file are still offered
for recovery. The copy is made in the
background and written like a save: to a temporary file, flushed to the disk, then
renamed, so a crash in the middle leaves no half backup. The user's own file is never
written by a backup.

A small text file beside each backup holds the document's title, the path of its own
file if it has one, and when the backup was made. Backups from earlier builds held the
title only and still open.

Saving or closing a document removes its backup, so a backup still there when Studio
starts is unsaved work. The welcome screen lists it to open (as a new untitled
document, so saving asks where) or throw away. A test writes a backup, leaves a
half-written one next to it as a crash would, and checks that the next start offers
only the whole one, with its pixels intact.

Each recovered backup shows a thumbnail of its first frame, its size and frame count
(read in the background from the backup's small chunks, like recent files), how long
ago it was made, and how it stands against the document's own file: never saved to a
file, newer than the saved file (the usual case: work after the last save), the file is
gone, or, in red, the file was saved after the backup, for example by another program,
so opening the backup may bring back something older than the file.

## Crash reports

If the program panics, it writes a short text file into a `crash` folder next to the
config file before it ends: the version, the system, the message, the place in the code
and the stack. Nothing is sent anywhere. The next time Studio's welcome screen shows,
it says that Studio closed unexpectedly, with the report's path, "show the report"
(opens the folder with the file selected) and "dismiss" (deletes the reports). At
startup only a function is stored for this; the folder is read when the welcome screen
first shows and written only on a crash. Backups (above) are separate: a crash report
says what went wrong, the backup holds the work.
