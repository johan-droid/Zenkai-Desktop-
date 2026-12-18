# Catalogue, Discovery, Browse/Detail UI & Native Player Container Layout — Phase 2 Final Report

**Agent:** Domain Agent 3 (Catalogue, Discovery & UI Integration)  
**Branch:** `integration/web-upstream-202612`  
**Scope:** Renderer browse/detail/search/hover-preview/home/player pages and unit-level safety verification.  
**Out-of-Scope (Unmodified):** `NativePlayerView.tsx`, `AuthContext.tsx`, `UpdatePrompt.tsx`, `DesktopSettingsCard.tsx`, `ipc-contract.ts`, `preload/index.ts`, `rust/crates/zenkai-ui/src/bridge.rs`, and all `rust/` files.

---

## 1. Exact Renderer Edits

1. **`src/renderer/src/pages/WatchPage.tsx`**
   - Moved `[data-testid="watch-native-player"]` trigger button and `<NativePlayerView>` out of the `<Frame>` (`aspect-video overflow-hidden`) wrapper so native player video and volume/fullscreen controls render without clipping.
   - Added a `useEffect` clearing `nativePlayback` when `[id, ep, server.id, audio]` changes.
   - Enriched the native playback `source` payload with `referer` fallback (`cur.d.referer`), `audioTracks` (`aud.tracks`), `subtitleTracks` (`cur.d.subtitles`), `startPosition` (`videoElRef.current?.currentTime` -> `zk:pos:${id}:${cur.ep}` -> `getHistory(id)`), and `zk:pos` persistence/cleanup in `onProgress` and `onEnded`.

2. **`src/renderer/src/pages/MovieWatchPage.tsx`**
   - Moved `[data-testid="movie-native-player"]` trigger button and `<NativePlayerView>` out of the `aspect-video overflow-hidden` player container so native player controls and video render cleanly without clipping.
   - Cleared `nativePlayback` when `[id, season, episode, selectedDub, providerId]` changes.
   - Enriched the native playback `source` payload with `referer` (`mbStream.data?.referer`), `audioTracks` (`playerAudio.tracks`), `subtitleTracks` (`mbStream.data?.subtitles`), `subtitle` (`S{season} E{episode}` or `releaseYear`), `startPosition` (`zk:pos:${id}:${epNum}`), `onProgress` (`awardWatch()` + `zk:pos`), and `onEnded` (`awardWatch()` + clear `zk:pos` + `nextTarget`).

3. **`src/renderer/src/components/AnimeHoverPreview.tsx`**
   - Imported `addToList`; updated `handleSelectStatus` to call `addToList(toMeta(item as any), s)` when `!isSaved` and `setStatus(item.id, s)` when `isSaved`, fixing adding unsaved anime to the library via the status dropdown.
   - Removed hardcoded fake placeholder values (`'Fall 2026'`, `'85% liked'`, `'Anime, Action, Drama'`) when metadata is missing, omitting unavailable metadata/genre `<p>` elements instead of inventing values.

4. **`src/renderer/src/components/SearchModal.tsx`**
   - Switched search execution from `searchAnime` (which swallows all provider errors and returns `[]`) to `fetchCatalog` + `searchCustomShows`, preserving AniList -> Kitsu -> MAL fallbacks while allowing total provider failures to surface.
   - Added `navigator.onLine === false` offline detection, `retryNonce` state, clearing `results` on error, and rendering `<ErrorState message={error} onRetry={...} />` instead of falsely displaying empty-result copy ("No anime found") on network/API failures.

5. **`src/renderer/src/pages/MoviesBrowsePage.tsx`**
   - Added `loadMoreError` state, guarded `loadMore()` with `seq.current` stale-request check and `Array.isArray(r?.items)`, reset `more`/`loadMoreError` on query/filter changes, and added explicit pagination error + `"Couldn’t load more — retry"` recovery UI when `loadMoreError && items.length > 0` (alongside full loading/error/retry states).

6. **`src/renderer/src/pages/NovelDetailsPage.tsx`**
   - Added defensive normalizers for `detail` (`genres` array guard, throwing when `detail` is missing so `<ErrorState>` renders instead of crashing on `genres.slice(...)`) and `chapters` (non-null `title`/`number`) while preserving upstream web `/api/novel/*` JSON compatibility.
   - Guarded `d.genres.length > 0` rendering and added an explicit `list.length === 0` `<ErrorState ... onRetry={chapters.reload} />` state.

7. **`src/renderer/src/pages/HomePage.tsx`**
   - Optional-chained all 5 `home.data` rail `.map(mediaToCard)` calls, added a `homeEmpty` check rendering a hero `<ErrorState>`, and removed duplicate `error={err}` props from the 5 `AnimeRow` shelves so only a single unified error/retry state is shown when `fetchHome` fails.

8. **`tests/unit/catalogue-ui-safety.test.ts`**
   - Added 6 Vitest unit tests covering `addToList`/`setStatus`, `AnimeHoverPreview` zero-fake-data/addToList contract, `WatchPage`/`MovieWatchPage` container layout & props, `fetchCatalog` error propagation + `SearchModal`, `MoviesBrowsePage`/`NovelDetailsPage`/`HomePage` guards, and `services/novel.ts` + `services/manga.ts` `/api/*` JSON contracts.

---

## 2. Exact `/api/*` JSON Contracts Expected by Renderer (for `bridge.rs` Alignment)

The renderer preserves upstream web JSON response shapes so both the remote upstream worker (`server/handler.js`, `server/manga.js`, `server/novel.js`) and local Rust `bridge.rs` (`route_api_fetch`) conform to one shared contract:

### Novels (`src/renderer/src/services/novel.ts`)
- `GET /api/novel/home?source={source}`
  ```json
  { "rankings": "NovelItem[]", "popular": "NovelItem[]", "latest": "NovelItem[]" }
  ```
- `GET /api/novel/search?source={source}&q={term}`
  ```json
  { "results": "NovelItem[]" }
  ```
- `GET /api/novel/detail?source={source}&slug={slug}`
  ```json
  {
    "detail": {
      "slug": "string",
      "title": "string",
      "cover": "string",
      "author": "string",
      "synopsis": "string",
      "genres": ["string"],
      "source": "string"
    }
  }
  ```
- `GET /api/novel/chapters?source={source}&slug={slug}`
  ```json
  {
    "chapters": [
      { "slug": "string", "title": "string", "number": 1, "cover": "string (optional)" }
    ]
  }
  ```
- `GET /api/novel/read?source={source}&novelSlug={novelSlug}&chapterSlug={chapterSlug}`
  ```json
  { "title": "string", "paragraphs": ["string"], "error": "string (optional)" }
  ```

### Manga (`src/renderer/src/services/manga.ts`)
- `GET /api/manga/home?source={source}`
  ```json
  { "trending": "MangaItem[]", "latest": "MangaItem[]", "newRelease": "MangaItem[]" }
  ```
  *(Note camelCase `newRelease`)*
- `GET /api/manga/search?source={source}&q={term}`
  ```json
  { "results": "MangaItem[]" }
  ```
- `GET /api/manga/chapters?source={source}&id={id}`
  ```json
  {
    "chapters": [
      {
        "chapterId": "string",
        "number": "number | string",
        "title": "string",
        "date": "string (optional)",
        "group": "string (optional)",
        "volume": "string (optional)"
      }
    ]
  }
  ```
  *(Note camelCase `chapterId`)*
- `GET /api/manga/pages?source={source}&chapterId={chapterId}`
  ```json
  { "pages": ["string"] }
  ```

### Movies / TV / TMDB (`src/renderer/src/services/movies.ts`, `showcase.ts`, `api.ts`, `tmdbDirect.ts`)
- `GET /api/movies/trending/{movie|tv}/week?page={n}` -> TMDB `RawPage` (`{ "results": [], "page": 1, "total_pages": 1 }`)
- `GET /api/movies/{movie|tv}/{popular|top_rated|now_playing|upcoming|airing_today|on_the_air}?page={n}` -> TMDB `RawPage`
- `GET /api/movies/discover/{movie|tv}?sort_by=...&with_genres=...&page={n}` -> TMDB `RawPage`
- `GET /api/movies/search/{movie|tv|multi}?query={q}&page={n}` -> TMDB `RawPage`
- `GET /api/movies/{movie|tv}/{id}?append_to_response=...` -> TMDB `RawDetails`
- `GET /api/movies/tv/{id}/season/{season}`
  ```json
  {
    "episodes": [
      {
        "episode_number": 1,
        "name": "string (optional)",
        "overview": "string (optional)",
        "still_path": "string (optional)",
        "runtime": "number (optional)",
        "air_date": "string (optional)"
      }
    ]
  }
  ```
- `GET /api/movies/{movie|tv}/{id}/external_ids` -> `{ "imdb_id": "string | null (optional)" }`
- `GET /api/movies/stream?id={id}&type={movie|tv}&s={s}&e={e}&...` -> `MovieStreamResult` (`{ "success": true, "streams": [], "subtitles": [], "referer": "...", "dubs": [] }`)
- `GET /api/tmdb?id={id}&title={title}&format={format}` -> `{ "success": true, "mapping": {}, "tmdb": {} }`
- `GET /api/tmdb/episodes?id={id}&season={season}` -> `{ "success": true, "episodes": [] }`
- `GET /api/tmdb/{...}` -> TMDB passthrough JSON (`search/multi`, `{type}/{id}`, `{type}/{id}/images`, `tv/{id}/episode_groups`, `tv/episode_group/{id}`, `tv/{id}/season/{season}`)

---

## 3. Integration vs Fallback vs Unit/Mocked Test Boundaries

1. **Upstream Public API Integration (Production Runtime):**
   - Anime catalogue, details, search, and schedule pages (`HomePage`, `CatalogPage`, `SchedulePage`, `DetailsPage`, `SearchModal`) query live public upstream APIs: AniList GraphQL (`https://graphql.anilist.co`) with multi-provider fallbacks (`Kitsu`, `MAL`, `Jikan`) and bundled snapshots (`public/home-data.json`, `public/anime-mapping.json`) only when upstream snapshot fallbacks apply.
   - Manga, Novel, Movies, and stream-resolution services call `/api/*` endpoints served by the configured upstream worker (`server/handler.js`, `server/manga.js`, `server/novel.js`) or direct public fallbacks (`tmdbDirect.ts`, `zenkai-api` Rust helpers).
2. **Local Rust Fallback Routes (`rust/crates/zenkai-ui/src/bridge.rs`):**
   - In the Tauri/Rust shell, `webview.rs` (`api:fetch` interceptor) delegates `/api/*` requests to `route_api_fetch` in `bridge.rs` (owned by Agent 4). Alignment of `bridge.rs` with the exact JSON shapes in Section 2 ensures parity when offline/local fallback handling is used instead of the remote Pages/Worker API.
3. **Mocked / Unit-Level Verification (`tests/unit/`):**
   - `tests/unit/catalogue-ui-safety.test.ts` runs in Vitest (`node` environment) using an in-memory `window`/`localStorage` shim to exercise `library.ts` (`addToList`, `setStatus`) and mocked `fetch` / source-level contract assertions for the edited UI components and services.
   - These unit tests do **not** render real React DOM trees in Chromium/Electron or hit live external HTTP endpoints; live UI layout verification requires running the desktop/Electron shell or Playwright E2E suite.

---

## 4. Verification Commands & Observed Output

Executed after all edits:

1. `npx vitest run tests/unit/catalogue-ui-safety.test.ts tests/unit/native-player.test.ts tests/unit/movie-filters.test.ts tests/unit/early-episodes.test.ts tests/unit/catalogue-sort.test.ts tests/unit/episodes.test.ts`
   - **Result:** Exit code `0` — `6` test files passed, `42` tests passed (`catalogue-ui-safety.test.ts`: 6, `native-player.test.ts`: 16, `movie-filters.test.ts`: 6, `early-episodes.test.ts`: 5, `catalogue-sort.test.ts`: 7, `episodes.test.ts`: 2).
2. `pnpm qa:registry && pnpm lint`
   - **Result:** Exit code `0` — Registry traceability validated (`37/37` features, `59/59` components, `20/20` gates); `eslint .` exited cleanly with `0` errors.
3. `pnpm release:check`
   - **Result:** Exit code `0` — Inspected `517` production source & build files; Zero-Mock Integrity Gate passed.
4. `npx tsc --noEmit`
   - **Result:** Exit code `1` due to **1** error outside Agent 3's owned files: `tests/unit/auth-sync-safety.test.ts:341` (`Property 'score' is missing in type '{ id: number; title: string; image: string; episodes: number; }'`). Zero TypeScript errors in any file edited by Agent 3 or anywhere under `src/`.
