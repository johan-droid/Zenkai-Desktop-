# Zenkai Desktop — Architecture Overview

**Document Version:** 2.0.0
**Scope:** High-level Zenkai 2 dual-runtime system topology (Rust-native desktop host + preserved Electron fallback).

---

## 1. System Topology

During the final qualification phase of the Zenkai 2 migration, the repository houses **two desktop runtimes** sharing one React 19 frontend (`src/renderer/`) and aligned IPC contracts (`src/shared/ipc-contract.ts`):

```text
┌─────────────────────────────────────────────────────────────────────────┐
│                           Operating System                              │
├─────────────────────────────────────────────────────────────────────────┤
│                                                                         │
│   ┌─────────────────────────────────────────────────────────────────┐   │
│   │               Shared React 19 Frontend (39 pages)               │   │
│   │        src/renderer/src/  •  out/renderer/  •  window.zenkai    │   │
│   └───────────────┬─────────────────────────────────┬───────────────┘   │
│                   │                                 │                   │
│   ┌───────────────▼───────────────┐ ┌───────────────▼───────────────┐   │
│   │   Rust-Native Runtime (2.0)   │ │  Electron Shell (Preserved)   │   │
│   │        (rust/crates/*)        │ │   (src/main/, src/preload/)   │   │
│   │                               │ │                               │   │
│   │ • zenkai-ui: Tao + Wry        │ │ • Main process lifecycle      │   │
│   │   (WebKitGTK 4.1 / WebView2 / │ │ • Preload contextBridge       │   │
│   │   WKWebView), AppCore,        │ │ • Local proxy (server/*.js)   │   │
│   │   TaskSupervisor, bridge/     │ │ • electron-updater & OTA      │   │
│   │ • zenkai-core: SQLite v7,     │ │ • Downloads & Discord RPC     │   │
│   │   SSRF/URI/SHA, Ed25519       │ │ • Hardware decoding switches  │   │
│   │   updater, keyring, flock     │ │   (VA-API/D3D11/VideoToolbox) │   │
│   │ • zenkai-api: resilient HTTP  │ └───────────────────────────────┘   │
│   │ • zenkai-media: libmpv ("sw") │                                     │
│   │   & HTTP/HLS downloader       │                                     │
│   │ • zenkai-gpu: wgpu 23 + policy│                                     │
│   └───────────────────────────────┘                                     │
│                                                                         │
└─────────────────────────────────────────────────────────────────────────┘
```

- **Primary migration target:** `rust/` (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`).
- **Fallback retained intact:** Electron `45.3.2` (`src/main/`, `src/preload/`, `server/`), not to be retired until controlled physical Linux qualification (M8-C) passes and retirement is explicitly authorized.
- **IPC contract alignment:** `src/shared/ipc-contract.ts` defines both `IpcContract` and `RustIpcContract`; `rust/crates/zenkai-ui/src/webview.rs` injects the compatible `window.zenkai` facade; `tests/unit/rust-ipc-contract.test.ts` checks parity mechanically.

---

## 2. Core Architectural Principles

1. **Security-First Process Isolation**:
   - Neither runtime exposes raw Node.js or unrestricted OS primitives to the renderer.
   - Electron enforces `nodeIntegration: false`, `contextIsolation: true`, `sandbox: true`, and `webSecurity: true`.
   - Rust enforces typed `IpcCommand` dispatch, `is_trusted_ipc_origin`, strict `api:fetch` path/method allow-lists, SSRF guards, and secret redaction.
2. **Zero-Mock Production Integrity**:
   - Live queries hit authentic upstream endpoints; offline fallback uses bundled authentic snapshots (`public/home-data.json`, `public/anime-mapping.json`), enforced by `pnpm release:check`.
3. **Resilient Fail-Closed Updating**:
   - Rust releases (`rust-v*`) use detached Ed25519 manifests (`ed25519-dalek 3.0`), SHA-256/512 checks, fsync durability, playback deferral, and `.prev.bak` rollback on failed health probes.
   - Electron releases (`v*`) use `electron-updater` feeds (`latest*.yml`, `SHA256SUMS.txt`).
4. **Honest Hardware & Fallback Boundaries**:
   - `zenkai-gpu` reports actual capability/metrics without faking physical verification. `libmpv` currently renders via `"sw"` CPU RGBA buffers rather than zero-copy GPU presentation.
   - Enhancement failures always fall back safely to standard software rendering so video playback continues.

---

## 3. Related Documentation

- [Electron Architecture](ELECTRON_ARCHITECTURE.md) — Electron sandbox, preload, and IPC model
- [Production Data Flow](PRODUCTION_DATA_FLOW.md) — Discovery, HLS proxying, and AES-128 decryption
- [Update Architecture](UPDATE_ARCHITECTURE.md) — Dual-track update overview
- [Rust Migration Index](../migration/README.md) — Authoritative migration status, checklist, and historical audits
- [Historical Iced PoC Architecture](SYSTEM_ARCHITECTURE.md) — Superseded Phase 7 Iced `0.13.1` architecture note
