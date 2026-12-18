import { beforeEach, describe, expect, it, vi } from "vitest";

const { getShieldToken } = vi.hoisted(() => ({ getShieldToken: vi.fn() }));

vi.mock("../../src/main/api/shield", () => ({ getShieldToken }));
vi.mock("../../src/main/logger", () => ({
  log: { api: { debug: vi.fn(), warn: vi.fn(), error: vi.fn() } },
}));

describe("Electron main API Shield gate", () => {
  beforeEach(() => {
    vi.resetModules();
    getShieldToken.mockReset().mockResolvedValue("test-shield-token");
  });

  it("adds the IP-bound token and refuses redirects on protected API calls", async () => {
    const fetchMock = vi.fn<typeof fetch>().mockResolvedValue(
      new Response(JSON.stringify({ success: true }), { status: 200 }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const { fetchJson } = await import("../../src/main/api/client");

    await fetchJson("/api/stream?id=21", { retries: 0, useFallbackOn5xx: false });

    expect(getShieldToken).toHaveBeenCalledOnce();
    const [, init] = fetchMock.mock.calls[0]!;
    expect(new Headers(init?.headers).get("X-Zenkai-Shield")).toBe("test-shield-token");
    expect(init?.redirect).toBe("error");
    vi.unstubAllGlobals();
  });
});
