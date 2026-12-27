// Zenkai Shield (server): proof-of-work challenge -> short-lived HMAC tokens/capabilities and per-IP rate limits.
// Web-standard APIs only, so it runs in Cloudflare Pages Functions and in the Vite dev server.

const TOKEN_TTL = 86400; // seconds a token stays valid (24 hours, covers the entire session)
const CHALLENGE_TTL = 90;
const PROXY_CAPABILITY_TTL = 4 * 60 * 60;
const MAX_PROXY_CAPABILITY_TTL = 6 * 60 * 60;
const DIFFICULTY = 3; // leading hex zeros (~4k hashes, a few ms in the browser)

// [max requests, per 60s]
const LIMITS = { shield: [30, 60], proxy: [180, 60], stream: [30, 60], subtitles: [40, 60], novel: [60, 60], manga: [60, 60], default: [120, 60] };

const enc = new TextEncoder();
const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
const sha256 = async (s) => hex(await crypto.subtle.digest("SHA-256", enc.encode(s)));
const hmac = async (data, secret) => {
  const key = await crypto.subtle.importKey("raw", enc.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(await crypto.subtle.sign("HMAC", key, enc.encode(data)));
};
const safeEq = (a, b) => {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
};

const clientIp = (r) =>
  r.headers.get("CF-Connecting-IP") || r.headers.get("X-Forwarded-For")?.split(",")[0]?.trim() || "0.0.0.0";
const ipHash = async (r, secret) => (await hmac(`ip:${clientIp(r)}`, secret)).slice(0, 16);

/* ---------- captcha (self-contained SVG, no third party) ---------- */
const CHARS = "ABCDEFGHJKLMNPQRTUVWXYZ2346789";
function captchaImage() {
  const r = crypto.getRandomValues(new Uint8Array(48));
  const text = [...r.slice(0, 5)].map((b) => CHARS[b % CHARS.length]).join("");
  let svg = '<svg xmlns="http://www.w3.org/2000/svg" width="180" height="60" viewBox="0 0 180 60"><rect width="180" height="60" rx="12" fill="#17171b"/>';
  for (let i = 0; i < 5; i++)
    svg += `<path d="M${r[5 + i] % 30} ${r[10 + i] % 60} Q${60 + (r[15 + i] % 60)} ${r[20 + i] % 60} ${150 + (r[25 + i] % 30)} ${r[30 + i] % 60}" stroke="hsl(${r[35 + i] * 1.4} 60% 55%)" stroke-width="1.6" fill="none" opacity=".7"/>`;
  [...text].forEach((c, i) => {
    const x = 20 + i * 30;
    svg += `<text x="${x}" y="${38 + (r[40 + i] % 10)}" font-size="${28 + (r[40 + i] % 8)}" font-family="monospace" font-weight="800" fill="hsl(${r[40 + i] * 1.4} 80% 72%)" transform="rotate(${(r[40 + i] % 41) - 20} ${x} 30)">${c}</text>`;
  });
  return { text, svg: svg + "</svg>" };
}

/* ---------- challenge + token ---------- */
const suspicious = (request, url) => {
  const ua = request.headers.get("User-Agent") || "";
  return (
    url.searchParams.get("cap") === "1" ||
    !ua ||
    /bot|crawl|spider|headless|curl|wget|python|scrapy|httpclient|axios|node-fetch/i.test(ua) ||
    !request.headers.get("Accept-Language") ||
    (hits.get(`shield:${clientIp(request)}`)?.n ?? 0) > 12
  );
};

async function challenge(request, secret, url) {
  const cid = crypto.randomUUID();
  const salt = hex(crypto.getRandomValues(new Uint8Array(8)));
  const t = Math.floor(Date.now() / 1000);
  const ih = await ipHash(request, secret);
  const cap = suspicious(request, url) ? 1 : 0;
  const { text, svg } = captchaImage();
  const capSig = await hmac(`cap:${cid}:${text}:${t}:${ih}`, secret);
  return {
    cid,
    salt,
    difficulty: DIFFICULTY,
    t,
    cap,
    sig: await hmac(`${cid}:${salt}:${DIFFICULTY}:${t}:${cap}:${ih}`, secret),
    svg,
    capSig,
  };
}

/** Returns { token, expiresIn } or { code } when the proof is rejected. */
async function verify(body, request, secret) {
  const { cid, salt, difficulty, t, cap, sig, nonce, answer, capSig } = body || {};
  const bad = { code: "SHIELD_BAD_PROOF" };
  if (!cid || !salt || !t || !sig || typeof difficulty !== "number" || typeof nonce !== "number") return bad;
  const now = Math.floor(Date.now() / 1000);
  if (now - t > CHALLENGE_TTL || t > now + 30) return bad;
  const ih = await ipHash(request, secret);
  if (!safeEq(await hmac(`${cid}:${salt}:${difficulty}:${t}:${cap}:${ih}`, secret), String(sig))) return bad;
  if (difficulty < DIFFICULTY || !(await sha256(`${cid}:${salt}:${nonce}`)).startsWith("0".repeat(difficulty))) return bad;
  if (cap) {
    const guess = String(answer || "").trim().toUpperCase();
    if (!guess || !safeEq(await hmac(`cap:${cid}:${guess}:${t}:${ih}`, secret), String(capSig || ""))) return { code: "SHIELD_CAPTCHA_WRONG" };
  }
  const exp = now + TOKEN_TTL;
  return { token: `${ih}.${exp}.${await hmac(`${ih}.${exp}`, secret)}`, expiresIn: TOKEN_TTL };
}

async function tokenOk(token, request, secret) {
  const [ih, exp, sig] = String(token || "").split(".");
  if (!ih || !exp || !sig || Number(exp) < Date.now() / 1000) return false;
  return safeEq(await hmac(`${ih}.${exp}`, secret), sig) && safeEq(ih, await ipHash(request, secret));
}

function normalizeProxyHost(targetUrl) {
  const target = new URL(targetUrl);
  if (target.protocol !== "http:" && target.protocol !== "https:") throw new Error("Unsupported proxy target");
  return target.hostname.toLowerCase();
}

/** Mint a short-lived IP-bound capability scoped to one target hostname and GET/HEAD. */
export async function mintProxyCapability(request, env, targetUrl, ttlSeconds = PROXY_CAPABILITY_TTL) {
  const secret = env?.SHIELD_SECRET;
  if (typeof secret !== "string" || !secret) throw new Error("Shield configuration unavailable");
  const host = normalizeProxyHost(targetUrl);
  const ttl = Math.max(1, Math.min(MAX_PROXY_CAPABILITY_TTL, Number(ttlSeconds) || PROXY_CAPABILITY_TTL));
  const expires = Math.floor(Date.now() / 1000) + ttl;
  const ih = await ipHash(request, secret);
  const signature = await hmac(`proxy:${host}:GET,HEAD:${ih}:${expires}`, secret);
  return { token: `${expires}.${ih}.${signature}`, expiresIn: ttl };
}

/** Verify the query capability against the target hostname, IP and request method. */
export async function verifyProxyCapability(request, env, targetUrl) {
  if (request.method !== "GET" && request.method !== "HEAD") return false;
  const secret = env?.SHIELD_SECRET;
  if (typeof secret !== "string" || !secret) return false;
  let host;
  try { host = normalizeProxyHost(targetUrl); } catch { return false; }
  const supplied = new URL(request.url).searchParams.get("cap") || "";
  const [rawExp, ih, signature] = supplied.split(".");
  const expires = Number(rawExp);
  const now = Math.floor(Date.now() / 1000);
  if (!Number.isSafeInteger(expires) || expires <= now || expires > now + MAX_PROXY_CAPABILITY_TTL || !ih || !signature) return false;
  const expectedIpHash = await ipHash(request, secret);
  if (!safeEq(ih, expectedIpHash)) return false;
  const expected = await hmac(`proxy:${host}:GET,HEAD:${ih}:${expires}`, secret);
  return safeEq(signature, expected);
}

/* ---------- rate limit (per isolate; cheap burst control) ---------- */
const hits = new Map();
function limited(ip, cat) {
  const [max, win] = LIMITS[cat] || LIMITS.default;
  const now = Date.now();
  const k = `${cat}:${ip}`;
  let h = hits.get(k);
  if (!h || now > h.reset) {
    if (hits.size > 2000) for (const [key, v] of hits) if (now > v.reset) hits.delete(key);
    hits.set(k, (h = { n: 0, reset: now + win * 1000 }));
  }
  return ++h.n > max ? Math.ceil((h.reset - now) / 1000) : 0;
}

const categoryOf = (path) =>
  path === "/proxy" || path === "/api/proxy" ? "proxy" : (path.match(/^\/api\/(stream|subtitles|novel|manga)\b/)?.[1] ?? "default");

/* ---------- Barrier check for Allowed Web Domains and Zenkai APK ---------- */
function isAllowedDomain(urlStr) {
  if (!urlStr) return false;
  try {
    const u = new URL(urlStr);
    const host = u.hostname.toLowerCase();
    return (
      host === "zenkai.cfd" ||
      host.endsWith(".zenkai.cfd") ||
      host === "zenkaii.pages.dev" ||
      host === "zenkai-web.pages.dev" ||
      /^zenkai[a-z0-9-]*\.pages\.dev$/.test(host) ||
      host === "localhost" ||
      host === "127.0.0.1"
    );
  } catch {
    return false;
  }
}

/**
 * Called first thing in handle(). Returns a Response when the request is answered or blocked here,
 * or null to let it continue. `json(data, status)` is the handler's own JSON helper (keeps CORS headers).
 */
export async function shield(request, env, path, json) {
  if (env?.IS_DEV) return null;
  if (request.method !== "OPTIONS" && (path.startsWith("/api/") || path === "/proxy") &&
      (typeof env?.SHIELD_SECRET !== "string" || env.SHIELD_SECRET.length === 0)) {
    return json({ error: "Shield configuration unavailable", code: "SHIELD_CONFIG_UNAVAILABLE" }, 503);
  }
  const secret = env?.SHIELD_SECRET;

  const origin = request.headers.get("Origin");
  const referer = request.headers.get("Referer");

  // Origins and referrers are useful for rejecting obvious cross-site requests,
  // but never authorize a request. All protected API clients need a Shield token.
  if ((origin && !isAllowedDomain(origin)) || (referer && !isAllowedDomain(referer))) {
    return json({ error: "Access denied by Zenkai barrier", code: "SHIELD_BARRIER_BLOCKED" }, 403);
  }

  // Web Challenge / Verify endpoints
  if (path === "/api/shield/challenge" || path === "/api/shield/verify") {
    const retry = limited(clientIp(request), "shield");
    if (retry) return json({ error: "Too many requests", retryAfter: retry }, 429);
    if (path.endsWith("challenge")) return json(await challenge(request, secret, new URL(request.url)));
    if (request.method !== "POST") return json({ error: "Not available" }, 404);
    const out = await verify(await request.json().catch(() => null), request, secret);
    return out.token ? json({ success: true, ...out }) : json({ error: "Verification failed", code: out.code }, 403);
  }

  if (path === "/api/shield/proxy-capability") {
    if (request.method !== "POST") return json({ error: "Method not allowed" }, 405);
    const token = request.headers.get("X-Zenkai-Shield");
    if (!(await tokenOk(token, request, secret))) {
      return json({ error: "Invalid or missing shield token", code: "SHIELD_TOKEN_INVALID" }, token ? 403 : 401);
    }
    const retry = limited(clientIp(request), "proxy");
    if (retry) return json({ error: "Too many requests", retryAfter: retry }, 429);
    const body = await request.json().catch(() => null);
    if (typeof body?.targetUrl !== "string") {
      return json({ error: "Missing proxy target" }, 400);
    }
    try {
      const capability = await mintProxyCapability(request, env, body.targetUrl, body.ttlSeconds);
      return json({ success: true, ...capability }, 200);
    } catch {
      return json({ error: "Invalid proxy target" }, 400);
    }
  }

  if (request.method === "OPTIONS" || !(path.startsWith("/api/") || path === "/proxy")) return null;

  const cat = categoryOf(path);
  const retry = limited(clientIp(request), cat);
  if (retry) return json({ error: "Too many requests", retryAfter: retry }, 429);

  if (cat === "proxy") {
    const token = request.headers.get("X-Zenkai-Shield");
    if (token && await tokenOk(token, request, secret)) return null;
    const target = new URL(request.url).searchParams.get("url");
    if (target && await verifyProxyCapability(request, env, target)) return null;
    const hasCredential = Boolean(token || new URL(request.url).searchParams.has("cap"));
    return json({ error: token ? "Invalid shield token" : "Proxy authorization required", code: token ? "SHIELD_TOKEN_INVALID" : "SHIELD_VERIFICATION_REQUIRED" }, hasCredential ? 403 : 401);
  }

  // All protected API endpoints, including embed/stream endpoints, require a
  // proof-of-work token bound to this client's IP. Marker, Origin and Referer
  // headers are client-controlled and never grant authorization.
  const token = request.headers.get("X-Zenkai-Shield");
  if (!token) {
    return json({ error: "Verification required", code: "SHIELD_VERIFICATION_REQUIRED" }, 401);
  }
  if (!(await tokenOk(token, request, secret))) {
    return json({ error: "Invalid or expired token", code: "SHIELD_TOKEN_INVALID" }, 403);
  }

  return null;
}
