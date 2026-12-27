import { app, BrowserWindow, dialog, shell } from "electron";
import { autoUpdater } from "electron-updater";
import crypto from "node:crypto";
import fs from "node:fs";
import { join } from "node:path";
import { Readable } from "node:stream";
import { finished } from "node:stream/promises";
import { showNotification } from "./notify";
import { isPlaybackActive } from "./playback";
import { readSettings } from "./settings";
import { log } from "./logger";

const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000; // 6 hours

export interface UpdateCheckResult {
  updateAvailable: boolean;
  version?: string;
  channel?: string;
  releaseDate?: string;
  notes?: string;
  mandatory?: boolean;
  releaseUrl?: string;
  assetUrl?: string;
  assetName?: string;
  sha256?: string;
  sha512?: string;
  isLinuxNativePackage?: boolean;
  reason?: string;
}

export interface UpdateDiagnostics {
  currentVersion: string;
  channel: "stable" | "beta" | "internal";
  lastCheckTime?: string;
  updateAvailable: boolean;
  availableVersion?: string;
  downloadState: "idle" | "downloading" | "downloaded" | "failed";
  downloadedVersion?: string;
  downloadedFile?: string;
  verificationState: "none" | "pending" | "verified" | "failed";
  computedHash?: string;
  expectedHash?: string;
  installationState: "idle" | "ready" | "in_progress" | "failed";
  lastFailureReason?: string;
  lastSuccessfulUpdate?: string;
}

let latestUpdateResult: UpdateCheckResult | null = null;
let downloadedPackagePath: string | null = null;
let isAutoUpdaterReady = false;
let isAutoUpdaterStaged = false;
let isDownloading = false;
let isApplyingUpdate = false;

const currentDiagnostics: UpdateDiagnostics = {
  currentVersion: "", // filled from app.getVersion() on the first check
  channel: "stable",
  updateAvailable: false,
  downloadState: "idle",
  verificationState: "none",
  installationState: "idle",
};

function getSettingsPath(): string {
  const dir = app.getPath("userData");
  return join(dir, "settings.json");
}

function getDiagnosticsPath(): string {
  const dir = app.getPath("userData");
  return join(dir, "update-diagnostics.json");
}

function persistDiagnostics(): void {
  try {
    fs.writeFileSync(getDiagnosticsPath(), JSON.stringify(currentDiagnostics, null, 2), "utf8");
  } catch {
    // ignore filesystem write errors during shutdown or testing
  }
}

export function getUpdateDiagnostics(): UpdateDiagnostics {
  try {
    currentDiagnostics.currentVersion = app.getVersion();
    const settings = readSettings(getSettingsPath());
    currentDiagnostics.channel = (settings.channel as "stable" | "beta" | "internal") || "stable";
  } catch {
    // fallback
  }
  return { ...currentDiagnostics };
}

function broadcastToWindows(channel: string, payload: unknown): void {
  for (const win of BrowserWindow.getAllWindows()) {
    if (!win.isDestroyed()) {
      win.webContents.send(channel, payload);
    }
  }
}

export function parseSemver(v: string): [number, number, number, string | null] {
  const clean = v.replace(/^v/, "").trim();
  const dashIdx = clean.indexOf("-");
  const core = dashIdx === -1 ? clean : clean.slice(0, dashIdx);
  const prerelease = dashIdx === -1 ? "" : clean.slice(dashIdx + 1).split("+", 1)[0];
  const [major, minor, patch] = core.split(".").map((n) => parseInt(n, 10) || 0);
  return [major, minor, patch, prerelease || null];
}

function comparePrerelease(a: string, b: string): number {
  const aParts = a.split(".");
  const bParts = b.split(".");
  const len = Math.max(aParts.length, bParts.length);
  for (let i = 0; i < len; i++) {
    if (i >= aParts.length) return -1;
    if (i >= bParts.length) return 1;
    const ap = aParts[i];
    const bp = bParts[i];
    if (ap === bp) continue;
    const aNum = /^\d+$/.test(ap);
    const bNum = /^\d+$/.test(bp);
    if (aNum && bNum) {
      const diff = Number(ap) - Number(bp);
      if (diff !== 0) return diff > 0 ? 1 : -1;
    } else if (aNum !== bNum) {
      // SemVer 2.0.0: numeric identifiers always have lower precedence than non-numeric
      return aNum ? -1 : 1;
    } else {
      return ap < bp ? -1 : 1;
    }
  }
  return 0;
}

export function compareSemver(a: string, b: string): number {
  const [aMaj, aMin, aPat, aPre] = parseSemver(a);
  const [bMaj, bMin, bPat, bPre] = parseSemver(b);
  if (aMaj !== bMaj) return aMaj > bMaj ? 1 : -1;
  if (aMin !== bMin) return aMin > bMin ? 1 : -1;
  if (aPat !== bPat) return aPat > bPat ? 1 : -1;
  if (!aPre && bPre) return 1;
  if (aPre && !bPre) return -1;
  if (!aPre && !bPre) return 0;
  return comparePrerelease(aPre!, bPre!);
}

export function isStrictlyNewer(candidate: string, current: string): boolean {
  return compareSemver(candidate, current) > 0;
}

export interface GitHubRelease {
  tag_name: string;
  prerelease: boolean;
  draft: boolean;
  body: string;
  published_at: string;
  html_url: string;
  assets?: Array<{ name: string; browser_download_url: string; size: number }>;
}

const releaseVersion = (r: GitHubRelease): string =>
  r.tag_name.replace(/^v/, "").trim();

/**
 * Picks the highest semver release for the channel. The GitHub list API is ordered by
 * creation time, not version, so a late-published older release must never shadow a newer one.
 */
export function pickNewestRelease(
  releases: GitHubRelease[],
  channel: string,
): GitHubRelease | null {
  const eligible = releases.filter((r) => {
    if (r.draft) return false;
    if (!r.tag_name) return false;
    if (channel === "beta" || channel === "internal") return true;
    return (
      !r.prerelease &&
      !/-beta|-alpha|-rc|-internal/.test(r.tag_name)
    );
  });
  let newest: GitHubRelease | null = null;
  for (const r of eligible) {
    if (!newest || isStrictlyNewer(releaseVersion(r), releaseVersion(newest))) {
      newest = r;
    }
  }
  return newest;
}

/**
 * Parses SHA256SUMS.txt matching exact filename (ignoring optional leading `*` or `./`).
 */
export function parseChecksumForAsset(csText: string, assetName: string): string | undefined {
  for (const line of csText.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const parts = trimmed.split(/\s+/);
    if (parts.length < 2) continue;
    const hash = parts[0].toLowerCase();
    if (!/^[a-f0-9]{64}$/.test(hash)) continue;
    const filename = parts
      .slice(1)
      .join(" ")
      .replace(/^\*/, "")
      .replace(/^\.\//, "");
    if (filename === assetName) {
      return hash;
    }
  }
  return undefined;
}

/**
 * Extracts SHA-512 digest matching `assetName` from electron-builder's latest*.yml.
 */
export function parseYmlSha512ForAsset(ymlText: string, assetName: string): string | undefined {
  const blocks = ymlText.split(/\n(?=\s*-\s+url:|path:)/);
  for (const block of blocks) {
    const urlMatch = block.match(/(?:url|path):\s*([^\r\n]+)/);
    const candidateName = urlMatch?.[1]?.trim().replace(/^['"]|['"]$/g, "");
    if (candidateName === assetName) {
      const shaMatch = block.match(/sha512:\s*([A-Za-z0-9+/=]+)/);
      if (shaMatch?.[1]) return shaMatch[1];
    }
  }
  const topPath = ymlText.match(/^path:\s*([^\r\n]+)/m)?.[1]?.trim().replace(/^['"]|['"]$/g, "");
  if (!topPath || topPath === assetName) {
    return ymlText.match(/^sha512:\s*([A-Za-z0-9+/=]+)/m)?.[1];
  }
  return undefined;
}

/**
 * Downloads a file while streaming into a destination and simultaneously calculating its SHA-256 and SHA-512.
 * Supports HTTP Range resume if a partial `.part` file already exists on disk.
 */
async function downloadFileWithHash(
  url: string,
  targetPath: string,
  onProgress: (percent: number) => void,
): Promise<{ computedHash: string; computedSha512: string }> {
  const partPath = `${targetPath}.part`;
  fs.mkdirSync(join(targetPath, ".."), { recursive: true });

  const existingBytes = fs.existsSync(partPath) ? fs.statSync(partPath).size : 0;
  const reqHeaders: Record<string, string> = {
    "User-Agent": `Zenkai-Desktop/${app.getVersion()}`,
  };
  if (existingBytes > 0) {
    reqHeaders.Range = `bytes=${existingBytes}-`;
  }

  let res = await fetch(url, {
    redirect: "follow",
    headers: reqHeaders,
  });
  if (res.status === 416 && existingBytes > 0) {
    try {
      fs.unlinkSync(partPath);
    } catch {
      // ignore
    }
    res = await fetch(url, {
      redirect: "follow",
      headers: { "User-Agent": `Zenkai-Desktop/${app.getVersion()}` },
    });
  }
  if (!res.ok || !res.body) {
    throw new Error(`Failed to download ${url}: HTTP ${res.status}`);
  }

  const contentRange = res.headers.get("content-range") ?? "";
  const isResumed =
    res.status === 206 &&
    existingBytes > 0 &&
    contentRange.startsWith(`bytes ${existingBytes}-`);

  const contentLength = res.headers.get("content-length");
  const chunkLen = contentLength ? parseInt(contentLength, 10) : 0;
  const total = isResumed && chunkLen > 0 ? existingBytes + chunkLen : chunkLen;
  let received = isResumed ? existingBytes : 0;
  let lastReported = 0;

  const hasher256 = crypto.createHash("sha256");
  const hasher512 = crypto.createHash("sha512");
  if (isResumed) {
    await new Promise<void>((resolve, reject) => {
      const existingStream = fs.createReadStream(partPath);
      existingStream.on("data", (chunk: string | Buffer) => {
        const buf = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
        hasher256.update(buf);
        hasher512.update(buf);
      });
      existingStream.on("end", resolve);
      existingStream.on("error", reject);
    });
  }

  const fileStream = fs.createWriteStream(partPath, { flags: isResumed ? "a" : "w" });
  const nodeReadable = Readable.fromWeb(res.body as import("stream/web").ReadableStream);

  nodeReadable.on("data", (chunk: Buffer) => {
    received += chunk.length;
    hasher256.update(chunk);
    hasher512.update(chunk);
    if (total > 0) {
      const pct = Math.min(100, Math.round((received / total) * 100));
      if (pct !== lastReported) {
        lastReported = pct;
        onProgress(pct);
      }
    }
  });

  nodeReadable.pipe(fileStream);
  await finished(fileStream);

  const computedHash = hasher256.digest("hex").toLowerCase();
  const computedSha512 = hasher512.digest("base64");
  return { computedHash, computedSha512 };
}

function detectLinuxPackagePreference(): "deb" | "rpm" {
  try {
    if (fs.existsSync("/etc/debian_version")) return "deb";
    if (
      fs.existsSync("/etc/redhat-release") ||
      fs.existsSync("/etc/fedora-release") ||
      fs.existsSync("/etc/SuSE-release")
    ) {
      return "rpm";
    }
  } catch {
    // fallback
  }
  return "deb";
}

function getArchSuffixes(): { deb: string[]; rpm: string[] } {
  const arch = process.arch;
  if (arch === "arm64") {
    return { deb: ["arm64", "aarch64"], rpm: ["aarch64", "arm64"] };
  }
  if (arch === "ia32") {
    return { deb: ["i386", "ia32"], rpm: ["i686", "i386"] };
  }
  return { deb: ["amd64", "x86_64"], rpm: ["x86_64", "amd64"] };
}

export function findMatchingPlatformAsset(
  release: GitHubRelease,
  platform: NodeJS.Platform = process.platform,
): { assetUrl: string; assetName: string; isLinuxNativePackage: boolean } | null {
  if (!release.assets || release.assets.length === 0) {
    return null;
  }

  // Electron updater must only match Electron installers, never Rust native preview bundles.
  const electronAssets = release.assets.filter((a) => {
    const lower = a.name.toLowerCase();
    return (
      !lower.includes("zenkai-desktop-rust") &&
      !lower.includes("-devtrust") &&
      !lower.endsWith(".blockmap") &&
      !lower.endsWith(".sig") &&
      !lower.endsWith(".yml") &&
      !lower.endsWith(".txt") &&
      !lower.endsWith(".json")
    );
  });

  if (platform === "win32") {
    const winAsset =
      electronAssets.find((a) => a.name.toLowerCase().endsWith(".exe") && a.name.toLowerCase().includes("setup")) ||
      electronAssets.find((a) => a.name.toLowerCase().endsWith(".exe"));
    if (winAsset) {
      return {
        assetUrl: winAsset.browser_download_url,
        assetName: winAsset.name,
        isLinuxNativePackage: false,
      };
    }
  } else if (platform === "linux") {
    if (process.env.APPIMAGE || (!fs.existsSync("/etc/debian_version") && !fs.existsSync("/etc/redhat-release"))) {
      const appImageAsset = electronAssets.find((a) => a.name.toLowerCase().endsWith(".appimage"));
      if (appImageAsset) {
        return {
          assetUrl: appImageAsset.browser_download_url,
          assetName: appImageAsset.name,
          isLinuxNativePackage: false,
        };
      }
    }
    const pref = detectLinuxPackagePreference();
    const suffixes = getArchSuffixes();
    const preferredExt = `.${pref}`;
    const targetSuffixes = suffixes[pref];

    let asset = electronAssets.find((a) => {
      const lower = a.name.toLowerCase();
      return lower.endsWith(preferredExt) && targetSuffixes.some((s) => lower.includes(s));
    });

    if (!asset) {
      asset = electronAssets.find((a) => a.name.toLowerCase().endsWith(preferredExt));
    }
    if (!asset) {
      asset = electronAssets.find(
        (a) => a.name.toLowerCase().endsWith(".deb") || a.name.toLowerCase().endsWith(".rpm") || a.name.toLowerCase().endsWith(".appimage"),
      );
    }

    if (asset) {
      return {
        assetUrl: asset.browser_download_url,
        assetName: asset.name,
        isLinuxNativePackage: !asset.name.toLowerCase().endsWith(".appimage"),
      };
    }
  } else if (platform === "darwin") {
    const macAsset = electronAssets.find((a) => a.name.toLowerCase().endsWith(".dmg"));
    if (macAsset) {
      return {
        assetUrl: macAsset.browser_download_url,
        assetName: macAsset.name,
        isLinuxNativePackage: false,
      };
    }
  }

  return null;
}

function syncAutoUpdaterChannel(channel: string, currentVersion: string): boolean {
  const isBeta =
    channel === "beta" ||
    channel === "internal" ||
    currentVersion.includes("-beta") ||
    currentVersion.includes("-alpha") ||
    currentVersion.includes("-rc");
  if (isBeta) {
    autoUpdater.channel = "beta";
    autoUpdater.allowPrerelease = true;
  } else {
    autoUpdater.channel = "latest";
    autoUpdater.allowPrerelease = false;
  }
  return isBeta;
}

export function setupAutoUpdater(): void {
  // Don't run updater in development
  if (!app.isPackaged) {
    console.log("[updater] app is not packaged — skipping updater setup");
    return;
  }

  // macOS unsigned check (B4): unsigned builds cannot be updated securely
  if (process.platform === "darwin" && !process.env.APPLE_ID) {
    console.warn(
      "[updater] macOS build unsigned (B4) — auto-updater disabled for security",
    );
    return;
  }

  // Linux package detection:
  // AppImage supports in-place auto-update via APPIMAGE env.
  // Debian/RPM installations should be updated via package manager / release page.
  if (process.platform === "linux" && !process.env.APPIMAGE) {
    console.log(
      "[updater] running as native Linux package (.deb/.rpm) — auto-update via package manager or GitHub Releases",
    );
    return;
  }

  // LOCKED DECISION: Notify-first delivery (never silent download or force install)
  autoUpdater.autoDownload = false;
  autoUpdater.autoInstallOnAppQuit = false;

  // Determine channel (latest default; beta if user opted in or running a prerelease build)
  const settings = readSettings(getSettingsPath());
  const currentVersion = app.getVersion();
  const isBetaChannel = syncAutoUpdaterChannel(settings.channel || "stable", currentVersion);

  try {
    if (typeof (autoUpdater as any).setFeedURL === "function") {
      (autoUpdater as any).setFeedURL({
        provider: "github",
        owner: "johan-droid",
        repo: "Zenkai-Desktop-",
        releaseType: isBetaChannel ? "prerelease" : "release",
      });
    }
  } catch {
    // ignore in tests where autoUpdater may be a stub
  }

  autoUpdater.on("checking-for-update", () => {
    log.updater.info("Checking for updates via autoUpdater...");
    console.log("[updater] checking for updates...");
    currentDiagnostics.lastCheckTime = new Date().toISOString();
    broadcastToWindows("updater:status", { status: "checking" });
  });

  autoUpdater.on("update-available", (info) => {
    log.updater.info(`Update available: v${info.version}`);
    console.log(`[updater] update available: ${info.version}`);
    isAutoUpdaterReady = true;
    currentDiagnostics.updateAvailable = true;
    currentDiagnostics.availableVersion = info.version;
    currentDiagnostics.downloadState = "idle";
    persistDiagnostics();

    latestUpdateResult = {
      updateAvailable: true,
      version: info.version,
      releaseDate: typeof info.releaseDate === "string" ? info.releaseDate : undefined,
      notes: typeof info.releaseNotes === "string" ? info.releaseNotes : undefined,
      releaseUrl: `https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v${info.version}`,
      sha512: typeof info.sha512 === "string" ? info.sha512 : undefined,
    };

    broadcastToWindows("updater:status", {
      status: "available",
      version: info.version,
      notes: typeof info.releaseNotes === "string" ? info.releaseNotes : undefined,
      releaseDate: latestUpdateResult.releaseDate,
      releaseUrl: latestUpdateResult.releaseUrl,
      currentVersion: app.getVersion(),
    });

    if (isPlaybackActive()) {
      console.log(`[updater] update notification deferred: media playback is active`);
    } else {
      try {
        showNotification({
          id: `update-available-${info.version}`,
          title: "⚡ Zenkai Desktop Update Available",
          body: `Version v${info.version} is now available. Click to review and download.`,
        });
      } catch {
        // ignore notification error
      }
    }
  });

  autoUpdater.on("update-not-available", () => {
    log.updater.success("Application is up to date");
    console.log("[updater] app is up to date");
    isAutoUpdaterReady = false;
    currentDiagnostics.updateAvailable = false;
    currentDiagnostics.availableVersion = undefined;
    persistDiagnostics();
    broadcastToWindows("updater:status", { status: "not-available" });
  });

  autoUpdater.on("download-progress", (progressObj) => {
    log.updater.debug(`Download progress: ${Math.round(progressObj.percent)}%`);
    currentDiagnostics.downloadState = "downloading";
    broadcastToWindows("updater:status", {
      status: "downloading",
      progress: progressObj.percent,
    });
  });

  autoUpdater.on("update-downloaded", (info) => {
    log.updater.success(`Update v${info.version} downloaded and verified`);
    console.log(`[updater] update downloaded: ${info.version}`);
    currentDiagnostics.downloadState = "downloaded";
    currentDiagnostics.downloadedVersion = info.version;
    currentDiagnostics.verificationState = "verified";
    currentDiagnostics.installationState = "ready";
    isAutoUpdaterStaged = true;
    persistDiagnostics();

    broadcastToWindows("updater:status", {
      status: "downloaded",
      version: info.version,
    });

    if (isPlaybackActive()) {
      console.log(`[updater] update-downloaded notification deferred: media playback is active`);
    } else {
      try {
        showNotification({
          id: `update-downloaded-${info.version}`,
          title: "⚡ Update Ready to Install",
          body: `Version v${info.version} is ready. Restart to apply update.`,
        });
      } catch {
        // ignore
      }
    }
  });

  autoUpdater.on("error", (err) => {
    console.warn("[updater] update check error:", err.message);
    isAutoUpdaterReady = false;
    currentDiagnostics.downloadState = "failed";
    currentDiagnostics.lastFailureReason = err.message;
    persistDiagnostics();

    // If the error is a 404 on the release metadata file or electron-updater unready state,
    // do not broadcast an alarming error banner to the user; fall back gracefully to direct release check.
    const isSuppressedError =
      err.message.includes("404") ||
      err.message.includes("latest-linux.yml") ||
      err.message.includes("latest.yml") ||
      err.message.includes("Please check update first");

    if (!isSuppressedError) {
      broadcastToWindows("updater:status", {
        status: "error",
        error: err.message,
      });
    } else {
      console.log(
        "[updater] autoUpdater check or manifest missing, falling back to direct release check:",
        err.message,
      );
    }
  });

  // Check on launch
  autoUpdater.checkForUpdates().catch((err) => {
    console.warn("[updater] initial check failed:", err.message);
  });
  checkForUpdatesClient().catch((err) => {
    console.warn("[updater] initial GitHub check failed:", err.message);
  });

  // Recurring check every 6 hours
  setInterval(() => {
    if (isPlaybackActive()) {
      console.log("[updater] interval update check skipped: media playback is active");
      return;
    }
    autoUpdater.checkForUpdates().catch((err) => {
      console.warn("[updater] interval check failed:", err.message);
    });
    checkForUpdatesClient().catch((err) => {
      console.warn("[updater] interval GitHub check failed:", err.message);
    });
  }, CHECK_INTERVAL_MS);
}

const RELEASES_API = "https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases";

/**
 * Fetches release metadata straight from GitHub. Falls back to the /releases/latest
 * endpoint when the list endpoint is rate-limited or failing, so a transient 403/403
 * never turns into a false "you are up to date".
 */
async function fetchGitHubReleases(
  currentVersion: string,
): Promise<{ releases: GitHubRelease[] | null; status?: number }> {
  const headers = {
    "User-Agent": `Zenkai-Desktop/${currentVersion}`,
    Accept: "application/vnd.github+json",
  };
  let status: number | undefined;

  // Paginate /releases?per_page=30 up to 3 pages via Link rel="next" before falling back to /releases/latest.
  const collected: GitHubRelease[] = [];
  let nextUrl: string | null = `${RELEASES_API}?per_page=30`;
  for (let page = 0; page < 3 && nextUrl; page++) {
    try {
      const res: Response = await fetch(nextUrl, {
        headers,
        signal: AbortSignal.timeout(8000),
      });
      status = res.status;
      if (!res.ok) {
        const remaining = res.headers.get("x-ratelimit-remaining");
        const retryAfter = res.headers.get("retry-after");
        console.warn(
          `[updater] GitHub releases request failed: status=${res.status} rateRemaining=${remaining ?? "unknown"} retryAfter=${retryAfter ?? "none"}`,
        );
        break;
      }
      const json = (await res.json()) as GitHubRelease[];
      if (Array.isArray(json) && json.length > 0) {
        collected.push(...json);
      }
      const link = res.headers.get("link") ?? "";
      const nextMatch = link.match(/<([^>]+)>;\s*rel="next"/);
      nextUrl = nextMatch?.[1] ?? null;
    } catch (err) {
      console.warn("[updater] GitHub releases fetch error:", err);
      break;
    }
  }
  if (collected.length > 0) {
    return { releases: collected, status };
  }

  try {
    const res = await fetch(`${RELEASES_API}/latest`, {
      headers,
      signal: AbortSignal.timeout(8000),
    });
    status ??= res.status;
    if (res.ok) {
      const json = (await res.json()) as GitHubRelease;
      if (json && json.tag_name) return { releases: [json], status };
    }
  } catch (err) {
    console.warn("[updater] GitHub /releases/latest fallback error:", err);
  }
  return { releases: null, status };
}

/**
 * Check for updates purely via GitHub Releases API with cryptographic hash discovery and downgrade prevention.
 */
export async function checkForUpdatesClient(): Promise<UpdateCheckResult> {
  const currentVersion = app.getVersion();
  const settings = readSettings(getSettingsPath());
  const channel = (settings.channel as "stable" | "beta" | "internal") || "stable";
  syncAutoUpdaterChannel(channel, currentVersion);

  currentDiagnostics.currentVersion = currentVersion;
  currentDiagnostics.channel = channel;
  currentDiagnostics.lastCheckTime = new Date().toISOString();

  broadcastToWindows("updater:status", { status: "checking" });

  try {
    const { releases, status } = await fetchGitHubReleases(currentVersion);

    if (releases === null) {
      const reason = `GitHub check returned status ${status ?? "unreachable"}`;
      currentDiagnostics.updateAvailable = false;
      currentDiagnostics.lastFailureReason = reason;
      persistDiagnostics();
      broadcastToWindows("updater:status", { status: "error", error: reason });
      return { updateAvailable: false, reason };
    }

    const newest = pickNewestRelease(releases, channel);

    if (newest && isStrictlyNewer(releaseVersion(newest), currentVersion)) {
      const newVer = releaseVersion(newest);
      let matchingAssetUrl = newest.html_url;
      let matchingAssetName: string | undefined;
      let isLinuxNative = false;

      const matched = findMatchingPlatformAsset(newest);
      if (matched) {
        matchingAssetUrl = matched.assetUrl;
        matchingAssetName = matched.assetName;
        isLinuxNative = matched.isLinuxNativePackage;
      }

        // Attempt to extract expected SHA-256 and SHA-512 hashes from release assets
        let expectedSha256: string | undefined;
        let expectedSha512: string | undefined;
        if (newest.assets && matchingAssetName) {
          const checksumAsset = newest.assets.find((a) => a.name === "SHA256SUMS.txt" || a.name.startsWith("checksums-"));
          if (checksumAsset) {
            try {
              const csRes = await fetch(checksumAsset.browser_download_url, { signal: AbortSignal.timeout(5000) });
              if (csRes.ok) {
                const csText = await csRes.text();
                expectedSha256 = parseChecksumForAsset(csText, matchingAssetName);
              }
            } catch {
              // checksum file fetch non-fatal
            }
          }

          // Extract exact SHA-512 entry for matchingAssetName from platform latest*.yml
          const ymlName =
            process.platform === "win32"
              ? "latest.yml"
              : process.platform === "darwin"
                ? "latest-mac.yml"
                : "latest-linux.yml";
          const ymlAsset = newest.assets.find((a) => a.name === ymlName);
          if (ymlAsset) {
            try {
              const ymlRes = await fetch(ymlAsset.browser_download_url, { signal: AbortSignal.timeout(5000) });
              if (ymlRes.ok) {
                const ymlText = await ymlRes.text();
                expectedSha512 = parseYmlSha512ForAsset(ymlText, matchingAssetName);
              }
            } catch {
              // yml fetch non-fatal
            }
          }
        }

        latestUpdateResult = {
          updateAvailable: true,
          version: newVer,
          channel: newest.prerelease ? "beta" : "stable",
          releaseDate: newest.published_at,
          notes: newest.body,
          releaseUrl: newest.html_url,
          assetUrl: matchingAssetUrl,
          assetName: matchingAssetName,
          sha256: expectedSha256,
          sha512: expectedSha512,
          isLinuxNativePackage: isLinuxNative,
        };

        currentDiagnostics.updateAvailable = true;
        currentDiagnostics.availableVersion = newVer;
        currentDiagnostics.expectedHash = expectedSha256;
        persistDiagnostics();

        broadcastToWindows("updater:status", {
          status: "available",
          version: newVer,
          notes: newest.body,
          releaseDate: newest.published_at,
          releaseUrl: newest.html_url,
          currentVersion: currentVersion,
        });

        if (!isPlaybackActive()) {
          try {
            showNotification({
              id: `update-available-${newVer}`,
              title: "⚡ Zenkai Desktop Update Available",
              body: `Version v${newVer} is now available. Click to review in settings.`,
            });
          } catch {
            // ignore
          }
        }

        return latestUpdateResult;
      }
  } catch (err) {
    const reason = err instanceof Error ? err.message : String(err);
    console.warn("[updater] direct GitHub check failed:", reason);
    currentDiagnostics.updateAvailable = false;
    currentDiagnostics.lastFailureReason = reason;
    persistDiagnostics();
    broadcastToWindows("updater:status", { status: "error", error: reason });
    return { updateAvailable: false, reason };
  }

  currentDiagnostics.updateAvailable = false;
  persistDiagnostics();
  broadcastToWindows("updater:status", { status: "not-available" });
  return { updateAvailable: false, reason: "Application is up to date" };
}

/**
 * Start downloading an update with streaming SHA-256 checksum verification (User-Approved action).
 */
export async function startUpdateDownload(): Promise<{ success: boolean; message?: string }> {
  if (isPlaybackActive()) {
    return {
      success: false,
      message: "Update download deferred: active media playback is in progress.",
    };
  }

  if (isDownloading) {
    return {
      success: false,
      message: "Update download already in progress.",
    };
  }

  isDownloading = true;
  try {
    // Reset staged flag on new download initiation
    isAutoUpdaterStaged = false;

    // 1. AppImage or Windows NSIS with electron-updater
    const currentSettings = readSettings(getSettingsPath());
    syncAutoUpdaterChannel(currentSettings.channel || "stable", app.getVersion());
    if (app.isPackaged && (process.platform === "win32" || process.env.APPIMAGE)) {
      if (!isAutoUpdaterReady) {
        try {
          const checkRes = await autoUpdater.checkForUpdates();
          const infoVer = checkRes?.updateInfo?.version;
          const matchesTarget =
            !latestUpdateResult?.version ||
            !infoVer ||
            compareSemver(infoVer, latestUpdateResult.version) === 0;
          if (checkRes && checkRes.updateInfo && matchesTarget) {
            isAutoUpdaterReady = true;
          }
        } catch (checkErr: any) {
          console.warn("[updater] autoUpdater.checkForUpdates before download failed:", checkErr?.message);
        }
      }
      if (isAutoUpdaterReady) {
        try {
          currentDiagnostics.downloadState = "downloading";
          broadcastToWindows("updater:status", { status: "downloading", progress: 0 });
          await autoUpdater.downloadUpdate();
          return { success: true };
        } catch (err: any) {
          console.warn("[updater] autoUpdater.downloadUpdate failed, attempting direct binary pull:", err?.message);
        }
      }
    }

    // 2. Direct binary pull from GitHub Releases to Downloads directory with cryptographic verification
    if (latestUpdateResult?.assetUrl && latestUpdateResult?.assetName) {
      try {
        currentDiagnostics.downloadState = "downloading";
        broadcastToWindows("updater:status", { status: "downloading", progress: 0 });
        const targetDir = app.getPath("downloads");
        const targetFile = join(targetDir, latestUpdateResult.assetName);
        const partPath = `${targetFile}.part`;

        const { computedHash, computedSha512 } = await downloadFileWithHash(latestUpdateResult.assetUrl, targetFile, (progress) => {
          broadcastToWindows("updater:status", { status: "downloading", progress });
        });

        // LIFECYCLE STAGE: VERIFYING
        currentDiagnostics.verificationState = "pending";
        currentDiagnostics.computedHash = computedHash;
        broadcastToWindows("updater:status", { status: "verifying", version: latestUpdateResult.version });

        // Fail closed if neither SHA-256 nor SHA-512 expected digest is present
        if (!latestUpdateResult.sha256 && !latestUpdateResult.sha512) {
          try {
            if (fs.existsSync(partPath)) fs.unlinkSync(partPath);
          } catch {}
          currentDiagnostics.verificationState = "failed";
          currentDiagnostics.downloadState = "failed";
          currentDiagnostics.lastFailureReason = "Refusing unverified update: no SHA-256 or SHA-512 checksum in release metadata";
          persistDiagnostics();
          broadcastToWindows("updater:status", {
            status: "error",
            error: "Missing cryptographic release checksum. Update aborted.",
          });
          return { success: false, message: "Missing cryptographic checksum" };
        }

        // Enforce cryptographic checksum match (SHA-256 or SHA-512)
        if (latestUpdateResult.sha256) {
          if (computedHash !== latestUpdateResult.sha256.toLowerCase()) {
            try {
              if (fs.existsSync(partPath)) fs.unlinkSync(partPath);
            } catch {}
            currentDiagnostics.verificationState = "failed";
            currentDiagnostics.downloadState = "failed";
            currentDiagnostics.lastFailureReason = `SHA-256 mismatch: expected ${latestUpdateResult.sha256}, got ${computedHash}`;
            persistDiagnostics();

            broadcastToWindows("updater:status", {
              status: "error",
              error: "Cryptographic SHA-256 integrity check failed. Update aborted.",
            });
            return { success: false, message: "Cryptographic checksum mismatch" };
          }
        } else if (latestUpdateResult.sha512) {
          if (computedSha512 !== latestUpdateResult.sha512) {
            try {
              if (fs.existsSync(partPath)) fs.unlinkSync(partPath);
            } catch {}
            currentDiagnostics.verificationState = "failed";
            currentDiagnostics.downloadState = "failed";
            currentDiagnostics.lastFailureReason = `SHA-512 mismatch: expected ${latestUpdateResult.sha512}, got ${computedSha512}`;
            persistDiagnostics();

            broadcastToWindows("updater:status", {
              status: "error",
              error: "Cryptographic SHA-512 integrity check failed. Update aborted.",
            });
            return { success: false, message: "Cryptographic checksum mismatch" };
          }
        }

        // Rename .part to final target file
        if (fs.existsSync(partPath)) {
          fs.renameSync(partPath, targetFile);
        }

        downloadedPackagePath = targetFile;
        currentDiagnostics.downloadState = "downloaded";
        currentDiagnostics.downloadedVersion = latestUpdateResult.version;
        currentDiagnostics.downloadedFile = targetFile;
        currentDiagnostics.verificationState = "verified";
        currentDiagnostics.installationState = "ready";
        persistDiagnostics();

        broadcastToWindows("updater:status", {
          status: "downloaded",
          version: latestUpdateResult.version,
        });

        if (!isPlaybackActive()) {
          try {
            showNotification({
              id: `update-downloaded-${latestUpdateResult.version}`,
              title: "⚡ Zenkai Desktop Downloaded & Verified",
              body: `Package ${latestUpdateResult.assetName} (cryptographically verified) is ready. Click to apply update.`,
            });
          } catch {
            // ignore
          }
        }

        return { success: true, message: `Package verified and saved to ${targetFile}` };
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        console.warn("[updater] direct download failed:", msg);
        currentDiagnostics.downloadState = "failed";
        currentDiagnostics.lastFailureReason = msg;
        persistDiagnostics();

        broadcastToWindows("updater:status", { status: "error", error: msg });
        return { success: false, message: msg };
      }
    }

    const msg = latestUpdateResult?.updateAvailable
      ? `Release v${latestUpdateResult.version} has no compatible downloadable installer for ${process.platform} (${process.arch}).`
      : "No compatible downloadable update asset found.";
    currentDiagnostics.downloadState = "failed";
    currentDiagnostics.lastFailureReason = msg;
    persistDiagnostics();
    broadcastToWindows("updater:status", {
      status: "error",
      version: latestUpdateResult?.version,
      error: msg,
    });
    return { success: false, message: msg };
  } finally {
    isDownloading = false;
  }
}

/**
 * Apply the downloaded update and restart the application (User-Approved action).
 */
export async function applyUpdateAndRestart(): Promise<void> {
  if (isPlaybackActive()) {
    console.warn("[updater] restart deferred because media playback is active");
    throw new Error("Cannot restart while media playback is in progress.");
  }

  if (isApplyingUpdate) {
    console.warn("[updater] update application already in progress");
    return;
  }

  isApplyingUpdate = true;
  try {
    currentDiagnostics.installationState = "in_progress";
    persistDiagnostics();

    // 1. If electron-updater has successfully downloaded and verified the package into its cache
    if (isAutoUpdaterStaged) {
      isAutoUpdaterStaged = false; // Reset immediately to prevent double execution
      try {
        autoUpdater.quitAndInstall();
        return;
      } catch (err) {
        console.warn("[updater] autoUpdater.quitAndInstall threw, checking direct downloaded file:", err);
      }
    }

    // 2. Direct binary package replacement / execution
    if (downloadedPackagePath && fs.existsSync(downloadedPackagePath)) {
      if (process.platform === "win32" && downloadedPackagePath.endsWith(".exe")) {
        shell.openPath(downloadedPackagePath);
        currentDiagnostics.lastSuccessfulUpdate = new Date().toISOString();
        persistDiagnostics();
        setTimeout(() => app.quit(), 500);
        return;
      }
      if (process.platform === "linux") {
        if (downloadedPackagePath.endsWith(".AppImage")) {
          try {
            fs.chmodSync(downloadedPackagePath, 0o755);
          } catch {}

          // In-place atomic AppImage swap if currently running from an AppImage
          if (process.env.APPIMAGE && fs.existsSync(process.env.APPIMAGE)) {
            const runningAppImage = process.env.APPIMAGE;
            const stagedNew = `${runningAppImage}.new`;
            const backupPath = `${runningAppImage}.old`;
            try {
              fs.copyFileSync(downloadedPackagePath, stagedNew);
              fs.chmodSync(stagedNew, 0o755);
              fs.copyFileSync(runningAppImage, backupPath);
              fs.renameSync(stagedNew, runningAppImage);
              fs.chmodSync(runningAppImage, 0o755);
              try { fs.unlinkSync(backupPath); } catch {}
              currentDiagnostics.lastSuccessfulUpdate = new Date().toISOString();
              persistDiagnostics();
              app.relaunch({ execPath: runningAppImage });
              setTimeout(() => app.quit(), 500);
              return;
            } catch (swapErr) {
              console.warn("[updater] In-place AppImage swap failed, restoring backup and launching downloaded binary:", swapErr);
              try { if (fs.existsSync(stagedNew)) fs.unlinkSync(stagedNew); } catch {}
              if (fs.existsSync(backupPath)) {
                try { fs.renameSync(backupPath, runningAppImage); } catch {}
              }
            }
          }

          shell.openPath(downloadedPackagePath);
          currentDiagnostics.lastSuccessfulUpdate = new Date().toISOString();
          persistDiagnostics();
          setTimeout(() => app.quit(), 500);
          return;
        }
        shell.showItemInFolder(downloadedPackagePath);
        return;
      }
      shell.showItemInFolder(downloadedPackagePath);
      return;
    }

    shell.openExternal("https://github.com/johan-droid/Zenkai-Desktop-/releases/latest");
  } finally {
    isApplyingUpdate = false;
  }
}

/**
 * Manual check for updates (callable from menu / tray).
 */
export async function checkForUpdatesManual(): Promise<void> {
  const result = await checkForUpdatesClient();
  if (result.updateAvailable && result.version) {
    if (!isPlaybackActive()) {
      showNotification({
        id: `manual-update-${result.version}`,
        title: "⚡ Zenkai Desktop Update Available",
        body: `Version v${result.version} is now available. Click to review in settings.`,
      });
    }
    const { response } = await dialog.showMessageBox({
      type: "info",
      title: "Update Available",
      message: `A new version of Zenkai Desktop (v${result.version}) is available!`,
      detail: `Channel: ${result.channel || "stable"}\n\nWould you like to download this update?`,
      buttons: ["Download Update", "Later"],
      defaultId: 0,
      cancelId: 1,
    });
    if (response === 0) {
      await startUpdateDownload();
    }
  } else {
    await dialog.showMessageBox({
      type: "info",
      title: "Up to Date",
      message: `Zenkai Desktop is up to date!`,
      detail: `You are currently running the latest version (v${app.getVersion()}).`,
      buttons: ["OK"],
    });
  }
}
