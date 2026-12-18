// @ts-expect-error server runtime module is JavaScript
import { shield } from "../../server/shield.js";
import { describe, expect, it } from "vitest";
import { createHmac } from "node:crypto";

const json = (data: unknown, status = 200) =>
  new Response(JSON.stringify(data), { status });
const hmac = (data: string, secret: string) =>
  createHmac("sha256", secret).update(data).digest("hex");
const shieldToken = (secret: string, ip = "203.0.113.42") => {
  const ipHash = hmac(`ip:${ip}`, secret).slice(0, 16);
  const expires = Math.floor(Date.now() / 1000) + 300;
  return { ip, token: `${ipHash}.${expires}.${hmac(`${ipHash}.${expires}`, secret)}` };
};

describe("server shield secret configuration", () => {
  it("fails closed with a non-secret 503 when SHIELD_SECRET is absent", async () => {
    const response = await shield(
      new Request("https://service.example/api/stream"),
      {},
      "/api/stream",
      json,
    );
    expect(response?.status).toBe(503);
    expect(await response?.json()).toEqual({
      error: "Shield configuration unavailable",
      code: "SHIELD_CONFIG_UNAVAILABLE",
    });
  });

  it("does not accept the removed barrier default or spoofable APK headers", async () => {
    const request = new Request("https://service.example/api/stream", {
      headers: {
        "X-Zenkai-Barrier": "zenkai-barrier-apk-2026-v1",
        "X-Zenkai-Client": "Zenkai-Android/1.0",
        "User-Agent": "Zenkai Android",
      },
    });
    const response = await shield(
      request,
      { SHIELD_SECRET: "test-only-secret" },
      "/api/stream",
      json,
    );
    expect(response?.status).toBe(401);
    expect(await response?.json()).toMatchObject({
      code: "SHIELD_VERIFICATION_REQUIRED",
    });
  });

  it("does not authorize embed requests from forged markers or referrers", async () => {
    const forgedHeaders: Array<Record<string, string>> = [
      { "X-Zenkai-Embed": "1" },
      { Referer: "https://zenkai.cfd/embed?id=21" },
      {
        Origin: "https://zenkaii.pages.dev",
        Referer: "https://zenkaii.pages.dev/embed?id=21",
        "X-Zenkai-Embed": "1",
      },
    ];
    for (const headers of forgedHeaders) {
      const response = await shield(
        new Request("https://service.example/api/stream", { headers }),
        { SHIELD_SECRET: "test-only-secret" },
        "/api/stream",
        json,
      );
      expect(response?.status).toBe(401);
      expect(await response?.json()).toMatchObject({
        code: "SHIELD_VERIFICATION_REQUIRED",
      });
    }
  });

  it("rejects an untrusted forged embed referrer and an invalid shield token", async () => {
    const forgedReferrer = await shield(
      new Request("https://service.example/api/stream", {
        headers: { Referer: "https://attacker.example/embed?id=21" },
      }),
      { SHIELD_SECRET: "test-only-secret" },
      "/api/stream",
      json,
    );
    expect(forgedReferrer?.status).toBe(403);

    const invalidToken = await shield(
      new Request("https://service.example/api/stream", {
        headers: {
          Origin: "https://zenkaii.pages.dev",
          "X-Zenkai-Shield": "forged.invalid.token",
        },
      }),
      { SHIELD_SECRET: "test-only-secret" },
      "/api/stream",
      json,
    );
    expect(invalidToken?.status).toBe(403);
    expect(await invalidToken?.json()).toMatchObject({ code: "SHIELD_TOKEN_INVALID" });
  });

  it("accepts a valid IP-bound shield token for a legitimate API request", async () => {
    const secret = "test-only-secret";
    const auth = shieldToken(secret);
    const response = await shield(
      new Request("https://service.example/api/stream", {
        headers: {
          "CF-Connecting-IP": auth.ip,
          Origin: "https://zenkaii.pages.dev",
          "X-Zenkai-Shield": auth.token,
        },
      }),
      { SHIELD_SECRET: secret },
      "/api/stream",
      json,
    );
    expect(response).toBeNull();
  });

  it("does not treat even the configured barrier token as API authorization", async () => {
    const response = await shield(
      new Request("https://service.example/api/stream", {
        headers: { "X-Zenkai-Barrier": "configured-test-barrier" },
      }),
      {
        SHIELD_SECRET: "test-only-secret",
        ZENKAI_BARRIER: "configured-test-barrier",
      },
      "/api/stream",
      json,
    );
    expect(response?.status).toBe(401);
    expect(await response?.json()).toMatchObject({
      code: "SHIELD_VERIFICATION_REQUIRED",
    });
  });

  it("keeps the explicit development bypass", async () => {
    const response = await shield(
      new Request("https://service.example/api/stream"),
      { IS_DEV: true },
      "/api/stream",
      json,
    );
    expect(response).toBeNull();
  });
});
