# Privacy

## M0 behavior

Velnaru has no account, analytics, crash reporting, or remote update checks. It saves only the selected theme using WebView2 local storage. It does not read music folders or transfer files.

Running from source starts a Vite server at `127.0.0.1:1420`; the dev webview uses that local address for app assets and hot reload. The npm and Cargo toolchains can contact package registries to obtain dependencies. Publishing source to GitHub is a separate developer action.

## Rules for future milestones

Use official service APIs for GitHub and the Internet Archive, respect access controls and limits, and disclose new network contacts before release. Music metadata stays local. Before adding torrents, document tracker and peer connections, IP visibility, and uploads that can occur during downloads as well as during seeding. Only include redistributable sample content and do not commit personal paths, credentials, or sensitive links.
