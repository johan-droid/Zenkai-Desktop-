import { lookup } from "node:dns/promises";
import { isIP } from "node:net";

const FORBIDDEN_HOSTNAMES = new Set([
  "localhost",
  "0.0.0.0",
  "127.0.0.1",
  "::1",
  "169.254.169.254",
  "metadata.google.internal",
  "instance-data",
]);

const PRIVATE_V4_RANGES: ReadonlyArray<readonly [number, number]> = [
  [0x00000000, 0x00ffffff], // 0.0.0.0/8 ("this" network)
  [0x0a000000, 0x0affffff], // 10.0.0.0/8 (RFC1918)
  [0x64400000, 0x647fffff], // 100.64.0.0/10 (CGNAT)
  [0x7f000000, 0x7fffffff], // 127.0.0.0/8 (loopback)
  [0xa9fe0000, 0xa9feffff], // 169.254.0.0/16 (link-local / cloud metadata)
  [0xac100000, 0xac1fffff], // 172.16.0.0/12 (RFC1918)
  [0xc0000000, 0xc00000ff], // 192.0.0.0/24 (IETF protocol)
  [0xc0000200, 0xc00002ff], // 192.0.2.0/24 (TEST-NET-1)
  [0xc0a80000, 0xc0a8ffff], // 192.168.0.0/16 (RFC1918)
  [0xc6120000, 0xc613ffff], // 198.18.0.0/15 (benchmarking)
  [0xc6336400, 0xc63364ff], // 198.51.100.0/24 (TEST-NET-2)
  [0xcb007100, 0xcb0071ff], // 203.0.113.0/24 (TEST-NET-3)
  [0xe0000000, 0xefffffff], // 224.0.0.0/4 (multicast)
  [0xf0000000, 0xffffffff], // 240.0.0.0/4 (reserved / broadcast)
];

export class SsrfBlockedError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "SsrfBlockedError";
  }
}

function v4ToInt(ip: string): number {
  return (
    ip.split(".").reduce((acc, octet) => (acc << 8) + Number(octet), 0) >>> 0
  );
}

function extractMappedV4FromV6(lower: string): string | null {
  // Dotted-quad forms: ::ffff:a.b.c.d, ::ffff:0:a.b.c.d, ::a.b.c.d
  const dotted = lower.match(
    /^::(?:ffff:(?:0:)?)?(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})$/,
  );
  if (dotted && isIP(dotted[1]) === 4) {
    return dotted[1];
  }
  // Hex forms produced by WHATWG URL parser: ::ffff:7f00:1 or ::ffff:7f00:0001
  const hex = lower.match(/^::(?:ffff:(?:0:)?)?([0-9a-f]{1,4}):([0-9a-f]{1,4})$/);
  if (hex) {
    const hi = parseInt(hex[1], 16);
    const lo = parseInt(hex[2], 16);
    return `${(hi >> 8) & 0xff}.${hi & 0xff}.${(lo >> 8) & 0xff}.${lo & 0xff}`;
  }
  return null;
}

export function isLoopbackIp(rawIp: string): boolean {
  const ip = rawIp.trim().replace(/^\[|\]$/g, "");
  const ver = isIP(ip);
  if (ver === 4) {
    const n = v4ToInt(ip);
    return n >= 0x7f000000 && n <= 0x7fffffff;
  }
  if (ver === 6) {
    const lower = ip.toLowerCase();
    if (lower === "::1") return true;
    const mapped = extractMappedV4FromV6(lower);
    if (mapped) return isLoopbackIp(mapped);
  }
  return false;
}

export function isPrivateIp(rawIp: string): boolean {
  const ip = rawIp.trim().replace(/^\[|\]$/g, "");
  const ver = isIP(ip);
  if (ver === 4) {
    const val = v4ToInt(ip);
    return PRIVATE_V4_RANGES.some(([min, max]) => val >= min && val <= max);
  }
  if (ver === 6) {
    const lower = ip.toLowerCase();
    if (lower === "::" || lower === "::1") return true;
    const mapped = extractMappedV4FromV6(lower);
    if (mapped) return isPrivateIp(mapped);
    if (/^f[cd][0-9a-f]{2}:/.test(lower)) return true; // fc00::/7 ULA
    if (/^fe[89ab][0-9a-f]:/.test(lower)) return true; // fe80::/10 link-local
    if (/^fec[0-9a-f]:/.test(lower)) return true; // deprecated site-local
    if (/^ff[0-9a-f]{2}:/.test(lower)) return true; // ff00::/8 multicast
    if (
      /^100::/.test(lower) ||
      /^2001:db8:/i.test(lower) ||
      /^2001:2:/i.test(lower)
    ) {
      return true;
    }
    return false;
  }
  return false;
}

export function validateExternalUrlSync(
  rawUrl: string,
  opts: { allowLoopback?: boolean } = {},
): URL {
  if (!rawUrl || typeof rawUrl !== "string") {
    throw new SsrfBlockedError("URL must be a non-empty string");
  }
  let url: URL;
  try {
    url = new URL(rawUrl);
  } catch {
    throw new SsrfBlockedError(`Invalid URL: ${rawUrl}`);
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    throw new SsrfBlockedError(`Disallowed URL scheme: ${url.protocol}`);
  }
  if (url.username || url.password) {
    throw new SsrfBlockedError("URLs containing embedded credentials are blocked");
  }
  const host = url.hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (!host) {
    throw new SsrfBlockedError("URL missing hostname");
  }
  if (opts.allowLoopback && (host === "127.0.0.1" || host === "::1")) {
    return url;
  }
  if (
    FORBIDDEN_HOSTNAMES.has(host) ||
    host.endsWith(".localhost") ||
    host.endsWith(".local") ||
    host.endsWith(".internal")
  ) {
    throw new SsrfBlockedError(`Blocked internal/private host: ${host}`);
  }
  if (isIP(host) !== 0 && isPrivateIp(host)) {
    throw new SsrfBlockedError(`Blocked private or loopback IP: ${host}`);
  }
  return url;
}

export async function assertSafeExternalUrl(
  rawUrl: string,
  opts: { allowLoopback?: boolean } = {},
): Promise<URL> {
  const url = validateExternalUrlSync(rawUrl, opts);
  const host = url.hostname.toLowerCase().replace(/^\[|\]$/g, "");

  if (isIP(host) !== 0) {
    if (isPrivateIp(host) && !(opts.allowLoopback && isLoopbackIp(host))) {
      throw new SsrfBlockedError(`Blocked private IP: ${host}`);
    }
    return url;
  }

  let records: Array<{ address: string }>;
  try {
    records = await lookup(host, { all: true });
  } catch (err) {
    throw new SsrfBlockedError(
      `DNS lookup failed for ${host}: ${err instanceof Error ? err.message : String(err)}`,
    );
  }
  if (!records || records.length === 0) {
    throw new SsrfBlockedError(`DNS lookup returned no addresses for ${host}`);
  }
  for (const rec of records) {
    if (
      isPrivateIp(rec.address) &&
      !(opts.allowLoopback && isLoopbackIp(rec.address))
    ) {
      throw new SsrfBlockedError(
        `Host ${host} resolved to blocked private IP ${rec.address}`,
      );
    }
  }
  return url;
}

export interface SafeFetchOptions extends RequestInit {
  maxRedirects?: number;
  allowLoopback?: boolean;
}

export async function safeFetch(
  rawUrl: string,
  options: SafeFetchOptions = {},
): Promise<Response> {
  const { maxRedirects = 5, allowLoopback = false, ...fetchInit } = options;
  let currentUrl = rawUrl;

  for (let hop = 0; hop <= maxRedirects; hop++) {
    await assertSafeExternalUrl(currentUrl, { allowLoopback });
    const res = await fetch(currentUrl, {
      ...fetchInit,
      redirect: "manual",
    });

    if (res.status >= 300 && res.status < 400) {
      void res.body?.cancel().catch(() => {});
      const location = res.headers.get("location");
      if (!location) {
        throw new SsrfBlockedError(
          `Redirect response (${res.status}) missing Location header`,
        );
      }
      currentUrl = new URL(location, currentUrl).href;
      continue;
    }

    return res;
  }

  throw new SsrfBlockedError(`Too many redirects (>${maxRedirects})`);
}
