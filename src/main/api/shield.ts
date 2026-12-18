import { createHash } from "node:crypto";

const USER_AGENT = "ZenkaiDesktop/1.3";
const tokenCache = new Map<string, { value: string; expiresAt: number }>();
const capabilityCache = new Map<string, { value: string; expiresAt: number }>();

function sha256(value: string): string {
  return createHash("sha256").update(value).digest("hex");
}

function solveProof(cid: string, salt: string, difficulty: number): number {
  if (!Number.isInteger(difficulty) || difficulty < 0 || difficulty > 6) {
    throw new Error("Shield returned an unsupported proof difficulty");
  }
  const prefix = "0".repeat(difficulty);
  for (let nonce = 0; nonce < 10_000_000; nonce++) {
    if (sha256(cid + ":" + salt + ":" + nonce).startsWith(prefix)) return nonce;
  }
  throw new Error("Shield proof search limit exceeded");
}

async function readJson(response: Response): Promise<Record<string, unknown>> {
  if (!response.ok) throw new Error("Shield service returned HTTP " + response.status);
  const value = await response.json().catch(() => null);
  if (!value || typeof value !== "object") throw new Error("Shield service returned an invalid response");
  return value as Record<string, unknown>;
}

export async function getShieldToken(apiBase: string): Promise<string> {
  const base = apiBase.replace(/\/+$/, "");
  const cached = tokenCache.get(base);
  if (cached && Date.now() < cached.expiresAt) return cached.value;

  const headers = {
    "Accept-Language": "en-US,en;q=0.9",
    "User-Agent": USER_AGENT,
  };
  const challengeResponse = await fetch(base + "/api/shield/challenge", { headers });
  const challenge = await readJson(challengeResponse);
  const cid = String(challenge.cid ?? "");
  const salt = String(challenge.salt ?? "");
  const difficulty = Number(challenge.difficulty);
  if (!cid || !salt) throw new Error("Shield challenge is missing required fields");
  if (Number(challenge.cap) === 1 || challenge.cap === true) {
    throw new Error("Shield requires an interactive verification step");
  }
  const nonce = solveProof(cid, salt, difficulty);
  const verifyResponse = await fetch(base + "/api/shield/verify", {
    method: "POST",
    headers: { ...headers, "Content-Type": "application/json" },
    body: JSON.stringify({ ...challenge, nonce, answer: null }),
  });
  const verified = await readJson(verifyResponse);
  const token = typeof verified.token === "string" ? verified.token : "";
  const expiresIn = Number(verified.expiresIn);
  if (!token || !Number.isFinite(expiresIn) || expiresIn < 60) {
    throw new Error("Shield verification returned an invalid token");
  }
  tokenCache.set(base, { value: token, expiresAt: Date.now() + (expiresIn - 30) * 1000 });
  return token;
}

export async function getProxyCapability(apiBase: string, targetUrl: string): Promise<string> {
  const base = apiBase.replace(/\/+$/, "");
  const target = new URL(targetUrl);
  const cacheKey = base + ":" + target.hostname.toLowerCase();
  const cached = capabilityCache.get(cacheKey);
  if (cached && Date.now() < cached.expiresAt) return cached.value;

  const token = await getShieldToken(base);
  const headers = {
    "Accept-Language": "en-US,en;q=0.9",
    "Content-Type": "application/json",
    "User-Agent": USER_AGENT,
    "X-Zenkai-Shield": token,
  };
  const response = await fetch(base + "/api/shield/proxy-capability", {
    method: "POST",
    headers,
    body: JSON.stringify({ targetUrl }),
  });
  const payload = await readJson(response);
  const capability = typeof payload.token === "string" ? payload.token : "";
  const expiresIn = Number(payload.expiresIn);
  if (!capability || !Number.isFinite(expiresIn) || expiresIn < 60) {
    throw new Error("Shield capability response is invalid");
  }
  capabilityCache.set(cacheKey, { value: capability, expiresAt: Date.now() + (expiresIn - 30) * 1000 });
  return capability;
}
