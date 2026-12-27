import { app, BrowserWindow } from "electron";
import type { AuthCallbackPayload } from "../shared/ipc-contract";

// T11 — zenkai:// deep links (auth transport).
const PROTOCOL = "zenkai";
export const MAX_PENDING_AUTH_CALLBACKS = 16;

let pendingAuthCallbacks: AuthCallbackPayload[] = [];
let rendererAuthSubscribed = false;

export function enqueueAuthCallback(payload: AuthCallbackPayload): void {
  if (pendingAuthCallbacks.length >= MAX_PENDING_AUTH_CALLBACKS) {
    pendingAuthCallbacks.shift();
  }
  pendingAuthCallbacks.push(payload);
}

export function drainPendingAuthCallbacks(): AuthCallbackPayload[] {
  rendererAuthSubscribed = true;
  if (pendingAuthCallbacks.length === 0) return [];
  const drained = pendingAuthCallbacks;
  pendingAuthCallbacks = [];
  return drained;
}

export function resetAuthCallbackQueueForTest(): void {
  pendingAuthCallbacks = [];
  rendererAuthSubscribed = false;
}

function focusMainWindow(): void {
  const win = BrowserWindow.getAllWindows().find((w) => !w.isDestroyed());
  if (!win) return;
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
}

export function findDeepLink(argv: readonly string[]): string | undefined {
  return argv.find((a) => a.startsWith(`${PROTOCOL}://`));
}

function extractAuthParam(u: URL, key: string): string | null {
  const fromQuery = u.searchParams.get(key);
  if (fromQuery && fromQuery.length > 0) return fromQuery;
  if (u.hash && u.hash.length > 1) {
    const cleanHash = u.hash.replace(/^#/, "").replace(/^\?/, "");
    const hashParams = new URLSearchParams(cleanHash);
    const fromHash = hashParams.get(key);
    if (fromHash && fromHash.length > 0) return fromHash;
  }
  return null;
}

function sanitizeStateParam(raw: string | null): string | null {
  if (!raw || raw.length === 0 || raw.length > 256 || /\s/.test(raw)) return null;
  return raw;
}

export function parseAuthDeepLink(
  raw: string,
): { payload: AuthCallbackPayload; kind: "error" | "code" | "token" } | null {
  const u = new URL(raw);
  if (u.protocol !== `${PROTOCOL}:` || u.hostname !== "auth") return null;

  // Priority 1: OAuth error / user cancellation
  const err = extractAuthParam(u, "error");
  if (err && err.length <= 128) {
    const desc = extractAuthParam(u, "error_description");
    const state = sanitizeStateParam(extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state"));
    return {
      kind: "error",
      payload: {
        error: err,
        errorDescription: desc && desc.length <= 512 ? desc : null,
        state,
      },
    };
  }

  // Priority 2: PKCE single-use authorization code (preferred desktop flow)
  const code = extractAuthParam(u, "code");
  if (code && code.length <= 2048 && !/\s/.test(code)) {
    const state = sanitizeStateParam(extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state"));
    return {
      kind: "code",
      payload: { code, state },
    };
  }

  // Priority 3: Legacy implicit/token deep link compatibility
  const direct = extractAuthParam(u, "token");
  if (direct && direct.length <= 8192) {
    const state = sanitizeStateParam(extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state"));
    return {
      kind: "token",
      payload: state ? { token: direct, state } : { token: direct },
    };
  }

  const access = extractAuthParam(u, "access_token");
  if (access && access.length <= 4096) {
    const state = sanitizeStateParam(extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state"));
    const refresh = extractAuthParam(u, "refresh_token");
    if (refresh && refresh.length <= 4096) {
      const encoded = new URLSearchParams({
        access_token: access,
        refresh_token: refresh,
      }).toString();
      if (encoded.length <= 8192) {
        return { kind: "token", payload: state ? { token: encoded, state } : { token: encoded } };
      }
    } else {
      return { kind: "token", payload: state ? { token: access, state } : { token: access } };
    }
  }

  return null;
}

export function handleDeepLink(raw: string): void {
  let u: URL;
  try {
    u = new URL(raw);
  } catch {
    // never log the raw URL or the error message — both can carry secrets/codes
    console.log("[protocol] malformed deep link ignored");
    return;
  }
  if (u.protocol !== `${PROTOCOL}:`) return;

  let parsed: { payload: AuthCallbackPayload; kind: "error" | "code" | "token" } | null = null;
  try {
    parsed = parseAuthDeepLink(raw);
  } catch {
    console.log("[protocol] malformed deep link ignored");
    return;
  }
  focusMainWindow();
  if (parsed) {
    console.log(`[protocol] auth link received (kind=${parsed.kind}, value redacted)`);
    const primaryWin = BrowserWindow.getAllWindows().find((w) => !w.isDestroyed());
    const winIsLoading =
      typeof primaryWin?.webContents?.isLoading === "function"
        ? primaryWin.webContents.isLoading()
        : false;
    if (!primaryWin || (!rendererAuthSubscribed && winIsLoading)) {
      enqueueAuthCallback(parsed.payload);
      return;
    }
    primaryWin.webContents.send("auth:callback", parsed.payload);
  } else {
    console.log("[protocol] deep link received (no auth payload)");
  }
}

export function registerProtocol(): boolean {
  if (!app.setAsDefaultProtocolClient(PROTOCOL)) {
    console.warn(
      `[protocol] could not register ${PROTOCOL}:// handler (expected in dev; packaged builds register via OS)`,
    );
  }

  // Single instance: second instance passes its argv via 'second-instance'.
  if (!app.requestSingleInstanceLock()) {
    app.quit();
    return false;
  }

  app.on("second-instance", (_e, argv) => {
    const url = findDeepLink(argv);
    if (url) handleDeepLink(url);
    else focusMainWindow(); // plain relaunch while running → just focus
  });

  // macOS delivers links via open-url instead of argv.
  app.on("open-url", (event, url) => {
    event.preventDefault();
    handleDeepLink(url);
  });

  return true;
}
