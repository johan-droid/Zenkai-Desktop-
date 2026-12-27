import { lookup } from "node:dns/promises";
import { isIP } from "node:net";

const FORBIDDEN_HOSTNAMES = new Set([
  "localhost",
  "127.0.0.1",
  "0.0.0.0",
  "::1",
  "[::1]",
  "169.254.169.254", // AWS/Cloud metadata
  "metadata.google.internal",
  "instance-data"
]);

const PRIVATE_V4 = [
  { min: "0.0.0.0", max: "0.255.255.255" }, // "this" network
  { min: "10.0.0.0", max: "10.255.255.255" }, // RFC1918
  { min: "100.64.0.0", max: "100.127.255.255" }, // CGNAT
  { min: "127.0.0.0", max: "127.255.255.255" }, // loopback
  { min: "169.254.0.0", max: "169.254.255.255" }, // link-local + cloud metadata
  { min: "172.16.0.0", max: "172.31.255.255" }, // RFC1918
  { min: "192.0.0.0", max: "192.0.0.255" }, // IETF protocol assignments
  { min: "192.0.2.0", max: "192.0.2.255" }, // documentation
  { min: "192.168.0.0", max: "192.168.255.255" }, // RFC1918
  { min: "198.18.0.0", max: "198.19.255.255" }, // benchmarking
  { min: "198.51.100.0", max: "198.51.100.255" }, // documentation
  { min: "203.0.113.0", max: "203.0.113.255" }, // documentation
  { min: "192.88.99.0", max: "192.88.99.255" }, // deprecated 6to4 relay
  { min: "224.0.0.0", max: "239.255.255.255" }, // multicast
  { min: "240.0.0.0", max: "255.255.255.255" }, // reserved + broadcast
];

function v4ToInt(ip) {
  return ip.split(".").reduce((acc, octet) => (acc << 8) + Number(octet), 0) >>> 0;
}

export function isPrivateAddress(ip) {
  if (!ip || typeof ip !== "string") return false;
  const clean = ip.startsWith("[") && ip.endsWith("]") ? ip.slice(1, -1) : ip;
  const version = isIP(clean);

  if (version === 4) {
    const value = v4ToInt(clean);
    return PRIVATE_V4.some(
      (range) => value >= v4ToInt(range.min) && value <= v4ToInt(range.max)
    );
  }

  if (version === 6) {
    const lower = clean.toLowerCase();
    if (lower === "::1" || lower === "::") return true;
    const mappedHex = lower.match(/^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/);
    if (mappedHex) {
      const hi = Number.parseInt(mappedHex[1], 16);
      const lo = Number.parseInt(mappedHex[2], 16);
      return isPrivateAddress(`${hi >>> 8}.${hi & 255}.${lo >>> 8}.${lo & 255}`);
    }
    const mappedDotted = lower.match(/^::ffff:(?:0:)?(\d+\.\d+\.\d+\.\d+)$/);
    if (mappedDotted) return isPrivateAddress(mappedDotted[1]);
    const compatible = lower.match(/^::(\d+\.\d+\.\d+\.\d+)$/);
    if (compatible) return isPrivateAddress(compatible[1]);
    // Only IPv6 global-unicast 2000::/3 is routable for this proxy.
    if (!/^2[0-9a-f]{3}:/i.test(lower)) return true;
    // Unique-local (fc00::/7) and link-local / site-local (fe80::/10, fec0::/10)
    if (/^f[cd][0-9a-f]{2}:/.test(lower)) return true;
    if (/^fe[89a-f][0-9a-f]:/.test(lower)) return true;
    // Documentation and benchmarking allocations inside global-unicast space.
    if (/^2001:(?:db8|2):/i.test(lower)) return true;
    return false;
  }

  return false;
}

export class BlockedUrlError extends Error {
  constructor(message) {
    super(message);
    this.name = "BlockedUrlError";
  }
}

export function hostAllowed(host, allowlist) {
  if (!allowlist || allowlist.length === 0) return false;
  return allowlist.some((entry) => host === entry || host.endsWith(`.${entry}`));
}

// Allowed streaming CDN domains and video providers
export const ALLOWED_STREAM_DOMAINS = [
  "megaplay.buzz",
  "nexabloom.top",
  "stellarfrontier.world",
  "phantomharbor.top",
  "shadowharbor.top",
  "hiddenvertex.top",
  "emeralddrift.top",
  "eclipseharbor.space",
  "broforgotsave.online",
  "imgnex.top",
  "akirax.top",
  "shiora.top",
  "krussdomi.com",
  "advancedairesearchlab.top",
  "animeapps.top",
  "nukitashi.top",
  "playeng.animeapps.top",
  "novelfire.net",
  "novelfull.com",
  "anikototv.to",
  "animegg.org",
  "anineko.to",
  "anizone.to",
  "aniwave.to",
  "animesalt.cx",
  "animesalt.ac",
  "animesalt.ro",
  "ravok.buzz",
  "acdn.top",
  "flixcloud.cc",
  "enc-dec.app",
  "reanime.to",
  "reanime.cz",
  "atomic4cdn.com",
  "rundowncdn.com",
  "rundowncdn.top",
  "vividcdn.com",
  "vividcdn.top",
  "fallencdn.com",
  "fallencdn.top",
  "akamaized.net",
  "brhgxkmnoken-mud-a7f7nyroxx.ammhfoo.workers.dev",
  "opensubtitles.org",
  "opensubtitles-v3.strem.io",
  "strem.io",
  "tmdb.org",
  "themoviedb.org",
  "image.tmdb.org",
  "demonicscans.org",
  "demoniclibs.com",
  "mangafifth.org",
  "readermc.org",
  "silentforge.top",
  "silentforge.space",
  "short.ink",
  "iamcdn.net",
  "as-cdn.top",
  "mysubsplay.com",
  "aoneroom.com",
  "hakunaymatata.com",
  "inmoviebox.com",
  "moviebox.ph",
  "movie-box.co",
  "movieboxonline.net",
  "123moviesfree.club",
  "sflix.film"
];

/**
 * Validates a target URL and asynchronously resolves it, ensuring every DNS record
 * points to a public, non-private IP address.
 */
export async function assertSafeUrl(rawUrl, options = {}) {
  let url;
  try {
    url = new URL(rawUrl);
  } catch {
    throw new BlockedUrlError("malformed URL");
  }

  if (url.protocol !== "http:" && url.protocol !== "https:") {
    throw new BlockedUrlError(`unsupported protocol: ${url.protocol}`);
  }

  if (url.username || url.password) {
    throw new BlockedUrlError("credentials in URL are not allowed");
  }

  const host = url.hostname.toLowerCase();
  const bareHost = host.startsWith("[") && host.endsWith("]") ? host.slice(1, -1) : host;

  // Explicit forbidden host check
  if (FORBIDDEN_HOSTNAMES.has(host)) {
    throw new BlockedUrlError(`Target host restricted (SSRF prevention): ${host}`);
  }

  // Internal suffixes
  if (host.endsWith(".internal") || host.endsWith(".local") || host.endsWith(".lan")) {
    throw new BlockedUrlError(`Internal network targets prohibited: ${host}`);
  }

  if (options.allowlist && options.allowlist.length > 0) {
    if (!hostAllowed(host, options.allowlist)) {
      throw new BlockedUrlError(`host not in allowlist: ${host}`);
    }
  }

  if (url.port && !["80", "443"].includes(url.port)) {
    throw new BlockedUrlError(`non-standard port blocked: ${url.port}`);
  }

  const literal = isIP(bareHost);
  if (literal) {
    if (isPrivateAddress(bareHost)) throw new BlockedUrlError(`private address blocked: ${host}`);
    return { url, address: bareHost };
  }

  let records;
  try {
    const resolve = options.resolve ?? lookup;
    records = await resolve(host, { all: true });
  } catch {
    throw new BlockedUrlError(`DNS resolution failed: ${host}`);
  }

  if (!records || records.length === 0) {
    throw new BlockedUrlError(`no DNS records for ${host}`);
  }

  for (const record of records) {
    if (isPrivateAddress(record.address)) {
      throw new BlockedUrlError(`host resolves to a private address: ${host} -> ${record.address}`);
    }
  }

  // The address is returned for callers that can pin their transport. The
  // shared Worker-compatible fetch path currently uses the hostname URL, so
  // this DNS check narrows but cannot eliminate resolver TOCTOU/rebinding.
  return { url, address: records[0].address, family: records[0].family };
}

export function validateProxyUrl(rawUrl) {
  if (!rawUrl || typeof rawUrl !== "string") {
    return { valid: false, error: "Missing URL parameter" };
  }

  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return { valid: false, error: "Invalid URL format" };
  }

  // Protocol check
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return { valid: false, error: "Only HTTP and HTTPS protocols permitted" };
  }

  if (parsed.username || parsed.password) {
    return { valid: false, error: "Credentials in URL are not permitted" };
  }

  const hostname = parsed.hostname.toLowerCase();

  // 1. Strict loopback / metadata block
  if (FORBIDDEN_HOSTNAMES.has(hostname)) {
    return { valid: false, error: "Target host restricted (SSRF prevention)" };
  }

  // 2. Private IP range block
  if (isIP(hostname) && isPrivateAddress(hostname)) {
    return { valid: false, error: "Private IP addresses prohibited" };
  }
  if (/^(127\.|10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[0-1])\.|169\.254\.)/.test(hostname)) {
    return { valid: false, error: "Private IP addresses prohibited" };
  }

  // Internal suffixes
  if (hostname.endsWith(".internal") || hostname.endsWith(".local") || hostname.endsWith(".lan")) {
    return { valid: false, error: "Internal network targets prohibited" };
  }

  // 3. Domain validation: only declared provider/CDN hosts are accepted.
  // URL paths and hostnames containing words like "cdn" or "stream" are not
  // authority to proxy an otherwise arbitrary public host.
  const isAllowed = ALLOWED_STREAM_DOMAINS.some(domain =>
    hostname === domain || hostname.endsWith("." + domain)
  ) || /^as-cdn\d*\.top$/i.test(hostname); // Declared ACDN host family.

  if (!isAllowed) {
    return { valid: false, error: "Target host not in permitted media streaming list" };
  }

  return { valid: true, url: parsed };
}

// =====================================================================
// 5. ABUSE SIGNALS CHECK
