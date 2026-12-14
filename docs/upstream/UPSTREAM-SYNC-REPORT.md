# Zenkai Desktop — Upstream Synchronization Report

**Date**: 2026-12-14  
**Desktop Target**: `johan-droid/Zenkai-Desktop-` (`main` @ `061c8c3`)  
**Canonical Web Upstream**: `https://github.com/nyyrox2/Zenkai` (`main`)  
**Release/Windows Upstream**: `https://github.com/Nyyrox/Zenkai` (`v1.7.8` latest tag)  
**Last Synchronized Upstream SHA**: `376c1bd` (`2026-12-01`) per `docs/upstream/sync-manifest.json`

---

## 1. Upstream Commits & Releases Discovered Since `376c1bd`

### `nyyrox2/Zenkai` (Web Source)
| Commit | Date | Summary |
|---|---|---|
| `d2cccb1` | 2026-12-10 | `fixed ui and knknown bugs` (UI/page updates across `src/` & `functions/`, plus `android/` Capacitor bundle) |
| `a787930` | 2026-12-10 | `Merge remote main with local Zenkai updates` |
| `2c03453` | 2026-12-11 | `Migrate Community chat to Cloudflare Durable Object WebSocket` (`src/hooks/useRoom.ts`, `src/pages/CommunityPage.tsx`) |
| `9676acb` | 2026-12-11 | `Sync APK Noto emojis and parse EMOJI tokens in Web chat` (`src/components/ChatMedia.tsx`, `src/lib/emojis.ts`) |
| `9d3bd23` | 2026-12-11 | `Fix verified badges for all users, sync 7TV/Noto emojis, and pause scroll animations` |

### `Nyyrox/Zenkai` (Releases & Windows Source)
| Ref / Tag | Date | Summary |
|---|---|---|
| `7e504a8` | 2026-12-07 | `feat(windows): add sanitized zenkai-release-windows source with .env.example and DoH/CS3 fixes` |
| `v1.7.7` | 2026-12-09 | Downloads metadata fix, Coming Soon unreleased movie filter, Player Watch Order / Next Season & Spoiler-Free Mode |
| `v1.7.8` | 2026-12-12 | Zenkai Hub, Zenkai Moments (Reels-style clips), Badges & Achievements (up to 5 animated icons), Enhanced Profiles |

---

## 2. Synchronization Status Summary
- **Already Implemented in Desktop** (prior sync at `376c1bd` + `zenkai-release-windows`): Community replies & 12 Fluent emojis, Bundled display fonts & Ascension cloud quests, WebRTC ICE/TURN & Watch Party, CinePlayer native audio tracks, `AnimeHoverPreview` / `BookHoverPreview`, regional MovieBox & SSRF guards, Rust backend (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`).
- **Integrated in This Read-Only Discovery Phase**: **0** (v1.1.1 release candidate frozen; read-only discovery only).
- **Deferred (Post-v1.1.1)**: All newly discovered `nyyrox2/Zenkai` (`d2cccb1`..`9d3bd23`) and `Nyyrox/Zenkai` (`v1.7.7`..`v1.7.8`) improvements are queued in `docs/upstream/FEATURE-COMPATIBILITY-MATRIX.md` so v1.1.1 stability is not destabilized.
- **Rejected**: Android Capacitor / CS3 APK host files (`android/`, `cs3-host/`).
- **Dependencies Introduced**: **0**.
- **Regression Results**: Existing v1.1.1 baseline unchanged (`43/43` Vitest / `298/298` tests, `43/43` Playwright E2E, `78/78` Rust tests).
