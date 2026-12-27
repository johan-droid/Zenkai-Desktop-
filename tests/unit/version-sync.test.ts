import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// The packaged app's version comes from package.json alone (electron-builder embeds it and
// app.getVersion() reads it back). These guards keep every other copy in step.
const root = process.cwd();
const read = (file: string): string =>
  fs.readFileSync(path.join(root, file), "utf8");

const parseSemver = (v: string) => {
  const [core, pre = ""] = v.split("-", 2);
  const [major, minor, patch] = core.split(".").map(Number);
  return { major, minor, patch, pre };
};

const compare = (a: string, b: string): number => {
  const sa = parseSemver(a);
  const sb = parseSemver(b);
  const coreDiff = sa.major - sb.major || sa.minor - sb.minor || sa.patch - sb.patch;
  if (coreDiff !== 0) return coreDiff;
  if (!sa.pre && sb.pre) return 1;
  if (sa.pre && !sb.pre) return -1;
  return sa.pre.localeCompare(sb.pre);
};

describe("single version source", () => {
  it("package.json version matches newest CHANGELOG release, Rust workspace, and zenkai-ui APP_VERSION", () => {
    const { version } = JSON.parse(read("package.json")) as { version: string };
    const headings = [
      ...read("CHANGELOG.md").matchAll(/^## \[(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\]/gm),
    ].map((m) => m[1]);
    expect(headings.length).toBeGreaterThan(0);
    const newest = headings.sort(compare).at(-1);
    expect(newest).toBe(version);

    const cargoToml = read("rust/Cargo.toml");
    expect(cargoToml).toContain(`version = "${version}"`);

    const rustUpdaterHost = read("rust/crates/zenkai-ui/src/app/updater_host.rs");
    expect(
      rustUpdaterHost.includes(`_ => "${version}"`) ||
        rustUpdaterHost.includes('_ => env!("CARGO_PKG_VERSION")'),
    ).toBe(true);
  });

  it("has no stale 0.0.1 version fallbacks in the app", () => {
    const files = [
      "src/main/updater.ts",
      "src/main/index.ts",
      "src/main/renderer-updater.ts",
      "src/renderer/src/components/DesktopSettingsCard.tsx",
    ];
    expect(files.filter((file) => /\b0\.0\.1\b/.test(read(file)))).toEqual([]);
  });
});
