# Account Synchronization, Authentication & `zenkai-api` Qualification Report

**Branch**: `integration/web-upstream-202612`
**Scope**: Agent 2 Phase 2 Implementation (owned files only)

## 1. Summary of Implemented Fixes

### 1.1 Renderer Auth, Account Isolation & LWW Sync
- [src/renderer/src/context/AuthContext.tsx](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/src/renderer/src/context/AuthContext.tsx)
  - Stopped `supabase.auth.onAuthStateChange` from calling `resetProfileStore()` and `clearAscensionCache()` whenever `session` is `null` (`INITIAL_SESSION` for guests/offline users or expired sessions). Local guest/offline profile and Ascension XP/quests are now preserved across offline startups and session expiries.
  - On expired/revoked refresh token errors in `getSession()`, clears only the broken auth session (`supabase.auth.signOut({ scope: 'local' })`) and surfaces a non-destructive notice without erasing local library, profile, or Ascension data.
  - Replaced blind `pushWatchHistory(user.id)` in `signOut()` with two-way `syncNow(uid)` (pull-and-merge before push; aborts push if pull fails) followed by `clearAccountLocalData(uid)` so signing out on an empty/stale device cannot overwrite non-empty cloud state and User A's local data cannot leak into User B.
  - Wired `prepareAccountSwitch(user.id)` across `getSession()`, `onAuthStateChange`, `signIn()`, and `signUp()` so switching from User A to User B clears User A's account-scoped `localStorage` keys (`zk:history`, `zk:list`, `zk:custom_lists`, `zk:reading:v1`, `zk:cloud:last_sync`, `zk:watchlist_private`, `zk_my_sent_msgs`, `zk:username_chosen:<userA>`) before loading User B's profile/sync, while preserving guest data on Guest -> User A first sign-in.
  - Stripped leading `?`/`#` in `onAuthCallback` so both query and fragment OAuth payloads parse reliably.
- [src/renderer/src/lib/sync.ts](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/src/renderer/src/lib/sync.ts)
  - Added structured error classification (`classifySyncError` / `SyncErrorCode`: `not_authenticated`, `session_expired`, `network`, `rls_denied`, `schema_missing`, `config_missing`, `unknown`) checking resolved `SUPABASE_URL` / `SUPABASE_ANON_KEY` instead of raw `import.meta.env.VITE_SUPABASE_*`, preventing false "Cloud is not configured" errors from masking real 401/network/RLS errors.
  - Added `ACTIVE_USER_KEY`, `clearAccountLocalData`, and `prepareAccountSwitch` with safe `StorageEvent` guards for non-DOM environments.
  - Tightened `pullWatchHistory` watchlist merge to strict Last-Write-Wins (`updatedAt ?? addedAt`, using `progress` only as a tie-breaker when timestamps match) and ensured failed pulls never modify `localStorage`.
  - Hardened `checkDailySync` to run `prepareAccountSwitch(userId)` before checking `LAST_SYNC_KEY` so User A's recent sync timestamp never causes User B's daily sync to be skipped.
- [src/renderer/src/lib/library.ts](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/src/renderer/src/lib/library.ts)
  - Updated `applyRemote` to spread `...old` (preserving `favorite` and `customLists`), respect LWW (`old.updatedAt > e.updated`), and avoid deleting `zk:history` entries whose local timestamp `oldHist.t` is newer than the remote AniList update.

### 1.2 OAuth / Deep-Link Callback Token Extraction
- [src/main/protocol.ts](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/src/main/protocol.ts)
  - Updated `handleDeepLink` to extract `token`, `access_token`, and `refresh_token` from both URL query parameters and `#` URL fragments for `zenkai://auth` / `zenkai://auth/callback`, enforcing length limits and never logging raw URLs or tokens.
- [rust/crates/zenkai-core/src/platform.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/platform.rs)
  - Updated `parse_deep_link` to parse `?token=`, `?access_token=`/`?refresh_token=`, and `#access_token=`/`#refresh_token=` on `zenkai://auth` deep links without exposing tokens.

### 1.3 `rust/crates/zenkai-api/` Integrity & Security Hardening
- [rust/crates/zenkai-api/src/anime_stream.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/anime_stream.rs)
  - Fixed clippy `doc_lazy_continuation` and `needless_borrow` errors.
  - Restored `test_hooks::override_base()` lookup under `#[cfg(feature = "test-local-fixtures")]`.
  - Gated relaxed `ZENKAI_API_DEFAULT` URL validation behind `cfg(any(debug_assertions, test, feature = "test-local-fixtures"))` so release builds validate with `validate_external_url` and fail closed to `DEFAULT_ZENKAI_API_BASE`.
  - Bounded `proxy_fetch_asset` body reads to `32 MiB` via `read_response_bytes_bounded(resp, 32 * 1024 * 1024)`.
- [rust/crates/zenkai-api/src/lib.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/lib.rs)
  - Declared `pub mod home;`, `pub mod progress;`, and `pub mod schedule;` with public re-exports and added shared `build_api_url` (validating/percent-encoding path segments) and `redact_error_snippet`.
- [rust/crates/zenkai-api/src/auth.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/auth.rs)
  - Awaited `logout()` HTTP POST request (`send().await?`), enforced `assert_safe_url` and non-empty token checks on all endpoints, added serde camelCase aliases (`expiresAt`, `displayName`, `avatarUrl`, `createdAt`), and ensured tokens are never echoed in error strings.
- [rust/crates/zenkai-api/src/library.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/library.rs)
  - Replaced unencoded `:kind`/`:mediaId` string replacement with `build_api_url` path-segment validation/encoding and enforced `assert_safe_url` and non-empty token checks.
- [rust/crates/zenkai-api/src/progress.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/progress.rs)
  - Fixed syntax error at line 12 (`Option{u32}` -> `Option<u32>`), added `get_continue_watching`, `save_progress`, `remove_progress`, `clear_progress`, and `user_sync` (`/api/v1/user/sync`), and enforced `assert_safe_url` + safe path-segment construction.
- [rust/crates/zenkai-api/src/home.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/home.rs) & [rust/crates/zenkai-api/src/schedule.rs](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/schedule.rs)
  - Enforced `assert_safe_url`, used `build_api_url` for `:id` in `schedule::sync_anime`, and conditionally attached `bearer_auth` only when a non-empty token is provided.

---

## 2. Verification Results (Honest Scope)

### Unit & Static Checks Executed (Offline / Mocked Transport)
- `cargo clippy --manifest-path rust/Cargo.toml -p zenkai-api -p zenkai-core --all-targets -- -D warnings` — **PASSED** (0 warnings).
- `cargo clippy --manifest-path rust/Cargo.toml -p zenkai-api --no-deps --features test-local-fixtures --all-targets -- -D warnings` — **PASSED** (0 warnings).
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-api -- --test-threads=2` — **PASSED** (19 unit tests, 4 provider acceptance tests, 3 security regression tests; total 26 passed).
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-api --features test-local-fixtures -- --test-threads=2` — **PASSED** (26 passed).
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-core -- --test-threads=1` — **PASSED** (43 unit tests including `platform::tests::parses_legacy_token_and_oauth_access_token_deep_links`, plus 4 `electron_chromium_migration`, 2 `sqlite_v5_migration`, and 5 `updater_acceptance` integration tests). Note: running `zenkai-core` tests with `--test-threads=2` previously hit a pre-existing SQLite lock contention between two parallel migration tests (`migration_creates_backup_and_is_idempotent_across_restarts` and `electron_dry_run_migration_handles_duplicates_malformed_and_unsupported_idempotently`), so `--test-threads=1` was used for `zenkai-core`.
- `npx vitest run tests/unit/auth-sync-safety.test.ts tests/unit/protocol.test.ts tests/unit/upstream-parity-sync.test.ts` — **PASSED** (3 files, 49 tests: 8 in `auth-sync-safety.test.ts`, 10 in `protocol.test.ts`, 31 in `upstream-parity-sync.test.ts`). Note: `supabase.from(...)` and `electron` IPC/window objects are mocked in unit tests.
- `pnpm typecheck` — **PASSED** (0 TypeScript errors).
- `pnpm lint` — **PASSED** (0 ESLint errors).

### Real Upstream Backend Status (Not Exercised Live)
- **Live upstream `/api/v1/auth/*`, `/api/v1/user/library/*`, `/api/v1/user/progress/*`, `/api/v1/user/sync`, and live Supabase account login/push/pull were NOT exercised against a real authenticated user session** in this phase because no user credentials or live upstream auth backend instance were provided.
- **Unwired cross-layer boundary (outside owned files)**: `rust/crates/zenkai-ui/src/bridge.rs`, `rust/crates/zenkai-ui/src/webview.rs`, `src/main/ipc/`, `src/preload/index.ts`, and `src/shared/ipc-contract.ts` were intentionally left unmodified per file ownership rules; wiring `zenkai-api` auth/library/progress/sync endpoints through IPC and migrating renderer auth tokens out of `localStorage` into OS keyring / HttpOnly cookie storage remains required before end-to-end upstream `ddd7726` auth & sync parity is live in the desktop shell.
