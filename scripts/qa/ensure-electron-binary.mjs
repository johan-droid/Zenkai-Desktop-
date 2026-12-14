#!/usr/bin/env node
/**
 * Ensures the Electron binary is provisioned in node_modules/electron/dist
 * after `pnpm install --frozen-lockfile` (guards against pnpm v12 side-effects
 * cache or skipped postinstall hooks).
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const electronDir = path.join(rootDir, "node_modules/electron");
const pathTxt = path.join(electronDir, "path.txt");
const installScript = path.join(electronDir, "install.js");

if (!fs.existsSync(electronDir) || !fs.existsSync(installScript)) {
  process.exit(0);
}

let binaryPresent = false;
if (fs.existsSync(pathTxt)) {
  const relBin = fs.readFileSync(pathTxt, "utf8").trim();
  const binPath = path.join(electronDir, "dist", relBin);
  binaryPresent = fs.existsSync(binPath);
}

if (!binaryPresent) {
  console.log("[ensure-electron] Electron binary missing from dist/; running electron/install.js...");
  execFileSync(process.execPath, [installScript], { stdio: "inherit", cwd: rootDir });
} else {
  console.log("[ensure-electron] Electron binary verified.");
}
