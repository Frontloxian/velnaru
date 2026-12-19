# Changelog

## Unreleased — 0.7.0 (Music library preview)

- Import local music folders recursively and index tracks, tag metadata and durations without editing the files.
- Browse by artist or album and search tracks by title, artist, album or filename.
- Keep the index across restarts, rescan folders, and remove folders from the index without deleting audio.

## 0.6.0 — Saved sets preview

- Create persistent named sets for Internet Archive items, magnet and `.torrent` links, and imported torrent metadata.
- Review one source or walk through a whole set, picking files and destinations before queueing each source. Transfers never start simply by opening a set.
- Queue completed torrents that stopped seeding again in a new folder without removing the old files.

## 0.5.0 — M4 preview

- Inspect BitTorrent v1 magnets and local or linked `.torrent` files, then select individual files and a download folder.
- Pause and resume torrents. Keep the torrent queue and file selections across restarts, with all transfers paused until resumed.
- See download and upload activity. Seeding after completion is off unless enabled when adding a torrent.

## 0.4.0 — M3 (tagged source)

- Use up to three parallel byte-range requests for eligible downloads, validating each response and falling back to one stream if needed.
- Add saved download settings: parallel transfers, an optional single-stream speed cap, and Windows completion notifications.

## 0.3.0 — M2 preview

- Browse public GitHub releases, download release assets, and choose source ZIPs from releases or plain tags.
- Browse public Internet Archive files with filename search, Select all, Unselect all, and a selected count and known size.
- Queue selected files into a chosen folder using the existing download queue. Direct file links still open Save As.

## 0.2.1 — Roadmap update

- Documented planned Windows notifications for successfully finished downloads (M3).
- Documented planned reusable sets of torrent sources and Internet Archive item links (after M4).
- No behavior changes or new installer; the tested preview binary is 0.2.0.

## 0.2.0 — M1 preview

- Queue direct HTTP(S) downloads using a native Save As dialog. Track progress, speed and ETA when known; pause, resume and retry.
- Restore pending work paused after restart. Append only when the server returns a matching validated byte range; otherwise restart safely. Never overwrite an existing destination file.
- Configure the first local Windows NSIS preview build. No auto-updater.

## 0.1.0 — M0 source milestone

- Added a Windows development shell with Downloads and Music views, the Velnaru icon, and a locally remembered dark/light theme.
- Added the source-only development workflow and project documentation. No installer or download/playback features in M0.
