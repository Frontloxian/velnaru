# Roadmap

One milestone at a time. A milestone closes after its Windows acceptance test. No installer in M0 and no stable tag until all v1 milestones pass.

| Milestone | Acceptance gate |
| --- | --- |
| M0 · App shell (accepted) | Run from source on Windows; switch views; verify the theme persists; push the first commit to a public GitHub repo. |
| M1 · Direct transfers (accepted) | Direct transfers and the local installer were user-tested. Public binary distribution still requires a signing decision and review of notices and corresponding source. |
| M2 · GitHub and Archive (accepted) | Pick GitHub release assets and tag source ZIPs. Queue selected files from Internet Archive with select-all and clear-all controls. |
| M3 · Speed tuning and completion notifications (awaiting Windows acceptance) | Verify bounded parallel transfers, file integrity, rate controls, and single-connection fallback. Show one Windows notification per successfully finished download, including when the app is minimized. Failed and paused downloads must not trigger it. Provide a setting to turn notifications off. |
| M4 · Torrents (implemented) | Open a magnet or .torrent, select files, restore paused after restart, and review upload/seeding behavior. Windows loopback tests passed; installed UI and public-swarm checks not run. |
| 0.6.0 · Saved download sets (implemented) | Create named sets containing torrent sources (magnets or imported `.torrent` files), Internet Archive item links, or both. Reopen a set to review its entries and queue one or all of them on demand. Verify that sets and their entries survive completed downloads and app restarts, and that opening a set never starts a transfer. |
| M5 / 0.7.0 · Music library (implemented) | Windows tests verify recursive imports, tag reading, persistence, rescan and removal without deleting audio. Browse by track, artist and album in the Music workspace. |
| M6 · Music playback | Test editable playlists, playback and media controls, and keep listening while in Downloads. |
| M7 · Stable 1.0 | Verify full regression, fresh install, update and uninstall before tagging and announcing. |

**Later:** Equalizer, ReplayGain, gapless playback, smart playlists, detachable mini-player, tag editing, browser extensions, private GitHub repos and Actions artifacts.
