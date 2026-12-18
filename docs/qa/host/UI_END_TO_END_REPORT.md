# Agent 8 — UI & End-to-End UX Report (Physical Host QA)

- **Date (UTC):** 2026-12-18 (window 06:26Z–06:36Z)
- **Host session:** COSMIC Wayland (`wayland-1`) with XWayland `DISPLAY=:1`, 1920x1080 physical desktop
- **Candidate root:** `/home/ashutoshsahoo/Downloads/Zenkai Desktop`
- **Evidence root:** `artifacts/host-qa/20261218-055352Z/`
- **Screenshots:** `artifacts/host-qa/20261218-055352Z/screenshots/agent8-*.png` (20 files, 8.2 MB total)
- **Logs:** `artifacts/host-qa/20261218-055352Z/logs/agent8-*` (harness JSON + Playwright logs)

## 1. Candidate identity (verified before and after — unchanged)

| Artifact                      | SHA-256                                                            |
| ----------------------------- | ------------------------------------------------------------------ |
| `out/main/index.js`           | `fb27ae2ac3100aca3857556a0af812625e0df9ba4bf58291cc00feba1d6a3ad3` |
| `out/preload/index.js`        | `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e` |
| `out/renderer/index.html`     | `6c5f399cbfcee2ff3099322ee91955706da8b504d8bdfde857566cccd583dff0` |
| `rust/target/debug/zenkai-ui` | `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` |

No source edits, rebuilds, installs, commits, or pushes were made.

## 2. Isolation & method

All Electron launches used an isolated, throwaway profile; production paths (`~/.config/zenkai-desktop`, `~/.local/share/zenkai-desktop`, installed AppImage) were never opened or modified.

- **Env:** `HOME=/tmp/hostqa-agent8-home`, `XDG_CONFIG_HOME=/tmp/hostqa-agent8-cfg`, `XDG_DATA_HOME=/tmp/hostqa-agent8-data`, `XDG_CACHE_HOME=/tmp/hostqa-agent8-cache`, `TMPDIR=/tmp/hostqa-agent8-tmp`, `DISPLAY=:1`; `ELECTRON_RUN_AS_NODE`, `ZENKAI_WEB_URL`, `ZENKAI_MODE`, `ELECTRON_RENDERER_URL`, `WAYLAND_DISPLAY`, `XDG_SESSION_TYPE` unset.
- **Launch args:** `--no-sandbox --ozone-platform=x11 --user-data-dir=/tmp/hostqa-agent8-ud* out/main/index.js`.
- **Driver:** `@playwright/test` `_electron` (installed in `node_modules`) via ad-hoc harness scripts in `/tmp/hostqa-agent8-harness/`. The bundled renderer was loaded from `file:///…/out/renderer/index.html` (verified in Electron main log `UI loaded successfully`).
- **Temp cleanup:** all `/tmp/hostqa-agent8-ud*`, caches, and Playwright output dirs removed after the run; `/` free space restored from 2.0 GiB to 2.7 GiB; no Electron/Zenkai processes remain (verified with `ps`).
- **Fresh-profile baseline:** isolated profile starts as `Guest / Not signed in`, Lv 1, joined Oct 3 2026 (seeded showcase defaults), watchlist 1 saved (ONE PIECE), downloads 0. No real user data, tokens, cookies, or emails were displayed or captured. Screenshots show only application UI.

## 3. Flows exercised and measured results

### 3.1 IPC / preload bridge (run1, run2)

| Check                                           | Result                                                                                                                                                                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `window.zenkai.isDesktop`                       | `true`                                                                                                                                                                   |
| `window.require` / `window.process` in renderer | `undefined` / `undefined`                                                                                                                                                |
| Exposed bridge namespaces                       | `isDesktop, platform, settings, downloads, rpc, app, gpu, onPlaybackPause, onNotifyClick, onAuthCallback`                                                                |
| `zenkai.settings.get()`                         | `{ pauseOnClose: true, rpcEnabled: true }`                                                                                                                               |
| `zenkai.downloads.list()`                       | `[]` (`Array`)                                                                                                                                                           |
| `zenkai.app.version()`                          | **`45.3.2`** (expected `1.3.0` — see Defect D1)                                                                                                                          |
| Window mapped on X11                            | `xwininfo`: `0x600004 "Zenkai — Watch Anime Online Free in HD · Movies, Manga & Novels" … 1280x800+0+0 +320+152`; Electron `visible:true, minimized:false, focused:true` |

Note: an earlier probe (`run2`) reported `visible:false / minimized:true` immediately after `win.setViewportSize()`; the dedicated check without prior resize (`run3`) shows the window correctly mapped, visible, focused. Not a defect.

### 3.2 Route render sweep (run1, 1440x900 viewport)

Every route rendered non-blank with `#root` populated, `document.title` set (except D2), zero React error-boundary crashes, and zero broken images (`naturalWidth === 0` count = 0 on every route).

| Route                      | Title observed                                  | Buttons / imgs | Notes                                                                                                                       |
| -------------------------- | ----------------------------------------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `#/` (Landing)             | Zenkai — Watch Anime Online Free in HD…         | 2 / 5          | "What are you in the mood for?" category carousel, onboarding tip toast, theme toggle                                       |
| `#/home`                   | Zenkai — Watch Anime Online Free in HD…         | 171 / 115      | Desktop sidebar + header, hero carousel, shelves                                                                            |
| `#/trending`               | Trending — Zenkai                               | 46 / 27        | catalog renders                                                                                                             |
| `#/browse`                 | Browse — Zenkai                                 | 48 / 27        | filters (Genre/Format/Year/Season/Status) + grid                                                                            |
| `#/watchlist`              | My List — Zenkai                                | 18 / 3         | 1 seeded item (ONE PIECE Ep 1), filters                                                                                     |
| `#/movies`                 | Movies — Zenkai                                 | 38 / 144       | TMDB-backed sections; some 401 upstream fallbacks (graceful)                                                                |
| `#/manga`                  | Manga — Zenkai                                  | 27 / 27        | renders; 1 console error (upstream 404 mapping, expected)                                                                   |
| `#/novel`                  | Novels — Zenkai                                 | 21 / 4         | renders empty/offline state from 401 upstream                                                                               |
| `#/schedule`               | Schedule — Zenkai                               | 32 / 17        | renders                                                                                                                     |
| `#/profile`                | Profile — Zenkai                                | 42 / 3         | Guest profile, seeded showcase stats                                                                                        |
| `#/settings`               | Profile — Zenkai                                | 42 / 3         | same page; sections Desktop & Updates / Preferences / Ascension Quests / Watchlist / Cloud & Sync / AniList / About & Legal |
| `#/downloads`              | Offline Downloads — Zenkai                      | 22 / 3         | 0 active, 0 completed, "2.6 GB free"                                                                                        |
| `#/api/docs`               | **Offline Downloads — Zenkai** (stale — see D2) | 9 / 1          | content renders (Zenkai Player Embed, Live Embed Generator)                                                                 |
| `#/definitely-not-a-route` | Nothing here. — Zenkai                          | 19 / 4         | 404 page renders inside shell                                                                                               |
| `#/messages`               | Inbox & Messages — Zenkai                       | —              | auth empty state: "Sign in with your Google account…"                                                                       |
| `#/community`              | Community — Zenkai                              | —              | auth empty state: "Log in to message"                                                                                       |

### 3.3 Interactive controls

| Interaction                                                                                                                | Result                                                                                                                                                                                                                                                                                                                                                                      | Evidence                                                                  |
| -------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Search open via `Ctrl+K`                                                                                                   | Opens `[role=dialog][aria-label="Search anime"]`, input auto-focused, genre chips shown                                                                                                                                                                                                                                                                                     | run2/run3                                                                 |
| Search open via sidebar icon button (`title="Search (Ctrl + K)"`)                                                          | Opens dialog                                                                                                                                                                                                                                                                                                                                                                | run2                                                                      |
| Search open via `/` shortcut                                                                                               | Opens dialog                                                                                                                                                                                                                                                                                                                                                                | run2/run4                                                                 |
| Search close via `Escape`                                                                                                  | Works — overlay opacity→0 at 300 ms, element removed by ~1000 ms (Framer-Motion exit)                                                                                                                                                                                                                                                                                       | run3 `searchClose.afterEsc_300/1000`                                      |
| Search close via backdrop click                                                                                            | Works (dialog removed)                                                                                                                                                                                                                                                                                                                                                      | run3                                                                      |
| Search close via `Ctrl+K` toggle                                                                                           | Works                                                                                                                                                                                                                                                                                                                                                                       | run3                                                                      |
| Search live query `naruto`                                                                                                 | 12 real results rendered (Naruto, Naruto Shippuden, Boruto, …) from upstream AniList; dialog text confirms                                                                                                                                                                                                                                                                  | run2 `search.resultsText`, screenshot `agent8-05-search-modal.png`        |
| Search keyboard selection (`ArrowDown` + `Enter`)                                                                          | Closes dialog and navigates `#/home` → `#/anime/171630` ("THE ONE PIECE — Zenkai")                                                                                                                                                                                                                                                                                          | run4 `searchEnterNav`                                                     |
| Genre chip on `/anime/21` (`Action`)                                                                                       | Opens search modal seeded with genre filter; results listed; `Escape` closes                                                                                                                                                                                                                                                                                                | run4 `genreSearch`                                                        |
| Detail page `#/anime/21`                                                                                                   | Bundled local data renders: ONE PIECE, 87% AniList / 8.8, 1180 eps aired, 24 min, Toei Animation, Watch now / My List / Share, genre chips; no broken imgs                                                                                                                                                                                                                  | run2 `detail21`, screenshot `agent8-06-detail-21.png`                     |
| Browse card click                                                                                                          | Navigates `#/browse` → `#/anime/16498` ("Attack on Titan — Zenkai"); back control present                                                                                                                                                                                                                                                                                   | run2 `cardProbe`, screenshot `agent8-10-after-card-click.png`             |
| History back / forward (hash router)                                                                                       | `#/home` ← back; forward → `#/browse`                                                                                                                                                                                                                                                                                                                                       | run1 `probe.afterGoBackHash/afterGoForwardHash`                           |
| Browse scroll                                                                                                              | `window.scrollY` 900, `scrollHeight` 3896 > viewport 900; no layout failure                                                                                                                                                                                                                                                                                                 | run2 `scroll`                                                             |
| Watch page `#/watch/21`                                                                                                    | Renders full player shell: ONE PIECE Ep 1, 24:37 duration, episode list (1–25 of 1180), SUB/DUB, server selector (MegaPlay / MegaPlay Embed 2 / TryEmbed), first-run tutorial popover (Step 1 of 5, Skip tutorial / Next); **one `<video>` reached `readyState=4`, 1440x1080, duration 1478 s, `error=null`, `paused=true`** (stream metadata loaded; autoplay not started) | run3 `watch`, screenshot `agent8-12-watch-player-9s.png`                  |
| Theme toggle (landing `ThemeToggle`, aria-label "Switch to light theme")                                                   | `dark → light → dark`; `html.className` flips, `localStorage["zenkai-theme"]` updates, aria-label updates                                                                                                                                                                                                                                                                   | run4 `landingTheme`, screenshot `agent8-14-landing-light-theme.png`       |
| Settings → Preferences tab → Theme Dark/Light buttons                                                                      | `Light` click → `html.className=light`, `aria-pressed` flips (`Dark=false Light=true`), localStorage `light`, toast "Light theme on"; `Dark` click restores                                                                                                                                                                                                                 | run4 `settingsTheme`                                                      |
| Release channel STABLE/BETA                                                                                                | `aria-pressed` reflects current (`STABLE=true`); present                                                                                                                                                                                                                                                                                                                    | run2/run3                                                                 |
| First-run changelog modal                                                                                                  | Opens on fresh profile, `Continue` dismisses, dismissal persists across restart                                                                                                                                                                                                                                                                                             | E2E `integrated-renderer.spec.ts` PASS                                    |
| Home hero pager layout                                                                                                     | Pager visible, shelves below hero (above-fold gap)                                                                                                                                                                                                                                                                                                                          | E2E `home-layout.spec.ts` PASS                                            |
| 10 workflow gates (boot, nav, search, catalog, settings/GPU, downloads, ascension, manga/novel, GPU diagnostics, schedule) | All pass                                                                                                                                                                                                                                                                                                                                                                    | E2E `qa-workflows.spec.ts` 10/10 PASS                                     |
| Movies Coming Soon filter + Watch Order modes                                                                              | Pass                                                                                                                                                                                                                                                                                                                                                                        | E2E `movies-coming-soon.spec.ts`, `watch-order-spoiler-free.spec.ts` PASS |

### 3.4 Accessibility basics (browse page, run2)

- 47 buttons, **0 without an accessible name** (text/title/aria-label); 27 images, **0 missing `alt`**.
- 1 `<h1>` ("Browse"); landmarks: 1 `main`, 4 `nav`, 3 `header`, 1 `footer`, 1 `aside`; `lang="en"`.
- 116 focusable controls; Tab order moved: search input → Genre → Format → Year → Season → Status; focus is visible via `box-shadow` (outline-style none, box-shadow present) on every focused control.
- Search dialog has `role="dialog" aria-modal="true" aria-label="Search anime"`; theme control has dynamic `aria-label`.

### 3.5 Console / network error attribution

- **Uncaught page errors (`pageerror`): 0** across all harness runs.
- Renderer console error entries are only Chromium resource-load failures, fully attributable to external services:
  - `401` from `https://zenkaii.pages.dev/api/...` — auth-gated backend API (novel home, TMDB lookups, subtitles endpoint); UI falls back to bundled/empty states.
  - `404` from `https://anibridge.eliasbenb.dev/api/mappings?source.descriptor=anilist:<id>` — mapping service returns 404 for the sampled IDs (21 calls).
  - `net::ERR_ABORTED / ERR_FAILED` on `api.jikan.moe`, `s4.anilist.co` covers, and the HLS proxy (`webpage-launchpad.lovable.app/api/public/proxy…`) — aborted/cancelled requests during route changes; the watch page nevertheless reached `readyState=4` on its `<video>`.
  - `file://www.gstatic.com/...` cast SDK probes — Chromium Cast sender lookups failing under `file://`, benign.
- No mock data was injected; content on `/home`, `/browse`, `/anime/21` comes from bundled `public/home-data.json` / network AniList where available.

## 4. Existing Playwright E2E runs (isolated)

All runs used isolated env (`HOME=/tmp/hostqa-agent8-home`, XDG dirs under `/tmp/hostqa-agent8-*`, `TMPDIR=/tmp/hostqa-agent8-tmp`, `OUTPUT` under `/tmp/hostqa-agent8-pw*`), which the specs' `mkdtemp(os.tmpdir())` and `app.getPath("userData")` honour.

| Command (abridged)                                                                                                                                                                        | Result                                                                                                                                                                                                                                          | Log                                |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| As-is env (`XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY=wayland-1`): `playwright test tests/e2e/home-layout.spec.ts tests/e2e/integrated-renderer.spec.ts --output=/tmp/hostqa-agent8-pw` | **0 passed / 3 failed** — Electron aborts at launch: `Failed to connect to Wayland display … The platform failed to initialize. Exiting.` (specs do not pass `--ozone-platform=x11`; `ELECTRON_OZONE_PLATFORM_HINT=x11` alone was insufficient) | `logs/agent8-e2e-safe.log`         |
| With `XDG_SESSION_TYPE` and `WAYLAND_DISPLAY` unset: `playwright test tests/e2e/home-layout.spec.ts tests/e2e/integrated-renderer.spec.ts`                                                | **3 passed (9.8 s)**                                                                                                                                                                                                                            | `logs/agent8-e2e-safe2.log`        |
| `playwright test tests/e2e/qa-workflows.spec.ts` (spec already passes `--ozone-platform=x11`)                                                                                             | **10 passed (7.9 s)**                                                                                                                                                                                                                           | `logs/agent8-e2e-qa-workflows.log` |
| `playwright test tests/e2e/movies-coming-soon.spec.ts tests/e2e/watch-order-spoiler-free.spec.ts`                                                                                         | **2 passed (9.0 s)**                                                                                                                                                                                                                            | `logs/agent8-e2e-phase-ab.log`     |

Total: **15/15 tests passed** in 4 suites when the host's Wayland session vars are unset for X11 auto-selection. No new `qa/artifacts/failures` files were created; no leftover `/tmp/zenkai-*` dirs from these runs.

**Specs deliberately not run:** `shell.spec.ts` (writes/restores production `~/.config/zenkai-desktop` paths), `app.spec.ts` network stream test (upstream fetch), `downloads-metadata.spec.ts`, `decoder-benchmark.spec.ts`, `device-loss-recovery.spec.ts`, `gpu-lifecycle-verification.spec.ts`, `ota-updater-lifecycle.spec.ts`, `sustained-playback.spec.ts`, `update-notification.spec.ts`, `webgpu-benchmark.spec.ts`, `webgpu-hardware.spec.ts`, `windows-ota-lifecycle.spec.ts` — out of UI scope, network/hardware/long-running or launch without user-data-dir isolation.

## 5. Screenshot inventory (all 1440x900 viewport, PNG)

| File                                 |     Bytes | Mtime (UTC) | Content verified                                                              |
| ------------------------------------ | --------: | ----------- | ----------------------------------------------------------------------------- |
| `agent8-01-first-window.png`         |   846,402 | 06:26:50    | Landing page, category carousel, onboarding toast (visual review ✓)           |
| `agent8-02-home.png`                 |   834,402 | 06:26:59    | Home hero "THE RAMPARTS OF ICE", sidebar, Latest Episodes (visual review ✓)   |
| `agent8-02-browse.png`               |   487,206 | 06:27:06    | Browse catalog grid + filters                                                 |
| `agent8-02-watchlist.png`            |    95,697 | 06:27:12    | My List (1 seeded item)                                                       |
| `agent8-02-movies.png`               |   947,549 | 06:27:18    | Movies & TV hub                                                               |
| `agent8-02-schedule.png`             |   149,244 | 06:27:29    | Schedule calendar                                                             |
| `agent8-02-profile.png`              |   145,475 | 06:27:35    | Guest profile                                                                 |
| `agent8-02-settings.png`             |   147,735 | 06:27:41    | Profile/Settings page (shows "v45.3.2")                                       |
| `agent8-02-api-docs.png`             |   127,122 | 06:27:50    | Developer docs / embed generator                                              |
| `agent8-02-404.png`                  |    76,679 | 06:27:55    | Not found page                                                                |
| `agent8-04-final-home.png`           | 1,084,691 | 06:28:02    | Home after interaction pass                                                   |
| `agent8-05-search-modal.png`         |   274,299 | 06:30:08    | Search modal with "naruto" results                                            |
| `agent8-06-detail-21.png`            |   995,255 | 06:30:22    | ONE PIECE detail page                                                         |
| `agent8-07-watch-21.png`             |   254,469 | 06:30:34    | Watch page (early frame)                                                      |
| `agent8-08-messages-empty.png`       |    39,392 | 06:30:48    | Messages auth empty state                                                     |
| `agent8-09-settings-after-theme.png` |   147,303 | 06:30:55    | Settings after theme probe                                                    |
| `agent8-10-after-card-click.png`     |   955,967 | 06:31:09    | Attack on Titan detail after browse card click                                |
| `agent8-12-watch-player-9s.png`      |   255,562 | 06:33:03    | Watch player shell: ONE PIECE Ep 1, 24:37, tutorial popover (visual review ✓) |
| `agent8-13-not-found.png`            |    78,741 | 06:33:08    | Not found page (recheck)                                                      |
| `agent8-14-landing-light-theme.png`  |   617,519 | 06:35:20    | Landing page in light theme                                                   |

Blank-screen check (PIL ImageStat): every screenshot has RGB stddev ≥ 19.7 and 3,191–297,839 distinct colors — none blank/uniform. Visual spot-check of landing, home, and watch screenshots confirms rendered UI with no personal information, desktop background, notifications, tokens, or emails.

## 6. Defects & observations

### D1 — Settings displays Electron version `v45.3.2` instead of app version `1.3.0` (Minor, cosmetic/version reporting)

- **Where:** `src/main/ipc/app.ipc.ts:return resolveAppVersion` → `app:version` IPC; surfaced in `ProfilePage` "Desktop & Updates" header text `v45.3.2`.
- **Cause:** `resolveAppVersion()` compensates for unpackaged Electron by reading `path.join(app.getAppPath(), "package.json")`. When the candidate is launched as `electron out/main/index.js`, `app.getAppPath()` resolves to `<repo>/out/main` (not repo root), the read throws, and it falls back to `app.getVersion()` = Electron's `45.3.2`.
- **Repro:** Launch candidate as in §2; `await window.zenkai.app.version()` → `"45.3.2"`; open `#/settings` → text shows `v45.3.2`. `app.evaluate` in run2: `{ getVersion: "45.3.2", electron: "45.3.2", appPath: "…/Zenkai Desktop/out/main", packaged: false }`.
- **Evidence:** `logs/agent8-harness-run2.json` (`checks.versionDiag`, `checks.settings.sample`), `screenshots/agent8-02-settings.png`.
- **Impact in packaged AppImage:** expected not to occur (`app.getAppPath()` points at the packaged app); applies to the unpackaged `out/` candidate only.

### D2 — `/api/docs` keeps the previous route's `document.title` (Trivial)

- **Where:** `src/renderer/src/pages/DocsPage.tsx` (no per-route title update found; heading "Zenkai Player Embed" renders).
- **Repro:** On `/downloads` title is "Offline Downloads — Zenkai"; navigate to `#/api/docs`; title remains "Offline Downloads — Zenkai" while docs content renders.
- **Evidence:** `logs/agent8-harness-run2.json` (`routes[api-docs]`), `logs/agent8-harness-run3.json` (`checks.docsTitle`).

### O1 — Checked-in E2E specs fail to launch Electron on this Wayland/XWayland host unless X11 is forced (Harness compatibility, not renderer defect)

- **Observed:** With the host environment as-is (`XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY=wayland-1`, `DISPLAY=:1`), specs that omit `--ozone-platform=x11` (`home-layout.spec.ts`, `integrated-renderer.spec.ts`) fail 3/3 with `Failed to connect to Wayland display: No such file or directory` and exit code 1. `ELECTRON_OZONE_PLATFORM_HINT=x11` did not change this. Unsetting `XDG_SESSION_TYPE` and `WAYLAND_DISPLAY` makes all 15 tests pass; `qa-workflows.spec.ts` already passes `--ozone-platform=x11` and passes as-is.
- **Evidence:** `logs/agent8-e2e-safe.log` (fail) vs `logs/agent8-e2e-safe2.log`, `logs/agent8-e2e-qa-workflows.log`, `logs/agent8-e2e-phase-ab.log` (pass).

### O2 — QA-harness isolation gap (risk note)

- `tests/e2e/app.spec.ts` and `qa-workflows.spec.ts` launch without `--user-data-dir` (rely on `HOME`), and `tests/e2e/shell.spec.ts` explicitly targets `os.homedir()/.config/zenkai-desktop` to back up/restore production files. Running them on a developer's live profile would mutate real user state; this audit only ran them with `HOME`/XDG redirected to temp. `shell.spec.ts` was not executed.

### O3 — Non-defects confirmed during investigation

- Search modal `Escape`: closes correctly (300 ms opacity fade, unmounted by ~1 s); an earlier 800 ms check misread the exit animation. Backdrop click and `Ctrl+K` toggle also close it.
- Initial `visible:false, minimized:true` reading was a transient artifact of `win.setViewportSize()`; without resize the window is mapped at 1280x800 and focused (`xwininfo` verified).
- 401/404 console errors are upstream auth/mapping responses, not app faults; 0 uncaught exceptions, 0 React error-boundary crashes.

## 7. UNVERIFIED / not tested

- **Rust `zenkai-ui` GUI binary** — checksummed only; not launched (scope preferred Electron path; exclusive temp dirs were reserved for one path). No UI claims for the native Rust shell.
- **Final video playback (audio/video decode, seek, fullscreen, PiP, subtitle rendering)** — `<video>` reached `readyState=4` with 1440x1080 metadata and 1478 s duration while `paused=true`; autoplay/playback, codec path, and the HLS proxy end-to-end are not validated here (owned by playback verification).
- **True offline / network-disabled mode** — network was reachable; upstream 401s were exercised but not DNS/connection loss.
- **Authenticated user states** — AniList/Google login, watchlist sync, messages, community, profile editing, cloud sync, RPC/Discord presence, Windows/macOS updater flows, downloads execution.
- **Light-theme visual coverage on all routes** — verified on landing and Settings only.
- **Long-session stability / memory, mobile/narrow layout, reduced-motion, screen-reader semantics beyond basic name/alt/landmark/focus checks**, and other updater/device/GPU E2E specs listed in §4.
