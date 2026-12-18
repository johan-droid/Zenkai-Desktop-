import { describe, expect, expectTypeOf, it, vi } from "vitest";
import {
  isUpdateNoticeVisible,
  shouldShowUpdateNotice,
  type UpdateStatus,
} from "../../src/renderer/src/lib/updateNotice";
import type { IpcContract, IpcEvents, UpdateDiagnostics } from "../../src/shared/ipc-contract";

describe("updater IPC contract & UpdatePrompt compatibility", () => {
  it("aligns self-update capability fields across updater:status, updater:check, app:checkUpdate, and UpdateDiagnostics", () => {
    type StatusPayload = IpcEvents["updater:status"];
    type UpdaterCheckResult = Awaited<ReturnType<IpcContract["updater:check"]>>;
    type AppCheckResult = Awaited<ReturnType<IpcContract["app:checkUpdate"]>>;

    expectTypeOf<StatusPayload["selfUpdateSupported"]>().toEqualTypeOf<boolean | undefined>();
    expectTypeOf<StatusPayload["installKind"]>().toEqualTypeOf<
      "portable" | "deb" | "appimage" | undefined
    >();
    expectTypeOf<StatusPayload["selfUpdateReason"]>().toEqualTypeOf<string | null | undefined>();
    expectTypeOf<StatusPayload["manualUpgradeHint"]>().toEqualTypeOf<string | null | undefined>();

    expectTypeOf<UpdaterCheckResult["selfUpdateReason"]>().toEqualTypeOf<string | null | undefined>();
    expectTypeOf<AppCheckResult["selfUpdateReason"]>().toEqualTypeOf<string | null | undefined>();
    expectTypeOf<UpdateDiagnostics["selfUpdateReason"]>().toEqualTypeOf<string | null | undefined>();
  });

  it("covers all lifecycle states including restarting without showing empty cards", () => {
    const lifecycle: Array<[UpdateStatus["status"], boolean]> = [
      ["idle", false],
      ["checking", false],
      ["available", true],
      ["not-available", false],
      ["downloading", true],
      ["verifying", false],
      ["downloaded", true],
      ["ready_to_install", false],
      ["restarting", false],
      ["error", true],
    ];

    for (const [status, expectedVisible] of lifecycle) {
      const payload: UpdateStatus = { status };
      expect(isUpdateNoticeVisible(payload)).toBe(expectedVisible);
      expect(shouldShowUpdateNotice(payload, null)).toBe(expectedVisible);
    }
  });

  it("handles selfUpdateSupported=false payloads with nullable selfUpdateReason and manualUpgradeHint", () => {
    const debPayload: UpdateStatus = {
      status: "available",
      version: "1.4.0",
      currentVersion: "1.3.0",
      selfUpdateSupported: false,
      installKind: "deb",
      selfUpdateReason: "System package (.deb) installations cannot self-update.",
      manualUpgradeHint: null,
    };

    const appImagePayload: UpdateStatus = {
      status: "available",
      version: "1.4.0",
      currentVersion: "1.3.0",
      selfUpdateSupported: false,
      installKind: "appimage",
      selfUpdateReason: null,
      manualUpgradeHint: "Download the latest AppImage from GitHub Releases.",
    };

    const portablePayload: UpdateStatus = {
      status: "available",
      version: "1.4.0",
      currentVersion: "1.3.0",
      selfUpdateSupported: true,
      installKind: "portable",
      selfUpdateReason: null,
      manualUpgradeHint: null,
    };

    expect(shouldShowUpdateNotice(debPayload, null)).toBe(true);
    expect(shouldShowUpdateNotice(appImagePayload, null)).toBe(true);
    expect(shouldShowUpdateNotice(portablePayload, null)).toBe(true);
    expect(shouldShowUpdateNotice(debPayload, "1.4.0")).toBe(false);
  });

  it("preload exposes expected bridge namespaces without dead auth stubs", async () => {
    vi.resetModules();
    const exposed = new Map<string, unknown>();
    const onHandlers = new Map<string, (...args: unknown[]) => void>();

    vi.doMock("electron", () => ({
      contextBridge: {
        exposeInMainWorld: (key: string, value: unknown) => {
          exposed.set(key, value);
        },
      },
      ipcRenderer: {
        invoke: vi.fn(),
        send: vi.fn(),
        on: vi.fn((ch: string, cb: (...args: unknown[]) => void) => {
          onHandlers.set(ch, cb);
        }),
        off: vi.fn(),
      },
    }));

    await import("../../src/preload/index");

    expect(exposed.get("isElectron")).toBe(true);
    const zenkai = exposed.get("zenkai") as Record<string, unknown>;
    expect(zenkai).toBeDefined();
    expect("login" in zenkai).toBe(false);
    expect("logout" in zenkai).toBe(false);
    expect("me" in zenkai).toBe(false);
    expect(typeof zenkai.onPlaybackPause).toBe("function");
    expect(typeof (zenkai.app as Record<string, unknown>).onStatus).toBe("function");
    expect(typeof (zenkai.app as Record<string, unknown>).diagnostics).toBe("function");

    vi.doUnmock("electron");
  });
});
