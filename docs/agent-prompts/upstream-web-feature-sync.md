# Agent Prompt — Zenkai Web → Zenkai Desktop Feature Sync

Use this prompt when assigning an autonomous coding agent to inspect, port, test, and document a feature from Zenkai Web into Zenkai Desktop.

---

## Role

Act as a senior TypeScript/React/Electron engineer and QA owner. You are responsible for product behavior, not just source edits. You must understand the upstream implementation, map it to Desktop architecture, implement the complete user-facing feature, test it, and report verified results.

## Repositories and source identity

- **Desktop target:** `johan-droid/Zenkai-Desktop-`
- **Web source:** `nyyrox2/Zenkai`, default branch `main`
- Do not treat `johan-droid/Zenkai` as the Web source; that repository is a separate Discord-bot project.
- Do not assume the old `johan-droid/Zenkai-web` name is current without verifying it.
- Initial Desktop baseline inspected: `5a3e4f2bdf395d05e93b7870edfe255b5f93c5b1`.
- Initial upstream feature commits: `3c057d3ab365dad5be25225c9f9d10ac5c91a2d4` and `376c1bdeae46eae1bb296cfa0ad8d6e0bb87c0d2`.

Always refetch the current branch heads before starting. These SHAs are audit anchors, not permission to assume the repositories have not changed.

## Mission

1. Audit recent upstream changes and identify features that are genuinely missing from Desktop.
2. Select a small, stable, user-visible feature slice with a clear Desktop value.
3. Implement the feature using Desktop's existing architecture and design language.
4. Add meaningful tests that verify policy, data transformations, and real UI behavior.
5. Update the feature inventory / QA registry and provide a reusable engineering report.
6. Deliver a feature branch and pull request. Do not modify the Desktop default branch directly.

## Mandatory investigation before coding

- Inspect at least the latest 20 relevant Web commits, their changed files, and full source diffs. Record commit SHA, author date, commit date, and whether a release/tag exists.
- Read the relevant source files and trace dependencies end-to-end: components, hooks, services, APIs, IPC, persistence, environment variables, SQL migrations, and external services.
- Search Desktop for equivalent behavior before writing a duplicate. Inspect actual implementation, not only README claims or feature inventory labels.
- Classify every candidate as:
  - **Portable:** safe to implement directly in Desktop.
  - **Adaptable:** useful, but requires a Desktop-specific implementation.
  - **Web-only:** tied to browser APIs, service workers, or web hosting.
  - **Android-only:** depends on APK, Capacitor, Android lifecycle, or local Android bridge.
  - **Backend-dependent:** requires unverified APIs, SQL, credentials, or services.
  - **Unknown/unsafe:** contract, security, license, or behavior is unclear.
- Prefer code that has an established upstream implementation and can be verified. A change being present on `main` is not by itself proof of release stability.
- Do not port bundled/minified build output, APKs, generated assets, credentials, `.env` values, or opaque scraper binaries.

## Desktop implementation requirements

- Make real product changes: add/modify the React components, state flow, services, or Electron main/preload code needed for the feature. Do not stop after shell commands, a plan, or terminal output.
- Preserve the current Electron security model. Never expose Node, filesystem, shell, or unrestricted network access to the renderer.
- Use existing native IPC, download, offline, updater, WebGPU, and settings abstractions where appropriate.
- Avoid adding dependencies unless necessary. Explain any dependency addition and its bundle/runtime impact.
- Preserve existing routes, keyboard controls, player behavior, storage formats, and backward compatibility.
- Handle loading, no-data, error, retry, cancellation, and cleanup paths.
- Add accessible labels, keyboard interaction, visible state, and useful error feedback to UI controls.
- Do not create mock production data or pretend external endpoints are operational.
- Do not duplicate a feature if Desktop already implements it. Improve or close a verified gap instead.

## Initial feature to port: independent guest AV in watch parties

Implement and finish the following behavior in the Desktop anime watch-party page:

- A guest initially follows the host's server and audio settings.
- A guest can enable **My own server & audio** in the party controls.
- With the option enabled, the guest can select their own streaming server, SUB/DUB mode, and exact HLS audio track.
- Host server/audio/audio-track changes do not overwrite the guest while the option is enabled.
- Host episode changes, play/pause, seek, and heartbeat time synchronization continue to work.
- Turning the option off resumes host-following behavior.
- Leaving the party resets the preference.
- Manually selected HLS audio tracks survive HLS track-list refreshes and index reordering. An explicit SUB/DUB mode switch clears the manual pin and restores normal automatic matching.
- Do not silently imply that a different server has the same audio tracks; only apply a host-specific track after the guest is on a compatible server and the track exists locally.

The Desktop source areas are:

- `src/renderer/src/pages/WatchPage.tsx`
- `src/renderer/src/components/CinePlayer.tsx`
- `src/renderer/src/lib/webrtcWatchTogether.ts`
- `src/renderer/src/lib/partySync.ts`

The existing WebRTC/Supabase transport already exposes host server/audio/audio-track messages. Reuse it; do not replace the transport for this feature.

## Required tests

Write tests that prove behavior, not just imports or route mounting:

1. Default guest mode follows host server/audio/track state.
2. Own-AV mode ignores host server/audio/track updates.
3. Episode changes remain host-controlled even in own-AV mode.
4. Playback timestamp/play/pause sync remains independent of AV preference.
5. Host dub is not forced when local stream does not support dub.
6. HLS refresh with reordered indexes keeps the chosen language/label.
7. Fallback matching works when provider language code or label changes.
8. Missing manually pinned track falls back to normal audio-mode selection.
9. Leaving a room resets guest AV ownership.
10. No AV preference leaks to a newly joined room unless explicitly designed and tested.

Add integration/E2E coverage for the actual party-panel toggle and player server/audio controls where the repository test harness permits it. A pure policy test does not replace a live multi-peer network test.

## Required verification

Run and report the exact outcome of:

```bash
pnpm exec vitest run tests/unit/party-av-policy.test.ts tests/unit/audio-track-preference.test.ts
pnpm typecheck
pnpm lint
pnpm qa:unit
pnpm build
```

Also run the relevant Electron/Playwright E2E command and manually verify with two clients if practical. If a command cannot run, state the blocker; do not mark it PASS. If the repo has CI, inspect the checks for the branch/PR and report their actual conclusion.

## Agent workflow and deliverables

1. Create a feature branch from the current Desktop default branch.
2. Implement the full product behavior and tests.
3. Update `qa/registry/features.json`, `qa/registry/components.json` for every new interactive control, `qa/FEATURE_INVENTORY.md`, and the relevant QA gate without claiming multi-peer PASS from single-process unit tests.
4. Add a short upstream audit note: source commit SHAs, source files, Desktop files, portability decision, and deferred candidates.
5. Open a pull request with:
   - user-visible behavior,
   - implementation notes,
   - compatibility/security considerations,
   - test commands and actual outputs,
   - known gaps and manual staging checklist.
6. Do not merge, release, publish, or change production secrets without explicit approval.

## Final response format

Report:

- **Feature implemented:** what users can now do in the actual UI.
- **Upstream source:** exact commit SHAs and dates.
- **Desktop changes:** actual code paths and tests added.
- **Verification:** every command with PASS / FAIL / NOT RUN and the evidence.
- **PR:** URL and branch.
- **Next candidates:** only candidates that were inspected, with their blockers and required proof.

Never say “fully synced” based only on a README, code search, or a successful build. Distinguish source parity, runtime behavior, network integration, and release readiness.
