import { resolve } from "node:path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

/**
 * Standalone Vite configuration for the shared React renderer used by the
 * Rust/Tao/Wry desktop runtime.
 *
 * Output contract matches `rust/crates/zenkai-ui/src/webview.rs` and
 * `electron.vite.config.ts` (`out/renderer/index.html` with relative `./`
 * asset URLs) without invoking Electron or `electron-vite`.
 */
export default defineConfig({
  root: resolve(__dirname, "src/renderer"),
  base: "./",
  publicDir: resolve(__dirname, "src/renderer/public"),
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "hls.js": "hls.js/dist/hls.js",
    },
  },
  build: {
    outDir: resolve(__dirname, "out/renderer"),
    emptyOutDir: true,
    rollupOptions: {
      input: resolve(__dirname, "src/renderer/index.html"),
    },
  },
});
