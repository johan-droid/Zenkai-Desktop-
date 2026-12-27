import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const root = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(root, rel), "utf8");

describe("Linux Rust RC package identity & Electron coexistence", () => {
  const electronBuilder = read("electron-builder.yml");
  const pkgJson = JSON.parse(read("package.json")) as { desktopName?: string; name?: string };
  const packageLinux = read("rust/scripts/package_linux.sh");
  const rustRelease = read(".github/workflows/rust-release.yml");
  const osHooks = read("rust/crates/zenkai-core/src/os_hooks.rs");
  const updater = read("rust/crates/zenkai-core/src/updater.rs");
  const webview = read("rust/crates/zenkai-ui/src/webview.rs");
  const manifestGen = read("scripts/generate-rust-manifests.mjs");

  it("preserves Electron package identity unchanged", () => {
    expect(pkgJson.name).toBe("zenkai-desktop");
    expect(pkgJson.desktopName).toBe("zenkai.desktop");
    expect(electronBuilder).toContain("executableName: zenkai-desktop");
    expect(electronBuilder).toContain("syncDesktopName: true");
  });

  it("uses distinct zenkai-desktop-rust identity in both package_linux.sh and rust-release.yml", () => {
    for (const [label, src] of [
      ["rust/scripts/package_linux.sh", packageLinux],
      [".github/workflows/rust-release.yml", rustRelease],
    ] as const) {
      expect(src, `${label} Package`).toContain("Package: zenkai-desktop-rust");
      expect(src, `${label} binary`).toContain("/usr/bin/zenkai-desktop-rust");
      expect(src, `${label} share dir`).toContain("/usr/share/zenkai-desktop-rust/renderer");
      expect(src, `${label} desktop entry`).toContain("zenkai-desktop-rust.desktop");
      expect(src, `${label} icon`).toContain("zenkai-desktop-rust.png");
      expect(src, `${label} Icon=`).toContain("Icon=zenkai-desktop-rust");
      expect(src, `${label} StartupWMClass=`).toContain("StartupWMClass=zenkai-desktop-rust");
      expect(src, `${label} portable dir`).toContain("zenkai-desktop-rust-linux-x64");
      expect(src, `${label} no Conflicts fallback`).not.toContain("Conflicts: zenkai-desktop");
    }
  });

  it("contains zero colliding Electron file paths in Rust Linux .deb definitions", () => {
    // Strip negative-assertion grep checks (which intentionally name forbidden Electron paths).
    const packageLinuxPayload = packageLinux
      .split("\n")
      .filter((line) => !line.includes("! grep") && !line.includes("collision:"))
      .join("\n");
    const collidingPatterns = [
      /^Package:\s*zenkai-desktop\s*$/m,
      /usr\/bin\/zenkai-desktop(?!-rust)\b/,
      /applications\/zenkai-desktop\.desktop\b/,
      /applications\/zenkai\.desktop\b/,
      /icons\/hicolor\/256x256\/apps\/zenkai-desktop\.png\b/,
      /usr\/share\/zenkai-desktop(?!-rust)\//,
    ];
    for (const pat of collidingPatterns) {
      expect(packageLinuxPayload, `package_linux.sh collided with ${pat}`).not.toMatch(pat);
      expect(rustRelease, `rust-release.yml collided with ${pat}`).not.toMatch(pat);
    }
  });

  it("wires runtime web dist resolution, .desktop registration, socket path, and updater matching", () => {
    expect(updater).toContain('pub const LINUX_EXE_NAME: &str = "zenkai-desktop-rust";');
    expect(updater).toContain('pub const LINUX_PORTABLE_DIR_NAME: &str = "zenkai-desktop-rust-linux-x64";');
    expect(updater).toContain('pub const LINUX_SHARE_RENDERER_DIR: &str = "share/zenkai-desktop-rust/renderer";');
    expect(webview).toContain('zenkai_core::updater::LINUX_SHARE_RENDERER_DIR');
    expect(webview).toContain('isRust: true,');
    expect(osHooks).toContain('zenkai-desktop-rust.desktop');
    expect(osHooks).toContain('zenkai-desktop-rust-instance.sock');
    expect(manifestGen).toContain('f.includes("linux") && f.endsWith(".tar.gz")');
  });

  it("pins AppImage tooling and wires install-and-play Windows/Linux/macOS release packaging", () => {
    const nsis = read("rust/installer/windows/zenkai.nsi");
    expect(packageLinux).toContain('APPIMAGE_RUNTIME_VERSION="20251108"');
    expect(packageLinux).toContain('2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d');
    expect(packageLinux).toContain('--runtime-file "$WORK/runtime-x86_64"');
    expect(rustRelease).toContain('APPIMAGE_RUNTIME_VERSION="20251108"');
    expect(rustRelease).toContain('Zenkai-x86_64${TRUST_SUFFIX}.AppImage');
    expect(rustRelease).toContain('Zenkai-Setup-x64$env:TRUST_SUFFIX.exe');
    expect(rustRelease).toContain('Zenkai-macOS-AppleSilicon${TRUST_SUFFIX}.dmg');
    expect(rustRelease).toContain('plutil -lint');
    expect(rustRelease).toContain('hdiutil verify');
    expect(nsis).toContain('RequestExecutionLevel user');
    expect(nsis).toContain('InstallDir "$LOCALAPPDATA\\Programs\\Zenkai Desktop"');
    expect(nsis).toContain('${If} $0 == ""');
    expect(nsis).not.toContain("RMDir /r \"$APPDATA");
  });
});
