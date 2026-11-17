# Files

## Saving

Every file Studio writes (documents, palettes, exported images, recipes) is written to
a temporary file next to the target first, flushed to disk, and then renamed over the
target. If the disk is full, the folder is read-only or the program dies halfway, the
file that was there before is left exactly as it was, and no half written file remains.
The temporary file is named `.<name>.<process id>.part` and is removed when writing
fails.

The rename is atomic because the temporary file lives in the same folder as the target.
The code is `xd_art_fmt::file::write`.
