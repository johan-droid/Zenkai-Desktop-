# Acceptance Gate: GATE-COMM — Community Hub, Direct Messaging & Watch Parties

**Target System**: Supabase Realtime Chat, WebRTC Watch Parties & Direct Messaging  
**Feature IDs**: `FEAT-COMM-01`, `FEAT-MESSAGES-01`, `FEAT-PARTY-01`  
**Gate Owner**: Senior Test Automation Engineer  
**Status**: **STRUCTURAL ONLY (WebSocket / WebRTC Requires Live Multi-Peer Session)**  

---

## 1. Mandatory Pass Criteria

1. **Community Room Connectivity**:
   - Navigation to `#/community` connects to Supabase Realtime channel.
   - Channel switchers (General, Spoilers, Seasonal) subscribe to correct topic.
2. **Message Stream**:
   - Outgoing messages broadcast with user profile data.
   - Incoming messages render in stream without duplicate keys or DOM memory leaks.
3. **WebRTC Watch Party**:
   - Creating watch party generates room code.
   - Playhead sync events broadcast within 200ms latency tolerance.
- Guests default to host AV control, then may enable their own server/audio without losing episode or playhead synchronization.
- Host AV heartbeats and direct server/audio/audio-track events do not override a guest while own-AV mode is enabled.
- Manual HLS audio-track selection survives track-list refreshes and index reordering; a deliberate SUB/DUB mode change clears the manual preference.
- Unit coverage: `tests/unit/party-av-policy.test.ts` and `tests/unit/audio-track-preference.test.ts`.

---

## 2. Verification Protocol & Execution Evidence

- **Navigation Verification**: Route `#/community` reachable via sidebar link (`@e34`).
- **Structural Integrity**: React components mount cleanly; WebSocket handler includes reconnection backoff.
- **Guest AV policy**: Unit tests cover host-following defaults, own-AV isolation, continued episode control, and local audio availability constraints.
- **HLS audio preference**: Unit tests cover exact language/label matching, fallback matching, and missing-track behavior after provider refresh.
- **Physical Boundary Note**: Full peer-to-peer WebRTC playhead synchronization requires live multi-user network peers; marked **STRUCTURAL ONLY** in automated single-instance CI environments.

---

## 3. Verdict
**STRUCTURAL ONLY**: Component lifecycle and routing verified; multi-peer live sync deferred to staging multi-client environments.

