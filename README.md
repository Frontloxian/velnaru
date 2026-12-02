# Velnaru

Velnaru is a Windows download manager and local music player built with Tauri v2, Rust, Svelte and TypeScript. **M0 is a source-only shell**: it has two workspaces and a theme setting, but does not download or play files yet.

## Run the development shell

The initial support target is Windows 11 x64. Install Git, Node.js (current LTS), the stable MSVC Rust toolchain, Visual Studio C++ Build Tools with **Desktop development with C++**, and Microsoft Edge WebView2. See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for setup details.

```powershell
npm.cmd ci
npm.cmd run check
npm.cmd run tauri dev
```

Vite binds only to `127.0.0.1:1420` during development. Close the window to stop the app; use Ctrl+C in the terminal if the dev command is still running. The source repo is public, but there is no M0 installer. A public preview installer is planned after M1 testing.

See [ROADMAP.md](ROADMAP.md) and [PRIVACY.md](PRIVACY.md). Project code is licensed under [GPL-3.0](LICENSE). See [ASSETS.md](ASSETS.md) for the icon source and credits.
