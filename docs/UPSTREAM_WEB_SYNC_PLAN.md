# Zenkai Web → Desktop Feature Sync Plan

**Updated:** 2026-12-02  
**Desktop target:** `johan-droid/Zenkai-Desktop-`  
**Web source:** `nyyrox2/Zenkai` (default branch: `main`)

## 1. Source-of-truth correction

The connected repository named `johan-droid/Zenkai` is a separate Discord-bot project, not the Zenkai Web application. The current Web application is `nyyrox2/Zenkai`. Older references to `johan-droid/Zenkai-web` should not be used as an implicit source until its ownership or redirect is re-verified.

Desktop baseline inspected for this sync: `5a3e4f2bdf395d05e93b7870edfe255b5f93c5b1` (2026-11-26).  
Web commits inspected for the initial port:

- `3c057d3ab365dad5be25225c9f9d10ac5c91a2d4` — 2026-12-01 06:10:56 UTC; guest-owned server/audio mode for anime watch parties.
- `376c1bdeae46eae1bb296cfa0ad8d6e0bb87c0d2` — 2026-12-01 06:11:18 UTC; retain a manually selected HLS audio rendition across track-list refreshes and expose the guest AV preference to CinePlayer.

These are mainline source commits, not proof of a tagged Desktop release or a completed upstream CI run. Each port must still pass Desktop checks and an actual UI workflow before it is called release-ready.

## 2. Initial implementation slice

### Feature: independent server/audio selection for watch-party guests

**User value:** A guest can use a server and audio rendition that works on their own network/device while staying synchronized with the host's play/pause, seek, and episode changes.

**Desktop files:**

- `src/renderer/src/pages/WatchPage.tsx`
- `src/renderer/src/components/CinePlayer.tsx`
- `src/renderer/src/lib/partyAvPolicy.ts`
- `src/renderer/src/lib/audioTrackPreference.ts`

**Behavioral contract:**

1. Guest default remains host-following: host server, audio mode, and exact audio rendition are applied.
2. Guest can turn on **My own server & audio** in the party panel.
3. With the preference enabled, host server/audio/audio-track heartbeats and direct AV-change events must not override local choices.
4. Episode changes remain host-controlled in both modes.
5. Playback-position, play, pause, and seek synchronization remain active in both modes.
6. Turning the preference off returns the guest to host-following behavior on the next heartbeat/event.
7. Leaving a party resets the local preference.
8. A manual HLS language selection remains selected when the provider refreshes or reorders its track list. A deliberate SUB/DUB mode switch clears that pin and resumes automatic mode selection.

**Test coverage added:**

- `tests/unit/party-av-policy.test.ts`
- `tests/unit/audio-track-preference.test.ts`

The pure policy tests intentionally do not pretend to prove multi-peer WebRTC networking. `GATE-COMM` remains structural-only until a real two-client session verifies network signaling, playhead sync, and reconnection.

## 3. Upstream feature intake queue

| Candidate | Upstream evidence | Desktop decision | Required work before port |
|---|---|---|---|
| Guest-owned watch-party AV + stable manual HLS track selection | 2026-12-01 commits listed above | **Ported in this branch** | Run unit, typecheck, lint, build, then live two-client verification |
| Configurable ICE/TURN servers for voice and watch parties | Web commit `ad88e95c42c42ce38687a863b5c1c2372bf7dd2b` (2026-11-25) adds shared ICE configuration | **Next candidate; not copied yet** | Compare Desktop's STUN configuration; make TURN optional and user/deployment-configured; never hard-code TURN credentials; test STUN-only fallback and relay connectivity |
| Helper APK v1.0.3 / provider and LAN bridge changes | Web commit `ecdb0c11f4f650e21e530ef1470a879e239f1978` (2026-11-26) | **Defer / adapt, do not copy APK logic** | Desktop cannot depend on an Android APK being present. Define a native Desktop resolver contract, threat-model localhost/LAN requests, and test SSRF, referer handling, timeouts, and fallback behavior |
| Movie/TV direct resolver changes | Web movie service and watch-page commits around 2026-11-26 | **Defer pending resolver audit** | Verify the endpoint contract, supported content types, audio/subtitle mapping, legal/content boundaries, rate limits, and whether it can use CinePlayer without Android-only dependencies |
| Ranking/profile/name visual effects | Web commits around 2026-11-17 | **Gap-check only** | Desktop already has Ascension/profile customizer work; compare actual user-visible components and data schema before considering a port. Avoid duplicate feature surfaces or new Supabase columns without migrations and compatibility tests |

## 4. Stable-sync rules

A Web commit is only a candidate, not an automatic Desktop update. Before implementing a candidate:

1. Fetch the actual Web default branch head and recent commits. Record full SHAs and UTC commit dates.
2. Inspect changed source files and their imports, APIs, backend assumptions, database migrations, environment variables, and runtime targets.
3. Compare against the current Desktop implementation and QA registry. Search for equivalent behavior before adding code.
4. Classify the change as **portable**, **adaptable**, **web-only**, **Android-only**, **backend-dependent**, or **unsafe/unknown**.
5. Prefer small feature slices. Do not copy built bundles, `dist/`, generated APKs, secrets, environment files, web-only service workers, or remote URLs without a contract review.
6. Preserve Desktop-native capabilities: Electron IPC boundaries, safe storage, native downloads, offline support, WebGPU/Anime4K, update flow, and existing stream-proxy security.
7. Add tests for the policy/service logic and for the UI path. Tests must assert observable behavior, not merely that a page mounts.
8. Run the relevant checks and record actual results. A test file being added is not a passing test.
9. Open a feature branch and PR. Never commit an unreviewed upstream sync directly to Desktop `main`.

## 5. Definition of done

A sync is complete only when all applicable conditions are met:

- The feature is visible and operable from the real Desktop UI.
- Keyboard/mouse interaction, loading, empty/error states, and state changes work.
- Existing Desktop behavior is preserved; no duplicate controls or duplicate data paths are introduced.
- Unit tests cover success, edge, and regression cases.
- Integration/E2E tests cover the actual UI path when the runtime allows it.
- `pnpm typecheck`, `pnpm lint`, `pnpm qa:unit`, and `pnpm build` pass.
- Electron E2E and a manual two-client network check pass where required.
- The PR reports exact commits, changed user-facing behavior, test commands, results, and any checks that could not run.
