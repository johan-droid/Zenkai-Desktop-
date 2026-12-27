import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("electron", () => ({
  app: {
    setAsDefaultProtocolClient: vi.fn(() => true),
    requestSingleInstanceLock: vi.fn(() => true),
    quit: vi.fn(),
    on: vi.fn(),
  },
  BrowserWindow: {
    getAllWindows: vi.fn(() => []),
  },
}));

import {
  MAX_PENDING_AUTH_CALLBACKS,
  drainPendingAuthCallbacks,
  handleDeepLink,
  parseAuthDeepLink,
  resetAuthCallbackQueueForTest,
} from "../../src/main/protocol";
import {
  ElectronOAuthGuard,
  constantTimeEqual,
  generateOAuthNonceHex,
} from "../../src/renderer/src/lib/oauthState";

describe("P1-D: Electron deep-link callback queue & OAuth state validation", () => {
  beforeEach(() => {
    resetAuthCallbackQueueForTest();
  });

  it("queues cold-start callbacks in FIFO order and drains them exactly once", () => {
    handleDeepLink("zenkai://auth/callback?code=code_first&state=state_1111111111111111");
    handleDeepLink("zenkai://auth/callback?code=code_second&state=state_2222222222222222");

    const drained = drainPendingAuthCallbacks();
    expect(drained).toEqual([
      { code: "code_first", state: "state_1111111111111111" },
      { code: "code_second", state: "state_2222222222222222" },
    ]);

    // Second drain is empty (no duplicate delivery)
    expect(drainPendingAuthCallbacks()).toEqual([]);
  });

  it("bounds queue size and drops oldest entries when full", () => {
    for (let i = 0; i < MAX_PENDING_AUTH_CALLBACKS + 5; i++) {
      handleDeepLink(`zenkai://auth/callback?code=c_${i}`);
    }
    const drained = drainPendingAuthCallbacks();
    expect(drained).toHaveLength(MAX_PENDING_AUTH_CALLBACKS);
    expect(drained[0]?.code).toBe("c_5");
    expect(drained[drained.length - 1]?.code).toBe(`c_${MAX_PENDING_AUTH_CALLBACKS + 4}`);
  });

  it("sanitizes invalid state values and never logs raw tokens/codes/URLs", () => {
    const spy = vi.spyOn(console, "log").mockImplementation(() => {});
    handleDeepLink("zenkai://auth/callback?code=TOP_SECRET_CODE_XYZ&state=bad%20space");
    handleDeepLink("zenkai://auth/callback#access_token=TOP_SECRET_TOKEN_ABC&refresh_token=TOP_SECRET_REF");
    handleDeepLink("not-a-valid-url-TOP_SECRET_RAW");

    const logged = spy.mock.calls.flat().join(" ");
    expect(logged).not.toContain("TOP_SECRET_CODE_XYZ");
    expect(logged).not.toContain("TOP_SECRET_TOKEN_ABC");
    expect(logged).not.toContain("TOP_SECRET_REF");
    expect(logged).not.toContain("TOP_SECRET_RAW");
    spy.mockRestore();

    const parsed = parseAuthDeepLink("zenkai://auth/callback?code=abc&state=bad%20space");
    expect(parsed?.payload.state).toBeNull();
  });

  it("validates state match, expiry, missing state, and replay in ElectronOAuthGuard", () => {
    const guard = new ElectronOAuthGuard();
    const state = generateOAuthNonceHex();
    expect(state).toMatch(/^[0-9a-f]{64}$/);
    expect(constantTimeEqual(state, state)).toBe(true);
    expect(constantTimeEqual(state, `${state}x`)).toBe(false);

    // Strict mode: rejects missing and mismatched state
    guard.begin(state, 1000, 60_000, { requireStateMatch: true });
    expect(guard.validateCallback(null, 2000)).toEqual({ ok: false, reason: "missing_state" });
    expect(guard.validateCallback("wrong_state_value_0000", 2000)).toEqual({
      ok: false,
      reason: "state_mismatch",
    });
    expect(guard.validateCallback(state, 2000)).toEqual({ ok: true });
    // Replaying the consumed state fails even with no active attempt
    expect(guard.validateCallback(state, 2500)).toEqual({ ok: false, reason: "replayed" });

    // Expiry enforcement
    const s2 = generateOAuthNonceHex();
    guard.begin(s2, 10_000, 5_000, { requireStateMatch: true });
    expect(guard.validateCallback(s2, 20_000)).toEqual({ ok: false, reason: "expired" });

    // Optional state mode (Supabase handles provider state internally): allows missing state,
    // still rejects mismatched/expired/replayed state if echoed.
    const s3 = generateOAuthNonceHex();
    guard.begin(s3, 10_000, 60_000, { requireStateMatch: false });
    expect(guard.validateCallback("attacker_state_123456", 12_000)).toEqual({
      ok: false,
      reason: "state_mismatch",
    });
    expect(guard.validateCallback(null, 12_000)).toEqual({ ok: true });
  });
});
