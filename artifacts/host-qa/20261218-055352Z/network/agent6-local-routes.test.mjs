import { test } from "vitest";
import { handle } from "/home/ashutoshsahoo/Downloads/Zenkai Desktop/server/handler.js";
import fs from "node:fs";

const BASE = "http://127.0.0.1:5173";
const DL = "/tmp/hostqa-agent6-server/downloads";
const lines = [];
const LEAK_PATTERNS = [/zenkai-barrier/i, /sb_publishable_/, /eyJhbGci/, /Bearer\s+[A-Za-z0-9._-]{8,}/, /X-Zenkai-Barrier/i];

async function probe({ label, env, method = "GET", path, headers = {}, expectNoLeak = true }) {
  const started = Date.now();
  let res, text = "";
  const ts = new Date().toISOString().replace(/\.\d+Z$/, "Z");
  try {
    res = await handle(new Request(BASE + path, { method, headers }), env);
    if (res) text = await res.text();
  } catch (e) {
    res = null;
    text = `THROWN ${e?.name}: ${e?.message}`;
  }
  const ms = Date.now() - started;
  const status = res ? res.status : "UNHANDLED(null)";
  const h = res ? res.headers : new Headers();
  const pick = ["content-type", "cache-control", "location", "access-control-allow-origin", "content-range", "accept-ranges", "content-length"]
    .map(k => h.get(k) ? `${k}=${h.get(k)}` : null).filter(Boolean).join(";");
  const snippet = text.slice(0, 180).replace(/[\r\n]+/g, " ").replace(/"/g, "'");
  const leaks = LEAK_PATTERNS.filter(p => p.test(text)).map(String);
  if (expectNoLeak && leaks.length) lines.push(`LEAK_DETECTED label=${label} patterns=${leaks.join(",")}`);
  lines.push(`[${ts}] mode=${env?.IS_DEV ? "IS_DEV" : "SHIELD_ON"} method=${method} path=${path} status=${status} elapsed_ms=${ms} headers={${pick}} snippet="${snippet}"`);
  return { res, text };
}

test("Agent 6 local backend route surface", async () => {
  const dev = { IS_DEV: true, ZENKAI_DOWNLOAD_DIR: DL };
  const prod = {}; // shield enabled (default secrets, no user data)

  // --- IS_DEV: route contracts & input validation ---
  await probe({ label: "api-root", env: dev, path: "/api" });
  await probe({ label: "api-html-redirect", env: dev, path: "/api", headers: { Accept: "text/html" } });
  await probe({ label: "api-options", env: dev, method: "OPTIONS", path: "/api/stream" });
  await probe({ label: "stream-missing-id", env: dev, path: "/api/stream" });
  await probe({ label: "stream-malformed-id", env: dev, path: "/api/stream?id=abc&ep=xyz" });
  await probe({ label: "mapping-nonnumeric", env: dev, path: "/api/mapping/abc" });
  await probe({ label: "tmdb-missing-id", env: dev, path: "/api/tmdb" });
  await probe({ label: "manga-sources", env: dev, path: "/api/manga/sources" });
  await probe({ label: "manga-unknown", env: dev, path: "/api/manga/does-not-exist" });
  await probe({ label: "novel-unknown", env: dev, path: "/api/novel/does-not-exist" });
  await probe({ label: "unknown-api", env: dev, path: "/api/agent6-unknown-route" });

  // --- IS_DEV: local-media containment & range (isolated temp root) ---
  await probe({ label: "local-media-missing-param", env: dev, path: "/api/local-media" });
  await probe({ label: "local-media-valid-range", env: dev, path: "/api/local-media?path=tiny.mp4", headers: { Range: "bytes=0-15" } });
  await probe({ label: "local-media-invalid-range", env: dev, path: "/api/local-media?path=tiny.mp4", headers: { Range: "bytes=9999-10000" } });
  await probe({ label: "local-media-traversal", env: dev, path: "/api/local-media?path=../outside/leak.mp4" });
  await probe({ label: "local-media-absolute", env: dev, path: "/api/local-media?path=/etc/passwd" });
  await probe({ label: "local-media-disallowed-ext", env: dev, path: "/api/local-media?path=secret.txt" });
  await probe({ label: "local-media-symlink-escape", env: dev, path: "/api/local-media?path=escape.mp4" });
  await probe({ label: "local-media-nul-byte", env: dev, path: "/api/local-media?path=tiny.mp4%00.txt" });

  // --- IS_DEV: proxy validation / SSRF / error surfaces ---
  await probe({ label: "proxy-no-url", env: dev, path: "/proxy" });
  await probe({ label: "proxy-file-scheme", env: dev, path: "/proxy?url=file%3A%2F%2F%2Fetc%2Fpasswd" });
  await probe({ label: "proxy-ftp-scheme", env: dev, path: "/proxy?url=ftp%3A%2F%2Fexample.com%2Fx" });
  await probe({ label: "proxy-loopback", env: dev, path: "/proxy?url=http%3A%2F%2F127.0.0.1%3A9%2Fx" });
  await probe({ label: "proxy-metadata", env: dev, path: "/proxy?url=http%3A%2F%2F169.254.169.254%2Flatest%2Fmeta-data%2F" });
  await probe({ label: "proxy-private-rfc1918", env: dev, path: "/proxy?url=http%3A%2F%2F10.0.0.1%2Fx" });
  await probe({ label: "proxy-testnet", env: dev, path: "/proxy?url=http%3A%2F%2F192.0.2.1%2Fx" });
  await probe({ label: "proxy-userinfo-cred", env: dev, path: "/proxy?url=https%3A%2F%2Fuser%3Apass%40example.com%2F" });
  await probe({ label: "proxy-public-example", env: dev, path: "/proxy?url=https%3A%2F%2Fexample.com%2F" });

  // --- SHIELD_ON (production mode): auth failures & barrier ---
  await probe({ label: "prod-api-no-token", env: prod, path: "/api" });
  await probe({ label: "prod-app-release-no-token", env: prod, path: "/api/app/release" });
  await probe({ label: "prod-stream-no-token", env: prod, path: "/api/stream?id=21&ep=1" });
  await probe({ label: "prod-embed-stream-no-token", env: prod, path: "/api/stream?id=21&ep=1", headers: { "X-Zenkai-Embed": "1", Referer: "https://evil.example/embed" } });
  await probe({ label: "prod-bad-origin", env: prod, path: "/api", headers: { Origin: "https://evil.example" } });
  await probe({ label: "prod-bad-referer", env: prod, path: "/api", headers: { Referer: "https://evil.example/page" } });
  await probe({ label: "prod-allowed-origin-no-token", env: prod, path: "/api", headers: { Origin: "https://zenkaii.pages.dev" } });
  await probe({ label: "prod-bogus-shield-token", env: prod, path: "/api", headers: { Origin: "https://zenkaii.pages.dev", "X-Zenkai-Shield": "0.0.bogus" } });
  await probe({ label: "prod-shield-challenge", env: prod, path: "/api/shield/challenge" });
  await probe({ label: "prod-shield-verify-malformed", env: prod, method: "POST", path: "/api/shield/verify", headers: { "Content-Type": "application/json" } });
  await probe({ label: "prod-shield-verify-get", env: prod, path: "/api/shield/verify" });
  await probe({ label: "prod-proxy-ssrf-loopback", env: prod, path: "/proxy?url=http%3A%2F%2F127.0.0.1%3A9%2Fx" });
  await probe({ label: "prod-local-media-no-shield", env: prod, path: "/api/local-media?path=tiny.mp4" });

  fs.writeFileSync("/tmp/hostqa-agent6-server/local-routes-results.log", lines.join("\n") + "\n");
  console.log("AGENT6_RESULT_COUNT=" + lines.length);
});
