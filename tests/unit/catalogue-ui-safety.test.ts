import fs from "node:fs";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const ROOT = path.resolve(__dirname, "../..");
const readSrc = (rel: string) => fs.readFileSync(path.join(ROOT, rel), "utf8");

function installWindowStorageShim() {
  const store = new Map<string, string>();
  const storage = {
    getItem: (k: string) => (store.has(k) ? store.get(k)! : null),
    setItem: (k: string, v: string) => {
      store.set(k, String(v));
    },
    removeItem: (k: string) => {
      store.delete(k);
    },
    clear: () => store.clear(),
  };
  const listeners = new Map<string, Set<EventListener>>();
  const win = {
    localStorage: storage,
    sessionStorage: storage,
    location: { href: "https://zenkai.local/home", origin: "https://zenkai.local", protocol: "https:", hostname: "zenkai.local", pathname: "/home", hash: "" },
    self: null as unknown,
    top: null as unknown,
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    addEventListener: (ev: string, fn: EventListener) => {
      if (!listeners.has(ev)) listeners.set(ev, new Set());
      listeners.get(ev)!.add(fn);
    },
    removeEventListener: (ev: string, fn: EventListener) => {
      listeners.get(ev)?.delete(fn);
    },
    dispatchEvent: () => true,
  };
  win.self = win;
  win.top = win;
  (globalThis as Record<string, unknown>).window = win;
  (globalThis as Record<string, unknown>).localStorage = storage;
  (globalThis as Record<string, unknown>).sessionStorage = storage;
  return store;
}

describe("Catalogue, Discovery & Native Player UI Safety", () => {
  const originalFetch = globalThis.fetch;
  const originalWindow = (globalThis as Record<string, unknown>).window;
  const originalLocalStorage = (globalThis as Record<string, unknown>).localStorage;
  const originalSessionStorage = (globalThis as Record<string, unknown>).sessionStorage;

  beforeEach(() => {
    installWindowStorageShim();
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    (globalThis as Record<string, unknown>).window = originalWindow;
    (globalThis as Record<string, unknown>).localStorage = originalLocalStorage;
    (globalThis as Record<string, unknown>).sessionStorage = originalSessionStorage;
    vi.restoreAllMocks();
    vi.resetModules();
  });

  it("1. Library status selection adds unsaved anime cleanly instead of no-oping", async () => {
    const lib = await import("../../src/renderer/src/lib/library");
    const unsaved = lib.meta({
      id: 21,
      title: "One Piece",
      image: "https://cdn.example.com/op.jpg",
      color: null,
      score: 88,
      format: "TV",
      episodes: 1120,
      year: 1999,
    });

    // setStatus alone ignores an unsaved item; addToList must be used first
    lib.setStatus(21, "watching");
    expect(JSON.parse(localStorage.getItem("zk:list") || "[]")).toHaveLength(0);

    lib.addToList(unsaved, "watching");
    const listAfterAdd = JSON.parse(localStorage.getItem("zk:list") || "[]");
    expect(listAfterAdd).toHaveLength(1);
    expect(listAfterAdd[0]).toMatchObject({ id: 21, status: "watching" });

    // Subsequent status update modifies existing entry
    lib.setStatus(21, "completed");
    const listAfterUpdate = JSON.parse(localStorage.getItem("zk:list") || "[]");
    expect(listAfterUpdate[0]).toMatchObject({ id: 21, status: "completed" });
  });

  it("2. AnimeHoverPreview uses addToList for unsaved items and contains zero hardcoded fake metadata", () => {
    const src = readSrc("src/renderer/src/components/AnimeHoverPreview.tsx");
    expect(src).toContain("addToList(toMeta(item");
    expect(src).not.toContain("Fall 2026");
    expect(src).not.toContain("85% liked");
    expect(src).not.toContain("Anime, Action, Drama");
  });

  it("3. WatchPage and MovieWatchPage render native player trigger and NativePlayerView outside aspect-video overflow-hidden", () => {
    const watch = readSrc("src/renderer/src/pages/WatchPage.tsx");
    const frameCloseIdx = watch.indexOf("</Frame>");
    const watchNativeBtnIdx = watch.indexOf('data-testid="watch-native-player"');
    const watchNativeViewIdx = watch.indexOf("<NativePlayerView", frameCloseIdx);
    expect(frameCloseIdx).toBeGreaterThan(-1);
    expect(watchNativeBtnIdx).toBeGreaterThan(frameCloseIdx);
    expect(watchNativeViewIdx).toBeGreaterThan(frameCloseIdx);
    expect(watch).toContain("startPosition={nativePlayback.startPosition}");
    expect(watch).toContain("audioTracks:");
    expect(watch).toContain("subtitleTracks:");
    expect(watch).toContain("referer: rawSrc.referer || (cur.d as any).referer");

    const movieWatch = readSrc("src/renderer/src/pages/MovieWatchPage.tsx");
    const movieFrameIdx = movieWatch.indexOf("aspect-video w-full overflow-hidden");
    const movieReactionsIdx = movieWatch.indexOf("<LiveReactionsOverlay", movieFrameIdx);
    const movieFrameCloseIdx = movieWatch.indexOf("</div>", movieReactionsIdx);
    const movieNativeBtnIdx = movieWatch.indexOf('data-testid="movie-native-player"');
    const movieNativeViewIdx = movieWatch.indexOf("<NativePlayerView");
    expect(movieFrameIdx).toBeGreaterThan(-1);
    expect(movieNativeBtnIdx).toBeGreaterThan(movieFrameCloseIdx);
    expect(movieNativeViewIdx).toBeGreaterThan(movieFrameCloseIdx);
    expect(movieWatch).toContain("startPosition={nativePlayback.startPosition}");
    expect(movieWatch).toContain("audioTracks:");
    expect(movieWatch).toContain("subtitleTracks:");
    expect(movieWatch).toContain("onEnded={() =>");
  });

  it("4. fetchCatalog propagates error when all search providers fail (for SearchModal error+retry UI)", async () => {
    globalThis.fetch = vi.fn(async () => {
      throw new Error("Network unreachable");
    }) as typeof fetch;

    const { fetchCatalog } = await import("../../src/renderer/src/services/anilist");
    await expect(
      fetchCatalog({ search: "frieren", sort: "POPULARITY_DESC" }, 1),
    ).rejects.toThrow();

    const modalSrc = readSrc("src/renderer/src/components/SearchModal.tsx");
    expect(modalSrc).toContain("fetchCatalog(");
    expect(modalSrc).toContain("navigator.onLine === false");
    expect(modalSrc).toContain("<ErrorState");
    expect(modalSrc).toContain("setRetryNonce");
  });

  it("5. MoviesBrowsePage, NovelDetailsPage, and HomePage expose safe normalization and error/retry states", () => {
    const moviesBrowse = readSrc("src/renderer/src/pages/MoviesBrowsePage.tsx");
    expect(moviesBrowse).toContain("loadMoreError");
    expect(moviesBrowse).toContain("Couldn’t load more — retry");

    const novelDetails = readSrc("src/renderer/src/pages/NovelDetailsPage.tsx");
    expect(novelDetails).toContain("Array.isArray(candidate.genres)");
    expect(novelDetails).toContain("The source returned no ${unit}s for this title.");
    expect(novelDetails).toContain("onRetry={chapters.reload}");

    const home = readSrc("src/renderer/src/pages/HomePage.tsx");
    expect(home).toContain("home.data?.trending?.map(mediaToCard)");
    expect(home).toContain("homeEmpty");
    expect(home).not.toContain("error={err}");
  });

  it("6. Novel and Manga renderer services validate canonical upstream /api/* JSON contracts", async () => {
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = typeof input === "string" ? input : input.toString();
      if (url.includes("/api/novel/detail")) {
        return new Response(
          JSON.stringify({
            detail: {
              slug: "lord-of-the-mysteries",
              title: "Lord of the Mysteries",
              cover: "https://cdn.example.com/lotm.jpg",
              author: "Cuttlefish",
              synopsis: "Praise the Fool.",
              genres: ["Fantasy", "Mystery"],
              source: "novelfire",
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/api/novel/chapters")) {
        return new Response(
          JSON.stringify({
            chapters: [{ slug: "ch-1", title: "Crimson", number: "1" }],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/api/novel/read")) {
        return new Response(
          JSON.stringify({ title: "Chapter 1", paragraphs: ["Paragraph one."] }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/api/manga/home")) {
        return new Response(
          JSON.stringify({
            trending: [{ id: "csm", title: "Chainsaw Man", poster: "https://cdn.example.com/csm.jpg", source: "weebcentral" }],
            latest: [],
            newRelease: [],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response(JSON.stringify({ error: "not mocked" }), { status: 404 });
    }) as typeof fetch;

    const novelSvc = await import("../../src/renderer/src/services/novel");
    const det = await novelSvc.fetchNovelDetail("novelfire", "lord-of-the-mysteries");
    expect(det.title).toBe("Lord of the Mysteries");
    expect(det.genres).toEqual(["Fantasy", "Mystery"]);

    const chs = await novelSvc.fetchNovelChapters("novelfire", "lord-of-the-mysteries");
    expect(chs).toHaveLength(1);
    expect(chs[0].slug).toBe("ch-1");

    const rd = await novelSvc.fetchNovelChapter("novelfire", "lord-of-the-mysteries", "ch-1");
    expect(rd.paragraphs).toEqual(["Paragraph one."]);

    const mangaSvc = await import("../../src/renderer/src/services/manga");
    const mh = await mangaSvc.fetchMangaHome("weebcentral");
    expect(mh.fallback).toBe(false);
    expect(mh.trending[0].id).toBe("csm");
  });
});
