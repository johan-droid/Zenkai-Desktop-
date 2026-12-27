# Zenkai Desktop — Dependency Inventory (HEAD `1a4afbe`)

> [!NOTE]
> **Historical Snapshot:** Point-in-time inventory captured at `1a4afbe`. Subsequent updates (e.g., `getrandom 0.4` in `zenkai-core`, current M8-B CI baseline) are reflected in `rust/Cargo.toml`, `package.json`, and the root [README.md](../../README.md).

## 1. Rust Workspace Crates (`rust/Cargo.toml`, v1.3.0)

| Crate | Purpose | Internal Deps | Key External Deps |
|---|---|---|---|
| `zenkai-core` | Core storage (SQLite v7), settings, Electron/LevelDB/IndexedDB migration, SSRF & path security, Ed25519 updater, OS keyring, Discord RPC, Linux OS hooks, platform probing | None | `anyhow`, `base64`, `ed25519-dalek 3.0`, `flate2`, `keyring 3.6`, `reqwest 0.12 (rustls-tls)`, `rusqlite 0.43 (bundled)`, `snap 1.1`, `serde`, `serde_json`, `sha2`, `tar`, `thiserror 2.0`, `tokio 1.42`, `tracing`, `tracing-subscriber`, `url`, `zip 9.9`, Linux: `zbus 4.4` |
| `zenkai-api` | External API clients (AniList, TMDB, Movies, Manga, Novel, Stremio, Auth, Social, Schedule, Shield) | `zenkai-core` | `anyhow`, `once_cell`, `reqwest`, `serde`, `serde_json`, `sha2`, `tokio` |
| `zenkai-media` | libmpv dynamic binding (`libloading`), SRT/ASS subtitle parsers, resumable HTTP & HLS VOD downloader | `zenkai-core` | `anyhow`, `libloading 0.8`, `reqwest`, `serde`, `thiserror`, `tokio`, `url` |
| `zenkai-gpu` | wgpu adapter probe, Anime4K presets + CNN x2M shaders, live upscaler with fallback | None | `anyhow`, `serde`, `wgpu 23.0` |
| `zenkai-ui` | Tao + Wry desktop host, custom protocol (`zenkai-app://`), IPC bridge, novel reader facade | `zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu` | `anyhow`, `serde`, `serde_json`, `tao 0.38`, `tokio`, `tracing`, `url`, `wry 0.58`, Linux: `cairo-rs 0.22`, `webkit2gtk 3.1` |

Dependency graph is strictly acyclic (DAG): `zenkai-ui → {zenkai-api, zenkai-media, zenkai-gpu, zenkai-core}`, `{zenkai-api, zenkai-media} → zenkai-core`, `zenkai-gpu` standalone.

## 2. Electron / Node Dependencies (`package.json`, v1.3.0)

### Keep (Frontend / Build / QA)
- `react`, `react-dom`, `react-router-dom`, `framer-motion`, `lucide-react`, `qrcode.react`, `gifenc`, `falling-snow`, `hls.js`, `anime4k-webgpu`, `@supabase/supabase-js`, `zod`
- Dev: `vite`, `@vitejs/plugin-react`, `tailwindcss`, `@tailwindcss/vite`, `typescript`, `eslint`, `prettier`, `vitest`, `@playwright/test`, `@webgpu/types`

### Electron-Only (Candidates for M8 Retirement Once Exit Criteria Met)
- `electron` (`45.3.2`) — desktop shell runtime
- `electron-builder` (`26.18.0`) — Electron packager
- `electron-vite` (`^6.0.0`) — Electron multi-target bundler (note: renderer build switches to plain Vite in M8)
- `electron-updater` (`6.8.11`) — replaced by `zenkai-core::updater`
- `@xhayper/discord-rpc` (`^1.5.1`) — replaced by `zenkai-core::discord_rpc`

## 3. Standalone Node Components Outside Desktop Binary
- `server/*.js` (16 files): standalone streaming/metadata resolvers & SSRF helper (legacy proxy/web reference; do not delete without confirming web/test usage).
- `services/update-control/`: independent backend microservice for rollout governance and webhook ingestion. Keep intact.

## 4. Security Audit Note
`cargo-audit` is installed at `/home/ashutoshsahoo/.cargo/bin/cargo-audit` and will be executed during M7 security hardening and M9 final qualification.
