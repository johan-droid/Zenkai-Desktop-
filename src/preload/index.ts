import { contextBridge, ipcRenderer } from "electron";
import type { IpcContract, IpcEvents } from "../shared/ipc-contract";

const call =
  <K extends keyof IpcContract>(ch: K) =>
  (...a: Parameters<IpcContract[K]>) =>
    ipcRenderer.invoke(ch, ...a) as ReturnType<IpcContract[K]>;

const on = <K extends keyof IpcEvents>(
  ch: K,
  cb: (p: IpcEvents[K]) => void,
) => {
  const h = (_: unknown, p: IpcEvents[K]) => cb(p);
  ipcRenderer.on(ch, h);
  return () => ipcRenderer.off(ch, h);
};

try {
  sessionStorage.setItem("zenkai_shield_token", "desktop-session-token");
  sessionStorage.setItem("zenkai_shield_exp", String(Date.now() + 315360000000));
} catch {}

contextBridge.exposeInMainWorld("isElectron", true);
contextBridge.exposeInMainWorld("zenkai", {
  isDesktop: true as const,
  platform: process.platform,
  settings: {
    get: call("settings:get"),
    set: call("settings:set"),
    pickDownloadDir: call("settings:pickDownloadDir"),
  },
  downloads: {
    start: call("downloads:start"),
    resolve: call("downloads:resolve"),
    list: call("downloads:list"),
    remove: call("downloads:remove"),
    pause: call("downloads:pause"),
    resume: call("downloads:resume"),
    retry: call("downloads:retry"),
    storage: call("downloads:storage"),
  },
  rpc: { set: call("rpc:set"), clear: call("rpc:clear") },
  app: {
    version: call("app:version"),
    checkUpdate: call("app:checkUpdate"),
    startUpdateDownload: call("app:startUpdateDownload"),
    installUpdate: call("app:installUpdate"),
    diagnostics: call("app:updateDiagnostics"),
    openFile: call("app:openFile"),
    drainAuthCallbacks: call("app:drainAuthCallbacks"),
    loadWebPortal: () => ipcRenderer.send("window:loadWebPortal"),
    onStatus: (cb: (p: IpcEvents["updater:status"]) => void) =>
      on("updater:status", cb),
    // E2E determinism: allows tests to suppress the renderer's startup update check.
    // Sandboxed preloads expose only a subset of `process` — guard the env read.
    flags: (() => {
      try {
        return { disableStartupUpdateCheck: process.env.ZENKAI_DISABLE_STARTUP_UPDATE_CHECK === "1" };
      } catch {
        return { disableStartupUpdateCheck: false };
      }
    })(),
  },
  gpu: {
    getDiagnostics: call("gpu:getDiagnostics"),
  },
  onPlaybackPause: (cb: () => void) => on("playback:pause", () => cb()),
  onNotifyClick: (cb: (p: IpcEvents["notify:click"]) => void) =>
    on("notify:click", cb),
  onAuthCallback: (cb: (p: IpcEvents["auth:callback"]) => void) =>
    on("auth:callback", cb),
});

// Auto-pause and banner cleanup when viewing the remote web portal
if (typeof window !== "undefined") {
  window.addEventListener("DOMContentLoaded", () => {
    const mobileBanner = document.getElementById("mobileAppBanner");
    if (mobileBanner) {
      mobileBanner.style.display = "none";
    }

    ipcRenderer.on("playback:pause", () => {
      const v = (document.getElementById("zenkaiVideo") ||
        document.querySelector("video.zp-v") ||
        document.querySelector("video")) as HTMLVideoElement | null;
      if (v && !v.paused) v.pause();
    });

    // Capture media play/pause/ended globally to inform main process of playback state
    const notifyPlayback = (isPlaying: boolean) => {
      try {
        ipcRenderer.send("playback:state", { isPlaying });
      } catch {
        // ignore if ipc is tearing down
      }
    };

    document.addEventListener(
      "play",
      (e) => {
        if (e.target instanceof HTMLMediaElement) notifyPlayback(true);
      },
      true,
    );

    document.addEventListener(
      "pause",
      (e) => {
        if (e.target instanceof HTMLMediaElement) notifyPlayback(false);
      },
      true,
    );

    document.addEventListener(
      "ended",
      (e) => {
        if (e.target instanceof HTMLMediaElement) notifyPlayback(false);
      },
      true,
    );
  });
}
