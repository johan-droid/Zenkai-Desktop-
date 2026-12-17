import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// T14 — auto-updater decision branches (electron-updater mocked; no network).
const h = vi.hoisted(() => {
  const autoUpdater = {
    autoDownload: false,
    autoInstallOnAppQuit: false,
    channel: "" as string,
    handlers: {} as Record<string, (...args: unknown[]) => void>,
    on: vi.fn((ev: string, cb: (...args: unknown[]) => void) => {
      autoUpdater.handlers[ev] = cb;
    }),
    checkForUpdates: vi.fn(async () => undefined),
    downloadUpdate: vi.fn(async () => undefined) as any,
    quitAndInstall: vi.fn() as any,
  };
  const app = {
    isPackaged: true,
    getVersion: vi.fn(() => "0.0.1"),
    getPath: vi.fn(() => "/tmp/zenkai-test-data"),
    relaunch: vi.fn(),
    quit: vi.fn(),
  };
  const shell = { openExternal: vi.fn(), openPath: vi.fn(), showItemInFolder: vi.fn() };
  const fetchMock = vi.fn();
  const BrowserWindow = {
    getAllWindows: vi.fn(() => []),
  };
  return { autoUpdater, app, shell, fetchMock, BrowserWindow };
});

vi.mock("electron", () => ({
  app: h.app,
  BrowserWindow: h.BrowserWindow,
  dialog: {},
  shell: h.shell,
}));
vi.mock("electron-updater", () => ({ autoUpdater: h.autoUpdater }));
vi.stubGlobal("fetch", h.fetchMock);

const ORIG_PLATFORM = process.platform;

async function freshSetup(): Promise<typeof import("../../src/main/updater")> {
  vi.resetModules();
  return await import("../../src/main/updater");
}

const setPlatform = (p: NodeJS.Platform): void => {
  Object.defineProperty(process, "platform", { value: p, configurable: true });
};

let logSpy: ReturnType<typeof vi.spyOn>;
let warnSpy: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  vi.clearAllMocks();
  h.app.isPackaged = true;
  h.app.getVersion.mockReturnValue("0.0.1");
  h.autoUpdater.autoDownload = false;
  h.autoUpdater.autoInstallOnAppQuit = false;
  h.autoUpdater.channel = "";
  h.autoUpdater.handlers = {};
  h.fetchMock.mockResolvedValue({
    ok: false,
    status: 404,
    json: async () => [],
    headers: { get: () => null },
    body: null,
  });
  delete process.env.APPLE_ID;
  delete process.env.APPIMAGE;
  setPlatform("linux");
  logSpy = vi.spyOn(console, "log").mockImplementation(() => {});
  warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  setPlatform(ORIG_PLATFORM);
  logSpy.mockRestore();
  warnSpy.mockRestore();
});

const logged = () =>
  [...logSpy.mock.calls, ...warnSpy.mock.calls].flat().join(" ");

describe("release selection", () => {
  it("picks the highest semver, not the most recently published", async () => {
    const { pickNewestRelease } = await freshSetup();
    const rel = (tag: string, extra: Record<string, unknown> = {}) => ({
      tag_name: tag,
      prerelease: false,
      draft: false,
      body: "",
      published_at: "",
      html_url: "",
      ...extra,
    });
    // a late-published older hotfix must not shadow the newer version
    const picked = pickNewestRelease(
      [rel("v1.0.2"), rel("v1.0.1"), rel("v1.0.3")],
      "stable",
    );
    expect(picked?.tag_name).toBe("v1.0.3");
    expect(pickNewestRelease([rel("v1.0.3", { prerelease: true })], "stable")).toBeNull();
    expect(pickNewestRelease([rel("v1.0.3", { draft: true })], "stable")).toBeNull();
    expect(pickNewestRelease([rel("v2.0.0-beta.1")], "beta")?.tag_name).toBe("v2.0.0-beta.1");
  });
});

describe("auto-updater decisions (T14)", () => {
  it("development (not packaged) → skipped, updater untouched", async () => {
    h.app.isPackaged = false;
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(logged()).toMatch(/not packaged/);
    expect(h.autoUpdater.checkForUpdates).not.toHaveBeenCalled();
    expect(h.autoUpdater.on).not.toHaveBeenCalled();
  });

  it("macOS unsigned (B4, no APPLE_ID) → disabled with log, no checks", async () => {
    setPlatform("darwin");
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(logged()).toMatch(/unsigned \(B4\).*disabled/i);
    expect(h.autoUpdater.checkForUpdates).not.toHaveBeenCalled();
  });

  it("linux .deb/.rpm (no APPIMAGE) → no-op banner, no checks", async () => {
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(logged()).toMatch(/native Linux package/);
    expect(h.autoUpdater.checkForUpdates).not.toHaveBeenCalled();
  });

  it("AppImage → full update path: flags set, launch check runs, events wired", async () => {
    process.env.APPIMAGE = "/tmp/Zenkai.AppImage";
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(h.autoUpdater.autoDownload).toBe(false);
    expect(h.autoUpdater.autoInstallOnAppQuit).toBe(false);
    expect(h.autoUpdater.checkForUpdates).toHaveBeenCalledTimes(1);
    for (const ev of [
      "checking-for-update",
      "update-available",
      "update-not-available",
      "update-downloaded",
      "error",
    ]) {
      expect(h.autoUpdater.handlers[ev]).toBeTypeOf("function");
    }
    delete process.env.APPIMAGE;
  });

  it("AppImage → recurring check every 6h (not sooner)", async () => {
    process.env.APPIMAGE = "/tmp/Zenkai.AppImage";
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(h.autoUpdater.checkForUpdates).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(5 * 60 * 60 * 1000); // 5h
    expect(h.autoUpdater.checkForUpdates).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(60 * 60 * 1000); // → 6h
    expect(h.autoUpdater.checkForUpdates).toHaveBeenCalledTimes(2);
    delete process.env.APPIMAGE;
  });

  it("channel: latest by default, beta when version carries -beta", async () => {
    process.env.APPIMAGE = "/tmp/Zenkai.AppImage";
    const { setupAutoUpdater } = await freshSetup();
    setupAutoUpdater();
    expect(h.autoUpdater.channel).toBe("latest");

    h.app.getVersion.mockReturnValue("0.0.2-beta.1");
    const fresh = await freshSetup();
    fresh.setupAutoUpdater();
    expect(h.autoUpdater.channel).toBe("beta");
    delete process.env.APPIMAGE;
  });

  it("update check failure → warned, never thrown (AppImage 404 case)", async () => {
    process.env.APPIMAGE = "/tmp/Zenkai.AppImage";
    h.autoUpdater.checkForUpdates.mockRejectedValueOnce(
      new Error("HttpError: 404"),
    );
    const { setupAutoUpdater } = await freshSetup();
    expect(() => setupAutoUpdater()).not.toThrow();
    await vi.advanceTimersByTimeAsync(0);
    expect(logged()).toMatch(/initial check failed.*404/);
    delete process.env.APPIMAGE;
    h.autoUpdater.checkForUpdates.mockResolvedValue(undefined);
  });

  it("active playback guard: applyUpdateAndRestart throws when media playback is active", async () => {
    const { applyUpdateAndRestart } = await freshSetup();
    const { setPlaybackState } = await import("../../src/main/playback");
    setPlaybackState(true);

    await expect(applyUpdateAndRestart()).rejects.toThrow(/media playback is in progress/);
    setPlaybackState(false);
  });

  it("active playback guard: startUpdateDownload defers when media playback is active", async () => {
    const { startUpdateDownload } = await freshSetup();
    const { setPlaybackState } = await import("../../src/main/playback");
    setPlaybackState(true);

    const res = await startUpdateDownload();
    expect(res.success).toBe(false);
    expect(res.message).toMatch(/media playback is in progress/);
    setPlaybackState(false);
  });

  it("downgrade prevention & semver comparison (Phase 8)", async () => {
    const { isStrictlyNewer } = await freshSetup();
    expect(isStrictlyNewer("0.0.2", "0.0.1")).toBe(true);
    expect(isStrictlyNewer("0.1.0", "0.0.9")).toBe(true);
    expect(isStrictlyNewer("1.0.0", "0.9.9")).toBe(true);
    expect(isStrictlyNewer("0.0.1", "0.0.1")).toBe(false);
    expect(isStrictlyNewer("0.0.1", "0.0.2")).toBe(false); // downgrade rejected
    expect(isStrictlyNewer("0.0.2", "0.0.2-beta.1")).toBe(true); // stable newer than beta
    expect(isStrictlyNewer("0.0.2-beta.1", "0.0.2")).toBe(false); // beta not newer than stable
  });

  it("local update diagnostics provides privacy-first observability (Phase 11)", async () => {
    const { getUpdateDiagnostics } = await freshSetup();
    const diag = getUpdateDiagnostics();
    expect(diag).toBeDefined();
    expect(diag.currentVersion).toBe("0.0.1");
    expect(diag.channel).toBe("stable");
    expect(diag.downloadState).toBe("idle");
    expect(diag.verificationState).toBe("none");
    expect(diag.installationState).toBe("idle");
  });

  it("stable channel ignores prerelease-only releases (Issue D)", async () => {
    h.fetchMock.mockResolvedValueOnce({
      ok: true,
      status: 200,
      json: async () => [
        {
          tag_name: "v0.0.2-beta.1",
          prerelease: true,
          draft: false,
          body: "",
          published_at: "",
          html_url: "",
          assets: [],
        },
      ],
      headers: { get: () => null },
    });
    const { checkForUpdatesClient } = await freshSetup();
    const result = await checkForUpdatesClient();
    expect(result.updateAvailable).toBe(false);
  });

  it("checkForUpdatesClient returns not-available on GitHub API non-200 (3f)", async () => {
    h.fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 429,
      json: async () => [],
      headers: { get: () => null },
    });
    const { checkForUpdatesClient } = await freshSetup();
    const result = await checkForUpdatesClient();
    expect(result.updateAvailable).toBe(false);
    expect(result.reason).toMatch(/429/);
  });

  it("concurrency & double-invocation protection: startUpdateDownload prevents concurrent executions", async () => {
    process.env.APPIMAGE = "/tmp/Zenkai.AppImage";
    const { startUpdateDownload } = await freshSetup();
    let resolveDownload: () => void = () => {};
    h.autoUpdater.downloadUpdate = vi.fn(
      () => new Promise<void>((resolve) => { resolveDownload = resolve; }),
    );

    // First call initiates download
    const firstCall = startUpdateDownload();
    // Immediate second call should be rejected by the concurrency lock
    const secondCall = await startUpdateDownload();
    expect(secondCall.success).toBe(false);
    expect(secondCall.message).toMatch(/already in progress/i);

    resolveDownload();
    await firstCall;
    delete process.env.APPIMAGE;
  });

  it("Phase 2+4: beta discovery finds v1.2.0-beta.4 from v1.1.1, compares betas, excludes rust assets, and parses exact checksums", async () => {
    const crypto = await import("node:crypto");
    const fs = await import("node:fs");
    const path = await import("node:path");
    const os = await import("node:os");
    const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "zenkai-upd-beta-"));
    try {
      h.app.getPath.mockImplementation((k?: string) => (k === "downloads" ? path.join(dataDir, "dl") : dataDir));
      fs.writeFileSync(path.join(dataDir, "settings.json"), JSON.stringify({ channel: "beta" }));
      h.app.getVersion.mockReturnValue("1.1.1");

      const payload = Buffer.from("Zenkai-Desktop-1.2.0-beta.4-Electron-AppImage");
      const sha256 = crypto.createHash("sha256").update(payload).digest("hex");
      const sha512 = crypto.createHash("sha512").update(payload).digest("base64");

      const releases = [
        {
          tag_name: "v1.2.0-beta.3",
          prerelease: true,
          draft: false,
          body: "Beta 3",
          published_at: "2026-12-14T12:00:00Z",
          html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0-beta.3",
          assets: [],
        },
        {
          tag_name: "v1.2.0-beta.4",
          prerelease: true,
          draft: false,
          body: "Beta 4",
          published_at: "2026-12-14T13:00:00Z",
          html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0-beta.4",
          assets: [
            {
              name: "zenkai-desktop-rust_1.2.0-beta.4_amd64-devtrust.deb",
              browser_download_url: "https://example.invalid/rust.deb",
              size: 100,
            },
            {
              name: "Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage",
              browser_download_url: "https://example.invalid/Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage",
              size: payload.length,
            },
            {
              name: "SHA256SUMS.txt",
              browser_download_url: "https://example.invalid/SHA256SUMS.txt",
              size: 120,
            },
            {
              name: "latest-linux.yml",
              browser_download_url: "https://example.invalid/latest-linux.yml",
              size: 200,
            },
          ],
        },
      ];

      h.fetchMock.mockImplementation(async (url: string) => {
        if (String(url).includes("/releases?per_page=30")) {
          return { ok: true, status: 200, json: async () => releases, headers: { get: () => null } };
        }
        if (String(url).endsWith("SHA256SUMS.txt")) {
          return {
            ok: true,
            status: 200,
            text: async () =>
              `${"f".repeat(64)}  Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage.blockmap\n${sha256}  Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage\n`,
          };
        }
        if (String(url).endsWith("latest-linux.yml")) {
          return {
            ok: true,
            status: 200,
            text: async () =>
              `version: 1.2.0-beta.4\nfiles:\n  - url: Zenkai-Desktop-v1.2.0-beta.4-Linux-x64.deb\n    sha512: wrongdebhash==\n  - url: Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage\n    sha512: ${sha512}\npath: Zenkai-Desktop-v1.2.0-beta.4-Linux-x64.deb\nsha512: wrongdebhash==\n`,
          };
        }
        return { ok: false, status: 404, headers: { get: () => null } };
      });

      process.env.APPIMAGE = "/tmp/Zenkai-Desktop-1.1.1-x86_64.AppImage";
      const mod = await freshSetup();
      expect(mod.isStrictlyNewer("1.2.0-beta.4", "1.2.0-beta.3")).toBe(true);
      expect(mod.isStrictlyNewer("1.2.0-beta.10", "1.2.0-beta.4")).toBe(true);
      expect(mod.isStrictlyNewer("1.2.0-beta.3", "1.2.0-beta.4")).toBe(false);

      const check = await mod.checkForUpdatesClient();
      expect(check.updateAvailable).toBe(true);
      expect(check.version).toBe("1.2.0-beta.4");
      expect(check.assetName).toBe("Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage");
      expect(check.sha256).toBe(sha256);
      expect(check.sha512).toBe(sha512);
      expect(h.autoUpdater.channel).toBe("beta");

      // Resumed download test from pre-existing partial .part
      const dlDir = path.join(dataDir, "dl");
      fs.mkdirSync(dlDir, { recursive: true });
      const partPath = path.join(dlDir, "Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage.part");
      const split = Math.floor(payload.length / 2);
      fs.writeFileSync(partPath, payload.subarray(0, split));

      h.autoUpdater.checkForUpdates.mockRejectedValueOnce(new Error("404 beta-linux.yml"));
      h.fetchMock.mockImplementationOnce(async (_url: string, init?: { headers?: Record<string, string> }) => {
        expect(init?.headers?.Range).toBe(`bytes=${split}-`);
        const tail = payload.subarray(split);
        return {
          ok: true,
          status: 206,
          headers: {
            get: (k: string) =>
              k.toLowerCase() === "content-range"
                ? `bytes ${split}-${payload.length - 1}/${payload.length}`
                : String(tail.length),
          },
          body: new ReadableStream({
            start(c) {
              c.enqueue(tail);
              c.close();
            },
          }),
        };
      });

      const dlRes = await mod.startUpdateDownload();
      expect(dlRes.success).toBe(true);
      const finalFile = path.join(dlDir, "Zenkai-Desktop-1.2.0-beta.4-x86_64.AppImage");
      expect(fs.readFileSync(finalFile)).toEqual(payload);
    } finally {
      delete process.env.APPIMAGE;
      fs.rmSync(dataDir, { recursive: true, force: true });
    }
  });

  it("paginates GitHub releases, broadcasts error on rate limit/network failure, and never masks failure as up-to-date", async () => {
    const fs = await import("node:fs");
    const path = await import("node:path");
    const os = await import("node:os");
    const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "zenkai-upd-net-"));
    const sent: unknown[] = [];
    h.BrowserWindow.getAllWindows.mockReturnValue([
      { isDestroyed: () => false, webContents: { send: (_ch: string, payload: unknown) => sent.push(payload) } },
    ] as any);
    try {
      h.app.getPath.mockImplementation(() => dataDir);
      fs.writeFileSync(path.join(dataDir, "settings.json"), JSON.stringify({ channel: "beta" }));
      h.app.getVersion.mockReturnValue("1.1.1");

      // 1) Pagination: page 1 has v1.1.1, Link rel="next" points to page 2 with v1.2.0-beta.5
      h.fetchMock
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: (k: string) => (k.toLowerCase() === "link" ? '<https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases?page=2>; rel="next"' : null) },
          json: async () => [{ tag_name: "v1.1.1", prerelease: false, draft: false, body: "", published_at: "", html_url: "", assets: [] }],
        })
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: () => null },
          json: async () => [{ tag_name: "v1.2.0-beta.5", prerelease: true, draft: false, body: "Beta 5", published_at: "", html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0-beta.5", assets: [] }],
        });
      const mod = await freshSetup();
      const paged = await mod.checkForUpdatesClient();
      expect(paged.updateAvailable).toBe(true);
      expect(paged.version).toBe("1.2.0-beta.5");

      // 2) Rate-limit 403 on list + fallback must broadcast status="error", not "not-available"
      sent.length = 0;
      h.fetchMock.mockReset();
      h.fetchMock.mockResolvedValue({
        ok: false,
        status: 403,
        headers: { get: (k: string) => (k === "x-ratelimit-remaining" ? "0" : null) },
        json: async () => ({ message: "API rate limit exceeded" }),
      });
      const rateRes = await mod.checkForUpdatesClient();
      expect(rateRes.updateAvailable).toBe(false);
      expect(rateRes.reason).toMatch(/403/);
      expect(sent.some((s: any) => s?.status === "error")).toBe(true);
      expect(sent.some((s: any) => s?.status === "not-available")).toBe(false);

      // 3) Network exception during asset check must still emit status="error", never "Application is up to date"
      sent.length = 0;
      h.fetchMock.mockReset();
      h.fetchMock.mockResolvedValueOnce({
        ok: true,
        status: 200,
        headers: { get: () => null },
        json: async () => {
          throw new Error("socket hang up");
        },
      }).mockRejectedValueOnce(new Error("socket hang up"));
      const errRes = await mod.checkForUpdatesClient();
      expect(errRes.updateAvailable).toBe(false);
      expect(errRes.reason).not.toBe("Application is up to date");
      expect(sent.some((s: any) => s?.status === "error")).toBe(true);
    } finally {
      h.BrowserWindow.getAllWindows.mockReturnValue([]);
      fs.rmSync(dataDir, { recursive: true, force: true });
    }
  });

  it("fails closed on missing checksum or SHA-256 mismatch and atomically replaces Linux AppImage on restart", async () => {
    const crypto = await import("node:crypto");
    const fs = await import("node:fs");
    const path = await import("node:path");
    const os = await import("node:os");
    const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "zenkai-upd-appimage-"));
    const dlDir = path.join(dataDir, "dl");
    fs.mkdirSync(dlDir, { recursive: true });
    const installedAppImage = path.join(dataDir, "Zenkai-Desktop.AppImage");
    fs.writeFileSync(installedAppImage, "OLD-APPIMAGE-1.1.1");
    fs.chmodSync(installedAppImage, 0o755);

    try {
      setPlatform("linux");
      process.env.APPIMAGE = installedAppImage;
      h.app.getPath.mockImplementation((k?: string) => (k === "downloads" ? dlDir : dataDir));
      fs.writeFileSync(path.join(dataDir, "settings.json"), JSON.stringify({ channel: "beta" }));
      h.app.getVersion.mockReturnValue("1.1.1");

      const newPayload = Buffer.from("NEW-APPIMAGE-1.2.0-beta.5");
      const goodSha256 = crypto.createHash("sha256").update(newPayload).digest("hex");
      const badSha256 = "0".repeat(64);
      const assetName = "Zenkai-Desktop-1.2.0-beta.5-x86_64.AppImage";

      // 1) SHA-256 mismatch must fail closed and delete .part
      h.fetchMock
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: () => null },
          json: async () => [
            {
              tag_name: "v1.2.0-beta.5",
              prerelease: true,
              draft: false,
              body: "Beta 5",
              published_at: "",
              html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0-beta.5",
              assets: [
                { name: assetName, browser_download_url: `https://example.test/${assetName}`, size: newPayload.length },
                { name: "SHA256SUMS.txt", browser_download_url: "https://example.test/SHA256SUMS.txt", size: 100 },
              ],
            },
          ],
        })
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: () => null },
          text: async () => `${badSha256}  ${assetName}\n`,
        });

      const mod = await freshSetup();
      const chkBad = await mod.checkForUpdatesClient();
      expect(chkBad.updateAvailable).toBe(true);

      h.autoUpdater.checkForUpdates.mockRejectedValueOnce(new Error("use direct verified download"));
      h.fetchMock.mockResolvedValueOnce({
        ok: true,
        status: 200,
        headers: { get: (k: string) => (k.toLowerCase() === "content-length" ? String(newPayload.length) : null) },
        body: new ReadableStream({
          start(c) {
            c.enqueue(newPayload);
            c.close();
          },
        }),
      });
      const badDl = await mod.startUpdateDownload();
      expect(badDl.success).toBe(false);
      expect(badDl.message).toMatch(/checksum/i);
      expect(fs.readFileSync(installedAppImage, "utf8")).toBe("OLD-APPIMAGE-1.1.1");

      // 2) Valid SHA-256 downloads, verifies, atomically swaps APPIMAGE with 0755, and relaunches
      h.fetchMock
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: () => null },
          json: async () => [
            {
              tag_name: "v1.2.0-beta.5",
              prerelease: true,
              draft: false,
              body: "Beta 5",
              published_at: "",
              html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0-beta.5",
              assets: [
                { name: assetName, browser_download_url: `https://example.test/${assetName}`, size: newPayload.length },
                { name: "SHA256SUMS.txt", browser_download_url: "https://example.test/SHA256SUMS.txt", size: 100 },
              ],
            },
          ],
        })
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          headers: { get: () => null },
          text: async () => `${goodSha256}  ${assetName}\n`,
        });
      await mod.checkForUpdatesClient();
      h.autoUpdater.checkForUpdates.mockRejectedValueOnce(new Error("use direct verified download"));
      h.fetchMock.mockResolvedValueOnce({
        ok: true,
        status: 200,
        headers: { get: (k: string) => (k.toLowerCase() === "content-length" ? String(newPayload.length) : null) },
        body: new ReadableStream({
          start(c) {
            c.enqueue(newPayload);
            c.close();
          },
        }),
      });
      const goodDl = await mod.startUpdateDownload();
      expect(goodDl.success).toBe(true);

      await mod.applyUpdateAndRestart();
      expect(fs.readFileSync(installedAppImage)).toEqual(newPayload);
      if (ORIG_PLATFORM !== "win32") {
        expect(fs.statSync(installedAppImage).mode & 0o111).toBe(0o111);
      }
      expect(fs.existsSync(`${installedAppImage}.old`)).toBe(false);
      expect(h.app.relaunch).toHaveBeenCalledWith({ execPath: installedAppImage });
    } finally {
      delete process.env.APPIMAGE;
      fs.rmSync(dataDir, { recursive: true, force: true });
    }
  });

  it("broadcasts error status when startUpdateDownload has no compatible downloadable asset", async () => {
    const fs = await import("node:fs");
    const path = await import("node:path");
    const os = await import("node:os");
    const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "zenkai-upd-empty-"));
    const sent: unknown[] = [];
    h.BrowserWindow.getAllWindows.mockReturnValue([
      { isDestroyed: () => false, webContents: { send: (_ch: string, payload: unknown) => sent.push(payload) } },
    ] as any);
    try {
      h.app.getPath.mockImplementation(() => dataDir);
      h.app.getVersion.mockReturnValue("1.1.1");
      h.fetchMock.mockResolvedValueOnce({
        ok: true,
        status: 200,
        headers: { get: () => null },
        json: async () => [
          {
            tag_name: "v1.2.0",
            prerelease: false,
            draft: false,
            body: "Empty manual release",
            published_at: "2026-12-17T08:16:45Z",
            html_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v1.2.0",
            assets: [],
          },
        ],
      });
      const mod = await freshSetup();
      const chk = await mod.checkForUpdatesClient();
      expect(chk.updateAvailable).toBe(true);
      const dlRes = await mod.startUpdateDownload();
      expect(dlRes.success).toBe(false);
      expect(dlRes.message).toMatch(/no compatible downloadable installer/i);
      expect(sent.some((s: any) => s?.status === "error" && String(s?.error).includes("1.2.0"))).toBe(true);
      expect(mod.getUpdateDiagnostics().downloadState).toBe("failed");
    } finally {
      h.BrowserWindow.getAllWindows.mockReturnValue([]);
      fs.rmSync(dataDir, { recursive: true, force: true });
    }
  });
});
