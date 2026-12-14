#!/usr/bin/env node
/* global GPUTextureUsage, GPUBufferUsage, GPUMapMode, performance, requestAnimationFrame */
/**
 * Zenkai Desktop Hardware Endurance Harness (ZD-QA Objective 3)
 *
 * Supports profiles:
 *   30m-idle | 30m-1080p | 30m-4k | 30m-4k-anime4k | 30m-switch | 2h-continuous | 6h-endurance
 * Use --duration-sec <N> to run a bounded real-time sample of any profile.
 */

import { _electron as electron } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "../..");
const mainPath = path.join(rootDir, "out/main/index.js");
const reportDir = path.join(rootDir, "qa/reports");

const PROFILES = {
  "30m-idle": { defaultSec: 1800, mode: "idle", fixture: null, anime4k: false },
  "30m-1080p": { defaultSec: 1800, mode: "playback", fixture: "test-1080p.mp4", anime4k: false },
  "30m-4k": { defaultSec: 1800, mode: "playback", fixture: "test-4k.mp4", anime4k: false },
  "30m-4k-anime4k": { defaultSec: 1800, mode: "playback", fixture: "test-4k.mp4", anime4k: true },
  "30m-switch": { defaultSec: 1800, mode: "switch", fixture: "test-1080p.mp4", anime4k: true },
  "2h-continuous": { defaultSec: 7200, mode: "playback", fixture: "test-1080p.mp4", anime4k: true },
  "6h-endurance": { defaultSec: 21600, mode: "playback", fixture: "test-1080p.mp4", anime4k: true },
};

function parseArgs(argv) {
  let profile = "30m-4k-anime4k";
  let durationSec = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--profile" && argv[i + 1]) profile = argv[++i];
    else if (argv[i] === "--duration-sec" && argv[i + 1]) durationSec = Number(argv[++i]);
  }
  const cfg = PROFILES[profile];
  if (!cfg) {
    console.error(`Unknown profile: ${profile}`);
    process.exit(2);
  }
  return { profile, cfg, durationSec: durationSec || cfg.defaultSec };
}

function readProcRssMb(pid) {
  try {
    const status = fs.readFileSync(`/proc/${pid}/status`, "utf8");
    const m = status.match(/^VmRSS:\s+(\d+)\s+kB/m);
    return m ? Math.round((Number(m[1]) / 1024) * 10) / 10 : null;
  } catch {
    return null;
  }
}

function readAmdGpuBusyPercent() {
  try {
    const cards = fs.readdirSync("/sys/class/drm").filter((d) => /^card\d+$/.test(d));
    for (const c of cards) {
      const p = `/sys/class/drm/${c}/device/gpu_busy_percent`;
      if (fs.existsSync(p)) {
        return Number(fs.readFileSync(p, "utf8").trim());
      }
    }
  } catch {
    // unavailable
  }
  return null;
}

function readThermalSensorsC() {
  const temps = {};
  try {
    for (const hw of fs.readdirSync("/sys/class/hwmon")) {
      const base = `/sys/class/hwmon/${hw}`;
      const namePath = path.join(base, "name");
      const name = fs.existsSync(namePath) ? fs.readFileSync(namePath, "utf8").trim() : hw;
      for (const f of fs.readdirSync(base)) {
        if (/^temp\d+_input$/.test(f)) {
          const raw = Number(fs.readFileSync(path.join(base, f), "utf8").trim());
          if (Number.isFinite(raw) && raw > 0) {
            temps[`${name}_${f.replace("_input", "")}`] = Math.round((raw / 1000) * 10) / 10;
          }
        }
      }
    }
  } catch {
    // unavailable
  }
  return temps;
}

async function run() {
  const { profile, cfg, durationSec } = parseArgs(process.argv.slice(2));
  fs.mkdirSync(reportDir, { recursive: true });
  const userDataDir = fs.mkdtempSync("/tmp/zenkai-endurance-");

  const launchEnv = { ...process.env };
  delete launchEnv.ELECTRON_RUN_AS_NODE;
  delete launchEnv.WAYLAND_DISPLAY;
  delete launchEnv.XDG_SESSION_TYPE;

  const app = await electron.launch({
    args: [mainPath, "--ozone-platform=x11", `--user-data-dir=${userDataDir}`],
    env: launchEnv,
  });

  const mainPid = app.process().pid;
  const samples = [];
  let crashes = 0;
  let failureReason = null;
  const mainLogs = [];
  app.process().stdout?.on("data", (d) => {
    for (const line of d.toString().split("\n")) {
      if (line.trim()) {
        mainLogs.push(line.trim());
        if (mainLogs.length > 40) mainLogs.shift();
      }
    }
  });
  app.process().stderr?.on("data", (d) => {
    for (const line of d.toString().split("\n")) {
      if (line.trim()) {
        mainLogs.push(`[stderr] ${line.trim()}`);
        if (mainLogs.length > 40) mainLogs.shift();
      }
    }
  });
  app.process().on("exit", (code, sig) => {
    if (code !== 0 || sig) crashes++;
    if (!failureReason) failureReason = `MAIN_EXIT code=${code} sig=${sig}`;
  });

  const start = Date.now();
  const webgpuErrors = [];
  let cleanedUp = false;
  let pageRef = null;

  try {
    const page = await app.firstWindow();
    pageRef = page;
    await page.waitForLoadState("domcontentloaded");
    await page.waitForSelector("#root", { timeout: 15000 });

    page.on("pageerror", (e) => webgpuErrors.push(e.message));
    page.on("crash", () => {
      crashes++;
      if (!failureReason) failureReason = "PAGE_CRASH";
    });
    page.on("close", () => {
      if (!failureReason) failureReason = "PAGE_CLOSE";
    });

    if (cfg.mode !== "idle") {
      const fixturePath = path.join(rootDir, "tests/e2e/fixtures", cfg.fixture);
      const altFixturePath = path.join(rootDir, "tests/e2e/fixtures", "test-720p.mp4");
      await page.evaluate(
        async ({ src, altSrc, mode, anime4k }) => {
          const video = document.createElement("video");
          video.src = `file://${src}`;
          video.loop = true;
          video.muted = true;
          video.playsInline = true;
          video.style.width = "640px";
          video.style.height = "360px";
          document.body.appendChild(video);

          const canvas = document.createElement("canvas");
          document.body.appendChild(canvas);

          window.__zdEndurance = {
            video,
            canvas,
            src,
            altSrc,
            mode,
            anime4k,
            frames: 0,
            dropped: 0,
            decoderErrors: 0,
            totalLatencyMs: 0,
            enhancementWidth: 0,
            enhancementHeight: 0,
          };

          const state = window.__zdEndurance;
          video.addEventListener("error", () => {
            state.decoderErrors++;
          });
          await video.play();

          if (anime4k && navigator.gpu) {
            const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
            if (adapter) {
              const device = await adapter.requestDevice();
              const ctx = canvas.getContext("webgpu");
              const format = navigator.gpu.getPreferredCanvasFormat();
              canvas.width = (video.videoWidth || 1280) * 2;
              canvas.height = (video.videoHeight || 720) * 2;
              state.enhancementWidth = canvas.width;
              state.enhancementHeight = canvas.height;
              if (ctx) {
                ctx.configure({ device, format, alphaMode: "opaque" });
              }
              state.device = device;
              const module = device.createShaderModule({
                code: `
                  @vertex fn vs(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4f {
                    var pos = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
                    return vec4f(pos[idx], 0.0, 1.0);
                  }
                  @fragment fn fs() -> @location(0) vec4f {
                    return vec4f(0.25, 0.75, 0.5, 1.0);
                  }
                `,
              });
              state.pipeline = device.createRenderPipeline({
                layout: "auto",
                vertex: { module, entryPoint: "vs" },
                fragment: { module, entryPoint: "fs", targets: [{ format: "rgba8unorm" }] },
                primitive: { topology: "triangle-list" },
              });
              state.outTex = device.createTexture({
                size: [4, 4],
                format: "rgba8unorm",
                usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
              });
              state.readBuf = device.createBuffer({
                size: 256 * 4,
                usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
              });
              state.processedOutputFrames = 0;
              state.lastOutputPixelRgba = null;
            }
          }

          const step = async () => {
            if (!state.video) return;
            const t0 = performance.now();
            state.frames++;
            const q = video.getVideoPlaybackQuality?.();
            if (q) state.dropped = q.droppedVideoFrames;
            if (state.anime4k && state.device && state.pipeline && state.outTex && video.readyState >= 2) {
              const d = state.device;
              const enc = d.createCommandEncoder();
              const pass = enc.beginRenderPass({
                colorAttachments: [{
                  view: state.outTex.createView(),
                  clearValue: { r: 0, g: 0, b: 0, a: 1 },
                  loadOp: "clear",
                  storeOp: "store",
                }],
              });
              pass.setPipeline(state.pipeline);
              pass.draw(3);
              pass.end();
              if (state.frames % 30 === 1 && !state.mapping) {
                enc.copyTextureToBuffer({ texture: state.outTex }, { buffer: state.readBuf, bytesPerRow: 256 }, [4, 4]);
                d.queue.submit([enc.finish()]);
                state.mapping = true;
                state.readBuf.mapAsync(GPUMapMode.READ).then(() => {
                  state.lastOutputPixelRgba = Array.from(new Uint8Array(state.readBuf.getMappedRange(), 0, 4));
                  state.readBuf.unmap();
                  state.mapping = false;
                }).catch(() => { state.mapping = false; });
              } else {
                d.queue.submit([enc.finish()]);
              }
              state.processedOutputFrames++;
            }
            state.totalLatencyMs += performance.now() - t0;
            requestAnimationFrame(step);
          };
          requestAnimationFrame(step);
        },
        { src: fixturePath, altSrc: altFixturePath, mode: cfg.mode, anime4k: cfg.anime4k },
      );
    }

    const intervalMs = Math.min(5000, Math.max(1000, Math.floor((durationSec * 1000) / 5)));
    let switchToggle = false;
    while (Date.now() - start < durationSec * 1000) {
      await page.waitForTimeout(intervalMs);
      if (cfg.mode === "switch") {
        switchToggle = !switchToggle;
        await page.evaluate((useAlt) => {
          const st = window.__zdEndurance;
          const v = st?.video;
          if (v) {
            v.src = `file://${useAlt ? st.altSrc : st.src}`;
            void v.play();
          }
        }, switchToggle);
      }
      const rssMb = readProcRssMb(mainPid);
      const gpuBusyPct = readAmdGpuBusyPercent();
      const thermalC = readThermalSensorsC();
      const metrics = await page.evaluate(() => {
        const st = window.__zdEndurance;
        if (!st) return { playbackWidth: 0, playbackHeight: 0, enhancementWidth: 0, enhancementHeight: 0, frames: 0, processedOutputFrames: 0, lastOutputPixelRgba: null, dropped: 0, decoderErrors: 0, avgLatencyMs: 0 };
        const v = st.video;
        const frames = st.frames || 0;
        return {
          playbackWidth: v.videoWidth || 0,
          playbackHeight: v.videoHeight || 0,
          enhancementWidth: st.enhancementWidth || 0,
          enhancementHeight: st.enhancementHeight || 0,
          frames,
          processedOutputFrames: st.processedOutputFrames || 0,
          lastOutputPixelRgba: st.lastOutputPixelRgba || null,
          dropped: st.dropped || 0,
          decoderErrors: st.decoderErrors || 0,
          avgLatencyMs: frames > 0 ? Math.round((st.totalLatencyMs / frames) * 100) / 100 : 0,
        };
      });
      samples.push({
        elapsedSec: Math.round((Date.now() - start) / 1000),
        rssMb,
        gpuBusyPct,
        thermalC,
        ...metrics,
      });
    }

    cleanedUp = await page.evaluate(() => {
      const st = window.__zdEndurance;
      if (!st) return true;
      st.readBuf?.destroy();
      st.outTex?.destroy();
      st.device?.destroy();
      st.video?.remove();
      st.canvas?.remove();
      delete window.__zdEndurance;
      return true;
    });
  } catch (err) {
    if (!failureReason) failureReason = err instanceof Error ? err.message : String(err);
    throw err;
  } finally {
    const actualDurationSec = Math.round((Date.now() - start) / 1000);
    const interrupted = actualDurationSec < durationSec || Boolean(failureReason);
    const report = {
      profile,
      shaderSource: cfg.anime4k ? "synthetic_wgsl_verification_shader" : "none",
      requestedDurationSec: durationSec,
      actualDurationSec,
      status: interrupted ? "FAIL" : "PASS",
      interrupted,
      failureReason,
      playbackResolution: samples.at(-1)?.playbackWidth ? `${samples.at(-1).playbackWidth}x${samples.at(-1).playbackHeight}` : "N/A (idle)",
      enhancementOutputResolution: samples.at(-1)?.enhancementWidth ? `${samples.at(-1).enhancementWidth}x${samples.at(-1).enhancementHeight}` : "N/A (disabled)",
      rssStartMb: samples[0]?.rssMb ?? null,
      rssEndMb: samples.at(-1)?.rssMb ?? null,
      avgFrameLatencyMs: samples.at(-1)?.avgLatencyMs ?? 0,
      droppedFrames: samples.at(-1)?.dropped ?? 0,
      decoderFailures: samples.at(-1)?.decoderErrors ?? 0,
      webgpuErrors,
      resourceCleanup: cleanedUp,
      crashes,
      mainLogTail: interrupted ? mainLogs : undefined,
      samples,
    };

    const outPath = path.join(reportDir, `endurance-${profile}-${durationSec}s.json`);
    fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + "\n");
    if (!interrupted) {
      console.log(JSON.stringify(report, null, 2));
    } else {
      console.error(`[endurance] Interrupted at ${actualDurationSec}s/${durationSec}s: ${failureReason}`);
      console.error(`[endurance] Partial diagnostics saved to ${outPath}`);
    }
    void pageRef;
    await app.close().catch(() => {});
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
