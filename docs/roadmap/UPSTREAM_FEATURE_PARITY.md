# Upstream Feature Parity — Zenkai Web v1.0+ into Zenkai Desktop v1.3.1

## Classification Definitions

| Classification | Description |
|---|---|
| COMPLETE | Already works with the shared backend; no desktop-specific changes needed. |
| PARTIAL | Implemented locally but missing behavior or integration with upstream. |
| DISCONNECTED | Implemented locally but not synchronized with upstream data. |
| MISSING | Not implemented in the desktop codebase. |
| NATIVE | Requires desktop-specific implementation (e.g. libmpv, GPU, filesystem). |
| UNSUPPORTED | Upstream does not expose a safe compatible interface for desktop. |
| DEFERRED | Valid feature but not suitable for the current integration scope. |

## P0 — Foundation (Critical for any integration)

### API Client
- **Classification**: COMPLETE (shared Rust API layer)
- **Upstream reference**: Backend at ; Zenkai API client at 
- **Desktop status**: Rust API integration layer needs to be consolidated (Phase 3). Existing  provides core logic but needs alignment with upstream contract.
- **Owner**: Rust Systems Engineer
- **Security**: Token storage in OS credential store; never in renderer localStorage.
- **Tests**: Serialization/deserialization, auth lifecycle, session expiry, timeout, cancellation, retry/idempotency, rate-limit, redacted logging, IPC validation.

### Authentication & Session State
- **Classification**: COMPLETE (shared backend)
- **Upstream reference**:  routes; session cookie  with HttpOnly, SameSite=Lax; Bearer token fallback.
- **Desktop status**: Desktop already has session management in  and . Need to verify alignment with upstream cookie naming and validation flow.
- **Owner**: Authentication & Security Agent
- **Security**: Secure flag in prod only; HttpOnly cookie; no token exposure to renderer.
- **Tests**: Web-to-desktop sync, desktop-to-web sync, duplicate event handling, concurrent updates, network loss during write, reconnection and recovery, logout and account switching, expired session behavior.

### Account / Session Identity
- **Classification**: PARTIAL — needs synchronization implementation
- **Upstream reference**:  routes;  for bi-directional LWW sync.
- **Desktop status**: Library and progress synchronization partially implemented but needs full bi-directional sync with upstream  endpoint.
- **Owner**: QA Lead / Rust Engineer
- **Security**: LWW conflict resolution; no silent overwrites; explicit handling of stale data.
- **Tests**: Web-to-desktop sync, desktop-to-web sync, duplicate event handling, concurrent updates, network loss during write, reconnection and recovery, logout and account switching, expired session behavior, empty and large libraries, pagination and partial API responses.

## P1 — Core Product Parity

### Search
- **Classification**: PARTIAL
- **Upstream reference**: Backend supports  with filters and search; frontend uses   and search queries.
- **Desktop status**: Desktop has search UI but needs backend API integration. Search queries need to route through the shared Rust API client.
- **Owner**: Full-Stack Engineer
- **Tests**: Search query correctness, empty search, Unicode search, pagination, details consistency, missing metadata.

### Catalogue / Details
- **Classification**: PARTIAL
- **Upstream reference**:  list,  detail (via service layer),  routes.
- **Desktop status**: Details page exists but data source needs to shift from direct provider calls to shared backend API.
- **Owner**: Full-Stack Engineer
- **Tests**: Details consistency, missing metadata, schedule timezone handling, manga direction, reading progress persistence.

### Schedule
- **Classification**: PARTIAL
- **Upstream reference**:  routes (today, week, upcoming, recent); sync-triggerable per-title.
- **Desktop status**: Schedule UI exists but data source needs backend integration.
- **Owner**: Full-Stack Engineer
- **Tests**: Schedule query correctness, timezone handling, manga direction, reading progress persistence.

### Watchlist
- **Classification**: PARTIAL
- **Upstream reference**:  routes (get, upsert, remove, batch);  for progress tracking.
- **Desktop status**: Library integration partially done via Rust core; needs full sync with .
- **Owner**: Rust Engineer
- **Tests**: Library add/remove, batch sync, progress save/clear, concurrent updates, conflict resolution.

### Manga & Reading Progress
- **Classification**: PARTIAL
- **Upstream reference**:  routes (list, search, detail, chapters, pages); reading progress in .
- **Desktop status**: Manga reader exists (libmpv-based) but catalogue integration needs backend API.
- **Owner**: Rust/media Engineer
- **Tests**: Search query correctness, empty search, Unicode search, pagination, details consistency, manga direction, reading progress persistence.

## P2 — Ecosystem Parity

### AniList/MAL Synchronization
- **Classification**: DEFERRED
- **Upstream reference**: AniList provider integration exists in backend; no direct desktop sync needed unless standalone client required.
- **Owner**: N/A
- **Rationale**: Upstream handles AniList integration at the server level; desktop can reuse computed metadata from shared backend.

### Profiles & Badges
- **Classification**: DEFERRED
- **Upstream reference**: Profile metadata and verified badges are part of user model; exposed via .
- **Owner**: N/A
- **Rationale**: Valid feature but not critical for core desktop functionality; can be addressed in a later phase.

### Notifications
- **Classification**: DEFERRED
- **Upstream reference**: Notification routes may exist; not yet investigated.
- **Owner**: N/A

### Community Metadata
- **Classification**: DEFERRED
- **Upstream reference**: Community data may be part of profile/progress endpoints.
- **Owner**: N/A

## P3 — Advanced Social Capabilities

### WebSocket Community Chat
- **Classification**: DEFERRED
- **Upstream reference**: WebSocket events for chat, reactions, emoji, presence.
- **Owner**: N/A
- **Rationale**: Requires significant architecture changes; deferred until P0-P2 foundation is solid.

### Reactions & Emoji
- **Classification**: DEFERRED
- **Upstream reference**: 7TV/Noto emoji integration; emoji search and categories.
- **Owner**: N/A

### Presence
- **Classification**: DEFERRED
- **Upstream reference**: Presence tracking via backend.
- **Owner**: N/A

### Watch-together Synchronization
- **Classification**: DEFERRED
- **Upstream reference**: Watch-together sync protocol.
- **Owner**: N/A

## Dependency Graph & Implementation Sequence



*Each phase must pass its exit gate before the next begins. Parallel work is only permitted for truly independent modules (e.g., GPU shaders vs. API contracts).*

---
*Feature parity map generated from upstream web backend at commit ddd7726 and desktop inspection at fea47ba.*
