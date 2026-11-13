# xd-art-fmt

Reading and writing files for xd-art Studio: the `.xda` document format
(`docs/studio/format-xda.md`), PNG images and numbered sequences, GIF animations,
sprite sheets with a JSON description, and palette files.

Readers treat every file as untrusted: a damaged file gives an error, never a panic, and
no reader allocates past the limit it is given.
