# Zenkai Desktop — Security & Data Integrity Acceptance Report

**Date:** 2026-12-08  
**Scope:** SSRF, Redirects, Path Traversal, Subtitles, Updater Signatures, Keyring, SQLite Transactions & Migrations.

---

## 1. Security Controls Verification

| Security Control | Implementation & Audit Evidence | Test / Command Evidence | Status |
|---|---|---|---|
| **SSRF & Scheme Filtering** | `zenkai_core::validate_external_url` & `assert_safe_url` block `localhost`, `127.0.0.1`, `::1`, `10.0.0.0/8`, `169.254.169.254`, `file://`, `javascript:`. **Fixed during audit:** `resolve_api_relative_url` in `anime_stream.rs` no longer prefixes `https://zenkaii.pages.dev/` onto `file:///etc/passwd` or non-HTTP(S) schemes. | `blocks_ssrf_and_unsafe_schemes`, `rejects_ssrf_media_urls`, `rejects_ssrf_and_unsafe_urls_in_stream_and_subtitle_payloads` | **PASS** |
| **HTTP Redirect Validation** | `safe_http_client()` attaches `Policy::custom` validating every redirect hop via `validate_external_url` (max 5 hops). | `blocks_ssrf_redirect_hops` | **PASS** |
| **Path Traversal & Safe File Open** | `safe_join_within`, `sanitize_filename`, `validate_open_path` enforce canonical root containment and reject `..`, UNC paths, and executables. | `enforces_path_containment_and_blocks_executables` | **PASS** |
| **Malicious Novel HTML & Subtitles** | Novel HTML parser strips `<script>`/`<style>`/entities (`MAX_NOVEL_BYTES = 10 MiB`); `subtitles.rs` sanitizes SRT/ASS/VTT payloads. | `novel::tests::*` (3 fuzz/adversarial tests), `parses_and_sanitizes_srt_and_ass_subtitles` | **PASS** |
| **Updater Signature & Release Key Policy** | Ed25519 detached signature + SHA-256 + anti-downgrade + anti-replay + atomic swap + `--self-check` auto-rollback. Confirmed `cargo check --release -p zenkai-ui` **fails closed (`exit 101`)** when neither `ZENKAI_UPDATE_PUBLIC_KEY_B64` nor `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` is set. | `updater_acceptance` (2/2), `embedded_key_tests` (11/11), `gui_updater_live_https_server_roundtrip_and_rollback`, release fail-closed check | **PASS** |
| **Token Storage & Sensitive Logging** | AniList & Supabase tokens stored in OS Keyring (`keyring_store.rs`), not SQLite settings; `zenkai://` deep links redact tokens. | `os_keyring_roundtrip_when_secret_service_available`, `validates_deep_links` | **PASS** |
| **Download Integrity** | HLS VOD & resumable `.part` downloads (`downloader.rs`) verify SSRF-safe URLs and atomic completion. | `downloads_hls_and_resumes_partial_over_real_local_http` | **PASS** |

---

## 2. Data Integrity & SQLite Schema v7 Audit

| Scenario | Evidence | Status |
|---|---|---|
| **Fresh DB -> v7** | `Storage::open_file_with_recovery` creates tables v1–v7 cleanly, `quick_check == ok`. | **PASS** (`sqlite_v5_migration`) |
| **v1–v4 & v6 -> v7 Upgrade** | Pre-upgrade backups created; `watchlist`, `playback_progress`, `ascension_state`, `manga_progress`, `novel_progress`, `offline_chapters`, `user_identifiers` preserved. | **PASS** (`migrates_existing_v6_and_interrupted_v7_preserving_offline_chapters_and_identifiers`) |
| **Interrupted v7 Migration** | Pre-existing `movie_progress` table without `version = 7` marker completes idempotently without quarantine. | **PASS** (`migrates_existing_v6_and_interrupted_v7_preserving_offline_chapters_and_identifiers`) |
| **Corrupt DB Recovery** | Invalid SQLite header quarantined to `.db.corrupt.bak` and reinitialized cleanly. | **PASS** (`recovers_corrupt_sqlite_and_tracks_ascension`) |
| **Movie & Offline Cache Persistence** | `save_movie_progress`, `save_offline_chapter`, `upsert_media_metadata` persist across restarts. | **PASS** (`slice3_*`, `slice4_*`, `slice1_*`) |
