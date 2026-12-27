import { app, session, shell } from "electron";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { ALLOWED_ORIGINS } from "../shared/config";
import { getActiveRendererPath } from "./renderer-updater";
import { log } from "./logger";

// §6.4: only these three permissions may be granted (T3 step 3).
const ALLOWED_PERMISSIONS = new Set(["notifications", "fullscreen", "media"]);

// §6.3 CSP — change only after review; never add 'unsafe-eval'.
const CSP =
  "default-src 'self'; script-src 'self' 'unsafe-inline' https://www.gstatic.com; " +
  "worker-src 'self' blob:; child-src 'self' blob:; " +
  "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; " +
  "img-src 'self' data: blob: https:; media-src 'self' blob: https:; " +
  "connect-src 'self' https: blob: data:; font-src 'self' data: https://fonts.gstatic.com; " +
  "frame-src 'self' blob: https:; object-src 'none'; base-uri 'none';";

const ALLOWED_SUBFRAME_EMBED_DOMAINS = [
  "youtube.com",
  "youtube-nocookie.com",
  "cdn.4animo.xyz",
  "flixera.co",
  "zangetsu.cc",
  "megacloud.tv",
  "rapid-cloud.ru",
  "rabbitstream.net",
  "animesalt.cc",
  "animesalt.to",
  "animesalt.cx",
  "animesalt.ro",
  "animesalt.ac",
  "novuscloud.buzz",
  "megaplay.buzz",
  "vidnest.fun",
  "yumezone.qzz.io",
  "videasy.net",
  "vidzee.net",
  "moviebox.ph",
  "movieboxonline.net",
  "rozgarlelo.modiplay.xyz",
  "vidbolt.xyz",
  "vidout.pages.dev",
  "vidlink.pro",
  "player.smashystream.com",
  "vidsrc.pm",
] as const;

export function isAllowedOrigin(
  url: string,
  isPackaged = app.isPackaged,
): boolean {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "file:") {
      // Treat only the active packaged renderer document as trusted. Arbitrary
      // local HTML must not inherit the preload bridge or privileged IPC.
      return path.resolve(fileURLToPath(parsed)) === path.resolve(getActiveRendererPath());
    }
    if (!isPackaged && parsed.origin === "http://localhost:5173") return true;
    return (ALLOWED_ORIGINS as readonly string[]).includes(parsed.origin);
  } catch {
    return false;
  }
}

export function isTrustedCorsInitiator(
  initiator: string | undefined,
  isPackaged = app.isPackaged,
): { trusted: boolean; allowOrigin?: string; allowCredentials: boolean } {
  if (!initiator || initiator === "null") {
    return { trusted: false, allowCredentials: false };
  }
  if (initiator === "file://" || initiator.startsWith("file:///")) {
    // Non-credentialed wildcard allows local file:// renderer fetches without exposing
    // credentialed responses to opaque/null origins.
    return { trusted: true, allowOrigin: "*", allowCredentials: false };
  }
  try {
    const parsed = new URL(initiator);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return { trusted: false, allowCredentials: false };
    }
    if (!isPackaged && parsed.origin === "http://localhost:5173") {
      return {
        trusted: true,
        allowOrigin: parsed.origin,
        allowCredentials: true,
      };
    }
    if ((ALLOWED_ORIGINS as readonly string[]).includes(parsed.origin)) {
      return {
        trusted: true,
        allowOrigin: parsed.origin,
        allowCredentials: true,
      };
    }
  } catch {
    return { trusted: false, allowCredentials: false };
  }
  return { trusted: false, allowCredentials: false };
}

export function applyCorsHeadersForInitiator(
  headers: Record<string, string[]>,
  initiator: string | undefined,
  isPackaged = app.isPackaged,
): boolean {
  const policy = isTrustedCorsInitiator(initiator, isPackaged);
  if (!policy.trusted || !policy.allowOrigin) {
    return false;
  }
  for (const key of Object.keys(headers)) {
    if (key.toLowerCase().startsWith("access-control-allow-")) {
      delete headers[key];
    }
  }
  headers["Access-Control-Allow-Origin"] = [policy.allowOrigin];
  if (policy.allowCredentials) {
    headers["Access-Control-Allow-Credentials"] = ["true"];
  }
  headers["Access-Control-Allow-Methods"] = [
    "GET, POST, PUT, DELETE, OPTIONS, HEAD, PATCH",
  ];
  headers["Access-Control-Allow-Headers"] = ["*"];
  headers["Access-Control-Expose-Headers"] = ["*"];
  return true;
}

function isAllowedSubFrameTarget(
  url: string,
  isPackaged = app.isPackaged,
): boolean {
  if (isAllowedOrigin(url, isPackaged)) return true;
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
      return false;
    }
    const host = parsed.hostname.toLowerCase();
    return ALLOWED_SUBFRAME_EMBED_DOMAINS.some(
      (d) => host === d || host.endsWith(`.${d}`),
    );
  } catch {
    return false;
  }
}

// §6.4: openExternal only for https: (and zenkai:, which routes back to our own
// protocol handler). file:, javascript:, and other schemes are rejected.
function openExternalSafe(url: string): void {
  try {
    const u = new URL(url);
    if (u.protocol !== "https:" && u.protocol !== "zenkai:") {
      console.log(`[security] rejected external scheme: ${u.protocol}`);
      return;
    }
    void shell.openExternal(u.href);
    console.log(`[security] opened external: ${u.origin}`);
  } catch {
    console.log("[security] rejected malformed url");
  }
}

// Embeds must not turn pop-ups into real browser windows/tabs (ad redirects). Only pop-ups
// requested by our own UI (app origin or no referrer) may reach the system browser.
function isAppReferrer(
  referrer: string | { url: string } | undefined,
  isPackaged = app.isPackaged,
): boolean {
  const raw = typeof referrer === "string" ? referrer : referrer?.url;
  if (!raw) return true;
  try {
    const u = new URL(raw);
    if (u.protocol === "file:") return isAllowedOrigin(raw);
    if (!isPackaged && u.origin === "http://localhost:5173") return true;
    return (ALLOWED_ORIGINS as readonly string[]).includes(u.origin);
  } catch {
    return false;
  }
}

export function registerSecurity(): void {
  // Navigation lockdown (§6.4): allowlisted origins load in-app, everything
  // else goes to the system browser and never loads in the app.
  app.on("web-contents-created", (_event, wc) => {
    wc.on("will-navigate", (details) => {
      if (isAllowedOrigin(details.url)) return;
      details.preventDefault();
      openExternalSafe(details.url);
    });

    wc.setWindowOpenHandler((details) => {
      if (isAllowedOrigin(details.url)) return { action: "allow" };
      if (isAppReferrer(details.referrer)) openExternalSafe(details.url);
      return { action: "deny" };
    });
  });

  // Permission lockdown: deny-by-default, three allowed (T3 step 3).
  session.defaultSession.setPermissionRequestHandler(
    (_wc, permission, callback) => {
      const allowed = ALLOWED_PERMISSIONS.has(permission);
      if (!allowed) console.log(`[security] permission denied: ${permission}`);
      callback(allowed);
    },
  );

  // Redirect root file:// asset requests to active renderer directory
  session.defaultSession.webRequest.onBeforeRequest(
    {
      urls: [
        "file:///logo.png",
        "file:///characters/*",
        "file:///frames/*",
        "file:///winter/*",
        "file:///og-image.jpg",
      ],
    },
    (details, callback) => {
      try {
        const u = new URL(details.url);
        const rendererDir = path.dirname(getActiveRendererPath());
        const subPath = u.pathname.replace(/^\/+/, "");
        const localFile = path.join(rendererDir, subPath);
        if (fs.existsSync(localFile)) {
          callback({ redirectURL: pathToFileURL(localFile).href });
          return;
        }
      } catch {}
      callback({});
    },
  );

  // Normalize outbound headers for public media APIs to prevent Cloudflare 403 access denial.
  session.defaultSession.webRequest.onBeforeSendHeaders(
    {
      urls: [
        "*://*.pages.dev/*",
        "*://zenkaii.pages.dev/*",
        "*://zenkai-web.pages.dev/*",
        "*://graphql.anilist.co/*",
        "*://*.anilist.co/*",
        "*://api.jikan.moe/*",
        "*://kitsu.io/*",
        "*://*.kitsu.io/*",
        "*://aniversee.vercel.app/*",
        "*://anibridge.eliasbenb.dev/*",
        "*://arm.haglund.dev/*",
        "*://api.themoviedb.org/*",
      ],
    },
    (details, callback) => {
      const requestHeaders = { ...details.requestHeaders };
      let isZenkai = false;
      try {
        const host = new URL(details.url).hostname.toLowerCase();
        isZenkai = host === "zenkaii.pages.dev" || host === "zenkai-web.pages.dev";
      } catch {
        isZenkai = false;
      }
      if (isZenkai) {
        requestHeaders["Origin"] = "https://zenkaii.pages.dev";
        requestHeaders["Referer"] = "https://zenkaii.pages.dev/";
      }
      requestHeaders["User-Agent"] =
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
      log.security.debug(`Injected trusted app origin headers -> ${details.url}`);
      callback({ requestHeaders });
    },
  );

  // Detailed network response tracking in terminal
  session.defaultSession.webRequest.onCompleted((details) => {
    if (
      details.url.startsWith("data:") ||
      details.url.startsWith("blob:") ||
      (details.url.startsWith("file:") && !details.url.endsWith(".html"))
    ) {
      return;
    }
    const method = details.method || "GET";
    const status = details.statusCode;
    if (status >= 400) {
      log.net.warn(`${method} ${details.url} -> ${status} ${details.statusLine}`);
    } else {
      log.net.debug(`${method} ${details.url} -> ${status}`);
    }
  });

  session.defaultSession.webRequest.onErrorOccurred((details) => {
    if (details.url.startsWith("data:") || details.url.startsWith("blob:")) return;
    log.net.error(`${details.method} ${details.url} -> ERROR: ${details.error}`);
  });

  // CSP header on app-origin document responses (§6.3) and frame header normalization for embeds.
  session.defaultSession.webRequest.onHeadersReceived((details, callback) => {
    const headers = { ...details.responseHeaders };
    let changed = false;

    const isAppOrigin = isAllowedOrigin(details.url);

    if (
      isAppOrigin &&
      (details.resourceType === "mainFrame" ||
        details.resourceType === "subFrame")
    ) {
      for (const key of Object.keys(headers)) {
        if (key.toLowerCase() === "content-security-policy")
          delete headers[key];
      }
      headers["Content-Security-Policy"] = [CSP];
      changed = true;
    }

    // Allow approved player/trailer iframes to render without being blocked by X-Frame-Options or frame-ancestors
    if (
      details.resourceType === "subFrame" &&
      isAllowedSubFrameTarget(details.url)
    ) {
      for (const key of Object.keys(headers)) {
        const lk = key.toLowerCase();
        if (lk === "x-frame-options") {
          delete headers[key];
          changed = true;
        } else if (lk === "content-security-policy") {
          const modified = headers[key].map((v) =>
            v.replace(/frame-ancestors[^;]+;?/gi, ""),
          );
          if (JSON.stringify(modified) !== JSON.stringify(headers[key])) {
            headers[key] = modified;
            changed = true;
          }
        }
      }
    }

    // Restrict CORS normalization strictly to trusted app initiators; untrusted origins/iframes
    // must never receive reflected Access-Control-Allow-Origin + Allow-Credentials: true.
    const isFetch =
      details.resourceType === "xhr" ||
      (details.resourceType as string) === "fetch";
    if (isFetch) {
      const initiator = (details as { initiator?: string }).initiator;
      if (applyCorsHeadersForInitiator(headers, initiator, app.isPackaged)) {
        changed = true;
      }
    }

    callback(changed ? { responseHeaders: headers } : {});
  });
}
