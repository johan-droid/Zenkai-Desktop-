import type { IpcContract, IpcEvents } from "../../shared/ipc-contract";
import type { NativePlayerState } from "./lib/nativePlayer";

declare global {
  interface Window {
    zenkai: {
      isDesktop: true;
      isRust?: boolean;
      platform: NodeJS.Platform;
      settings: {
        get: () => Promise<import("../../shared/settings.schema").Settings>;
        set: (patch: Partial<import("../../shared/settings.schema").Settings>) => Promise<import("../../shared/settings.schema").Settings>;
        pickDownloadDir: IpcContract["settings:pickDownloadDir"];
      };
      downloads: {
        start: IpcContract["downloads:start"];
        resolve: IpcContract["downloads:resolve"];
        list: IpcContract["downloads:list"];
        remove: IpcContract["downloads:remove"];
        pause: IpcContract["downloads:pause"];
        resume: IpcContract["downloads:resume"];
        retry: IpcContract["downloads:retry"];
        storage: IpcContract["downloads:storage"];
        onProgress?: (cb: (p: IpcEvents["downloads:progress"]) => void) => () => void;
      };
      rpc: {
        set: IpcContract["rpc:set"];
        clear: IpcContract["rpc:clear"];
      };
      app: {
        version: IpcContract["app:version"];
        checkUpdate: IpcContract["updater:check"];
        startUpdateDownload: IpcContract["updater:start-download"];
        installUpdate: IpcContract["updater:install"];
        diagnostics?: IpcContract["app:updateDiagnostics"];
        openFile?: (path: string) => Promise<void>;
        drainAuthCallbacks?: IpcContract["app:drainAuthCallbacks"];
        loadWebPortal?: IpcContract["window:loadWebPortal"];
        onStatus: (cb: (p: IpcEvents["updater:status"]) => void) => () => void;
        flags: { disableStartupUpdateCheck: boolean };
      };
      gpu: {
        getDiagnostics: IpcContract["gpu:getDiagnostics"];
      };
      /** Desktop OAuth & OS-keyring auth storage bridge — injected by the Rust desktop app. */
      auth?: {
        beginOAuth: (opts?: {
          redirectUri?: string;
          state?: string;
          timeoutSecs?: number;
        }) => Promise<import("../../shared/ipc-contract").PendingOAuthInfo>;
        openAuthorizeUrl: (url: string) => Promise<{ opened: boolean }>;
        cancelOAuth: () => Promise<{ cancelled: boolean }>;
        drainCallbacks: () => Promise<{ callbacks: IpcEvents["auth:callback"][] }>;
        storageGet: (key: string) => Promise<{ available: boolean; value: string | null }>;
        storageSet: (key: string, value: string) => Promise<{ available: boolean; stored: boolean }>;
        storageRemove: (key: string) => Promise<{ available: boolean; removed: boolean }>;
      };
      system?: {
        openExternal: (url: string) => Promise<void>;
      };
      /** Native libmpv player bridge — injected only by the Rust desktop app (zenkai-ui), never by Electron. */
      player?: {
        load: (
          url: string,
          referer?: string,
          opts?: { preservePosition?: boolean; startPosition?: number },
        ) => Promise<{ loaded: boolean; pendingSeek: number | null }>;
        play: () => Promise<void>;
        pause: () => Promise<void>;
        close: () => Promise<void>;
        seek: (position: number) => Promise<void>;
        setMuted: (muted: boolean) => Promise<void>;
        setVolume?: (volume: number) => Promise<{ volume: number }>;
        setFullscreen?: (fullscreen: boolean) => Promise<{ fullscreen: boolean }>;
        setSpeed: (speed: number) => Promise<void>;
        setUpscale: (enabled: boolean) => Promise<{ aiUpscale: boolean; gpuInitialized: boolean }>;
        renderFrame: (width: number, height: number) => Promise<{
          width: number;
          height: number;
          bytes: number;
          upscaled: boolean;
          gpuMs?: number;
        }>;
        addSubtitle: (url: string) => Promise<void>;
        selectTrack: (kind: string, pref?: string) => Promise<{ selected: string }>;
        state: () => Promise<NativePlayerState>;
        onState: (cb: (s: NativePlayerState) => void) => () => void;
      };
      onPlaybackPause: (cb: () => void) => () => void;
      onNotifyClick: (cb: (p: IpcEvents["notify:click"]) => void) => () => void;
      onAuthCallback: (cb: (p: IpcEvents["auth:callback"]) => void) => () => void;
    };
  }
}

