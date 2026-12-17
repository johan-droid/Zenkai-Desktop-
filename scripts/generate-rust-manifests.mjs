#!/usr/bin/env node
/**
 * Generates platform SignedReleaseManifest JSON files for bundled Rust release archives.
 *
 * Output schema matches `zenkai_core::updater::SignedReleaseManifest` exactly:
 *   { version, target_os, target_arch, asset_name, asset_url, package_format, sha256, issued_at_unix, expires_at_unix, manifest_seq }
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i += 2) {
    const k = argv[i];
    const v = argv[i + 1];
    if (!k?.startsWith("--") || v === undefined) {
      throw new Error(`Invalid argument pair near ${k ?? "<eof>"}`);
    }
    out[k.slice(2)] = v;
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
const version = args.version;
const tag = args.tag;
const dir = args.dir;
const repo = args.repo || "johan-droid/Zenkai-Desktop-";
const seq = Number(args.seq || Math.floor(Date.now() / 1000));
const ttlDays = Number(args["ttl-days"] || 90);

if (!version || !tag || !dir) {
  console.error(
    "Usage: generate-rust-manifests.mjs --version <ver> --tag <tag> --dir <bundle-dir> [--repo <owner/repo>] [--seq <n>] [--ttl-days <d>]",
  );
  process.exit(1);
}
if (!Number.isInteger(seq) || seq < 1) {
  throw new Error(`Invalid manifest_seq: ${seq}`);
}

const nowUnix = Math.floor(Date.now() / 1000);
const expiresUnix = nowUnix + ttlDays * 86400;
const files = fs.readdirSync(dir);

const targets = [
  {
    target_os: "linux",
    target_arch: "x86_64",
    package_format: "tar.gz",
    match: (f) => f.includes("linux") && f.endsWith(".tar.gz"),
  },
  {
    target_os: "windows",
    target_arch: "x86_64",
    package_format: "zip",
    match: (f) => f.includes("windows") && f.endsWith(".zip"),
  },
  {
    target_os: "macos",
    target_arch: "aarch64",
    package_format: "tar.gz",
    match: (f) => f.includes("macos") && f.endsWith(".tar.gz"),
  },
];

let generated = 0;
for (const target of targets) {
  const assetName = files.find((f) => target.match(f));
  if (!assetName) continue;
  const bytes = fs.readFileSync(path.join(dir, assetName));
  const sha256 = crypto.createHash("sha256").update(bytes).digest("hex").toLowerCase();

  const manifest = {
    version,
    target_os: target.target_os,
    target_arch: target.target_arch,
    asset_name: assetName,
    asset_url: `https://github.com/${repo}/releases/download/${tag}/${assetName}`,
    package_format: target.package_format,
    sha256,
    issued_at_unix: nowUnix,
    expires_at_unix: expiresUnix,
    manifest_seq: seq,
  };

  const outFile = path.join(
    dir,
    `zenkai-rust-manifest-${target.target_os}-${target.target_arch}.json`,
  );
  fs.writeFileSync(outFile, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
  console.log(`Generated ${path.basename(outFile)} -> ${assetName} (${sha256.slice(0, 12)}...)`);
  generated++;
}

if (generated === 0) {
  throw new Error(`No Rust release archives found in ${dir}`);
}
