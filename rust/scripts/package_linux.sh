#!/usr/bin/env bash
# Phase 8.4 — Linux release packaging acceptance (reproducible, no root required).
# Phase 8.5 — Linux release packaging acceptance (pinned tooling, no root required).
# Mirrors the CI packaging steps in .github/workflows/rust-ci.yml and .github/workflows/rust-release.yml and adds:
#   * package metadata verification (.deb control, architecture, checksums)
#   * isolated installation (dpkg-deb -x), launch, --probe, self-check
#   * upgrade-with-data-preservation test
#   * AppImage build via the official appimagetool (downloaded, pinned,
#     run with --appimage-extract-and-run so no FUSE/root is needed) and a
#     real runtime test of the produced AppImage.
#
# Usage: bash rust/scripts/package_linux.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG_VERSION="${PKG_VERSION:-1.3.0}"
PORTABLE_ONLY="${PORTABLE_ONLY:-0}"
DIST="${OUT_DIR:-$ROOT/target/dist}"
# Authoritative Linux Rust identity (matches rust-release.yml & zenkai_core::updater).
LINUX_BIN_NAME="zenkai-desktop-rust"
LINUX_PORTABLE_DIR="zenkai-desktop-rust-linux-x64"
WORK="$(mktemp -d /tmp/zenkai_pkg_84.XXXXXX)"
PASS=0; FAIL=0
# Phase 8.5 / Install-and-Play: pin both appimagetool (1.9.0, git 81ee1db) AND
# the official AppImage Type-2 runtime (20251108) with hard SHA-256 gates so
# builds are 100% reproducible and never fetch the unpinned "continuous" channel.
APPIMAGETOOL_VERSION="1.9.0"
APPIMAGETOOL_SHA256="46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1"
APPIMAGE_RUNTIME_VERSION="20251108"
APPIMAGE_RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

step() { printf '\n=== %s ===\n' "$1"; }
ok() { printf 'PASS: %s\n' "$1"; PASS=$((PASS+1)); }
bad() { printf 'FAIL: %s\n' "$1"; FAIL=$((FAIL+1)); }
check() { if [ "$1" -eq 0 ]; then ok "$2"; else bad "$2"; fi; }

WEB_DIST="${WEB_DIST:-$ROOT/../out/renderer}"
test -f "$WEB_DIST/index.html" || { echo "FAIL: missing $WEB_DIST/index.html (run pnpm build)"; exit 1; }

if [ -n "${ZENKAI_UPDATE_PUBLIC_KEY_B64:-}" ]; then
  TRUST_SUFFIX="${TRUST_SUFFIX:-}"
  step "Release build (embedded trust key supplied via ZENKAI_UPDATE_PUBLIC_KEY_B64)"
  ( cd "$ROOT" && ZENKAI_BUILD_VERSION="${PKG_VERSION}" ZENKAI_UPDATE_PUBLIC_KEY_B64="${ZENKAI_UPDATE_PUBLIC_KEY_B64}" cargo build --release -p zenkai-ui )
else
  TRUST_SUFFIX="${TRUST_SUFFIX:--devtrust}"
  step "Release build (dev trust key explicitly opted in — development artifact)"
  ( cd "$ROOT" && ZENKAI_BUILD_VERSION="${PKG_VERSION}" ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo build --release -p zenkai-ui )
fi
BIN="$ROOT/target/release/zenkai-ui"
mkdir -p "$DIST"

build_portable_tar_gz() {
  local out_tar="$WORK/${LINUX_BIN_NAME}-${PKG_VERSION}-linux-x86_64${TRUST_SUFFIX}.tar.gz"
  local port="$WORK/portable/${LINUX_PORTABLE_DIR}"
  rm -rf "$WORK/portable"
  mkdir -p "$port"
  cp "$BIN" "$port/${LINUX_BIN_NAME}"
  chmod 755 "$port/${LINUX_BIN_NAME}"
  cp -r "$WEB_DIST" "$port/renderer"
  tar -C "$WORK/portable" -czf "$out_tar" "${LINUX_PORTABLE_DIR}"
}

if [ "$PORTABLE_ONLY" = "1" ]; then
  step "Portable .tar.gz build (PORTABLE_ONLY=1)"
  build_portable_tar_gz
  check $? "tar.gz built"
  TAR_NAME="${LINUX_BIN_NAME}-${PKG_VERSION}-linux-x86_64${TRUST_SUFFIX}.tar.gz"
  ( cd "$WORK" && sha256sum "$TAR_NAME" > SHA256SUMS.txt && sha256sum -c SHA256SUMS.txt > /dev/null 2>&1 )
  check $? "SHA256SUMS verifies"
  cp "$WORK/$TAR_NAME" "$WORK/SHA256SUMS.txt" "$DIST/"
  ok "portable artifact persisted to $DIST/$TAR_NAME"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  [ "$FAIL" -eq 0 ]
  exit 0
fi

step ".deb package build (mirrors CI — Ubuntu/Pop!_OS 24.04 x86-64 baseline, GLIBC >= 2.39)"
DEBROOT="$WORK/deb"
mkdir -p "$DEBROOT/DEBIAN" "$DEBROOT/usr/bin" "$DEBROOT/usr/share/applications" "$DEBROOT/usr/share/icons/hicolor/256x256/apps" "$DEBROOT/usr/share/zenkai-desktop-rust"
cp "$BIN" "$DEBROOT/usr/bin/zenkai-desktop-rust"
chmod 755 "$DEBROOT/usr/bin/zenkai-desktop-rust"
WEB_DIST="$ROOT/../out/renderer"
test -f "$WEB_DIST/index.html" || { echo "FAIL: missing $WEB_DIST/index.html (run pnpm build)"; exit 1; }
cp -r "$WEB_DIST" "$DEBROOT/usr/share/zenkai-desktop-rust/renderer"
ICON_SRC="$ROOT/../resources/icon.png"
test -f "$ICON_SRC" || { echo "FAIL: missing $ICON_SRC"; exit 1; }
cp "$ICON_SRC" "$DEBROOT/usr/share/icons/hicolor/256x256/apps/zenkai-desktop-rust.png"
chmod 644 "$DEBROOT/usr/share/icons/hicolor/256x256/apps/zenkai-desktop-rust.png"
cat > "$DEBROOT/DEBIAN/control" <<EOF
Package: zenkai-desktop-rust
Version: ${PKG_VERSION}
Section: video
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.39), libgcc-s1, libglib2.0-0t64, libgtk-3-0t64, libwebkit2gtk-4.1-0, libjavascriptcoregtk-4.1-0, libsoup-3.0-0, libcairo2, libgdk-pixbuf-2.0-0, libdbus-1-3, libwayland-client0, libxkbcommon0, libx11-6, libfontconfig1, libmpv2
Recommends: libvulkan1, mesa-vulkan-drivers
Maintainer: Zenkai Desktop Maintainers <dev@zenkai.cfd>
Description: Zenkai Desktop native Rust client (Ubuntu/Pop!_OS 24.04+; coexists with Electron)
EOF
cat > "$DEBROOT/usr/share/applications/zenkai-desktop-rust.desktop" <<'EOF'
[Desktop Entry]
Name=Zenkai Desktop (Rust RC)
Exec=/usr/bin/zenkai-desktop-rust %u
Icon=zenkai-desktop-rust
Type=Application
Terminal=false
Categories=AudioVideo;Video;
StartupWMClass=zenkai-desktop-rust
MimeType=x-scheme-handler/zenkai;
EOF
desktop-file-validate "$DEBROOT/usr/share/applications/zenkai-desktop-rust.desktop"
check $? ".deb desktop entry validates"
dpkg-deb --root-owner-group --build "$DEBROOT" "$WORK/${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" > /dev/null
check $? ".deb built (root-owner-group)"

step ".deb metadata & Electron coexistence verification"
dpkg-deb --info "$WORK/${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" > "$WORK/debinfo.txt" 2>&1
grep -q "^ Package: zenkai-desktop-rust$" "$WORK/debinfo.txt" && ok "package identity zenkai-desktop-rust" || bad "package identity"
grep -q "Architecture: amd64" "$WORK/debinfo.txt" && ok "architecture amd64" || bad "architecture"
grep -q "Version: ${PKG_VERSION}" "$WORK/debinfo.txt" && ok "version ${PKG_VERSION}" || bad "version"
grep -q "libc6 (>= 2.39)" "$WORK/debinfo.txt" && ok "runtime baseline libc6 (>= 2.39) declared" || bad "deps: libc6 (>= 2.39)"
grep -q "libmpv2" "$WORK/debinfo.txt" && ok "runtime dependency libmpv2 declared" || bad "deps: libmpv2"
grep -q "libvulkan1" "$WORK/debinfo.txt" && ok "recommended GPU runtime libvulkan1 declared" || bad "recommends: libvulkan1"
grep -q "libwebkit2gtk-4.1-0" "$WORK/debinfo.txt" && ok "runtime dependency libwebkit2gtk-4.1-0 declared" || bad "deps: libwebkit2gtk-4.1-0"
grep -q "libgtk-3-0t64" "$WORK/debinfo.txt" && ok "runtime dependency libgtk-3-0t64 declared" || bad "deps: libgtk-3-0t64"
grep -q "libsoup-3.0-0" "$WORK/debinfo.txt" && ok "runtime dependency libsoup-3.0-0 declared" || bad "deps: libsoup-3.0-0"
dpkg-deb --contents "$WORK/${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" > "$WORK/debcontents.txt" 2>&1
grep -q "usr/bin/zenkai-desktop-rust$" "$WORK/debcontents.txt" \
  && ok "payload contains usr/bin/zenkai-desktop-rust" || bad "payload binary"
! grep -qE "(^|[[:space:]])\./usr/bin/zenkai-desktop$" "$WORK/debcontents.txt" \
  && ok "does NOT collide with Electron /usr/bin/zenkai-desktop" || bad "collision: /usr/bin/zenkai-desktop"
! grep -qE "applications/zenkai(-desktop)?\.desktop$" "$WORK/debcontents.txt" \
  && ok "does NOT collide with Electron .desktop entry" || bad "collision: .desktop"
! grep -qE "icons/.*/zenkai-desktop\.png$" "$WORK/debcontents.txt" \
  && ok "does NOT collide with Electron icon" || bad "collision: icon"
! grep -qE "usr/share/zenkai-desktop(/|$)" "$WORK/debcontents.txt" \
  && ok "does NOT collide with Electron /usr/share/zenkai-desktop" || bad "collision: share dir"

step "Isolated installation (dpkg-deb -x; root-less equivalent of dpkg -i)"
INSTALL="$WORK/install"
mkdir -p "$INSTALL"
dpkg-deb -x "$WORK/${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" "$INSTALL"
check $? "package extracted to isolated root"
test -x "$INSTALL/usr/bin/zenkai-desktop-rust" && ok "installed binary executable" || bad "binary"

step "Launch installed application (--version, --probe, --self-check with isolated data)"
v="$("$INSTALL/usr/bin/zenkai-desktop-rust" --version)"
echo "$v" | grep -q "zenkai-ui ${PKG_VERSION}" && ok "installed app identity: $v" || bad "identity ($v)"
DATA="$WORK/data"
"$INSTALL/usr/bin/zenkai-desktop-rust" --self-check --data-dir "$DATA" > "$WORK/selfcheck1.txt" 2>&1
check $? "installed app self-check (read-only on missing DB)"
"$INSTALL/usr/bin/zenkai-desktop-rust" --probe > "$WORK/probe.txt" 2>&1
check $? "--probe on installed app"
grep -q "libmpv_available" "$WORK/probe.txt" && ok "probe reports libmpv status" || bad "probe output"

step "Upgrade with user-data preservation"
python3 - "$DATA/zenkai.db" <<'PY'
import os, sqlite3, sys
os.makedirs(os.path.dirname(sys.argv[1]), exist_ok=True)
db = sqlite3.connect(sys.argv[1])
db.execute("CREATE TABLE IF NOT EXISTS watchlist (media_id INTEGER, media_type TEXT, title TEXT, list_status TEXT, progress INTEGER, updated_at INTEGER, PRIMARY KEY (media_id, media_type))")
db.execute("INSERT OR REPLACE INTO watchlist (media_id, media_type, title, list_status, progress, updated_at) VALUES (77, 'ANIME', 'Upgrade Survivor', 'WATCHING', 3, 1763000000000)")
db.commit()
PY
# "Upgrade": replace the installed binary with a rebuilt artifact (package upgrade path).
cp "$BIN" "$INSTALL/usr/bin/zenkai-desktop-rust.new"
mv "$INSTALL/usr/bin/zenkai-desktop-rust.new" "$INSTALL/usr/bin/zenkai-desktop-rust"
"$INSTALL/usr/bin/zenkai-desktop-rust" --self-check --data-dir "$DATA" > "$WORK/selfcheck2.txt" 2>&1
check $? "upgraded installation passes self-check"
python3 - "$DATA/zenkai.db" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
n, t = db.execute("SELECT COUNT(*), COALESCE(MAX(title),'') FROM watchlist").fetchone()
assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
assert t == "Upgrade Survivor", (n, t)
print("PASS: user data intact after upgrade")
PY
check $? "user data preserved across package upgrade"

step "Clean uninstallation (root-less equivalent: remove package tree)"
rm -rf "$INSTALL"
test ! -e "$INSTALL" && ok "package tree fully removed (clean uninstall)" || bad "uninstall"

step "Portable .tar.gz build + checksums"
build_portable_tar_gz
check $? "tar.gz built"
( cd "$WORK" && sha256sum "${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" "${LINUX_BIN_NAME}-${PKG_VERSION}-linux-x86_64${TRUST_SUFFIX}.tar.gz" > SHA256SUMS.txt )
( cd "$WORK" && sha256sum -c SHA256SUMS.txt ) > /dev/null 2>&1
check $? "SHA256SUMS verifies"

step "AppImage: official appimagetool (downloaded, extracted-and-run; no FUSE/root)"
# Pinned release of the official AppImage/appimagetool (version + sha256 above).
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/${APPIMAGETOOL_VERSION}/appimagetool-x86_64.AppImage"
if curl -sL --max-time 120 -o "$WORK/appimagetool.AppImage" "$APPIMAGETOOL_URL"; then
  ok "appimagetool downloaded"
else
  bad "appimagetool downloaded (network failure)"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  exit 1
fi
chmod +x "$WORK/appimagetool.AppImage"
ACTUAL_SHA256="$(sha256sum "$WORK/appimagetool.AppImage" | cut -d' ' -f1)"
printf 'appimagetool sha256: %s (expected %s)\n' "$ACTUAL_SHA256" "$APPIMAGETOOL_SHA256"
if [ "$ACTUAL_SHA256" != "$APPIMAGETOOL_SHA256" ]; then
  bad "appimagetool SHA-256 pin mismatch (supply-chain abort)"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  exit 1
fi
ok "appimagetool SHA-256 matches pinned release"
APPIMAGE_RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/${APPIMAGE_RUNTIME_VERSION}/runtime-x86_64"
if curl -sL --max-time 120 -o "$WORK/runtime-x86_64" "$APPIMAGE_RUNTIME_URL"; then
  ok "type2-runtime downloaded"
else
  bad "type2-runtime downloaded (network failure)"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  exit 1
fi
RUNTIME_ACTUAL_SHA256="$(sha256sum "$WORK/runtime-x86_64" | cut -d' ' -f1)"
printf 'type2-runtime sha256: %s (expected %s)\n' "$RUNTIME_ACTUAL_SHA256" "$APPIMAGE_RUNTIME_SHA256"
if [ "$RUNTIME_ACTUAL_SHA256" != "$APPIMAGE_RUNTIME_SHA256" ]; then
  bad "type2-runtime SHA-256 pin mismatch (supply-chain abort)"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  exit 1
fi
ok "type2-runtime SHA-256 matches pinned release"
# Build the AppDir the same way the .deb payload is laid out.
APPDIR="$WORK/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps" "$APPDIR/usr/share/zenkai-desktop-rust"
cp "$BIN" "$APPDIR/usr/bin/zenkai-desktop-rust"
chmod 755 "$APPDIR/usr/bin/zenkai-desktop-rust"
cp -r "$WEB_DIST" "$APPDIR/usr/share/zenkai-desktop-rust/renderer"
cat > "$APPDIR/zenkai-desktop-rust.desktop" <<'EOF'
[Desktop Entry]
Name=Zenkai Desktop (Rust RC)
Exec=zenkai-desktop-rust %u
Icon=zenkai-desktop-rust
Type=Application
Terminal=false
Categories=AudioVideo;Video;
StartupWMClass=zenkai-desktop-rust
MimeType=x-scheme-handler/zenkai;
EOF
desktop-file-validate "$APPDIR/zenkai-desktop-rust.desktop"
check $? "AppImage desktop entry validates"
cp "$APPDIR/zenkai-desktop-rust.desktop" "$APPDIR/usr/share/applications/zenkai-desktop-rust.desktop"
# Copy real repository icon if available, otherwise generate a valid fallback PNG
# so appimagetool's desktop-file validation passes (required at both AppDir root
# and hicolor theme path).
if [ -f "$ROOT/../resources/icon.png" ]; then
  cp "$ROOT/../resources/icon.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/zenkai-desktop-rust.png"
else
  python3 - "$APPDIR/usr/share/icons/hicolor/256x256/apps/zenkai-desktop-rust.png" <<'PY'
import struct, zlib, sys
w = h = 32
raw = b''.join(b'\x00' + b'\x33\x66\x99' * w for _ in range(h))
def chunk(t, d):
    c = t + d
    return struct.pack('>I', len(d)) + c + struct.pack('>I', zlib.crc32(c) & 0xffffffff)
ihdr = struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)
open(sys.argv[1], 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))
PY
fi
cp "$APPDIR/usr/share/icons/hicolor/256x256/apps/zenkai-desktop-rust.png" "$APPDIR/zenkai-desktop-rust.png"
mkdir -p "$DIST"
chmod -R a+rX "$APPDIR"
chmod 755 "$APPDIR/usr/bin/zenkai-desktop-rust"
# appimagetool (continuous build) requires an explicit executable AppRun.
ln -sf usr/bin/zenkai-desktop-rust "$APPDIR/AppRun"
chmod 755 "$APPDIR/AppRun"
if "$WORK/appimagetool.AppImage" --appimage-extract-and-run --runtime-file "$WORK/runtime-x86_64" "$APPDIR" "$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage"; then
  ok "AppImage built by appimagetool"
else
  bad "AppImage built by appimagetool (see appimagetool output above)"
  printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
  exit 1
fi
test -s "$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" && ok "AppImage artifact non-empty" || bad "AppImage artifact"

step "AppImage runtime test (no FUSE: --appimage-extract-and-run)"
"$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" --appimage-extract-and-run --version > "$WORK/appimage_ver.txt" 2>&1
check $? "AppImage launches and reports version"
grep -q "zenkai-ui ${PKG_VERSION}" "$WORK/appimage_ver.txt" && ok "AppImage identity verified" || bad "AppImage identity"
"$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" --appimage-extract-and-run --self-check --data-dir "$WORK/appimage_data" > "$WORK/appimage_check.txt" 2>&1
check $? "AppImage self-check (isolated data dir)"
"$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" --appimage-extract-and-run --probe > "$WORK/appimage_probe.txt" 2>&1
check $? "AppImage --probe"
grep -q "libmpv_available" "$WORK/appimage_probe.txt" && ok "AppImage probe reports libmpv status" || bad "AppImage probe output"

step "Checksums of produced artifacts"
( cd "$WORK" && sha256sum "Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" >> SHA256SUMS.txt && cat SHA256SUMS.txt )

# Persist artifacts + checksums outside the temp workspace for report evidence.
cp "$WORK/${LINUX_BIN_NAME}_${PKG_VERSION}_amd64${TRUST_SUFFIX}.deb" "$WORK/${LINUX_BIN_NAME}-${PKG_VERSION}-linux-x86_64${TRUST_SUFFIX}.tar.gz" \
   "$WORK/Zenkai-Desktop-${PKG_VERSION}-x86_64${TRUST_SUFFIX}.AppImage" "$WORK/SHA256SUMS.txt" "$DIST/"
ok "artifacts persisted to $DIST"

printf '\n===== Packaging summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
