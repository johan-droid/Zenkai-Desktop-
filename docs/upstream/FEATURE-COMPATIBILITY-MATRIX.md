# Zenkai Desktop — Upstream Feature Compatibility Matrix

**Date**: 2026-12-14  
**Baseline**: Desktop `v1.1.1` (`061c8c3`) vs `nyyrox2/Zenkai` (`376c1bd` → `9d3bd23`) & `Nyyrox/Zenkai` (`v1.7.7`–`v1.7.8`)

Decision categories: `INTEGRATED` · `ALREADY IMPLEMENTED` · `DEFERRED` · `REJECTED` · `INVESTIGATION REQUIRED`

---

## Top 10 Ranked Candidate Improvements (Since `376c1bd`)

| Rank | Upstream Commit / Release | Feature | User Value | Compatibility | Dependencies | Affected Desktop Modules | Risk | Recommendation / Status |
|---|---|---|---|---|---|---|---|---|
| 1 | `Nyyrox/Zenkai` `v1.7.7` | Player Watch Order, Next Season & Spoiler-Free Mode | Prevents episode thumbnail/title spoilers and simplifies sequel playback | **B — Adaptable** | None | `src/renderer/src/pages/WatchPage.tsx`, `EpisodeList.tsx` | Low | **DEFERRED** (Post-v1.1.1) |
| 2 | `Nyyrox/Zenkai` `v1.7.7` | Offline Downloads Thumbnail, Title & Metadata Persistence | Rich offline library cards for movies/series/anime | **B — Adaptable** (must wire to `src/main/downloads/manager.ts` & Rust `zenkai-media`) | None | `src/main/downloads/manager.ts`, `DownloadsPage.tsx`, `rust/crates/zenkai-media` | Medium | **DEFERRED** (Post-v1.1.1) |
| 3 | `Nyyrox/Zenkai` `v1.7.7` / `d2cccb1` | Coming Soon Unreleased Movie Filter | Keeps main movie shelves playable by grouping unreleased titles | **A — Directly portable** | None | `src/renderer/src/pages/MoviesHomePage.tsx`, `MoviesBrowsePage.tsx` | Low | **DEFERRED** (Post-v1.1.1) |
| 4 | `nyyrox2/Zenkai` `9d3bd23` | Pause Scroll Animations | Improves accessibility (`prefers-reduced-motion`) & lowers idle GPU/CPU | **A — Directly portable** | None | `src/renderer/src/index.css`, `src/renderer/src/components/` | Low | **DEFERRED** (Post-v1.1.1) |
| 5 | `nyyrox2/Zenkai` `9676acb`, `9d3bd23` | 7TV / Noto Emoji Sync & `EMOJI` Token Parsing | Consistent cross-platform chat emoji rendering | **A — Directly portable** | Bundled/proxied emoji assets | `src/renderer/src/components/ChatMedia.tsx`, `EmojiPicker.tsx` | Low | **DEFERRED** (Post-v1.1.1) |
| 6 | `nyyrox2/Zenkai` `9d3bd23` | Verified Badges Fix Across Users | Accurate profile/chat badge rendering | **A — Directly portable** | None | `src/renderer/src/pages/CommunityPage.tsx`, `PublicProfilePage.tsx` | Low | **DEFERRED** (Post-v1.1.1) |
| 7 | `nyyrox2/Zenkai` `2c03453` | Community Chat Migration to Cloudflare Durable Object WebSocket | Lower-latency room messaging vs polling/Supabase | **D — Requires investigation** | Cloudflare DO WebSocket endpoint & CSP `connect-src` | `src/renderer/src/pages/CommunityPage.tsx`, `src/main/security.ts` | Medium | **INVESTIGATION REQUIRED** |
| 8 | `Nyyrox/Zenkai` `v1.7.8` | Badges & Achievements (up to 5 animated badge icons) | Deeper Ascension progression & profile customization | **B — Adaptable** | Supabase/SQLite schema sync | `src/renderer/src/pages/AscensionPage.tsx`, `ProfileCustomizer.tsx`, `zenkai-core` | Medium | **DEFERRED** (Post-v1.1.1) |
| 9 | `Nyyrox/Zenkai` `v1.7.8` | Zenkai Hub & Zenkai Moments (Reels-style short clips) | Social feed + short anime clip sharing | **D — Requires investigation** | Video clip CDN/upload & player integration | New pages/routes + `CinePlayer.tsx` | High | **INVESTIGATION REQUIRED** |
| 10 | `Nyyrox/Zenkai` `85a740e` | Interactive One Piece Gear 5 Live Wallpaper | Cosmetic theme flair | **C / B — Low priority** | GPU/canvas budget impact | `src/renderer/src/pages/` | Medium | **DEFERRED** (Post-v1.1.1) |

---

## Previously Synced & Rejected Items (Preserved Baseline)
- **ALREADY IMPLEMENTED (`376c1bd` & `zenkai-release-windows`)**: `AnimeHoverPreview`, `BookHoverPreview`, CinePlayer native audio tracks, `||spoiler||` chat masking, Ascension quests & bundled fonts, WebRTC Watch Party, regional MovieBox/TMDB/Stremio resolvers, Rust backend (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`).
- **REJECTED**: `android/` Capacitor bundle (`d2cccb1`), `cs3-host/` Android Java stubs (`7e504a8`), and `Zenkaivision Studio` duplicate GPU subsystem.
