# Zenkai Desktop — Security Audit & Engineering Controls (Phase 8.2)

**Date:** `2026-12-07` | **Branch:** `feat/rust-poc` | **Audit Tool:** `cargo-audit` + Manual Security Review

---

## 1. Dependency Vulnerability Audit (`cargo audit`)

- **Command**: `cargo audit --file rust/Cargo.lock` (`1627` RustSec advisories, `599` locked dependencies).
- **Resolved Vulnerabilities**:
  - `RUSTSEC-2026-0459` (C SQLite CVE-2026-119375) resolved via `rusqlite 0.43.0` (`libsqlite3-sys 0.40.0`).
  - `RUSTSEC-2026-0620` (`curve25519-dalek 4.1.3` AVX-512 bug introduced by `ed25519-dalek 2.2.0`) resolved immediately by upgrading to `ed25519-dalek 3.0.0` (`curve25519-dalek 5.1.0`).
- **Current Result**: **0 known vulnerabilities (exit code `0`)**.
- **Allowed Transitive Warnings (`12`)**: From upstream `iced 0.13` / `winit` / `zbus` (`lru 0.12.5` `RUSTSEC-2026-0253`/`0002` inside `iced_glyphon`, plus unmaintained crates `instant`, `paste`, `pin-utils`, `rustybuzz`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive`). Exploiting `lru::pop`/`IterMut` requires direct caller panics/mutable iteration inside glyph cache paths not reachable from user input, tracked for upstream Iced `0.14` migration.

---

## 2. Network, SSRF & Path Security

| Surface | Control | Implementation | Verification |
|---|---|---|---|
| **URL Scheme & Private IP Guard** | Rejects non-`https` (`file://`, `javascript:`, `http://`, UNC), `localhost`, metadata hosts, and RFC1918 / loopback / ULA / link-local / CGNAT / IPv4-mapped IPv6 before DNS and after DNS lookup | `zenkai-core::security::validate_external_url`, `assert_safe_url`, `is_private_ip` | `blocks_ssrf_and_unsafe_schemes`, XTest E2E `p7_e2e_08` (`Blocked URL` on `http://127.0.0.1/...`) |
| **HTTP Redirect SSRF Defense** | Updater & downloader disable automatic redirects (`Policy::none()`) and manually resolve + validate every redirect `Location` (`<=5` hops) with async DNS resolution (`assert_safe_url`); `zenkai-api::safe_http_client` enforces `Policy::custom` (`validate_external_url`) | `send_ssrf_safe_get`, `build_ssrf_safe_client`, `safe_http_client` | `blocks_ssrf_redirect_hops`, `rejects_ssrf_media_urls` |
| **Bounded Streaming** | Rejects oversized `Content-Length` and aborts mid-stream over limits (`MAX_UPDATE_BYTES = 512 MiB`, `MAX_MEDIA_BYTES = 4 GiB`, `MAX_PLAYLIST_BYTES = 8 MiB`, `32 MiB` reader page cap) | `read_response_bytes_bounded`, `downloader.rs`, `fetch_image_bytes` | Streaming unit assertions + bounds guards |
| **Download & Novel Path Containment** | Strips traversal/control chars, rejects >10 MiB novels, rejects symlinks resolving to uncanonical/blocked extensions, and validates canonical paths inside allow-listed bounds | `safe_join_within`, `sanitize_filename`, `validate_open_path` (blocks `.sh`/`.exe`/`.AppImage`/etc.) | `enforces_path_containment_and_blocks_executables`, `novel::tests::parses_markdown_and_adversarial_html_novels_safely` |
| **Adversarial Novel HTML Sanitization** | State-machine text extractor strips HTML comments, `<script>`/`<style>`/`<noscript>`/`<iframe>`/`<object>`/`<embed>`/`<svg>`/`<template>`/`<head>` (including spaced `</ script >` and unclosed EOF tags), quoted `>` in attributes, unclosed trailing tags, decodes named/numeric entities once (no double-unescape), and strips control chars + `\u{202E}` | `zenkai-ui::novel::strip_html_to_text` (`read_local_novel`) | `novel::tests::parses_markdown_and_adversarial_html_novels_safely`, Xvfb E2E `p81_e2e_02_novel_adversarial_sanitized.png` |
| **Pre-v5 Migration Safety** | Checkpoints WAL and copies existing `0 < ver < 5` SQLite DB to `<db>.pre-v5-from-v{ver}.bak` before idempotent schema v5 migration | `zenkai-core::storage::Storage::open_file` | `tests/sqlite_v5_migration.rs` |

---

## 3. Secrets, Authentication & Native Safety

- **Verified-Before-Store Keyring**: `keyring 3.6` (`org.freedesktop.secrets` SecretService on Linux, Credential Manager on Windows, Keychain on macOS). In Phase 7, `ConnectAnilistToken` verifies the bearer token via `fetch_anilist_viewer` **before** persisting `"anilist_token"` into the OS Keyring; invalid tokens (`401`) are rejected without storing stale secrets. Supabase auth tokens (`"supabase_token"`) use `.secure(true)` password input and `keyring_store::delete_secret` on sign-out.
- **No Plaintext Secrets / Logs**: API tokens are omitted from SQLite (`kv_settings`), logs (`tracing`), and UI state serialization. Community post creation sanitizes control characters, enforces length bounds (`3..120` title, `3..2000` body), and fails closed if unauthenticated.
- **Updater Fail-Closed Ed25519 Integrity & Rollback**: `verify_signed_manifest` embeds `EMBEDDED_UPDATE_PUBLIC_KEY_B64` (private signing key is never bundled) and rejects unsigned, digest-only, modified, expired, replayed (`manifest_seq`), wrong-platform/arch, or downgrade manifests. `verify_staged_binary_sha256` validates staged bytes before `stage_and_activate_update` + `.prev.bak` rollback on failed `--probe` (`tests/updater_acceptance.rs`).
- **Remaining Security Limitation**: Local release signing key ceremony is decoupled from the repo; production OTA key rotation requires provisioning the offline release signing key in CI secrets.

---

## 4. Defect Register (Phase 7 Audit & Resolution)

| ID | Sev | Module | Root Cause | Fix & Regression Test |
|---|---|---|---|---|
| **P0-1** | High | `Cargo.lock` / `rusqlite` | `libsqlite3-sys 0.30.1` vulnerable to `RUSTSEC-2026-0459` | Upgraded `rusqlite` → `0.43.0` (`libsqlite3-sys 0.40.0`); `cargo audit` = `0` vulns |
| **Electron Fallback Path Resolution (`P7.1 Fix`)** | High (Usability/Reliability) | `zenkai-ui::main` | Hardcoded developer username path `/home/.../Zenkai-Desktop-1.0.0-x86_64.AppImage` | Replaced with `ZENKAI_FALLBACK_BIN`, `$HOME/Applications/Zenkai/Zenkai-Desktop.AppImage`, and standard Linux paths |
| **Updater Lifecycle Integration Test (`P7.1 Closure`)** | High (Release Gate) | `zenkai-core::updater` | Prior shell script swapped files via `cp`/`mv` without failing health checks | Added `tests/updater_acceptance.rs` exercising `.part` interruption, digest fail, exit-`134` health fail rollback, and SQLite v5 `quick_check` |
| **P0-2** | High | `updater.rs`, `downloader.rs` | Raw `reqwest::Client` allowed HTTP/private redirect hops & unbounded `.bytes()` buffering; `download_and_verify_update` allowed `None/None` hashes | Added `send_ssrf_safe_get`, `read_response_bytes_bounded`, `safe_join_within`, required digest in updater, staged activation/rollback (`rejects_ssrf_media_urls`, `updater_staged_activation_and_auto_rollback_work`) |
| **P1-1** | Med | `storage.rs`, `zenkai-ui` | Repeated `SelectEpisode`/`OpenMangaChapter` farmed duplicate +50/+25 XP; Manga page progress not saved; `ConnectAnilistToken` wrote unverified token to keyring | Added `ascension_rewards` + `manga_progress` SQLite v4 tables; `record_unique_ascension_reward`; verified token before keyring store (`unique_ascension_reward_prevents_xp_farming_and_saves_manga_progress`, `ui_persists_state_across_restart_and_window_resize`) |
| **P1-2** | Med | `migration.rs` | Repeated Electron migration re-applied `settings.json` over newer Rust edits and lacked pre-migration DB backup & watchlist/history import | Added `.pre-migration.bak`, SHA-256 `migration_history`, `watchlist.json` + `history.json` import (`migration_creates_backup_and_is_idempotent_across_restarts`, XTest E2E) |
| **P1-3** | Med | `zenkai-gpu`, `zenkai-ui` | Stacked Anime4K presets (`ModeA`/`B`/`C`/`AA`/`Denoise`) missing; `AppSettings` defaulted to `modeA` (~9.4 FPS on RADV RENOIR) instead of real-time `fast` | Extracted & implemented all 6 presets (`anime4k_presets.rs`, `anime4k_runner.rs`), defaulted `upscale_mode="fast"` (`executes_all_anime4k_presets_on_real_gpu`, 21 Chrome vs Rust comparisons) |
