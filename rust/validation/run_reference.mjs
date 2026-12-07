#!/usr/bin/env node
/**
 * Reference runner: executes the ORIGINAL anime4k-webgpu presets (node_modules
 * UMD bundle) on Chrome's WebGPU and dumps raw RGBA output.
 *
 * Usage: node run_reference.mjs <manifest.json> <input.rgba ...>
 *   (invoked as: node run_reference.mjs inputs/manifest.json --format rgba8|rgba16f --out-dir reference/<format>)
 *
 * Input texture format:
 *   rgba8   — byte-identical to the Rust side's upload format (format-faithful)
 *   rgba16f — matches the Electron production path in upscale.ts (production-faithful)
 *
 * Requires: google-chrome, WebGPU (Vulkan/RADV on this host).
 */
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "..", "..");
const PORT = 9444;
const PROFILE = "/tmp/opencode/chrome-val-profile";

function parseArgs(argv) {
  const args = { format: "rgba8", outDir: null, manifest: null };
  for (let i = 2; i < argv.length; i++) {
    if (argv[i] === "--format") args.format = argv[++i];
    else if (argv[i] === "--out-dir") args.outDir = argv[++i];
    else if (!args.manifest) args.manifest = argv[i];
  }
  if (!args.manifest || !args.outDir) {
    console.error(
      "usage: node run_reference.mjs <manifest.json> --format rgba8|rgba16f --out-dir <dir>",
    );
    process.exit(2);
  }
  if (args.format !== "rgba8" && args.format !== "rgba16f") {
    console.error("--format must be rgba8 or rgba16f");
    process.exit(2);
  }
  return args;
}

async function launchChrome() {
  const chrome = spawn(
    "google-chrome",
    [
      "--headless=new",
      "--remote-debugging-port=" + PORT,
      "--user-data-dir=" + PROFILE,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-dev-shm-usage",
      "--enable-unsafe-webgpu",
      "--enable-features=Vulkan",
      "--use-webgpu-adapter=vulkan",
      "--window-size=800,600",
      "about:blank",
    ],
    { stdio: ["ignore", "pipe", "pipe"] },
  );
  let stderr = "";
  chrome.stderr.on("data", (d) => {
    stderr += d;
  });

  for (let i = 0; i < 60; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${PORT}/json/version`);
      if (r.ok) return { chrome, wsUrl: (await r.json()).webSocketDebuggerUrl };
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  chrome.kill("SIGKILL");
  throw new Error(
    "Chrome did not expose the DevTools endpoint.\n" + stderr.slice(-2000),
  );
}

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.pending = new Map();
    this.sessionId = null;
    ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message));
        else resolve(msg.result);
      }
    });
  }
  static async connect(url) {
    const ws = new WebSocket(url);
    await new Promise((res, rej) => {
      ws.addEventListener("open", res, { once: true });
      ws.addEventListener("error", () => rej(new Error("ws connect failed")), {
        once: true,
      });
    });
    return new Cdp(ws);
  }
  send(method, params = {}, sessionId) {
    const id = ++this.id;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    this.ws.send(JSON.stringify(payload));
    return new Promise((resolve, reject) =>
      this.pending.set(id, { resolve, reject }),
    );
  }
  close() {
    this.ws.close();
  }
}

async function main() {
  const args = parseArgs(process.argv);
  const manifest = JSON.parse(readFileSync(args.manifest, "utf8"));
  mkdirSync(args.outDir, { recursive: true });

  const { chrome, wsUrl } = await launchChrome();
  const cdp = await Cdp.connect(wsUrl);
  try {
    const { targetId } = await cdp.send("Target.createTarget", {
      url: pathToFileURL(join(HERE, "reference.html")).href,
    });
    const { sessionId } = await cdp.send("Target.attachToTarget", {
      targetId,
      flatten: true,
    });
    await cdp.send("Runtime.enable", {}, sessionId);

    // Wait for the UMD bundle to load.
    for (let i = 0; i < 40; i++) {
      const r = await cdp.send(
        "Runtime.evaluate",
        {
          expression: "typeof window.runPreset === 'function'",
          returnByValue: true,
        },
        sessionId,
      );
      if (r.result.value === true) break;
      await new Promise((r) => setTimeout(r, 250));
    }

    const results = [];
    for (const input of manifest.inputs) {
      const inPath = join(HERE, "inputs", `${input.name}.rgba`);
      const b64 = readFileSync(inPath).toString("base64");
      for (const preset of [
        "fast",
        "denoise",
        "modeA",
        "modeB",
        "modeC",
        "modeAA",
      ]) {
        const expr = `window.runPreset(${JSON.stringify(preset)}, ${input.width}, ${input.height}, ${JSON.stringify(b64)}, ${JSON.stringify(args.format)})`;
        const t0 = Date.now();
        const resp = await cdp.send(
          "Runtime.evaluate",
          {
            expression: expr,
            awaitPromise: true,
            returnByValue: true,
          },
          sessionId,
        );
        if (resp.exceptionDetails) {
          throw new Error(
            `Chrome run failed (${input.name}/${preset}): ` +
              (resp.exceptionDetails.exception?.description ??
                resp.exceptionDetails.text),
          );
        }
        const { ok, error, outWidth, outHeight, outB64, gpuMs } =
          resp.result.value;
        if (!ok)
          throw new Error(
            `Chrome run failed (${input.name}/${preset}): ${error}`,
          );
        const outPath = join(args.outDir, `${input.name}__${preset}.rgba`);
        writeFileSync(outPath, Buffer.from(outB64, "base64"));
        results.push({
          input: input.name,
          preset,
          outWidth,
          outHeight,
          gpuMs: Math.round(gpuMs * 100) / 100,
          wallMs: Date.now() - t0,
          file: outPath,
        });
        console.log(
          `  ${input.name} / ${preset} -> ${outWidth}x${outHeight} (${Date.now() - t0}ms)`,
        );
      }
    }
    writeFileSync(
      join(args.outDir, "reference-results.json"),
      JSON.stringify(results, null, 2),
    );
    console.log(`reference(${args.format}): ${results.length} runs OK`);
  } finally {
    cdp.close();
    chrome.kill("SIGTERM");
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
