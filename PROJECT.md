# Velnaru — Phase 0

**Product:** A Windows-only desktop download manager and standalone local music player in one app. Develop in `C:\dev\velnaru` with Git from the first commit, and publish the source to `Frontloxian/velnaru` on GitHub as a public repo from that commit. Do not publish an M0 installer. The first installer is a public M1 preview, eligible only after the user approves M1 and tests the packaged installer. No v1.0 tag until all v1 milestones are tested and approved.

The Tauri identifier and AppData namespace remain `com.loxianthepeak.velnaru`, separate from the GitHub owner and from Trayload.

## Scope and decisions

- **Downloads:** One paste box for direct HTTP(S), public GitHub repos, Internet Archive item URLs, and magnet links; also open local or linked `.torrent` files. Show queue state, speed and ETA when known, and let users choose where to save. Persist the queue; resume only when safe and supported. Try bounded parallel connections for large compatible transfers after reliable resume works. Respect host limits and fall back to one connection.
- **GitHub:** List published releases and assets first. Clearly label prereleases. Offer source ZIPs separately, including tags without a release. Use official APIs.
- **Internet Archive:** List files for a pasted item. Include search, **Select all**, **Unselect all**, selected count and known total size. Use the official metadata API and download URLs; do not bypass restrictions.
- **Torrents:** Select files before the payload transfer. Expose peer upload activity and seeding settings. Test with content that explicitly permits redistribution.
- **Music:** Import existing local folders independent of Downloads. Browse and search by artist, album or track. Include local cover art, editable playlists, a play queue, seek, shuffle, repeat, and Windows media controls. Keep a Now Playing bar visible in both workspaces. Removing music from the library must not delete source files. AIMP is a usability reference, not a feature-parity target.
- **Stack:** Tauri v2 + Rust, as selected by the user. Proposed: Svelte + TypeScript for the UI, SQLite for local state, a Rust HTTP engine, a Windows evaluation of `librqbit` for BitTorrent, and Rodio/Symphonia for audio. Prove relevant behavior before committing to engines or advertised codecs. Proposed support baseline: Windows 11 x64. Use a shared theme with light and dark variants.
- **Public release:** GPL-3.0 is the user's choice for the project code. Review dependency compatibility and document how to obtain the corresponding source for distributed builds. Proposed: free distribution via NSIS on GitHub Releases. Use original or appropriately licensed assets and record their terms separately. Decide Windows installer signing before publishing M1; do not present an unsigned build as trusted.
- **Standing rules:** No telemetry, no upload of music-library metadata, no access-control bypass, and no redistribution without permission. Document network contacts and peer-to-peer IP visibility; uploading may occur before a torrent finishes. Don't log or commit credentials, sensitive links, local media, or personal paths. Run builds and tests in the real repository and report checks that could not be verified. Publish via GitHub Actions when authorized.

## Roadmap and acceptance gates

| Milestone | User test |
|---|---|
| M0 — Source-only shell | A Tauri window opens from source; switch between Downloads and Music and confirm the theme survives restart. Source is in a public GitHub repo. No installer. |
| M1 — Direct downloads / first preview | Download over HTTP(S), pick a save folder, pause/resume where supported, retry, and restore the queue after restart. Verify a clean install and basic uninstall before publishing a preview installer. |
| M2 — GitHub and Archive | Select a release asset, download a tag's source ZIP, and queue only selected files from an Archive item. |
| M3 — Speed and limits | Compare single and parallel transfers, confirm file integrity and resume behavior, test the speed cap and fallback for hosts without ranges. |
| M4 — Torrents | Open a magnet and a `.torrent`, select files, recover after a restart, and verify visible upload/seeding behavior. |
| M5 — Music library | Import a folder, search and browse it, and remove it from the index without touching the audio files. |
| M6 — Music playback | Play local files, reorder playlists, check seek/shuffle/repeat and media controls, and switch to Downloads while playing. |
| M7 — Stable v1.0 | Validate the full app, a fresh install, an update from a preview, and uninstall. Tag and announce only after approval. |

**Later:** Equalizer, ReplayGain, gapless playback, smart playlists, detachable mini-player, tag editing, browser extensions, private GitHub repos, and GitHub Actions artifacts.

## M0 brief (accepted)

Check Git, Node.js and the Windows Tauri/Rust prerequisites. Prepare the minimal Svelte/TypeScript and Rust app shell, `.gitignore`, and README/ROADMAP/CHANGELOG/PRIVACY/license. Establish the first commit and public remote under the user's chosen GitHub owner. Deliver a ZIP overlay and pasteable PowerShell steps. No download or music engine, installer, or release tag in M0.

**Name screen:** Velnaru is the chosen name. Direct GitHub repository search returned zero results at planning time; web results did surface an EVE Online character. The Store page did not return readable search results. Domain availability and exact/similar-mark database searches are not confirmed. This is a preliminary screen, not trademark clearance; no domain purchase is needed for M0.
