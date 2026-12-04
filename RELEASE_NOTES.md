# Velnaru 0.3.0 — GitHub and Internet Archive (draft)

- **GitHub:** Paste a public repository link to choose a release and its files, or switch to Tags to download a source ZIP without a published release.
- **Internet Archive:** Paste a public item link, search its file list, and select individual files or all selectable files. The picker shows the selected count and known size before you choose a destination.
- Both sources use the existing download queue. Direct file links still open Save As. An existing file is never overwritten.

This is a Windows preview. No sign-in is supported; the GitHub public API can rate-limit requests. Internet Archive entries are saved by filename in the selected folder. If a filename would collide, choose another folder or select the conflicting entries separately. Torrents, music playback, and an automatic updater are not included.

Before publishing: pass the Windows source and installed-app checks, then dry-run the GitHub Actions packaging workflow. Publish the tested CI-built assets only after explicit approval. The installer will be unsigned; include a checksum and matching source and third-party notices. Do not reuse the 0.2.0 installer or publish binaries for the source-only 0.2.1 tag.
