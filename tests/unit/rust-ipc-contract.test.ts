import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(root, rel), "utf8");

function walkFiles(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(full, out);
    else if (/\.(ts|tsx|js|jsx|mjs|cjs)$/.test(entry.name)) out.push(full);
  }
  return out;
}

describe("React / Rust IPC contract qualification", () => {
  const tsContract = read("src/shared/ipc-contract.ts");
  const webviewRs = read("rust/crates/zenkai-ui/src/webview.rs");
  const commandsRs = read("rust/crates/zenkai-ui/src/bridge/commands/mod.rs");
  const errorsRs = read("rust/crates/zenkai-ui/src/bridge/errors.rs");
  const eventsRs = read("rust/crates/zenkai-ui/src/bridge/events.rs");

  it("maps every IpcContract and RustIpcContract method in Rust init_script and IpcCommand::from_method", () => {
    const expectedMethods = [
      "settings:get",
      "settings:set",
      "settings:pickDownloadDir",
      "downloads:start",
      "downloads:resolve",
      "downloads:list",
      "downloads:remove",
      "downloads:pause",
      "downloads:resume",
      "downloads:retry",
      "downloads:storage",
      "rpc:set",
      "rpc:clear",
      "app:version",
      "app:checkUpdate",
      "app:startUpdateDownload",
      "app:installUpdate",
      "app:updateDiagnostics",
      "app:openFile",
      "window:loadWebPortal",
      "updater:check",
      "updater:start-download",
      "updater:install",
      "updater:diagnostics",
      "gpu:getDiagnostics",
      "ipc:cancel",
      "auth:beginOAuth",
      "auth:openAuthorizeUrl",
      "auth:cancelOAuth",
      "auth:drainCallbacks",
      "auth:storageGet",
      "auth:storageSet",
      "auth:storageRemove",
    ];

    for (const method of expectedMethods) {
      expect(tsContract, `missing in ipc-contract.ts: ${method}`).toContain(`"${method}"`);
      expect(commandsRs, `missing in bridge/commands/mod.rs: ${method}`).toContain(`"${method}"`);
    }

    // Methods invoked directly by Rust init_script (aliases like updater:* map to the same IpcCommand).
    const initScriptInvoked = [
      "settings:get",
      "settings:set",
      "settings:pickDownloadDir",
      "downloads:start",
      "downloads:resolve",
      "downloads:list",
      "downloads:remove",
      "downloads:pause",
      "downloads:resume",
      "downloads:retry",
      "downloads:storage",
      "rpc:set",
      "rpc:clear",
      "app:version",
      "app:checkUpdate",
      "app:startUpdateDownload",
      "app:installUpdate",
      "app:updateDiagnostics",
      "app:openFile",
      "window:loadWebPortal",
      "ipc:cancel",
      "gpu:getDiagnostics",
      "system:openExternal",
      "tmdb:status",
      "tmdb:setCredentials",
      "tmdb:clearCredentials",
      "player:load",
      "player:play",
      "player:pause",
      "player:close",
      "player:seek",
      "player:setMuted",
      "player:setVolume",
      "player:setFullscreen",
      "player:setSpeed",
      "player:setUpscale",
      "player:renderFrame",
      "player:addSubtitle",
      "player:selectTrack",
      "player:state",
      "api:fetch",
    ];

    for (const method of initScriptInvoked) {
      expect(webviewRs, `missing invoke("${method}") in webview.rs`).toContain(`"${method}"`);
      expect(commandsRs, `missing "${method}" in bridge/commands/mod.rs`).toContain(`"${method}"`);
    }
  });

  it("matches all structured BridgeErrorCode variants across TypeScript and Rust", () => {
    const tsCodes = [
      "INVALID_PARAMS",
      "UNAUTHORIZED",
      "SECURITY_VIOLATION",
      "UNKNOWN_METHOD",
      "CONFLICT",
      "NOT_FOUND",
      "TIMEOUT",
      "CANCELLED",
      "UNAVAILABLE",
      "INTERNAL",
    ];
    const rustVariants = [
      "InvalidParams",
      "Unauthorized",
      "SecurityViolation",
      "UnknownMethod",
      "Conflict",
      "NotFound",
      "Timeout",
      "Cancelled",
      "Unavailable",
      "Internal",
    ];

    for (const code of tsCodes) {
      expect(tsContract).toContain(`"${code}"`);
    }
    for (const variant of rustVariants) {
      expect(errorsRs).toContain(variant);
    }
  });

  it("matches public event channel names across ipc-contract.ts, events.rs, and webview.rs", () => {
    const publicEvents = [
      "playback:pause",
      "notify:click",
      "auth:callback",
      "downloads:progress",
      "updater:status",
    ];
    for (const ev of publicEvents) {
      expect(tsContract, `missing event in ipc-contract.ts: ${ev}`).toContain(`"${ev}"`);
      expect(eventsRs, `missing event in events.rs: ${ev}`).toContain(`"${ev}"`);
      expect(webviewRs, `missing event listener in webview.rs: ${ev}`).toContain(`"${ev}"`);
    }
    expect(eventsRs).toContain('"player:state"');
    expect(webviewRs).toContain('"player:state"');
  });

  it("keeps downloads:progress payload field names aligned between TypeScript and Rust", () => {
    for (const field of [
      "id",
      "status",
      "bytes",
      "total",
      "segmentsDone",
      "segmentsTotal",
      "error",
    ]) {
      expect(tsContract).toContain(field);
      expect(eventsRs).toContain(`"${field}"`);
    }
  });

  it("verifies React renderer has zero direct Electron runtime imports or globals", () => {
    const files = walkFiles(path.join(root, "src/renderer/src"));
    expect(files.length).toBeGreaterThan(20);
    const forbidden = /\bwindow\.electron\b|\bipcRenderer\b|\brequire\s*\(|\bELECTRON_/;
    const offenders: string[] = [];
    for (const file of files) {
      const content = fs.readFileSync(file, "utf8");
      if (forbidden.test(content)) {
        offenders.push(path.relative(root, file));
      }
    }
    expect(offenders).toEqual([]);
  });

  it("preserves structured error codes, correlationId, safe fallback, and cancellation in __zenkaiResolve", async () => {
    const start = webviewRs.indexOf("window.__zenkaiResolve = function(resp)");
    const end = webviewRs.indexOf("window.__zenkaiEmit = function(name, payload)");
    expect(start).toBeGreaterThan(-1);
    expect(end).toBeGreaterThan(start);
    const fnSrc = webviewRs
      .slice(start, end)
      .replace(/\{\{/g, "{")
      .replace(/\}\}/g, "}");

    const pending = new Map<
      number,
      { resolve: (v: unknown) => void; reject: (e: unknown) => void }
    >();
    const fakeWindow: { __zenkaiResolve?: (r: Record<string, unknown>) => void } = {};
    new Function("window", "pending", fnSrc)(fakeWindow, pending);
    expect(typeof fakeWindow.__zenkaiResolve).toBe("function");

    const invokeMock = (id: number) =>
      new Promise((resolve, reject) => pending.set(id, { resolve, reject }));

    // 1. Success response unchanged
    const okP = invokeMock(1);
    fakeWindow.__zenkaiResolve!({ id: 1, ok: true, result: { version: "1.3.0" } });
    await expect(okP).resolves.toEqual({ version: "1.3.0" });

    // 2. Structured error retains message, code, and correlationId
    const errP = invokeMock(2);
    fakeWindow.__zenkaiResolve!({
      id: 2,
      ok: false,
      error: "Origin rejected",
      errorCode: "UNAUTHORIZED",
      correlationId: "req-42",
    });
    await expect(errP).rejects.toMatchObject({
      message: "Origin rejected",
      code: "UNAUTHORIZED",
      correlationId: "req-42",
    });

    // 3. Unknown/missing errorCode gets safe INTERNAL fallback
    const unkP = invokeMock(3);
    fakeWindow.__zenkaiResolve!({ id: 3, ok: false });
    await expect(unkP).rejects.toMatchObject({
      message: "Bridge error",
      code: "INTERNAL",
    });

    // 4. CANCELLED error is distinguishable from ordinary failures
    const cancelP = invokeMock(4);
    fakeWindow.__zenkaiResolve!({
      id: 4,
      ok: false,
      error: "Request cancelled",
      errorCode: "CANCELLED",
      correlationId: "req-99",
    });
    await expect(cancelP).rejects.toMatchObject({
      message: "Request cancelled",
      code: "CANCELLED",
      cancelled: true,
      correlationId: "req-99",
    });
  });

  it("tracks playback:state and keeps window:loadWebPortal strictly typed without permissive unions", () => {
    const envDts = read("src/renderer/src/env.d.ts");
    expect(commandsRs).toContain('"playback:state"');
    expect(webviewRs).toContain('method: "playback:state"');
    expect(webviewRs).toContain("activeVideos");
    expect(tsContract).toContain("export type WebPortalResult = { opened: boolean; url: string };");
    expect(tsContract).toContain('Omit<IpcContract, "window:loadWebPortal">');
    expect(tsContract).toContain('"window:loadWebPortal": () => Promise<WebPortalResult>;');
    expect(envDts).toContain('loadWebPortal?: IpcContract["window:loadWebPortal"];');
    expect(envDts).not.toContain("void | Promise");
    expect(tsContract).toContain("export interface BridgeIpcError extends Error");
  });
});
