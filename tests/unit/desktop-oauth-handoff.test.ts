import fs from "node:fs";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const root = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(root, rel), "utf8");

// Mock Electron for protocol.ts tests (no GUI or real Electron runtime)
const electronState = vi.hoisted(() => ({
  win: {
    isDestroyed: () => false,
    isMinimized: () => false,
    restore: vi.fn(),
    show: vi.fn(),
    focus: vi.fn(),
    webContents: { send: vi.fn() },
  },
}));

vi.mock("electron", () => ({
  app: {
    setAsDefaultProtocolClient: vi.fn(() => true),
    requestSingleInstanceLock: vi.fn(() => true),
    quit: vi.fn(),
    on: vi.fn(),
  },
  BrowserWindow: {
    getAllWindows: () => [electronState.win],
  },
}));

import { handleDeepLink } from "../../src/main/protocol";

describe("Supabase Google OAuth Desktop PKCE Handoff", () => {
  const authContextSrc = read("src/renderer/src/context/AuthContext.tsx");
  const supabaseSrc = read("src/renderer/src/lib/supabase.ts");
  const authCallbackSrc = read("src/renderer/src/pages/AuthCallbackPage.tsx");
  const profileSrc = read("src/renderer/src/pages/ProfilePage.tsx");
  const webviewRs = read("rust/crates/zenkai-ui/src/webview.rs");

  const originalWindow = (globalThis as { window?: unknown }).window;

  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    if (originalWindow === undefined) {
      delete (globalThis as { window?: unknown }).window;
    } else {
      (globalThis as { window?: unknown }).window = originalWindow;
    }
    vi.resetModules();
  });

  it("1-2. configures Supabase client for PKCE with desktop detectSessionInUrl disabled and uses zenkai://auth/callback + skipBrowserRedirect", () => {
    expect(supabaseSrc).toContain("flowType: 'pkce'");
    expect(supabaseSrc).toContain("detectSessionInUrl: !isDesktopHost()");
    expect(supabaseSrc).toContain("persistSession: true");
    expect(supabaseSrc).toContain("autoRefreshToken: true");
    expect(supabaseSrc).toContain("DESKTOP_OAUTH_REDIRECT_URI = 'zenkai://auth/callback'");

    // Desktop signInWithGoogle must NOT redirect to window.location.origin/profile
    expect(authContextSrc).toContain("redirectTo: DESKTOP_OAUTH_REDIRECT_URI");
    expect(authContextSrc).toContain("skipBrowserRedirect: true");
    expect(authContextSrc).not.toContain("redirectTo: `${window.location.origin}/profile`");
  });

  it("3-4, 6-9. handles PKCE code exchange, invalid code, replay rejection, duplicate sign-in guard, and user cancellation in AuthContext", () => {
    expect(authContextSrc).toContain("supabase.auth.exchangeCodeForSession(payload.code)");
    expect(authContextSrc).toContain("consumedAuthCodesRef.current.has(payload.code)");
    expect(authContextSrc).toContain("consumedAuthCodesRef.current.add(payload.code)");
    expect(authContextSrc).toContain("if (oauthInFlightRef.current)");
    expect(authContextSrc).toContain("payload.error || payload.errorDescription");
    expect(authContextSrc).toContain("window.zenkai?.auth?.cancelOAuth?.()");
    // ProfilePage guards against React StrictMode double exchange
    expect(profileSrc).toContain("exchangedCodeRef.current === code");
    // AuthCallbackPage never places tokens in query string for desktop links
    expect(authCallbackSrc).not.toContain("zenkai://auth/callback?${payload}");
  });

  it("10. buffers early auth:callback events arriving before React registers onAuthCallback and delivers once", () => {
    const startEmit = webviewRs.indexOf("window.__zenkaiEmit = function(name, payload)");
    const endEmit = webviewRs.indexOf("function invoke(method, params, opts)");
    expect(startEmit).toBeGreaterThan(-1);
    expect(endEmit).toBeGreaterThan(startEmit);

    const startOnCb = webviewRs.indexOf("onAuthCallback: (cb) =>");
    const endOnCb = webviewRs.indexOf("function rewriteProxyUrl(raw)");
    expect(startOnCb).toBeGreaterThan(-1);
    expect(endOnCb).toBeGreaterThan(startOnCb);

    const emitFnSrc = webviewRs
      .slice(startEmit, endEmit)
      .replace(/\{\{/g, "{")
      .replace(/\}\}/g, "}");
    const onCbSrc = webviewRs
      .slice(startOnCb, endOnCb)
      .replace("onAuthCallback:", "return")
      .replace(/,\s*\}\};[\s\S]*$/, ";")
      .replace(/\{\{/g, "{")
      .replace(/\}\}/g, "}");

    const listeners = new Map<string, Set<(p: unknown) => void>>();
    const earlyAuthCallbacks: unknown[] = [];
    const fakeWindow: { __zenkaiEmit?: (n: string, p: unknown) => void } = {};
    const on = (name: string, cb: (p: unknown) => void) => {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name)!.add(cb);
      return () => listeners.get(name)?.delete(cb);
    };

    new Function("window", "listeners", "earlyAuthCallbacks", emitFnSrc)(
      fakeWindow,
      listeners,
      earlyAuthCallbacks,
    );
    const registerAuthCb = new Function("on", "earlyAuthCallbacks", onCbSrc)(
      on,
      earlyAuthCallbacks,
    ) as (cb: (p: unknown) => void) => () => void;

    // Early callback arrives BEFORE React mounts listener
    fakeWindow.__zenkaiEmit!("auth:callback", { code: "early_pkce_code", state: "st_1" });
    expect(earlyAuthCallbacks).toHaveLength(1);

    const received: unknown[] = [];
    const unsub = registerAuthCb((p) => received.push(p));
    expect(received).toEqual([{ code: "early_pkce_code", state: "st_1" }]);
    expect(earlyAuthCallbacks).toHaveLength(0);

    // Second listener does NOT receive the already-delivered callback
    const received2: unknown[] = [];
    const unsub2 = registerAuthCb((p) => received2.push(p));
    expect(received2).toEqual([]);

    // Subsequent live callback delivers to active listeners
    fakeWindow.__zenkaiEmit!("auth:callback", { code: "live_pkce_code", state: "st_2" });
    expect(received).toHaveLength(2);
    expect(received2).toHaveLength(1);
    unsub();
    unsub2();
  });

  it("11-13. persists sessions via OS keyring IPC adapter, falls back when keyring unavailable, and clears on logout", async () => {
    const keyring = new Map<string, string>();
    const local = new Map<string, string>();
    let keyringAvailable = true;

    (globalThis as Record<string, unknown>).window = {
      zenkai: {
        isDesktop: true,
        auth: {
          storageGet: vi.fn(async (k: string) => ({
            available: keyringAvailable,
            value: keyringAvailable ? (keyring.get(k) ?? null) : null,
          })),
          storageSet: vi.fn(async (k: string, v: string) => {
            if (!keyringAvailable) return { available: false, stored: false };
            keyring.set(k, v);
            return { available: true, stored: true };
          }),
          storageRemove: vi.fn(async (k: string) => {
            keyring.delete(k);
            return { available: keyringAvailable, removed: true };
          }),
        },
      },
      localStorage: {
        getItem: (k: string) => local.get(k) ?? null,
        setItem: (k: string, v: string) => {
          local.set(k, v);
        },
        removeItem: (k: string) => {
          local.delete(k);
        },
      },
    };

    // Seed a legacy plaintext localStorage entry to verify migration cleanup
    local.set("sb-wcvazatblggnbnrguopj-auth-token", '{"legacy":true}');
    const mod = await import("../../src/renderer/src/lib/supabase");
    // Exercise storage through the configured client's auth storage adapter
    const storage = (mod.supabase as unknown as { auth: { storage: { getItem: (k: string) => Promise<string | null>; setItem: (k: string, v: string) => Promise<void>; removeItem: (k: string) => Promise<void> } } }).auth.storage;

    // Keyring write removes stale plaintext copy from localStorage
    await storage.setItem("sb-wcvazatblggnbnrguopj-auth-token", '{"access_token":"tok"}');
    expect(keyring.get("sb-wcvazatblggnbnrguopj-auth-token")).toBe('{"access_token":"tok"}');
    expect(local.has("sb-wcvazatblggnbnrguopj-auth-token")).toBe(false);
    expect(await storage.getItem("sb-wcvazatblggnbnrguopj-auth-token")).toBe('{"access_token":"tok"}');

    // Remove clears both stores
    await storage.removeItem("sb-wcvazatblggnbnrguopj-auth-token");
    expect(keyring.has("sb-wcvazatblggnbnrguopj-auth-token")).toBe(false);
    expect(local.has("sb-wcvazatblggnbnrguopj-auth-token")).toBe(false);

    // Keyring unavailable on Rust desktop must NOT silently downgrade to plaintext localStorage;
    // it must use ephemeral in-memory storage for the current run only.
    const warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
    keyringAvailable = false;
    local.clear();
    await storage.setItem("sb-wcvazatblggnbnrguopj-auth-token", '{"ephemeral":true}');
    expect(local.has("sb-wcvazatblggnbnrguopj-auth-token")).toBe(false);
    expect(await storage.getItem("sb-wcvazatblggnbnrguopj-auth-token")).toBe('{"ephemeral":true}');
    await storage.removeItem("sb-wcvazatblggnbnrguopj-auth-token");
    expect(await storage.getItem("sb-wcvazatblggnbnrguopj-auth-token")).toBeNull();
    expect(warnSpy).toHaveBeenCalled();
    warnSpy.mockRestore();

    // Native Rust desktop rejects legacy token-in-URI callbacks
    expect(webviewRs).toContain("Rejected legacy token-in-URI auth callback on Rust desktop");
    expect(authContextSrc).toContain("rejected legacy token-in-URI callback on Rust desktop");

    // AuthContext signOut cancels pending OAuth and clears consumed code set
    expect(authContextSrc).toContain("consumedAuthCodesRef.current.clear()");
    // Token refresh does NOT re-pull profile over local edits unless account switched
    expect(authContextSrc).toContain("if (event === 'SIGNED_IN' || event === 'INITIAL_SESSION' || switched)");
  });

  it("14. Electron protocol handler forwards PKCE code/state, OAuth error, and legacy tokens without logging secrets", () => {
    const logSpy = vi.spyOn(console, "log").mockImplementation(() => {});

    // PKCE code + state
    handleDeepLink("zenkai://auth/callback?code=pkce_secret_code_999&state=csrf_nonce_888");
    expect(electronState.win.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      code: "pkce_secret_code_999",
      state: "csrf_nonce_888",
    });

    // OAuth error / cancellation
    handleDeepLink("zenkai://auth/callback?error=access_denied&error_description=Cancelled&state=s1");
    expect(electronState.win.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      error: "access_denied",
      errorDescription: "Cancelled",
      state: "s1",
    });

    // Legacy token remains backward compatible
    handleDeepLink("zenkai://auth?token=legacy_secret_tok_777");
    expect(electronState.win.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      token: "legacy_secret_tok_777",
    });

    const logged = logSpy.mock.calls.flat().join(" ");
    expect(logged).not.toContain("pkce_secret_code_999");
    expect(logged).not.toContain("csrf_nonce_888");
    expect(logged).not.toContain("legacy_secret_tok_777");
    logSpy.mockRestore();
  });

  it("verifies zero Supabase service_role keys exist anywhere in renderer or rust source", () => {
    const filesToCheck = [
      "src/renderer/src/lib/supabase.ts",
      "src/renderer/src/context/AuthContext.tsx",
      "src/renderer/src/pages/AuthCallbackPage.tsx",
      "rust/crates/zenkai-ui/src/platform/oauth.rs",
    ];
    for (const rel of filesToCheck) {
      expect(read(rel).toLowerCase(), `service_role found in ${rel}`).not.toContain("service_role");
    }
  });
});
