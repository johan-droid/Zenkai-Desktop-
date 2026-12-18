import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hoisted = await vi.hoisted(async () => {
  const fsM = await import("node:fs");
  const osM = await import("node:os");
  const pathM = await import("node:path");
  const ipcHandlers = new Map<string, (event: unknown, raw: unknown) => Promise<unknown>>();
  const tmpDir = fsM.mkdtempSync(pathM.join(osM.tmpdir(), "zenkai-sec-fix-"));
  const dlDir = pathM.join(tmpDir, "downloads");
  fsM.mkdirSync(dlDir, { recursive: true });
  return {
    ipcHandlers,
    tmpDir,
    dlDir,
    settings: {
      pauseOnClose: true,
      hwDecode: true,
      gpuPreference: "auto" as const,
      aiUpscale: false,
      spoilerFree: false,
      subtitleDelay: 0,
      downloadDir: dlDir,
      rpcEnabled: true,
      theme: "system" as const,
      channel: "stable" as const,
      installationId: "zenkai-test",
      updateServerUrl: "https://update.zenkai.cfd",
    },
  };
});

vi.mock("electron", () => ({
  app: {
    isPackaged: false,
    getPath: (k: string) => (k === "downloads" ? hoisted.dlDir : hoisted.tmpDir),
    whenReady: () => Promise.resolve(),
    on: vi.fn(),
  },
  BrowserWindow: {
    getFocusedWindow: () => null,
    getAllWindows: () => [],
  },
  dialog: {
    showOpenDialog: vi.fn(async () => ({ canceled: true, filePaths: [] })),
  },
  ipcMain: {
    handle: (ch: string, fn: (event: unknown, raw: unknown) => Promise<unknown>) => {
      hoisted.ipcHandlers.set(ch, fn);
    },
  },
  session: {
    defaultSession: {
      setPermissionRequestHandler: vi.fn(),
      webRequest: {
        onBeforeRequest: vi.fn(),
        onBeforeSendHeaders: vi.fn(),
        onCompleted: vi.fn(),
        onErrorOccurred: vi.fn(),
        onHeadersReceived: vi.fn(),
      },
    },
  },
  shell: {
    openExternal: vi.fn(),
  },
}));

vi.mock("../../src/main/settings", () => ({
  getSettings: () => hoisted.settings,
  updateSettings: (patch: Record<string, unknown>) => {
    Object.assign(hoisted.settings, patch);
    return hoisted.settings;
  },
}));

import {
  SsrfBlockedError,
  assertSafeExternalUrl,
  isPrivateIp,
  safeFetch,
  validateExternalUrlSync,
} from "../../src/main/api/ssrf";
import { createLogger, redactSensitiveString, redactUrl } from "../../src/main/logger";
import {
  applyCorsHeadersForInitiator,
  isAllowedOrigin,
  isTrustedCorsInitiator,
} from "../../src/main/security";
import { getActiveRendererPath } from "../../src/main/renderer-updater";
import { assertTrustedSender } from "../../src/main/ipc";
import "../../src/main/ipc/downloads.ipc";
import "../../src/main/ipc/settings.ipc";

describe("Security hardening fixes (Agent 5)", () => {
  const openServers: http.Server[] = [];

  beforeEach(() => {
    vi.restoreAllMocks();
    delete process.env.ZENKAI_ENFORCE_STRICT_SSRF;
  });

  afterEach(async () => {
    delete process.env.ZENKAI_ENFORCE_STRICT_SSRF;
    await Promise.all(
      openServers.splice(0).map(
        (srv) => new Promise<void>((resolve) => srv.close(() => resolve())),
      ),
    );
  });

  describe("1. SSRF validation & safeFetch redirect defense", () => {
    it("blocks private/loopback/metadata IPs, IPv4-mapped IPv6, credentials, and unsafe schemes", async () => {
      for (const bad of [
        "http://127.0.0.1:8080/secret",
        "http://localhost:3000/admin",
        "https://169.254.169.254/latest/meta-data/",
        "https://metadata.google.internal/computeMetadata/v1/",
        "http://10.0.0.5/internal",
        "http://172.16.0.1/internal",
        "http://192.168.1.1/router",
        "http://[::1]/loopback",
        "http://[::ffff:127.0.0.1]/mapped",
        "http://[::ffff:169.254.169.254]/mapped-meta",
        "https://user:pass@example.com/resource",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
      ]) {
        expect(() => validateExternalUrlSync(bad)).toThrow(SsrfBlockedError);
        await expect(assertSafeExternalUrl(bad)).rejects.toThrow(SsrfBlockedError);
      }

      expect(isPrivateIp("::ffff:7f00:1")).toBe(true);
      expect(isPrivateIp("::ffff:a9fe:a9fe")).toBe(true);
      expect(isPrivateIp("8.8.8.8")).toBe(false);
    });

    it("safeFetch validates redirect hops and blocks redirect to metadata IP", async () => {
      const srv = http.createServer((_req, res) => {
        res.statusCode = 302;
        res.setHeader("Location", "http://169.254.169.254/latest/meta-data/");
        res.end();
      });
      await new Promise<void>((resolve) => srv.listen(0, "127.0.0.1", resolve));
      openServers.push(srv);
      const addr = srv.address() as { port: number };

      await expect(
        safeFetch(`http://127.0.0.1:${addr.port}/start`, { allowLoopback: true }),
      ).rejects.toThrow(SsrfBlockedError);
    });

    it("downloads:start IPC rejects legacy private/loopback/metadata URLs", async () => {
      const errSpy = vi.spyOn(console, "error").mockImplementation(() => {});
      const startHandler = hoisted.ipcHandlers.get("downloads:start")!;
      expect(startHandler).toBeDefined();

      for (const unsafeUrl of [
        "http://127.0.0.1:8080/video.mp4",
        "https://169.254.169.254/latest/meta-data/",
        "http://10.0.0.1/video.mp4",
        "http://localhost:9000/video.mp4",
        "file:///etc/passwd",
      ]) {
        await expect(
          startHandler({}, { id: "ssrf-1", url: unsafeUrl, name: "bad.mp4" }),
        ).rejects.toThrow(/invalid payload for downloads:start/);
      }
      errSpy.mockRestore();
    });

    it("downloadDirect enforces SSRF when strict mode is active", async () => {
      process.env.ZENKAI_ENFORCE_STRICT_SSRF = "1";
      vi.resetModules();
      const mgr = await import("../../src/main/downloads/manager");
      mgr.startDownload({
        id: "ssrf-direct-1",
        url: "http://127.0.0.1:1/secret.mp4",
        name: "blocked.mp4",
      });

      await new Promise<void>((resolve) => {
        const start = Date.now();
        const poll = () => {
          const item = mgr.listDownloads().find((d) => d.id === "ssrf-direct-1");
          if (item && (item.status === "error" || Date.now() - start > 3000)) {
            resolve();
          } else {
            setTimeout(poll, 25);
          }
        };
        poll();
      });

      const entry = mgr.listDownloads().find((d) => d.id === "ssrf-direct-1");
      expect(entry?.status).toBe("error");
      expect(entry?.error).toMatch(/Blocked|SsrfBlockedError|loopback|private/i);
    });
  });

  describe("IPC sender validation", () => {
    it("fails closed when the sender frame is absent or untrusted", () => {
      expect(() => assertTrustedSender({} as never, "settings:get")).toThrow(
        "Unauthorized IPC sender",
      );
      expect(() => assertTrustedSender({ senderFrame: { url: "data:text/html,x" } } as never, "settings:get"))
        .toThrow("Unauthorized IPC sender");
    });
  });

  describe("2. Subtitles SSRF fallback removal", () => {
    it("never falls back to unguarded fetch() for loopback/metadata/unsafe subtitle URLs", async () => {
      vi.resetModules();
      const fetchSpy = vi.fn(async () => new Response("WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi"));
      vi.stubGlobal("fetch", fetchSpy);

      vi.doMock("../../src/main/api/routes", () => ({
        getMapping: vi.fn(async () => ({ imdb: "tt0388629" })),
        getSubtitles: vi.fn(async () => ({
          subtitles: [{ file: "http://127.0.0.1:8080/internal-subs.vtt", label: "Evil" }],
        })),
      }));

      const { downloadSubtitles } = await import("../../src/main/downloads/subtitles");
      const res = await downloadSubtitles({
        anilistId: 21,
        episode: 1,
        destinationTsPath: path.join(hoisted.dlDir, "ep1.ts"),
        title: "One Piece",
      });

      expect(res.saved).toBe(false);
      expect(res.reason).toBe("download_failed");
      expect(fetchSpy).not.toHaveBeenCalled();

      vi.unstubAllGlobals();
      vi.doUnmock("../../src/main/api/routes");
    });

    it("does not bypass ProxyProtocolDenied with raw fetch() for http:// URLs", async () => {
      vi.resetModules();
      const fetchSpy = vi.fn(async () => new Response("SHOULD NOT BE CALLED"));
      vi.stubGlobal("fetch", fetchSpy);

      vi.doMock("../../src/main/api/routes", () => ({
        getMapping: vi.fn(async () => ({ imdb: "tt0388629" })),
        getSubtitles: vi.fn(async () => ({
          subtitles: [{ file: "http://93.184.216.34/sub.vtt", label: "PlainHttp" }],
        })),
      }));

      const { downloadSubtitles } = await import("../../src/main/downloads/subtitles");
      const res = await downloadSubtitles({
        anilistId: 21,
        episode: 1,
        destinationTsPath: path.join(hoisted.dlDir, "ep2.ts"),
        title: "One Piece",
      });

      expect(res.saved).toBe(false);
      expect(res.reason).toBe("download_failed");
      expect(fetchSpy).not.toHaveBeenCalled();

      vi.unstubAllGlobals();
      vi.doUnmock("../../src/main/api/routes");
    });
  });

  describe("3. Deep-link & HTTP token log redaction", () => {
    it("redacts tokens, access_token fragments, userinfo, Bearer headers, and nested secrets", () => {
      expect(redactUrl("zenkai://auth?token=super_secret_jwt_123")).toBe(
        "zenkai://auth?token=[REDACTED]",
      );
      expect(
        redactUrl("zenkai://auth#access_token=oauth_secret_abc&token_type=bearer"),
      ).toBe("zenkai://auth#access_token=[REDACTED]&token_type=bearer");
      expect(redactUrl("https://alice:hunter2@api.example.com/v1?api_key=k123")).toBe(
        "https://[REDACTED]@api.example.com/v1?api_key=[REDACTED]",
      );
      expect(
        redactSensitiveString("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig"),
      ).toBe("Authorization: Bearer [REDACTED]");

      const spy = vi.spyOn(console, "info").mockImplementation(() => {});
      const logSpy = vi.spyOn(console, "log").mockImplementation(() => {});
      const logger = createLogger("AUTH");
      logger.info("Launched with deep link argument:", "zenkai://auth?token=dl_secret_999");
      logger.info("Nested payload", {
        user: { name: "ash", access_token: "nested_secret_token_xyz" },
      });
      logger.info(new Error("GET https://example.com/me?token=err_secret_777 failed"));

      const combined = logSpy.mock.calls.flat().join(" ");
      expect(combined).not.toContain("dl_secret_999");
      expect(combined).not.toContain("nested_secret_token_xyz");
      expect(combined).not.toContain("err_secret_777");
      expect(combined).toContain("[REDACTED]");
      spy.mockRestore();
      logSpy.mockRestore();
    });
  });

  describe("4. Electron CORS & origin isolation", () => {
    it("rejects data: URLs and prefix-spoofed domains in isAllowedOrigin", () => {
      expect(isAllowedOrigin("data:text/html,<script>alert(1)</script>", true)).toBe(false);
      expect(isAllowedOrigin("https://zenkai-web.pages.dev.evil.com/x", true)).toBe(false);
      expect(isAllowedOrigin("http://localhost:5173/", true)).toBe(false);
      expect(isAllowedOrigin("http://localhost:5173/", false)).toBe(true);
      expect(isAllowedOrigin("https://zenkai-web.pages.dev/watch/1", true)).toBe(true);
      expect(isAllowedOrigin("file:///tmp/untrusted.html", true)).toBe(false);
      expect(isAllowedOrigin(new URL(`file://${getActiveRendererPath()}`).href, true)).toBe(true);
    });

    it("never reflects CORS + Allow-Credentials: true for untrusted or opaque initiators", () => {
      for (const untrusted of [
        undefined,
        "null",
        "data:text/html,evil",
        "https://evil-embed.example",
        "https://zenkai-web.pages.dev.evil.com",
      ]) {
        const headers: Record<string, string[]> = {};
        expect(isTrustedCorsInitiator(untrusted, true).trusted).toBe(false);
        expect(applyCorsHeadersForInitiator(headers, untrusted, true)).toBe(false);
        expect(headers["Access-Control-Allow-Origin"]).toBeUndefined();
        expect(headers["Access-Control-Allow-Credentials"]).toBeUndefined();
      }

      // file:// gets non-credentialed wildcard only (never * + Allow-Credentials: true)
      const fileHeaders: Record<string, string[]> = {};
      expect(applyCorsHeadersForInitiator(fileHeaders, "file://", true)).toBe(true);
      expect(fileHeaders["Access-Control-Allow-Origin"]).toEqual(["*"]);
      expect(fileHeaders["Access-Control-Allow-Credentials"]).toBeUndefined();

      // Exact trusted web origin receives exact origin + credentials
      const appHeaders: Record<string, string[]> = {};
      expect(
        applyCorsHeadersForInitiator(appHeaders, "https://zenkai-web.pages.dev", true),
      ).toBe(true);
      expect(appHeaders["Access-Control-Allow-Origin"]).toEqual([
        "https://zenkai-web.pages.dev",
      ]);
      expect(appHeaders["Access-Control-Allow-Credentials"]).toEqual(["true"]);
    });

    it("settings:set rejects system directories and UNC paths for downloadDir", async () => {
      const errSpy = vi.spyOn(console, "error").mockImplementation(() => {});
      const setHandler = hoisted.ipcHandlers.get("settings:set")!;
      for (const badDir of ["/", "/usr/bin", "/etc", "\\\\attacker\\share"]) {
        await expect(setHandler({}, { downloadDir: badDir })).rejects.toThrow(
          /invalid payload for settings:set/,
        );
      }
      errSpy.mockRestore();
    });
  });
});
