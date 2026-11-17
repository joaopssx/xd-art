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

## Saving

Every file Studio writes (documents, palettes, exported images, recipes) is written to
a temporary file next to the target first, flushed to disk, and then renamed over the
target. If the disk is full, the folder is read-only or the program dies halfway, the
file that was there before is left exactly as it was, and no half written file remains.
The temporary file is named `.<name>.<process id>.part` and is removed when writing
fails.

The rename is atomic because the temporary file lives in the same folder as the target.
The code is `xd_art_fmt::file::write`.
