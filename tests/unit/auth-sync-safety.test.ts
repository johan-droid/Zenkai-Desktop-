import fs from "node:fs";
import path from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";

const storageState = vi.hoisted(() => {
  const localMap = new Map<string, string>();
  const sessionMap = new Map<string, string>();
  const dispatched: Array<{ type: string; key?: string }> = [];

  const makeStorage = (map: Map<string, string>): Storage => ({
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => {
      map.set(k, String(v));
    },
    removeItem: (k: string) => {
      map.delete(k);
    },
    clear: () => {
      map.clear();
    },
    get length() {
      return map.size;
    },
    key: (i: number) => Array.from(map.keys())[i] ?? null,
  });

  const local = makeStorage(localMap);
  const session = makeStorage(sessionMap);

  (globalThis as Record<string, unknown>).localStorage = local;
  (globalThis as Record<string, unknown>).sessionStorage = session;
  (globalThis as Record<string, unknown>).window = {
    location: { protocol: "https:", origin: "https://zenkaii.pages.dev", pathname: "/", hash: "" },
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: (ev: { type?: string; key?: string }) => {
      dispatched.push({ type: ev?.type ?? "unknown", key: ev?.key });
      return true;
    },
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
    localStorage: local,
    sessionStorage: session,
  };

  const electronWin = {
    isMinimized: vi.fn(() => false),
    restore: vi.fn(),
    show: vi.fn(),
    focus: vi.fn(),
    isDestroyed: vi.fn(() => false),
    webContents: { send: vi.fn() },
  };
  const electronApp = {
    setAsDefaultProtocolClient: vi.fn(() => true),
    requestSingleInstanceLock: vi.fn(() => true),
    on: vi.fn(),
    quit: vi.fn(),
  };

  return { localMap, sessionMap, dispatched, electronWin, electronApp };
});

vi.mock("electron", () => ({
  app: storageState.electronApp,
  BrowserWindow: { getAllWindows: () => [storageState.electronWin] },
}));

import { handleDeepLink } from "../../src/main/protocol";
import { supabase } from "../../src/renderer/src/lib/supabase";
import {
  ACTIVE_USER_KEY,
  LAST_SYNC_KEY,
  checkDailySync,
  classifySyncError,
  clearAccountLocalData,
  prepareAccountSwitch,
  pullWatchHistory,
  pushWatchHistory,
  syncNow,
} from "../../src/renderer/src/lib/sync";
import { applyRemote, getHistory } from "../../src/renderer/src/lib/library";

describe("Authentication, Account Isolation, LWW Sync & Deep-Link Callback Safety", () => {
  let logSpy: ReturnType<typeof vi.spyOn>;
  let warnSpy: ReturnType<typeof vi.spyOn>;
  let errorSpy: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.restoreAllMocks();
    storageState.localMap.clear();
    storageState.sessionMap.clear();
    storageState.dispatched.length = 0;
    storageState.electronWin.webContents.send.mockClear();
    logSpy = vi.spyOn(console, "log").mockImplementation(() => {});
    warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
    errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
  });

  const allLogs = () =>
    [...logSpy.mock.calls, ...warnSpy.mock.calls, ...errorSpy.mock.calls].flat().join(" ");

  it("extracts ?token=, ?access_token=, and #access_token= deep-link callbacks without logging secrets", () => {
    handleDeepLink("zenkai://auth?token=TOK_LEGACY");
    expect(storageState.electronWin.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      token: "TOK_LEGACY",
    });

    handleDeepLink(
      "zenkai://auth/callback?access_token=JWT_QUERY&refresh_token=REF_QUERY&token_type=bearer",
    );
    expect(storageState.electronWin.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      token: "access_token=JWT_QUERY&refresh_token=REF_QUERY",
    });

    handleDeepLink("zenkai://auth/callback#access_token=JWT_FRAG&refresh_token=REF_FRAG");
    expect(storageState.electronWin.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      token: "access_token=JWT_FRAG&refresh_token=REF_FRAG",
    });

    handleDeepLink("zenkai://auth/callback?access_token=JWT_ONLY");
    expect(storageState.electronWin.webContents.send).toHaveBeenLastCalledWith("auth:callback", {
      token: "JWT_ONLY",
    });

    // Non-auth deep link with token parameter must not trigger auth:callback
    storageState.electronWin.webContents.send.mockClear();
    handleDeepLink("zenkai://anime/21?token=SHOULD_NOT_FIRE");
    expect(storageState.electronWin.webContents.send).not.toHaveBeenCalled();

    const logs = allLogs();
    for (const secret of [
      "TOK_LEGACY",
      "JWT_QUERY",
      "REF_QUERY",
      "JWT_FRAG",
      "REF_FRAG",
      "JWT_ONLY",
      "SHOULD_NOT_FIRE",
    ]) {
      expect(logs).not.toContain(secret);
    }
  });

  it("classifies expired session and network errors without falsely reporting missing config", () => {
    const expired = classifySyncError({ status: 401, message: "JWT expired" });
    expect(expired.errorCode).toBe("session_expired");
    expect(expired.error).toContain("Session expired");

    const net = classifySyncError({ message: "Failed to fetch" });
    expect(net.errorCode).toBe("network");
    expect(net.error).toContain("connection");
  });

  it("preserves local library/history on failed pull and prevents syncNow from overwriting cloud", async () => {
    const localHistory = [{ id: 21, title: "One Piece", ep: 12, server: "megaplay", audio: "sub", pos: 100, dur: 1400, t: 5000 }];
    const localList = [{ id: 21, title: "One Piece", status: "watching", progress: 12, addedAt: 1000, updatedAt: 5000 }];
    storageState.localMap.set("zk:history", JSON.stringify(localHistory));
    storageState.localMap.set("zk:list", JSON.stringify(localList));

    const upsertSpy = vi.fn(async () => ({ error: null }));
    vi.spyOn(supabase, "from").mockImplementation(((table: string) => {
      if (table === "user_sync") {
        return {
          select: () => ({
            eq: () => ({
              maybeSingle: async () => ({
                data: null,
                error: { status: 401, message: "JWT expired" },
              }),
            }),
          }),
          upsert: upsertSpy,
        };
      }
      return {
        select: () => ({ eq: () => ({ maybeSingle: async () => ({ data: null, error: null }) }) }),
      };
    }) as unknown as typeof supabase.from);

    const res = await syncNow("user-a");
    expect(res.success).toBe(false);
    expect(res.errorCode).toBe("session_expired");
    expect(upsertSpy).not.toHaveBeenCalled();

    // Local data must remain intact
    expect(JSON.parse(storageState.localMap.get("zk:history") || "[]")).toEqual(localHistory);
    expect(JSON.parse(storageState.localMap.get("zk:list") || "[]")).toEqual(localList);
  });

  it("isolates User A data when switching to User B and resets stale daily sync timestamp", async () => {
    // Guest -> User A preserves guest items
    storageState.localMap.set("zk:history", JSON.stringify([{ id: 1, title: "Guest Show", ep: 1, t: 100 }]));
    expect(prepareAccountSwitch("user-a")).toBe(false);
    expect(storageState.localMap.get(ACTIVE_USER_KEY)).toBe("user-a");
    expect(JSON.parse(storageState.localMap.get("zk:history") || "[]")).toHaveLength(1);

    // Populate User A private keys
    storageState.localMap.set("zk:list", JSON.stringify([{ id: 99, title: "User A Secret", status: "watching", addedAt: 10 }]));
    storageState.localMap.set("zk:reading:v1", JSON.stringify([{ kind: "novel", id: "n1", title: "User A Novel", t: 10 }]));
    storageState.localMap.set(LAST_SYNC_KEY, String(Date.now()));
    storageState.localMap.set("zk:username_chosen:user-a", "true");
    storageState.localMap.set("zk_my_sent_msgs", "[\"hi\"]");

    // Switching to User B must wipe User A's keys
    expect(prepareAccountSwitch("user-b")).toBe(true);
    expect(storageState.localMap.get(ACTIVE_USER_KEY)).toBe("user-b");
    expect(storageState.localMap.has("zk:history")).toBe(false);
    expect(storageState.localMap.has("zk:list")).toBe(false);
    expect(storageState.localMap.has("zk:reading:v1")).toBe(false);
    expect(storageState.localMap.has(LAST_SYNC_KEY)).toBe(false);
    expect(storageState.localMap.has("zk:username_chosen:user-a")).toBe(false);
    expect(storageState.localMap.has("zk_my_sent_msgs")).toBe(false);

    // Explicit clearAccountLocalData clears account keys and active user
    storageState.localMap.set("zk:list", "[]");
    clearAccountLocalData("user-b");
    expect(storageState.localMap.has("zk:list")).toBe(false);
    expect(storageState.localMap.has(ACTIVE_USER_KEY)).toBe(false);
  });

  it("checkDailySync does not skip User B due to User A's recent LAST_SYNC_KEY", async () => {
    storageState.localMap.set(ACTIVE_USER_KEY, "user-a");
    storageState.localMap.set(LAST_SYNC_KEY, String(Date.now()));

    let syncedForUser: string | null = null;
    vi.spyOn(supabase, "from").mockImplementation(((table: string) => {
      if (table === "user_sync") {
        return {
          select: () => ({
            eq: (_col: string, val: string) => ({
              maybeSingle: async () => {
                syncedForUser = val;
                return { data: null, error: null };
              },
            }),
          }),
          upsert: async () => ({ error: null }),
        };
      }
      return {
        select: () => ({ eq: () => ({ maybeSingle: async () => ({ data: null, error: null }) }) }),
        upsert: async () => ({ error: null }),
      };
    }) as unknown as typeof supabase.from);

    const ran = await checkDailySync("user-b");
    expect(ran).toBe(true);
    expect(syncedForUser).toBe("user-b");
  });

  it("pullWatchHistory uses strict LWW on watchlist so older remote progress does not clobber newer local status", async () => {
    storageState.localMap.set(
      "zk:list",
      JSON.stringify([
        {
          id: 77,
          title: "Show 77",
          status: "completed",
          progress: 12,
          favorite: true,
          addedAt: 1000,
          updatedAt: 5000,
        },
      ]),
    );

    vi.spyOn(supabase, "from").mockImplementation((() => ({
      select: () => ({
        eq: () => ({
          maybeSingle: async () => ({
            data: {
              history: [],
              watchlist: [
                {
                  id: 77,
                  title: "Show 77",
                  status: "watching",
                  progress: 99, // stale timestamp (2000 < 5000), higher bogus progress
                  addedAt: 1000,
                  updatedAt: 2000,
                },
              ],
              custom_lists: [],
              reading: [],
              profile: null,
            },
            error: null,
          }),
        }),
      }),
    })) as unknown as typeof supabase.from);

    const res = await pullWatchHistory("user-lww");
    expect(res.success).toBe(true);
    const merged = JSON.parse(storageState.localMap.get("zk:list") || "[]");
    expect(merged[0].status).toBe("completed");
    expect(merged[0].progress).toBe(12);
    expect(merged[0].favorite).toBe(true);
  });

  it("library.ts applyRemote preserves favorites/customLists and respects LWW timestamps", () => {
    const now = Date.now();
    storageState.localMap.set(
      "zk:list",
      JSON.stringify([
        {
          id: 88,
          title: "Frieren",
          image: "",
          status: "watching",
          progress: 20,
          favorite: true,
          customLists: ["list_1"],
          addedAt: now - 10_000,
          updatedAt: now,
        },
      ]),
    );
    storageState.localMap.set(
      "zk:history",
      JSON.stringify([
        {
          id: 88,
          title: "Frieren",
          image: "",
          ep: 20,
          server: "megaplay",
          audio: "sub",
          pos: 500,
          dur: 1400,
          t: now,
        },
      ]),
    );

    // Older AniList entry (updated = now - 5000) must NOT downgrade local status/progress or delete newer history
    applyRemote(
      [
        {
          meta: { id: 88, title: "Frieren", image: "", score: 91, episodes: 28 },
          status: "dropped",
          progress: 5,
          updated: now - 5000,
        },
      ],
      "megaplay",
      "sub",
    );

    const listAfter = JSON.parse(storageState.localMap.get("zk:list") || "[]");
    expect(listAfter[0].status).toBe("watching");
    expect(listAfter[0].progress).toBe(20);
    expect(listAfter[0].favorite).toBe(true);
    expect(listAfter[0].customLists).toEqual(["list_1"]);
    expect(getHistory(88)?.ep).toBe(20);
  });

  it("AuthContext.tsx does not wipe guest profile/ascension on null session and uses syncNow on signOut", () => {
    const src = fs.readFileSync(
      path.resolve(__dirname, "../../src/renderer/src/context/AuthContext.tsx"),
      "utf8",
    );
    // onAuthStateChange must not call resetProfileStore or clearAscensionCache when s?.user is null
    const onAuthBlock = src.slice(src.indexOf("onAuthStateChange"), src.indexOf("onAuthCallback"));
    const elseBranch = onAuthBlock.slice(onAuthBlock.indexOf("} else {"));
    expect(elseBranch).not.toContain("resetProfileStore()");
    expect(elseBranch).not.toContain("clearAscensionCache()");
    // signOut must sync two-way (syncNow) rather than blind pushWatchHistory and clear account keys
    const signOutBlock = src.slice(src.indexOf("const signOut = useCallback"), src.indexOf("const username ="));
    expect(signOutBlock).toContain("syncNow(");
    expect(signOutBlock).not.toContain("pushWatchHistory(");
    expect(signOutBlock).toContain("clearAccountLocalData(");
  });
});
