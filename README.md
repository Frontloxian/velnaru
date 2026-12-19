# Velnaru

Velnaru is a Windows download manager and local music player built with Tauri v2, Rust, Svelte and TypeScript. **0.7.0 adds a local music library** alongside Downloads, Torrents and Saved Sets. Music playback and playlists are not yet available.

## Run the development shell

The initial support target is Windows 11 x64. Install Git, Node.js (current LTS), the stable MSVC Rust toolchain, Visual Studio C++ Build Tools with **Desktop development with C++**, and Microsoft Edge WebView2. See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for setup details.

```powershell
npm.cmd ci
npm.cmd run check
npm.cmd run tauri dev
```

Vite binds only to `127.0.0.1:1420` during development. Close the window to stop the app; use Ctrl+C in the terminal if the dev command is still running. The source repo is public.  See [RELEASING.md](RELEASING.md) for CI packaging and publication.

See [ROADMAP.md](ROADMAP.md) and [PRIVACY.md](PRIVACY.md). Project code is licensed under [GPL-3.0](LICENSE). See [ASSETS.md](ASSETS.md) for the icon source and credits.

## Verify M1 on Windows

1. Run `cargo test --locked --manifest-path src-tauri/Cargo.toml` alongside the Svelte check.
2. In a separate terminal at the repo root, run `node scripts/m1-fixture.mjs`. The local test payload transfers slowly enough to pause and retry; the fixture prints the expected SHA-256. Use a disposable destination folder.
3. Add `http://127.0.0.1:18765/file.bin`, pause after bytes arrive, close and reopen Velnaru, then resume. The server should log a `206` from a nonzero offset. Check the result with `Get-FileHash -Algorithm SHA256`. Add `/no-range.bin` to verify the safe restart fallback, and `/retry.bin` to verify recovery from its first HTTP 503. Stop the fixture with Ctrl+C.
4. Once the dev smoke test passes, run `npm.cmd run tauri build -- --bundles nsis` for a local installer. Close Velnaru before testing the installed copy. See [the preview checklist](RELEASE_NOTES.md) before publishing anything.

## Verify M2 on Windows

1. Paste `https://github.com/Frontloxian/velnaru` in **Downloads** and click **Continue**. In **Releases**, choose `v0.2.0` and click **Show files** to see its assets and **Source ZIP**. In **Tags (Source ZIP)** choose `v0.2.1`, click **Show files**, then queue only the source ZIP into a disposable folder. Check that the archive opens.
2. Paste `https://archive.org/details/xfetch`. Try **Select all** and **Unselect all**, then search for and select `xfetch.pdf`. **Choose folder and queue...** prompts before adding the batch. Cancel once, then choose an empty test folder and confirm only the selected file downloads. Try queueing it again to the same folder: the app must refuse to overwrite it and must not add a duplicate job.
3. Paste a direct file URL and confirm it still opens **Save As** instead of a source picker. The local M1 fixture can be used for regression testing.

The GitHub API is used without sign-in and can rate-limit requests. Use **Load more** where offered. For Internet Archive, selected files are saved flat in the chosen folder; nested paths remain visible for selection, but only the basename is saved. A batch is rejected if filenames collide with each other or an existing destination.

## Verify M3 on Windows

Start `node scripts/m3-fixture.mjs` from the repo root, then open **Downloads > Download settings**. The fixture prints the expected SHA-256 for all four files. Use a disposable folder.

- Keep parallel enabled with a cap of zero. Queue `http://127.0.0.1:18766/parallel.bin`; the fixture should log several overlapping bounded range requests. A completed file must match the printed hash.
- Queue `/fallback.bin` before restarting the fixture. It deliberately sends a wrong ETag in a later batch. Expect single-stream resume from the verified prefix and the same final hash. `/no-range.bin` should use one stream from the start.
- Set a cap of `512` KiB/s, save, and queue `/cap.bin`. Expect one stream and about 36 seconds for 18 MiB (or longer). Close and reopen the app to verify saved settings.
- In the installed app, enable notifications, start a transfer and minimize. Expect one completion toast. Pausing or failing a transfer must not send a toast; turning notifications off suppresses the next success. Windows notification settings and Do Not Disturb can suppress banners. Check the installed build rather than relying on dev-mode toast behavior.

## Torrents (M4)

Paste a magnet or a link ending in `.torrent` in **Downloads** to route it to **Torrents**, or open a `.torrent` file there. **Show files** previews the metadata before any payload is requested. Choose files, then a destination; Velnaru creates a separate subfolder. Parts of unselected files can be needed when a torrent piece overlaps two files, and the engine may create empty placeholders for unselected entries.

The torrent queue is separate from HTTP downloads. On restart, unfinished torrents are paused and completed entries remain listed. Click **Resume** to recheck local pieces and continue. Uploads can occur during downloads. Seeding after completion is off by default; opt in when adding a torrent, and use **Pause** to stop it. HTTP acceleration, speed caps and completion notifications do not apply to torrents.

`cargo test --locked --manifest-path src-tauri/Cargo.toml` includes a loopback torrent tracker and peer test (no public swarm). It exercises magnet metadata, selected-file byte integrity, queue persistence, and default stop-on-completion. Only use torrents you have permission to download and share.

## Saved sets (0.6.0)

Open **Saved sets** and create a named set. Paste Internet Archive item links, BitTorrent v1 magnets, or HTTP(S) links ending in `.torrent`. **Import .torrent** keeps a local copy of the metadata so the original file is no longer required. Opening a set does not contact the sources.

Choose **Review to download** for one entry or **Review all to download** to step through the set. Confirm files and a destination for each source, or skip it. The original set stays intact after transfers, and removing it does not change either queue or delete downloaded files. Archive downloads still will not overwrite existing files. A completed torrent that was not configured to seed can be queued again into a new subfolder; unfinished and seeding-enabled torrents still have one queue entry per source.

## Music library (0.7.0)

In **Music**, choose **Import folder** to index an existing folder and its subfolders. Use the artist and album filters or search by title, artist, album or filename. Missing titles fall back to the filename. The index persists across launches, and **Rescan** updates it when files change. **Remove folder** removes only index entries; audio remains where it is.

The index supports MP3, FLAC, WAV, Ogg Vorbis, Opus, M4A, AAC and AIFF with readable metadata or audio headers. These are indexing formats, not a playback compatibility claim. Links, junctions and other reparse points are skipped during scanning. Unreadable entries are counted; search and browsing use the saved index, not a live scan. The preview supports 100 folders and 50,000 tracks. Tags and cover art are not fetched online.
