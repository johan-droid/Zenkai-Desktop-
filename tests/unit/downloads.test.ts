import fs from "node:fs";
import path from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";

const h = await vi.hoisted(async () => {
  const fsM = await import("node:fs");
  const osM = await import("node:os");
  const pathM = await import("node:path");
  const userData = fsM.mkdtempSync(pathM.join(osM.tmpdir(), "zenkai-dl-"));
  const downloadDir = pathM.join(userData, "dl");
  fsM.mkdirSync(downloadDir, { recursive: true });
  return { userData, downloadDir };
});

vi.mock("electron", () => ({
  app: { getPath: () => h.userData },
}));
vi.mock("../../src/main/settings", () => ({
  getSettings: () => ({ downloadDir: h.downloadDir }),
}));

async function freshManager() {
  vi.resetModules();
  return await import("../../src/main/downloads/manager");
}

const indexFile = path.join(h.userData, "downloads.json");

beforeEach(() => {
  fs.rmSync(indexFile, { force: true });
  fs.rmSync(`${indexFile}.tmp`, { force: true });
  for (const f of fs.readdirSync(h.downloadDir)) {
    fs.rmSync(path.join(h.downloadDir, f), { force: true, recursive: true });
  }
});

describe("downloads index (T8)", () => {
  it("corrupt index → ignored, empty list, no throw", async () => {
    fs.writeFileSync(indexFile, "not json{{");
    const m = await freshManager();
    expect(m.listDownloads()).toEqual([]);
  });

  it("malformed (non-array) index → ignored, no throw", async () => {
    fs.writeFileSync(indexFile, JSON.stringify({ evil: true }));
    const m = await freshManager();
    expect(m.listDownloads()).toEqual([]);
  });

  it("interrupted (active) entry resumes as queued with bytes from .part", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "r",
          url: "http://127.0.0.1:1/x",
          name: "video.bin",
          status: "active",
          bytes: 999,
          total: 1000,
        },
      ]),
    );
    fs.writeFileSync(
      path.join(h.downloadDir, "video.bin.part"),
      Buffer.alloc(123),
    );
    const m = await freshManager();
    const [item] = m.listDownloads();
    expect(item.status).toBe("queued");
    expect(item.bytes).toBe(123); // .part is source of truth, not stale index
    expect(item.total).toBe(1000);
  });

  it("queued entry with no URL → error (nothing to resume)", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        { id: "x", name: "a.bin", status: "active", bytes: 0, total: 0 },
      ]),
    );
    const m = await freshManager();
    expect(m.listDownloads()[0]?.status).toBe("error");
  });

  it("done/error entries keep their status across relaunch", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "d",
          url: "http://u",
          name: "done.bin",
          status: "done",
          bytes: 100,
          total: 100,
        },
        {
          id: "e",
          url: "http://u",
          name: "err.bin",
          status: "error",
          bytes: 5,
          total: 100,
        },
      ]),
    );
    const m = await freshManager();
    const list = m.listDownloads();
    expect(list.map((i) => i.status)).toEqual(["done", "error"]);
    expect(list[0]?.bytes).toBe(100);
  });

  it("storageUsage: usedBytes = index byte sum, freeBytes > 0 (statfs)", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "d1",
          url: "http://u",
          name: "a",
          status: "done",
          bytes: 100,
          total: 100,
        },
        {
          id: "d2",
          url: "http://u",
          name: "b",
          status: "done",
          bytes: 250,
          total: 250,
        },
      ]),
    );
    const m = await freshManager();
    m.listDownloads(); // load
    const usage = await m.storageUsage();
    expect(usage.usedBytes).toBe(350);
    expect(usage.freeBytes).toBeGreaterThan(0);
  });

  it("public list never leaks the resume URL", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "d",
          url: "http://u/secret?token=abc",
          name: "f",
          status: "done",
          bytes: 1,
          total: 1,
        },
      ]),
    );
    const m = await freshManager();
    expect(Object.keys(m.listDownloads()[0] ?? {})).toEqual([
      "id",
      "name",
      "status",
      "bytes",
      "total",
    ]);
  });

  it("canFitDownload checks disk space with 15% safety headroom (B3)", async () => {
    const m = await freshManager();
    const fit = await m.canFitDownload(100 * 1024 * 1024);
    expect(fit.requiredBytes).toBe(115 * 1024 * 1024);
    expect(typeof fit.ok).toBe("boolean");
  });

  it("updateTaskbarProgress runs safely without BrowserWindow throwing (B1)", async () => {
    const m = await freshManager();
    expect(() => m.updateTaskbarProgress()).not.toThrow();
  });
});

describe("downloads metadata persistence & security (Phase C)", () => {
  it("persists optional metadata across simulated restart and exposes it via listDownloads", async () => {
    const m1 = await freshManager();
    m1.startDownload({
      id: "meta-1",
      url: "http://127.0.0.1:1/video.mp4",
      name: "Frieren_E05.mp4",
      title: "Frieren: Beyond Journey's End",
      format: "TV",
      thumbnail: "https://cdn.example.com/frieren.jpg",
      mediaType: "anime",
      season: 1,
      overview: "Episode 5 overview",
      provider: "megaplay",
      mediaId: "154587",
    });
    m1.pauseDownload("meta-1");

    const m2 = await freshManager();
    const [item] = m2.listDownloads();
    expect(item).toMatchObject({
      id: "meta-1",
      name: "Frieren_E05.mp4",
      title: "Frieren: Beyond Journey's End",
      format: "TV",
      thumbnail: "https://cdn.example.com/frieren.jpg",
      mediaType: "anime",
      season: 1,
      overview: "Episode 5 overview",
      provider: "megaplay",
      mediaId: "154587",
    });
    expect((item as Record<string, unknown>).url).toBeUndefined();
  });

  it("updates metadata on active/queued entry without corrupting bytes, total, or status", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "prog-1",
          url: "http://127.0.0.1:1/video.mp4",
          name: "ep1.mp4",
          status: "paused",
          bytes: 4096,
          total: 8192,
        },
      ]),
    );
    fs.writeFileSync(path.join(h.downloadDir, "ep1.mp4.part"), Buffer.alloc(4096));
    const m = await freshManager();
    m.resumeDownload("prog-1");
    m.startDownload({
      id: "prog-1",
      url: "http://127.0.0.1:1/video.mp4",
      name: "ep1.mp4",
      title: "Updated Title",
      thumbnail: "https://cdn.example.com/poster.jpg",
      mediaType: "tv",
      season: 2,
    });
    const [item] = m.listDownloads();
    expect(item?.bytes).toBe(4096);
    expect(item?.total).toBe(8192);
    expect(item?.title).toBe("Updated Title");
    expect(item?.thumbnail).toBe("https://cdn.example.com/poster.jpg");
    expect(item?.mediaType).toBe("tv");
    expect(item?.season).toBe(2);
  });

  it("sanitizes unsafe thumbnail schemes, oversized strings, and malformed metadata from index", async () => {
    fs.writeFileSync(
      indexFile,
      JSON.stringify([
        {
          id: "sec-1",
          url: "http://127.0.0.1:1/secret.mp4",
          name: "safe.mp4",
          status: "done",
          bytes: 100,
          total: 100,
          thumbnail: "javascript:alert(1)",
          title: `  ${"A".repeat(700)}  `,
          overview: "B".repeat(2500),
          mediaType: "invalid-type",
          season: -5,
        },
        {
          id: "sec-2",
          url: "http://127.0.0.1:1/secret2.mp4",
          name: "file-thumb.mp4",
          status: "done",
          bytes: 50,
          total: 50,
          thumbnail: "file:///etc/passwd",
        },
      ]),
    );
    const m = await freshManager();
    const list = m.listDownloads();
    expect(list[0]?.thumbnail).toBeUndefined();
    expect(list[0]?.title?.length).toBe(512);
    expect(list[0]?.overview?.length).toBe(2000);
    expect(list[0]?.mediaType).toBeUndefined();
    expect(list[0]?.season).toBeUndefined();
    expect((list[0] as Record<string, unknown>).url).toBeUndefined();
    expect(list[1]?.thumbnail).toBeUndefined();
  });

  it("removeDownload cleans up persisted metadata from downloads.json", async () => {
    const m1 = await freshManager();
    m1.startDownload({
      id: "rm-1",
      url: "http://127.0.0.1:1/v.mp4",
      name: "rm.mp4",
      title: "Remove Me",
      thumbnail: "https://cdn.example.com/rm.jpg",
    });
    m1.removeDownload("rm-1");

    const m2 = await freshManager();
    expect(m2.listDownloads()).toEqual([]);
  });
});
