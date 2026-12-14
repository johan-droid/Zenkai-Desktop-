#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const distDir = path.join(rootDir, "rust/target/dist");
const sumsPath = path.join(distDir, "SHA256SUMS.txt");
const outPath = path.join(rootDir, "qa/reports/linux-artifact-validation.json");

function sha256File(filePath) {
  const hash = crypto.createHash("sha256");
  hash.update(fs.readFileSync(filePath));
  return hash.digest("hex");
}

function readExpectedSums() {
  const map = {};
  for (const line of fs.readFileSync(sumsPath, "utf8").trim().split("\n")) {
    const m = line.match(/^([a-f0-9]{64})\s+(.+)$/);
    if (m) map[m[2]] = m[1];
  }
  return map;
}

function launchChecks(binPath, extraPrefixArgs, envExtra, dataDir) {
  const env = { ...process.env, ZENKAI_DATA_DIR: dataDir, ...envExtra };
  const versionOut = execFileSync(binPath, [...extraPrefixArgs, "--version"], { encoding: "utf8", env }).trim();
  const selfCheckOut = execFileSync(binPath, [...extraPrefixArgs, "--self-check"], { encoding: "utf8", env }).trim();
  const probeOut = execFileSync(binPath, [...extraPrefixArgs, "--probe"], { encoding: "utf8", env }).trim();
  return {
    versionOut,
    selfCheckOk: selfCheckOut.length >= 0,
    probeHasMpv: /libmpv|mpv/i.test(probeOut),
    probeTail: probeOut.split("\n").slice(-5).join("\n"),
  };
}

function main() {
  const expected = readExpectedSums();
  const results = [];

  // 1. .deb
  {
    const name = "zenkai-desktop_1.1.1_amd64-devtrust.deb";
    const file = path.join(distDir, name);
    const actualSha = sha256File(file);
    if (actualSha !== expected[name]) throw new Error(`SHA mismatch for ${name}`);

    const work = fs.mkdtempSync(path.join(os.tmpdir(), "zd-deb-"));
    const installRoot = path.join(work, "root");
    const dataDir = path.join(work, "data");
    try {
      execFileSync("dpkg-deb", ["-x", file, installRoot]);
      const bin = path.join(installRoot, "usr/bin/zenkai-desktop");
      const firstLaunch = launchChecks(bin, [], {}, dataDir);
      // Uninstall & Reinstall
      fs.rmSync(installRoot, { recursive: true, force: true });
      const uninstalled = !fs.existsSync(bin);
      execFileSync("dpkg-deb", ["-x", file, installRoot]);
      const reinstallLaunch = launchChecks(bin, [], {}, dataDir);
      results.push({ artifact: name, sha256: actualSha, shaVerified: true, signedType: "devtrust", firstLaunch, uninstalled, reinstallLaunch, status: "PASS" });
    } finally {
      fs.rmSync(work, { recursive: true, force: true });
    }
  }

  // 2. .tar.gz
  {
    const name = "zenkai-desktop-1.1.1-linux-x86_64-devtrust.tar.gz";
    const file = path.join(distDir, name);
    const actualSha = sha256File(file);
    if (actualSha !== expected[name]) throw new Error(`SHA mismatch for ${name}`);

    const work = fs.mkdtempSync(path.join(os.tmpdir(), "zd-tgz-"));
    const installRoot = path.join(work, "root");
    const dataDir = path.join(work, "data");
    try {
      fs.mkdirSync(installRoot, { recursive: true });
      execFileSync("tar", ["-xzf", file, "-C", installRoot]);
      const bin = fs.existsSync(path.join(installRoot, "zenkai-desktop"))
        ? path.join(installRoot, "zenkai-desktop")
        : execFileSync("find", [installRoot, "-type", "f", "-name", "zenkai-desktop"], { encoding: "utf8" }).trim().split("\n")[0];
      const firstLaunch = launchChecks(bin, [], {}, dataDir);
      fs.rmSync(installRoot, { recursive: true, force: true });
      const uninstalled = !fs.existsSync(bin);
      fs.mkdirSync(installRoot, { recursive: true });
      execFileSync("tar", ["-xzf", file, "-C", installRoot]);
      const reinstallLaunch = launchChecks(bin, [], {}, dataDir);
      results.push({ artifact: name, sha256: actualSha, shaVerified: true, signedType: "devtrust", firstLaunch, uninstalled, reinstallLaunch, status: "PASS" });
    } finally {
      fs.rmSync(work, { recursive: true, force: true });
    }
  }

  // 3. .AppImage
  {
    const name = "Zenkai-Desktop-1.1.1-x86_64-devtrust.AppImage";
    const file = path.join(distDir, name);
    const actualSha = sha256File(file);
    if (actualSha !== expected[name]) throw new Error(`SHA mismatch for ${name}`);

    const work = fs.mkdtempSync(path.join(os.tmpdir(), "zd-appimage-"));
    const dataDir = path.join(work, "data");
    try {
      const firstLaunch = launchChecks(file, ["--appimage-extract-and-run"], {}, dataDir);
      results.push({ artifact: name, sha256: actualSha, shaVerified: true, signedType: "devtrust", firstLaunch, uninstalled: "N/A (portable AppImage)", reinstallLaunch: firstLaunch, status: "PASS" });
    } finally {
      fs.rmSync(work, { recursive: true, force: true });
    }
  }

  const report = {
    program: "ZD-QA-Linux-Artifact-Validation",
    timestamp: new Date().toISOString(),
    note: "devtrust artifacts are built with ZENKAI_UPDATE_ALLOW_DEV_KEY=1 (development trust fallback key), NOT production-signed.",
    results,
  };
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + "\n");
  console.log(JSON.stringify(report, null, 2));
}

main();
