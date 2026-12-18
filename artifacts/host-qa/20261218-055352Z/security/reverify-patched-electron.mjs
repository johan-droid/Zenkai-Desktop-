import fs from "node:fs";
import crypto from "node:crypto";
import os from "node:os";
import path from "node:path";
import { _electron as electron } from "@playwright/test";

const repo = process.cwd();
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "hostqa-patched-electron-"));
for (const name of ["home", "config", "cache", "data", "state", "tmp"]) {
  fs.mkdirSync(path.join(profile, name), { recursive: true });
}
const env = {
  PATH: process.env.PATH ?? "/usr/bin:/bin",
  HOME: path.join(profile, "home"),
  XDG_CONFIG_HOME: path.join(profile, "config"),
  XDG_CACHE_HOME: path.join(profile, "cache"),
  XDG_DATA_HOME: path.join(profile, "data"),
  XDG_STATE_HOME: path.join(profile, "state"),
  TMPDIR: path.join(profile, "tmp"),
  DISPLAY: process.env.DISPLAY ?? ":1",
  XDG_SESSION_TYPE: "x11",
  ZENKAI_DISABLE_STARTUP_UPDATE_CHECK: "1",
};
if (process.env.DBUS_SESSION_BUS_ADDRESS) {
  env.DBUS_SESSION_BUS_ADDRESS = process.env.DBUS_SESSION_BUS_ADDRESS;
}

const result = {
  started_utc: new Date().toISOString(),
  candidate_main_sha256: null,
  isolated_profile: profile,
  gpu_diagnostics: null,
  renderer_webgpu: null,
  ipc_untrusted_frame: null,
  application_load_errors: [],
};
const mainPath = path.join(repo, "out/main/index.js");
const preloadPath = path.join(repo, "out/preload/index.js");
result.candidate_main_sha256 = crypto.createHash("sha256").update(fs.readFileSync(mainPath)).digest("hex");
const app = await electron.launch({
  args: [mainPath, `--user-data-dir=${path.join(profile, "user-data")}`, "--ozone-platform=x11"],
  env,
});
try {
  const page = await app.firstWindow();
  page.on("pageerror", (error) => result.application_load_errors.push(error.message));
  await page.waitForLoadState("domcontentloaded", { timeout: 30000 });
  await page.waitForSelector("#root", { timeout: 30000 });

  result.gpu_diagnostics = await page.evaluate(async () => {
    const diagnostics = await window.zenkai?.gpu?.getDiagnostics?.();
    return diagnostics
      ? { platform: diagnostics.platform, webGpuStatus: diagnostics.webGpuStatus }
      : null;
  });

  result.renderer_webgpu = await page.evaluate(async () => {
    if (!navigator.gpu) return { available: false, reason: "navigator.gpu missing" };
    try {
      const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
      if (!adapter) return { available: false, reason: "requestAdapter returned null" };
      const info = adapter.info ?? {};
      const device = await adapter.requestDevice();
      const module = device.createShaderModule({ code: "@compute @workgroup_size(1) fn main() {}" });
      const pipeline = await device.createComputePipelineAsync({ layout: "auto", compute: { module, entryPoint: "main" } });
      const encoder = device.createCommandEncoder();
      const pass = encoder.beginComputePass();
      pass.setPipeline(pipeline);
      pass.dispatchWorkgroups(1);
      pass.end();
      device.queue.submit([encoder.finish()]);
      await device.queue.onSubmittedWorkDone();
      const out = {
        available: true,
        vendor: info.vendor ?? "",
        architecture: info.architecture ?? "",
        device: info.device ?? "",
        description: info.description ?? "",
        fallback: adapter.isFallbackAdapter ?? false,
        computeSubmitted: true,
      };
      device.destroy();
      return out;
    } catch (error) {
      return { available: false, reason: String(error?.message ?? error).slice(0, 200) };
    }
  });

  // Create an isolated, hidden untrusted data: window with the app preload. It
  // must not gain privileged IPC access even if a preload-bearing frame exists.
  const [untrusted] = await Promise.all([
    app.waitForEvent("window", { timeout: 10000 }),
    app.evaluate(async ({ BrowserWindow }, preload) => {
      const child = new BrowserWindow({
        show: false,
        webPreferences: { preload, contextIsolation: true, nodeIntegration: false, sandbox: true },
      });
      void child.loadURL("data:text/html,<title>untrusted-probe</title><body>probe</body>").catch(() => {});
      return true;
    }, preloadPath),
  ]);
  if (untrusted) {
    result.ipc_untrusted_frame = await untrusted.evaluate(async () => {
      let isDesktop = false;
      let rejected = false;
      let error = "";
      try {
        isDesktop = window.zenkai?.isDesktop === true;
        await window.zenkai?.app?.version?.();
      } catch (e) {
        rejected = true;
        error = String(e?.message ?? e).slice(0, 160);
      }
      return { isDesktop, rejected, error };
    });
  } else {
    result.ipc_untrusted_frame = { probe: "child-window-not-observed" };
  }
} finally {
  await app.close();
  result.finished_utc = new Date().toISOString();
  fs.writeFileSync(path.join(profile, "result.json"), `${JSON.stringify(result, null, 2)}\n`);
  fs.writeFileSync(
    path.join(repo, "artifacts/host-qa/20261218-055352Z/security/patched-electron-runtime.json"),
    `${JSON.stringify(result, null, 2)}\n`,
  );
  process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
}
