# Privacy

Velnaru has no account, telemetry, crash reporting, or update service. The M1 music view does not access any files. The selected theme is stored locally in WebView2.

## M1 direct downloads

- A request starts only after you select a destination or click Resume/Retry. Velnaru contacts the pasted HTTP(S) host and follows supported HTTP(S) redirects, which can include other hosts and CDNs. HTTPS-to-HTTP downgrades are refused. As with other downloads, servers and intermediaries can see connection metadata, and HTTP is not encrypted. No cookies or embedded URL credentials are used.
- Queue entries are stored in `downloads-v1.json` in `%LOCALAPPDATA%\com.loxianthepeak.velnaru`. This file is **not encrypted**. It can contain complete source URLs (including signed query strings), final redirected URLs used for resuming, local destination paths, transfer status and HTTP validators. Do not share it without reviewing it. Queue entries remain after completion in this preview.
- Until a transfer succeeds, its bytes sit in a `.velnaru-*.part` file beside the selected destination. Pending transfers are restored paused and do not make requests until resumed. Velnaru does not execute the downloaded files and adds the Windows Internet-zone marker when the filesystem supports it. Skipping or uninstalling the app does not remove downloaded files or their partials.
- The development webview loads from the local Vite server at `127.0.0.1:1420`. The npm and Cargo toolchains can contact package registries; the NSIS/WebView2 toolchain may fetch packaging prerequisites. These are not app telemetry.

## Future milestones

Use official service APIs, respect access controls and limits, and disclose new network contacts before release. Music metadata stays local. Before adding torrents, document tracker and peer connections, IP visibility, and uploads during downloads and seeding. Only include redistributable sample content and do not commit personal paths, credentials, or sensitive links.
