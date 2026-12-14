import { test, expect, _electron as electron } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const mainPath = path.resolve("out/main/index.js");

test("Objective 4: real GPU adapter -> WebGPU init -> shader -> display -> repeated disposal & unsupported config", async () => {
  const userDataDir = fs.mkdtempSync("/tmp/zenkai-gpu-obj4-");
  const launchEnv: Record<string, string> = Object.fromEntries(
    Object.entries(process.env).filter(
      (entry): entry is [string, string] =>
        typeof entry[1] === "string" && entry[0] !== "ELECTRON_RUN_AS_NODE",
    ),
  );

  const app = await electron.launch({
    args: [mainPath, `--user-data-dir=${userDataDir}`],
    env: launchEnv,
  });

  try {
    const page = await app.firstWindow();
    await page.waitForLoadState("domcontentloaded");
    await page.waitForSelector("#root", { timeout: 15000 });

    const diag = await page.evaluate(async () => {
      const api = (window as unknown as { zenkai?: { gpu?: { getDiagnostics: () => Promise<unknown> } } }).zenkai;
      return api?.gpu ? await api.gpu.getDiagnostics() : null;
    });
    expect(diag).toBeTruthy();

    const result = await page.evaluate(async () => {
      if (!navigator.gpu) {
        return { webgpuAvailable: false };
      }

      const cycles: Array<{ cycle: number; adapterDesc: string; pixelRgba: number[]; disposed: boolean }> = [];
      for (let i = 0; i < 5; i++) {
        const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
        if (!adapter) throw new Error(`Cycle ${i}: adapter null`);
        const info = (adapter as unknown as { info?: { description?: string } }).info;
        const device = await adapter.requestDevice();

        const canvas = document.createElement("canvas");
        canvas.width = 64;
        canvas.height = 64;
        document.body.appendChild(canvas);
        const ctx = canvas.getContext("webgpu");
        if (!ctx) throw new Error(`Cycle ${i}: webgpu context null`);
        const format = navigator.gpu.getPreferredCanvasFormat();
        ctx.configure({ device, format, alphaMode: "opaque" });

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

        const pipeline = device.createRenderPipeline({
          layout: "auto",
          vertex: { module, entryPoint: "vs" },
          fragment: { module, entryPoint: "fs", targets: [{ format }] },
          primitive: { topology: "triangle-list" },
        });

        const encoder = device.createCommandEncoder();
        const pass = encoder.beginRenderPass({
          colorAttachments: [
            {
              view: ctx.getCurrentTexture().createView(),
              clearValue: { r: 0, g: 0, b: 0, a: 1 },
              loadOp: "clear",
              storeOp: "store",
            },
          ],
        });
        pass.setPipeline(pipeline);
        pass.draw(3);
        pass.end();

        // Also render with a WGSL pipeline into an offscreen rgba8unorm texture and read back processed pixels
        const tex = device.createTexture({
          size: [4, 4],
          format: "rgba8unorm",
          usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
        });
        const offscreenPipeline = device.createRenderPipeline({
          layout: "auto",
          vertex: { module, entryPoint: "vs" },
          fragment: { module, entryPoint: "fs", targets: [{ format: "rgba8unorm" }] },
          primitive: { topology: "triangle-list" },
        });
        const outBuf = device.createBuffer({ size: 256 * 4, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
        const enc2 = device.createCommandEncoder();
        const p2 = enc2.beginRenderPass({
          colorAttachments: [
            {
              view: tex.createView(),
              clearValue: { r: 0, g: 0, b: 0, a: 1 },
              loadOp: "clear",
              storeOp: "store",
            },
          ],
        });
        p2.setPipeline(offscreenPipeline);
        p2.draw(3);
        p2.end();
        enc2.copyTextureToBuffer({ texture: tex }, { buffer: outBuf, bytesPerRow: 256 }, [4, 4]);
        device.queue.submit([encoder.finish(), enc2.finish()]);
        await device.queue.onSubmittedWorkDone();

        await outBuf.mapAsync(GPUMapMode.READ);
        const bytes = Array.from(new Uint8Array(outBuf.getMappedRange(), 0, 4));
        outBuf.unmap();
        outBuf.destroy();
        tex.destroy();
        ctx.unconfigure();
        canvas.remove();
        device.destroy();

        cycles.push({
          cycle: i + 1,
          adapterDesc: info?.description || "unknown",
          pixelRgba: bytes,
          disposed: true,
        });
      }

      // Unsupported configuration test: requesting an impossible requiredLimits value
      let unsupportedRejected = false;
      try {
        const adapter = await navigator.gpu.requestAdapter();
        if (adapter) {
          await adapter.requestDevice({
            requiredLimits: { maxTextureDimension2D: 999999999 },
          });
        }
      } catch {
        unsupportedRejected = true;
      }

      return {
        webgpuAvailable: true,
        cycles,
        unsupportedRejected,
      };
    });

    console.log("[Objective 4 GPU Verification]", JSON.stringify(result, null, 2));
    expect(result.webgpuAvailable).toBe(true);
    expect(result.cycles).toHaveLength(5);
    for (const c of result.cycles!) {
      expect(c.disposed).toBe(true);
      expect(c.pixelRgba[3]).toBe(255);
      expect(c.pixelRgba[1]).toBeGreaterThan(150);
    }
    expect(result.unsupportedRejected).toBe(true);
  } finally {
    await app.close();
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
});
