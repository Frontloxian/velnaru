# Velnaru 0.4.0 — Download speed and notifications

- Large compatible HTTP(S) downloads can use up to three parallel byte-range requests. Velnaru verifies each range against the original file and falls back to one stream when needed.
- **Downloads → Download settings** lets you turn parallel transfers off, set a speed cap, and enable or disable Windows completion notifications. The settings are remembered between launches.
- A notification is requested only after a download finishes successfully. Windows can suppress banners depending on your device settings.

This unsigned Windows preview still runs one queue item at a time. A speed cap uses one stream. Torrents, saved sets, music playback and an automatic updater are not included yet.
