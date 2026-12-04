# Shelf to Atrio's Biblioteca

Hovering an image or a video on the Shelf (Archivos) shows an upload button on
the thumbnail's top-left corner (the remove button keeps the other corner),
while the island is signed in to Atrio. A click sends the file to Atrio's
Biblioteca with the island's device token, through Atrio's own media API (no
server change):

- Up to 90 MB: one `POST /api/media` (`X-Filename` percent-encoded,
  `Content-Type` from the extension), read from disk as it goes out
  (`HttpStreamContent`).
- Bigger: `POST /api/media/multipart`, then each part `PUT .../:id/:n` (the
  size Atrio says, 50 MB, read into one buffer just before it goes), then
  `POST .../:id/complete`.
- Atrio takes jpg, png, gif, webp, heic, heif, avif, mp4, mov, webm, m4v and
  mpeg (`poni_core::isla_upload::mime_of`); other files get no button.

The tile's caption follows it ("Subiendo 42 %" with a thin bar, then "En
Biblioteca" or "No se subió"), and the end is a notice: done opens the
Biblioteca in the installed app, a failure says why and opens the Shelf.

Cost: nothing at rest. Each upload runs on a thread that ends with it, one at
a time; progress reaches the UI thread at most once per percent, and the tile
redraws only then. Memory: up to one 50 MB buffer while a big file's part goes.
