import { BrowserWindow, dialog, ipcMain } from "electron";
import path from "node:path";
import { z } from "zod";
import { SettingsSchema, type Settings } from "../../shared/settings.schema";
import { getSettings, updateSettings } from "../settings";

const BLOCKED_SYSTEM_DIRS = new Set([
  "/",
  "/bin",
  "/sbin",
  "/usr",
  "/etc",
  "/lib",
  "/lib64",
  "/boot",
  "/dev",
  "/proc",
  "/sys",
  "/root",
  "/system",
  "/library",
  "c:\\",
  "c:\\windows",
  "c:\\program files",
  "c:\\program files (x86)",
]);

function isSafeDownloadDir(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.includes("\0")) return false;
  if (trimmed === "/" || trimmed === "\\" || /^[a-zA-Z]:[\\/]?$/.test(trimmed)) return false;
  if (/^\\\\/.test(trimmed) || /^\/\//.test(trimmed)) return false;
  const resolved = path.resolve(trimmed);
  const normalized = resolved.replace(/[\\/]+$/, "").toLowerCase() || "/";
  if (/^[a-z]:$/.test(normalized)) return false;
  const posixLike = normalized.replace(/^[a-z]:/, "").replace(/\\/g, "/") || "/";
  for (const blocked of BLOCKED_SYSTEM_DIRS) {
    if (normalized === blocked || posixLike === blocked) return false;
    if (
      blocked !== "/" &&
      blocked !== "c:\\" &&
      (normalized.startsWith(`${blocked}/`) ||
        normalized.startsWith(`${blocked}\\`) ||
        posixLike.startsWith(`${blocked}/`))
    ) {
      return false;
    }
  }
  return true;
}

const NoInput = z.undefined();

// Patch schema: validate ONLY the keys the caller sent, key by key.
// (zod v4's SettingsSchema.partial() fills absent keys with defaults, which
// would silently reset untouched settings on every set — validated per key and
// passed through raw instead.)
const shape = SettingsSchema.shape as Record<string, z.ZodType>;
const SetInput = z
  .record(z.string(), z.unknown())
  .superRefine((record, ctx) => {
    for (const [key, value] of Object.entries(record)) {
      const field = shape[key];
      if (!field) {
        ctx.addIssue({
          code: "custom",
          message: `unknown settings key: ${key}`,
          path: [key],
        });
        continue;
      }
      const r = field.safeParse(value);
      if (!r.success) {
        ctx.addIssue({
          code: "custom",
          message: `${key}: ${r.error.issues[0]?.message ?? "invalid"}`,
          path: [key],
        });
      } else if (key === "downloadDir" && typeof value === "string" && !isSafeDownloadDir(value)) {
        ctx.addIssue({
          code: "custom",
          message: "downloadDir: unsafe or system directory rejected",
          path: [key],
        });
      }
    }
  });

function reject(channel: string, issues: unknown): never {
  console.error(`[ipc] invalid payload for ${channel}`, issues);
  throw new Error(`invalid payload for ${channel}`);
}

ipcMain.handle("settings:get", async (_e, raw: unknown) => {
  const parsed = NoInput.safeParse(raw);
  if (!parsed.success) reject("settings:get", parsed.error.issues);
  return getSettings();
});

ipcMain.handle("settings:set", async (_e, raw: unknown) => {
  const parsed = SetInput.safeParse(raw);
  if (!parsed.success) reject("settings:set", parsed.error.issues);
  // validated per key → merge only the sent keys
  return updateSettings(parsed.data as Partial<Settings>);
});

ipcMain.handle("settings:pickDownloadDir", async (_e, raw: unknown) => {
  const parsed = NoInput.safeParse(raw);
  if (!parsed.success) reject("settings:pickDownloadDir", parsed.error.issues);

  const opts: Electron.OpenDialogOptions = {
    title: "Select Download Folder",
    defaultPath: getSettings().downloadDir,
    properties: ["openDirectory", "createDirectory"],
  };
  const win =
    BrowserWindow.getFocusedWindow() ??
    BrowserWindow.getAllWindows().find((w) => !w.isDestroyed());
  const res = win
    ? await dialog.showOpenDialog(win, opts)
    : await dialog.showOpenDialog(opts);

  if (res.canceled || res.filePaths.length === 0) {
    return { canceled: true };
  }
  return { canceled: false, path: res.filePaths[0] };
});
