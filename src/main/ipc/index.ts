import { ipcMain, type IpcMainEvent, type IpcMainInvokeEvent } from "electron";
import { log } from "../logger";
import { isAllowedOrigin } from "../security";

export function assertTrustedSender(event: IpcMainInvokeEvent | IpcMainEvent, channel: string): void {
  const senderUrl = event?.senderFrame?.url;
  if (!senderUrl || !isAllowedOrigin(senderUrl)) {
    log.security.warn(
      `Rejected IPC [${channel}] from untrusted sender frame: ${senderUrl ?? "<missing>"}`,
    );
    throw new Error(`Unauthorized IPC sender for ${channel}`);
  }
}

/** Install guards before loading modules that register IPC handlers. */
export async function registerIpc(): Promise<void> {
  const originalHandle = ipcMain.handle.bind(ipcMain);
  (ipcMain as unknown as { handle: typeof originalHandle }).handle = (
    channel: string,
    listener: (event: IpcMainInvokeEvent, ...args: unknown[]) => unknown,
  ) => originalHandle(channel, async (event, ...args) => {
    assertTrustedSender(event, channel);
    const start = Date.now();
    log.ipc.debug(`-> [${channel}]`, args.length > 0 ? args[0] : "");
    try {
      const result = await listener(event, ...args);
      log.ipc.debug(`<- [${channel}] OK (${Date.now() - start}ms)`);
      return result;
    } catch (err) {
      log.ipc.error(
        `<- [${channel}] FAILED (${Date.now() - start}ms):`,
        (err as Error)?.message || err,
      );
      throw err;
    }
  });

  const originalOn = ipcMain.on.bind(ipcMain);
  (ipcMain as unknown as { on: typeof originalOn }).on = (channel, listener) =>
    originalOn(channel, (event, ...args) => {
      assertTrustedSender(event, channel);
      listener(event, ...args);
    });

  // Dynamic imports ensure the wrappers above are installed before side-effect
  // registration in any handler module. Keep registration order stable.
  await import("./app.ipc");
  await import("./downloads.ipc");
  await import("./rpc.ipc");
  await import("./settings.ipc");
  await import("./updater.ipc");
  await import("./playback.ipc");
  await import("./open-file.ipc");
  await import("./gpu.ipc");
  const { registerWindowIpc } = await import("./window.ipc");
  registerWindowIpc();
}
