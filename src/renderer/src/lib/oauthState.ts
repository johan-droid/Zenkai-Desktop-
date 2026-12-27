/**
 * Electron/desktop OAuth state & callback-deduplication guard.
 * Pure, deterministic helpers usable in headless unit tests without DOM/Electron.
 */

export const OAUTH_STATE_TTL_MS = 300_000;
const MAX_REPLAY_CACHE = 64;

export interface PendingElectronOAuthState {
  state: string;
  createdAtMs: number;
  expiresAtMs: number;
  requireStateMatch: boolean;
}

export function constantTimeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

export class ElectronOAuthGuard {
  private pending: PendingElectronOAuthState | null = null;
  private replayedStates = new Set<string>();
  private replayOrder: string[] = [];

  begin(
    state: string,
    nowMs = Date.now(),
    ttlMs = OAUTH_STATE_TTL_MS,
    opts?: { requireStateMatch?: boolean },
  ): PendingElectronOAuthState {
    if (!state || state.length < 16 || state.length > 256 || /\s/.test(state)) {
      throw new Error("Invalid OAuth state nonce");
    }
    this.pending = {
      state,
      createdAtMs: nowMs,
      expiresAtMs: nowMs + ttlMs,
      requireStateMatch: opts?.requireStateMatch ?? true,
    };
    return this.pending;
  }

  clear(): void {
    this.pending = null;
  }

  getPending(): PendingElectronOAuthState | null {
    return this.pending;
  }

  /**
   * Validates an incoming OAuth callback state against the active pending attempt.
   * - Always rejects replayed state values (even with no active attempt).
   * - Always rejects expired attempts.
   * - When `incomingState` is present during an active attempt, enforces constant-time match.
   * - When `incomingState` is missing during an active attempt, rejects if `requireStateMatch` is true
   *   (set when the nonce was transmitted to the IdP); otherwise consumes the pending attempt safely.
   */
  validateCallback(
    incomingState: string | null | undefined,
    nowMs = Date.now(),
  ): { ok: true } | { ok: false; reason: "expired" | "missing_state" | "state_mismatch" | "replayed" } {
    if (incomingState && this.replayedStates.has(incomingState)) {
      return { ok: false, reason: "replayed" };
    }

    if (this.pending) {
      if (nowMs > this.pending.expiresAtMs) {
        this.pending = null;
        return { ok: false, reason: "expired" };
      }
      if (!incomingState) {
        if (this.pending.requireStateMatch) {
          return { ok: false, reason: "missing_state" };
        }
        this.pending = null;
        return { ok: true };
      }
      if (!constantTimeEqual(this.pending.state, incomingState)) {
        return { ok: false, reason: "state_mismatch" };
      }
      const consumed = this.pending.state;
      this.pending = null;
      this.recordConsumed(consumed);
      return { ok: true };
    }

    if (incomingState) {
      this.recordConsumed(incomingState);
    }
    return { ok: true };
  }

  private recordConsumed(state: string): void {
    if (this.replayedStates.has(state)) return;
    this.replayedStates.add(state);
    this.replayOrder.push(state);
    if (this.replayOrder.length > MAX_REPLAY_CACHE) {
      const oldest = this.replayOrder.shift();
      if (oldest) this.replayedStates.delete(oldest);
    }
  }
}

export function generateOAuthNonceHex(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}
