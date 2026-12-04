# Velnaru

Velnaru is a Windows download manager and local music player built with Tauri v2, Rust, Svelte and TypeScript. **M2 adds public GitHub and Internet Archive file pickers** alongside direct HTTP(S) downloads. Torrents and the local music player are not yet available.

## Run the development shell

The initial support target is Windows 11 x64. Install Git, Node.js (current LTS), the stable MSVC Rust toolchain, Visual Studio C++ Build Tools with **Desktop development with C++**, and Microsoft Edge WebView2. See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for setup details.

```powershell
npm.cmd ci
npm.cmd run check
npm.cmd run tauri dev
```

Vite binds only to `127.0.0.1:1420` during development. Close the window to stop the app; use Ctrl+C in the terminal if the dev command is still running. The source repo is public. The M2 source build passed Windows acceptance. See [RELEASING.md](RELEASING.md) for CI packaging and publication.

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
