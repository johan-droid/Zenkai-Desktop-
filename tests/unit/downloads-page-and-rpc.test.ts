import { describe, expect, it, vi } from "vitest";

type Handler = (event: unknown, raw: unknown) => Promise<unknown>;

const { rpcCalls, handlers } = vi.hoisted(() => ({
  rpcCalls: {
    set: [] as unknown[],
    cleared: 0,
  },
  handlers: new Map<string, Handler>(),
}));

vi.mock("electron", () => ({
  ipcMain: {
    handle: (channel: string, fn: Handler) => {
      handlers.set(channel, fn);
    },
  },
  app: {
    getPath: () => "/tmp",
    whenReady: () => Promise.resolve(),
  },
}));

vi.mock("../../src/main/downloads/manager", () => ({
  startDownload: vi.fn(),
  listDownloads: vi.fn(() => []),
  removeDownload: vi.fn(),
  pauseDownload: vi.fn(),
  resumeDownload: vi.fn(),
  retryDownload: vi.fn(),
  resumeDownloads: vi.fn(),
  storageUsage: vi.fn(async () => ({ usedBytes: 0, freeBytes: 0 })),
}));

vi.mock("../../src/main/api/stream", () => ({
  resolveStream: vi.fn(),
}));

vi.mock("../../src/main/discord-rpc", () => ({
  setRpcActivity: (data: unknown) => {
    rpcCalls.set.push(data);
  },
  clearRpcActivity: () => {
    rpcCalls.cleared++;
  },
}));

import "../../src/main/ipc/rpc.ipc";
import "../../src/main/ipc/downloads.ipc";

describe("Phase 1 & 2 Integration: Discord RPC & Offline Downloads IPC", () => {
  it("rpc:set accepts valid activity payload and calls setRpcActivity", async () => {
    const handler = handlers.get("rpc:set");
    expect(handler).toBeDefined();

    await handler!({}, {
      title: "One Piece",
      details: "Episode 1000",
      startedAt: 1700000000000,
    });

    expect(rpcCalls.set.length).toBe(1);
    expect(rpcCalls.set[0]).toEqual({
      title: "One Piece",
      details: "Episode 1000",
      startedAt: 1700000000000,
    });
  });

  it("rpc:set rejects empty title with schema validation error", async () => {
    const handler = handlers.get("rpc:set");
    await expect(handler!({}, { title: "" })).rejects.toThrow("invalid payload for rpc:set");
  });

  it("rpc:clear succeeds and clears activity", async () => {
    const handler = handlers.get("rpc:clear");
    expect(handler).toBeDefined();

    await handler!({}, undefined);
    expect(rpcCalls.cleared).toBe(1);
  });

  it("rpc:clear rejects invalid arguments with error", async () => {
    const handler = handlers.get("rpc:clear");
    await expect(handler!({}, { unexpected: true })).rejects.toThrow("invalid payload for rpc:clear");
  });

  it("downloads:start accepts valid optional metadata", async () => {
    const handler = handlers.get("downloads:start");
    expect(handler).toBeDefined();
    await expect(
      handler!({}, {
        id: "dl-1",
        anilistId: 154587,
        episode: 1,
        audio: "sub",
        server: "megaplay",
        withSubtitles: true,
        title: "Frieren",
        thumbnail: "https://cdn.example.com/poster.jpg",
        mediaType: "anime",
        season: 1,
        overview: "First episode",
        provider: "megaplay",
        mediaId: "154587",
      }),
    ).resolves.toBeUndefined();
  });

  it("downloads:start rejects unsafe thumbnail URL schemes and oversized strings", async () => {
    const handler = handlers.get("downloads:start");
    await expect(
      handler!({}, {
        id: "dl-2",
        anilistId: 154587,
        episode: 1,
        audio: "sub",
        server: "megaplay",
        withSubtitles: true,
        thumbnail: "javascript:alert(1)",
      }),
    ).rejects.toThrow("invalid payload for downloads:start");

    await expect(
      handler!({}, {
        id: "dl-3",
        anilistId: 154587,
        episode: 1,
        audio: "sub",
        server: "megaplay",
        withSubtitles: true,
        thumbnail: "file:///etc/passwd",
      }),
    ).rejects.toThrow("invalid payload for downloads:start");

    await expect(
      handler!({}, {
        id: "dl-4",
        anilistId: 154587,
        episode: 1,
        audio: "sub",
        server: "megaplay",
        withSubtitles: true,
        title: "X".repeat(600),
      }),
    ).rejects.toThrow("invalid payload for downloads:start");
  });
});

