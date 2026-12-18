import { beforeEach, describe, expect, it, vi } from "vitest";

describe("client shield token flow", () => {
  beforeEach(() => vi.resetModules());

  it("desktop fetches a proof token and sends it instead of a bundled barrier", async () => {
    const fetchMock = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(JSON.stringify({
        cid: "test-cid",
        salt: "test-salt",
        difficulty: 0,
        t: Math.floor(Date.now() / 1000),
        cap: 0,
        sig: "test-signature",
        svg: "",
      }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({
        token: "ip-bound-test-token",
        expiresIn: 600,
      }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ success: true }), { status: 200 }));

    const originalWindow = globalThis.window;
    const testWindow = {
      location: { protocol: "file:", hostname: "", origin: "null", href: "file:///index.html", pathname: "/index.html" },
      fetch: fetchMock,
      sessionStorage: { getItem: () => null, setItem: vi.fn(), removeItem: vi.fn() },
      self: null as unknown,
      top: null as unknown,
      addEventListener: vi.fn(),
      setInterval: vi.fn(() => 1),
      dispatchEvent: vi.fn(),
    };
    testWindow.self = testWindow;
    testWindow.top = testWindow;
    vi.stubGlobal("window", testWindow);
    vi.stubGlobal("location", testWindow.location);
    vi.stubGlobal("navigator", { userAgent: "Electron", languages: ["en"] });

    const { getToken, startShield } = await import("../../src/renderer/src/lib/shield");
    const token = await getToken();
    expect(token).toBe("ip-bound-test-token");
    startShield();
    await testWindow.fetch("https://zenkaii.pages.dev/api/stream");

    const protectedHeaders = new Headers(fetchMock.mock.calls[2]?.[1]?.headers);
    expect(protectedHeaders.get("X-Zenkai-Shield")).toBe(token);
    expect(protectedHeaders.has("X-Zenkai-Barrier")).toBe(false);
    expect(fetchMock.mock.calls[0]?.[0]).toContain("/api/shield/challenge");
    expect(fetchMock.mock.calls[1]?.[0]).toContain("/api/shield/verify");

    vi.unstubAllGlobals();
    if (originalWindow) vi.stubGlobal("window", originalWindow);
  });
});
