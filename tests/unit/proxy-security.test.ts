// @ts-expect-error server runtime module is JavaScript
import { assertSafeUrl, BlockedUrlError, isPrivateAddress, validateProxyUrl } from "../../server/ssrf.js";
// @ts-expect-error server runtime module is JavaScript
import { fetchWithSafeRedirects, handle, proxyCorsHeaders } from "../../server/handler.js";
import { describe, expect, it, vi } from "vitest";
// @ts-expect-error server runtime module is JavaScript
import { mintProxyCapability, shield, verifyProxyCapability } from "../../server/shield.js";

vi.mock("node:dns/promises", () => ({
  lookup: async () => [{ address: "104.16.132.229", family: 4 }],
}));

describe("proxy SSRF hardening", () => {
  it("blocks private, reserved, mapped, and unsupported IP ranges", () => {
    for (const ip of [
      "192.0.2.1",
      "198.51.100.4",
      "203.0.113.5",
      "::ffff:7f00:1",
      "2001:db8::1",
      "fc00::1",
      "fe80::1",
      "ff02::1",
    ]) expect(isPrivateAddress(ip), ip).toBe(true);
  });

  it("rejects private IP URLs, unsupported schemes, credentials, and non-standard ports", async () => {
    for (const target of [
      "http://127.0.0.1/",
      "http://2130706433/",
      "http://[::ffff:7f00:1]/",
      "ftp://megaplay.buzz/file",
      "https://user:pass@megaplay.buzz/file",
      "https://megaplay.buzz:8443/file",
    ]) {
      await expect(assertSafeUrl(target, {
        allowlist: ["megaplay.buzz"],
        resolve: vi.fn(),
      })).rejects.toBeInstanceOf(BlockedUrlError);
    }
    expect(validateProxyUrl("http://2130706433/").valid).toBe(false);
  });

  it("blocks allowlisted names whose DNS answers include a private address", async () => {
    const resolve = vi.fn(async () => [
      { address: "104.16.132.229", family: 4 },
      { address: "10.0.0.7", family: 4 },
    ]);
    await expect(assertSafeUrl("https://megaplay.buzz/media.m3u8", {
      allowlist: ["megaplay.buzz"], resolve,
    })).rejects.toThrow(/private address/);
    expect(resolve).toHaveBeenCalledOnce();
  });

  it("rejects a DNS name outside the explicit host allowlist", async () => {
    await expect(assertSafeUrl("https://cdn.attacker.example/stream.m3u8", {
      allowlist: ["megaplay.buzz"],
      resolve: vi.fn(),
    })).rejects.toThrow(/not in allowlist/);
  });

  it("allows only the configured Cloudflare Worker host, not arbitrary workers.dev tenants", async () => {
    const resolve = vi.fn(async () => [{ address: "104.16.132.229", family: 4 }]);
    await expect(assertSafeUrl("https://attacker.workers.dev/stream.m3u8", {
      allowlist: ["brhgxkmnoken-mud-a7f7nyroxx.ammhfoo.workers.dev"], resolve,
    })).rejects.toThrow(/not in allowlist/);
    await expect(assertSafeUrl("https://brhgxkmnoken-mud-a7f7nyroxx.ammhfoo.workers.dev/stream.m3u8", {
      allowlist: ["brhgxkmnoken-mud-a7f7nyroxx.ammhfoo.workers.dev"], resolve,
    })).resolves.toMatchObject({ url: expect.any(URL) });
  });

  it("validates the first hop and blocks redirects to private targets before fetching them", async () => {
    const fetchImpl = vi.fn(async () => new Response(null, {
      status: 302,
      headers: { Location: "http://127.0.0.1/admin" },
    }));
    const resolveSafeUrl = async (value: string) => assertSafeUrl(value, {
      allowlist: ["megaplay.buzz"],
      resolve: async () => [{ address: "104.16.132.229", family: 4 }],
    });
    await expect(fetchWithSafeRedirects(
      "https://megaplay.buzz/start.m3u8",
      new Headers(),
      { fetchImpl, resolveSafeUrl },
    )).rejects.toThrow(BlockedUrlError);
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it("rejects redirects to allowlisted names resolving to private IPs", async () => {
    const fetchImpl = vi.fn(async () => new Response(null, {
      status: 302,
      headers: { Location: "https://megaplay.buzz/next.m3u8" },
    }));
    let resolutions = 0;
    const resolveSafeUrl = async (value: string) => assertSafeUrl(value, {
      allowlist: ["megaplay.buzz"],
      resolve: async () => {
        resolutions++;
        return [{ address: resolutions === 1 ? "104.16.132.229" : "10.0.0.9", family: 4 }];
      },
    });
    await expect(fetchWithSafeRedirects(
      "https://megaplay.buzz/start.m3u8",
      new Headers(),
      { fetchImpl, resolveSafeUrl },
    )).rejects.toThrow(/private address/);
    expect(fetchImpl).toHaveBeenCalledOnce();
    expect(resolutions).toBe(2);
  });

  it("does not grant CORS to forged origins and never allows credentialed wildcard CORS", () => {
    const forged = proxyCorsHeaders(new Request("https://api.example/proxy", {
      headers: { Origin: "https://attacker.example" },
    }));
    expect(forged.has("Access-Control-Allow-Origin")).toBe(false);
    expect(forged.has("Access-Control-Allow-Credentials")).toBe(false);

    const packaged = proxyCorsHeaders(new Request("https://api.example/proxy", {
      headers: { Origin: "null" },
    }));
    expect(packaged.get("Access-Control-Allow-Origin")).toBe("*");
    expect(packaged.has("Access-Control-Allow-Credentials")).toBe(false);
    expect(packaged.has("Access-Control-Allow-Private-Network")).toBe(false);
  });

  it("requires valid shield authorization for proxy requests and rejects forged caps", async () => {
    const env = { SHIELD_SECRET: "test-proxy-secret" };
    const target = "https://megaplay.buzz/a.ts";
    const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
    const anonymous = await shield(
      new Request(`https://api.example/proxy?url=${encodeURIComponent(target)}`), env, "/proxy", json,
    );
    expect(anonymous?.status).toBe(401);

    const forged = await shield(
      new Request(`https://api.example/proxy?url=${encodeURIComponent(target)}&cap=forged`), env, "/proxy", json,
    );
    expect(forged?.status).toBe(403);
  });

  it("accepts only host- and IP-bound proxy capabilities", async () => {
    const secret = "test-proxy-secret";
    const env = { SHIELD_SECRET: secret };
    const ip = "203.0.113.42";
    const target = "https://megaplay.buzz/a.ts";
    const capability = await mintProxyCapability(
      new Request("https://api.example/api/shield/proxy-capability", { headers: { "CF-Connecting-IP": ip } }),
      env, target, 120,
    );
    const proxyRequest = new Request(
      `https://api.example/proxy?url=${encodeURIComponent(target)}&cap=${encodeURIComponent(capability.token)}`,
      { headers: { "CF-Connecting-IP": ip } },
    );
    expect(await verifyProxyCapability(proxyRequest, env, target)).toBe(true);
    expect(await verifyProxyCapability(proxyRequest, env, "https://other.megaplay.buzz/a.ts")).toBe(false);

    const wrongIp = new Request(proxyRequest.url, { headers: { "CF-Connecting-IP": "203.0.113.43" } });
    expect(await verifyProxyCapability(wrongIp, env, target)).toBe(false);
  });

  it("rewrites HLS children with scoped capabilities", async () => {
    const secret = "test-proxy-secret";
    const ip = "203.0.113.42";
    const { createHmac } = await import("node:crypto");
    const hash = (value: string) => createHmac("sha256", secret).update(value).digest("hex");
    const ipHash = hash(`ip:${ip}`).slice(0, 16);
    const expires = Math.floor(Date.now() / 1000) + 300;
    const token = `${ipHash}.${expires}.${hash(`${ipHash}.${expires}`)}`;
    const fetchMock = vi.fn(async () => new Response(
      "#EXTM3U\n#EXTINF:5,\nsegment.ts\n",
      { status: 200, headers: { "Content-Type": "application/vnd.apple.mpegurl" } },
    ));
    vi.stubGlobal("fetch", fetchMock);
    try {
      const response = await handle(new Request(
        `https://api.example/proxy?url=${encodeURIComponent("https://megaplay.buzz/master.m3u8")}`,
        { headers: { "CF-Connecting-IP": ip, "X-Zenkai-Shield": token } },
      ), { SHIELD_SECRET: secret });
      expect(response?.status).toBe(200);
      const body = await response!.text();
      const child = new URL(body.trimEnd().split("\n").at(-1)!, "https://api.example");
      expect(child.searchParams.get("url")).toBe("https://megaplay.buzz/segment.ts");
      expect(child.searchParams.get("cap")).toBeTruthy();
      const nestedRequest = new Request(child.href, { headers: { "CF-Connecting-IP": ip } });
      expect(await verifyProxyCapability(nestedRequest, { SHIELD_SECRET: secret }, child.searchParams.get("url")!)).toBe(true);
      expect(fetchMock).toHaveBeenCalledOnce();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
