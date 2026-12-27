import { app, BrowserWindow } from "electron";

// T11 — zenkai:// deep links (auth transport). B2 remains open: this is the
// plumbing (protocol registration, single-instance handoff, parse + forward);
// the upstream auth scheme/flow decision does not depend on it.

const PROTOCOL = "zenkai";

function focusMainWindow(): void {
  const win = BrowserWindow.getAllWindows()[0];
  if (!win || win.isDestroyed()) return;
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

export function handleDeepLink(raw: string): void {
  let payload: Record<string, string | null> | null = null;
  let kind: "error" | "code" | "token" | null = null;
  try {
    const u = new URL(raw);
    if (u.protocol !== `${PROTOCOL}:`) return;
    if (u.hostname === "auth") {
      // Priority 1: OAuth error / user cancellation
      const err = extractAuthParam(u, "error");
      if (err && err.length <= 128) {
        const desc = extractAuthParam(u, "error_description");
        const state = extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state");
        payload = {
          error: err,
          errorDescription: desc && desc.length <= 512 ? desc : null,
          state: state && state.length <= 256 ? state : null,
        };
        kind = "error";
      } else {
        // Priority 2: PKCE single-use authorization code (preferred desktop flow)
        const code = extractAuthParam(u, "code");
        if (code && code.length <= 2048 && !/\s/.test(code)) {
          const state = extractAuthParam(u, "state") ?? extractAuthParam(u, "zk_state");
          payload = {
            code,
            state: state && state.length <= 256 ? state : null,
          };
          kind = "code";
        } else {
          // Priority 3: Legacy implicit/token deep link compatibility
          const direct = extractAuthParam(u, "token");
          if (direct && direct.length <= 8192) {
            payload = { token: direct };
            kind = "token";
          } else {
            const access = extractAuthParam(u, "access_token");
            if (access && access.length <= 4096) {
              const refresh = extractAuthParam(u, "refresh_token");
              if (refresh && refresh.length <= 4096) {
                const encoded = new URLSearchParams({
                  access_token: access,
                  refresh_token: refresh,
                }).toString();
                if (encoded.length <= 8192) {
                  payload = { token: encoded };
                  kind = "token";
                }
              } else {
                payload = { token: access };
                kind = "token";
              }
            }
          }
        }
      }
    }
  } catch {
    // never log the raw URL or the error message — both can carry secrets/codes
    console.log("[protocol] malformed deep link ignored");
    return;
  }
  focusMainWindow();
  if (payload && kind) {
    console.log(`[protocol] auth link received (kind=${kind}, value redacted)`);
    for (const win of BrowserWindow.getAllWindows()) {
      if (!win.isDestroyed()) win.webContents.send("auth:callback", payload);
    }
  } else {
    console.log("[protocol] deep link received (no auth payload)");
  }
}

export function registerProtocol(): void {
  if (!app.setAsDefaultProtocolClient(PROTOCOL)) {
    console.warn(
      `[protocol] could not register ${PROTOCOL}:// handler (expected in dev; packaged builds register via OS)`,
    );
  }

  // Single instance: second instance passes its argv via 'second-instance'.
  if (!app.requestSingleInstanceLock()) {
    app.quit();
    return;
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
}
