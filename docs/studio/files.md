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
