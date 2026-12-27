export type Settings = import("./settings.schema").Settings;

export type DownloadMediaType = "anime" | "movie" | "tv";

export type DownloadItem = {
  id: string;
  name: string;
  status: "queued" | "active" | "paused" | "done" | "error";
  bytes: number;
  total: number;
  anilistId?: number;
  episode?: number;
  audio?: "sub" | "dub";
  server?: string;
  segmentsTotal?: number;
  segmentsDone?: number;
  path?: string;
  title?: string;
  format?: string;
  thumbnail?: string;
  mediaType?: DownloadMediaType;
  season?: number;
  overview?: string;
  provider?: string;
  mediaId?: string;
  error?: string;
};

export type UpdateDiagnostics = {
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
  selfUpdateSupported?: boolean;
  installKind?: "portable" | "deb" | "appimage";
  selfUpdateReason?: string | null;
  manualUpgradeHint?: string | null;
};

export type WebPortalResult = { opened: boolean; url: string };

export type IpcContract = {
  "settings:get": () => Promise<Settings>;
  "settings:set": (patch: Partial<Settings>) => Promise<Settings>;
  "settings:pickDownloadDir": () => Promise<{ canceled: boolean; path?: string }>;
  "downloads:start": (p: {
    id: string;
    anilistId: number;
    episode: number;
    audio: "sub" | "dub";
    server: string;
    withSubtitles: boolean;
    name?: string;
    title?: string;
    format?: string;
    thumbnail?: string;
    mediaType?: DownloadMediaType;
    season?: number;
    overview?: string;
    provider?: string;
    mediaId?: string;
  }) => Promise<void>;
  "downloads:resolve": (p: {
    anilistId: number;
    episode: number;
    audio: "sub" | "dub";
    server: string;
  }) => Promise<{
    playable: boolean;
    streamUrl?: string;
    rawUrl?: string;
    subtitles?: import("./api-types").SubtitleTrack[];
    audioTracks?: import("./api-types").AudioTrack[];
    intro?: { start: number; end: number } | null;
    outro?: { start: number; end: number } | null;
    referer?: string;
    reason?: string;
  }>;
  "downloads:list": () => Promise<DownloadItem[]>;
  "downloads:remove": (id: string) => Promise<void>;
  "downloads:pause": (id: string) => Promise<void>;
  "downloads:resume": (id: string) => Promise<void>;
  "downloads:retry": (id: string) => Promise<void>;
  "downloads:storage": () => Promise<{ usedBytes: number; freeBytes: number }>;
  "rpc:set": (p: {
    title: string;
    details?: string;
    startedAt?: number;
  }) => Promise<void>;
  "rpc:clear": () => Promise<void>;
  "app:version": () => Promise<string>;
  "app:checkUpdate": () => Promise<{
    updateAvailable: boolean;
    version?: string;
    currentVersion?: string;
    channel?: string;
    releaseDate?: string;
    notes?: string;
    mandatory?: boolean;
    releaseUrl?: string;
    assetUrl?: string;
    reason?: string;
    selfUpdateSupported?: boolean;
    installKind?: "portable" | "deb" | "appimage";
    selfUpdateReason?: string | null;
    manualUpgradeHint?: string | null;
  }>;
  "app:startUpdateDownload": () => Promise<{ success: boolean; message?: string }>;
  "app:installUpdate": () => Promise<void>;
  "app:updateDiagnostics": () => Promise<UpdateDiagnostics>;
  "app:openFile": (path: string) => Promise<void>;
  "app:drainAuthCallbacks": () => Promise<{ callbacks: AuthCallbackPayload[] }>;
  /** Electron fire-and-forget send channel; see RustIpcContract for invoke response. */
  "window:loadWebPortal": () => void;
  "updater:check": () => Promise<{
    updateAvailable: boolean;
    version?: string;
    currentVersion?: string;
    channel?: string;
    releaseDate?: string;
    notes?: string;
    mandatory?: boolean;
    releaseUrl?: string;
    assetUrl?: string;
    reason?: string;
    sha256?: string;
    sha512?: string;
    selfUpdateSupported?: boolean;
    installKind?: "portable" | "deb" | "appimage";
    selfUpdateReason?: string | null;
    manualUpgradeHint?: string | null;
  }>;
  "updater:start-download": () => Promise<{ success: boolean; message?: string }>;
  "updater:install": () => Promise<void>;
  "updater:diagnostics": () => Promise<UpdateDiagnostics>;
  "gpu:getDiagnostics": () => Promise<import("./gpu-types").UnifiedGpuDiagnostics>;
};

export type AuthCallbackPayload = {
  /** Legacy implicit/token callback payload (kept for Electron compatibility). */
  token?: string;
  /** Preferred PKCE single-use authorization code callback. */
  code?: string;
  /** Optional CSRF state / nonce echoed back by the callback. */
  state?: string | null;
  /** OAuth provider error code (e.g. access_denied). */
  error?: string;
  /** Human-readable OAuth provider error description. */
  errorDescription?: string | null;
  /** Redirect URI bound to the active desktop attempt. */
  redirectUri?: string;
};

export type PendingOAuthInfo = {
  redirectUri: string;
  state: string;
  expiresInSecs: number;
};

export type RustIpcContract = Omit<IpcContract, "window:loadWebPortal"> & {
  "ipc:cancel": (p: { id: number }) => Promise<{ cancelled: boolean; id: number }>;
  /** Rust invoke variant returning launch confirmation or rejecting with BridgeIpcError. */
  "window:loadWebPortal": () => Promise<WebPortalResult>;
  "auth:beginOAuth": (p?: {
    redirectUri?: string;
    state?: string;
    timeoutSecs?: number;
  }) => Promise<PendingOAuthInfo>;
  "auth:openAuthorizeUrl": (p: { url: string }) => Promise<{ opened: boolean }>;
  "auth:cancelOAuth": () => Promise<{ cancelled: boolean }>;
  "auth:drainCallbacks": () => Promise<{ callbacks: AuthCallbackPayload[] }>;
  "auth:storageGet": (p: { key: string }) => Promise<{ available: boolean; value: string | null }>;
  "auth:storageSet": (p: { key: string; value: string }) => Promise<{ available: boolean; stored: boolean }>;
  "auth:storageRemove": (p: { key: string }) => Promise<{ available: boolean; removed: boolean }>;
};

export type BridgeErrorCode =
  | "INVALID_PARAMS"
  | "UNAUTHORIZED"
  | "SECURITY_VIOLATION"
  | "UNKNOWN_METHOD"
  | "CONFLICT"
  | "NOT_FOUND"
  | "TIMEOUT"
  | "CANCELLED"
  | "UNAVAILABLE"
  | "INTERNAL";

export interface BridgeIpcError extends Error {
  code: BridgeErrorCode;
  correlationId?: string;
  cancelled?: boolean;
}

export type IpcEvents = {
  "playback:pause": void;
  "notify:click": { id: string };
  "auth:callback": AuthCallbackPayload;
  "downloads:progress": {
    id: string;
    status: "queued" | "active" | "paused" | "done" | "error";
    bytes: number;
    total: number;
    segmentsDone: number;
    segmentsTotal: number;
    error?: string | null;
  };
  "updater:status": {
    status:
      | "idle"
      | "checking"
      | "available"
      | "not-available"
      | "downloading"
      | "verifying"
      | "downloaded"
      | "ready_to_install"
      | "restarting"
      | "error";
    version?: string;
    notes?: string;
    progress?: number;
    error?: string;
    releaseUrl?: string;
    releaseDate?: string;
    currentVersion?: string;
    selfUpdateSupported?: boolean;
    installKind?: "portable" | "deb" | "appimage";
    selfUpdateReason?: string | null;
    manualUpgradeHint?: string | null;
  };
};
