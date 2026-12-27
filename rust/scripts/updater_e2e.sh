#!/usr/bin/env bash
# Phase 8.3+ — Secure format-aware archive updater E2E acceptance with REAL release builds.
#
# Performs a complete offline key ceremony in a temporary workspace:
#   1. Generates a dedicated Ed25519 signing keypair (private key never leaves
#      the workspace, never enters the repository or any binary).
#   2. Ensures renderer assets exist (`out/renderer/index.html`) and builds REAL
#      release binaries (`v1.2.2`, `v1.2.3`, `v1.2.5`) with the ceremony public
#      key embedded via `ZENKAI_UPDATE_PUBLIC_KEY_B64`.
#   3. Generates authentic `.tar.gz` release archives using the REAL
#      `rust/scripts/package_linux.sh` script (authoritative layout:
#      `zenkai-desktop-rust-linux-x64/{zenkai-desktop-rust, renderer/...}`) and
#      generates manifests via `scripts/generate-rust-manifests.mjs`.
#   4. Installs v1.2.2 as `zenkai-desktop-rust` with a seeded SQLite data dir
#      and real `renderer/` dir.
#   5. Exercises: tamper manifest rejection, tampered `.tar.gz` rejection,
#      signed malicious path-traversal, symlink escape, wrong archive root,
#      missing executable, missing renderer/index.html, truncated staging,
#      legacy `zenkai-desktop` target refusal, downgrade rejection, invalid
#      signature rejection, successful signed `.tar.gz` upgrade (even under an
#      untrusted staged local filename), restart survival, replay rejection,
#      failed health-check `.tar.gz` full rollback (binary AND renderer), and
#      concurrent `.tar.gz` update serialization.
#
# Usage: bash rust/scripts/updater_e2e.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$ROOT/.." && pwd)"
WEB_DIST="$REPO_ROOT/out/renderer"
LINUX_BIN_NAME="zenkai-desktop-rust"
LINUX_PORTABLE_DIR="zenkai-desktop-rust-linux-x64"
WORK="$(mktemp -d /tmp/zenkai_updater_e2e.XXXXXX)"
OLD_VER=1.2.2
NEW_VER=1.2.3
ROLLOUT_VER=1.2.4
CONC_VER=1.2.5
PASS=0
FAIL=0

cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

step() { printf '\n=== %s ===\n' "$1"; }
assert_ok() { # assert_ok <description> <exit-code> [invert]
  local desc="$1" code="$2" want="${3:-0}"
  if [ "$want" = "0" ] && [ "$code" -eq 0 ]; then
    printf 'PASS: %s\n' "$desc"; PASS=$((PASS+1))
  elif [ "$want" = "ne0" ] && [ "$code" -ne 0 ]; then
    printf 'PASS: %s (rejected, exit %s)\n' "$desc" "$code"; PASS=$((PASS+1))
  else
    printf 'FAIL: %s (exit %s, wanted %s)\n' "$desc" "$code" "$want"; FAIL=$((FAIL+1))
  fi
}
expect_contain() { # expect_contain <desc> <haystack-file> <needle>
  if grep -q "$3" "$2"; then
    printf 'PASS: %s\n' "$1"; PASS=$((PASS+1))
  else
    printf 'FAIL: %s (missing %q)\n' "$1" "$3"; FAIL=$((FAIL+1))
  fi
}

if [ ! -f "$WEB_DIST/index.html" ]; then
  step "Building renderer bundle ($WEB_DIST)"
  ( cd "$REPO_ROOT" && pnpm build )
fi
test -f "$WEB_DIST/index.html"

# Negative-test helper only (builds intentionally malformed/adversarial archives).
package_malformed_tar_gz() { # package_malformed_tar_gz <root_dir> <exe_name> <bin> <include_index> <out_dir> <out_name>
  local root_dir="$1" exe_name="$2" bin="$3" include_index="$4" out_dir="$5" out_name="$6"
  local stage="$WORK/malformed_$$"
  rm -rf "$stage"
  mkdir -p "$stage/$root_dir/renderer"
  if [ -n "$exe_name" ]; then
    cp "$bin" "$stage/$root_dir/$exe_name"
    chmod 755 "$stage/$root_dir/$exe_name"
  fi
  cp -r "$WEB_DIST/." "$stage/$root_dir/renderer/"
  if [ "$include_index" != "1" ]; then
    rm -f "$stage/$root_dir/renderer/index.html"
  fi
  mkdir -p "$out_dir"
  tar -C "$stage" -czf "$out_dir/$out_name" "$root_dir"
  rm -rf "$stage"
}

# Production-path helper: invokes the REAL rust/scripts/package_linux.sh.
package_real_linux_tar_gz() { # package_real_linux_tar_gz <version> <out_dir>
  local ver="$1" out_dir="$2"
  mkdir -p "$out_dir"
  PKG_VERSION="$ver" \
  PORTABLE_ONLY=1 \
  OUT_DIR="$out_dir" \
  WEB_DIST="$WEB_DIST" \
  ZENKAI_UPDATE_PUBLIC_KEY_B64="$PK" \
  TRUST_SUFFIX="" \
    bash "$ROOT/scripts/package_linux.sh"
}

gen_manifest_from_dir() { # gen_manifest_from_dir <ver> <tag> <bundle_dir> <seq> <out_json>
  local ver="$1" tag="$2" bdir="$3" seq="$4" out="$5"
  node "$REPO_ROOT/scripts/generate-rust-manifests.mjs" \
    --version "$ver" --tag "$tag" --dir "$bdir" --seq "$seq" > /dev/null
  mv "$bdir/zenkai-rust-manifest-linux-x86_64.json" "$out"
}

sign() { # sign <key> <manifest> <out-sig>
  cargo run --manifest-path "$ROOT/Cargo.toml" --release -q -p zenkai-core \
    --example update_sign "$1" "$2" > "$3"
}

# ---------------------------------------------------------------- ceremony ---
step "Offline key ceremony (workspace-only private key)"
cargo run --manifest-path "$ROOT/Cargo.toml" --release -q -p zenkai-core \
  --example update_keygen "$WORK/signing.key" > "$WORK/public_key.b64"
PK="$(cat "$WORK/public_key.b64")"
test -n "$PK" && test "$(stat -c %a "$WORK/signing.key")" = 600
printf 'ceremony public key: %s\n' "$PK"

# ------------------------------------------------------------ build v1.2.2 ---
step "Release build A (real package_linux.sh, ZENKAI_BUILD_VERSION=$OLD_VER, ceremony key embedded)"
mkdir -p "$WORK/bundles/v$OLD_VER"
package_real_linux_tar_gz "$OLD_VER" "$WORK/bundles/v$OLD_VER"
TAR_A="$WORK/bundles/v$OLD_VER/${LINUX_BIN_NAME}-${OLD_VER}-linux-x86_64.tar.gz"
test -f "$TAR_A"
mkdir -p "$WORK/app_extract"
tar -C "$WORK/app_extract" -xzf "$TAR_A"
mkdir -p "$WORK/app"
mv "$WORK/app_extract/${LINUX_PORTABLE_DIR}/${LINUX_BIN_NAME}" "$WORK/app/${LINUX_BIN_NAME}"
mv "$WORK/app_extract/${LINUX_PORTABLE_DIR}/renderer" "$WORK/app/renderer"
printf '%s\n' "$OLD_VER" > "$WORK/app/renderer/.zenkai-e2e-rev"
cp "$WORK/app/${LINUX_BIN_NAME}" "$WORK/zenkai-$OLD_VER"

# ------------------------------------------------------------ build v1.2.3 ---
step "Release build B (real package_linux.sh, ZENKAI_BUILD_VERSION=$NEW_VER, ceremony key embedded)"
mkdir -p "$WORK/bundles/v$NEW_VER"
package_real_linux_tar_gz "$NEW_VER" "$WORK/bundles/v$NEW_VER"
TAR_B_NAME="${LINUX_BIN_NAME}-${NEW_VER}-linux-x86_64.tar.gz"
TAR_B="$WORK/bundles/v$NEW_VER/$TAR_B_NAME"
test -f "$TAR_B"
cp "$ROOT/target/release/zenkai-ui" "$WORK/zenkai-$NEW_VER"

step "Inspect real production .tar.gz layout"
tar -tzf "$TAR_B" > "$WORK/tar_b_list.txt"
TOP_ROOTS="$(cut -d/ -f1 "$WORK/tar_b_list.txt" | sort -u)"
test "$TOP_ROOTS" = "$LINUX_PORTABLE_DIR"
assert_ok "real package top-level root is strictly $LINUX_PORTABLE_DIR" $?
expect_contain "real package contains $LINUX_BIN_NAME" "$WORK/tar_b_list.txt" "^${LINUX_PORTABLE_DIR}/${LINUX_BIN_NAME}$"
expect_contain "real package contains renderer/index.html" "$WORK/tar_b_list.txt" "^${LINUX_PORTABLE_DIR}/renderer/index.html$"

sha_a="$(sha256sum "$WORK/zenkai-$OLD_VER" | cut -d' ' -f1)"
sha_b="$(sha256sum "$WORK/zenkai-$NEW_VER" | cut -d' ' -f1)"
sha_tar_b="$(sha256sum "$TAR_B" | cut -d' ' -f1)"
printf 'build A sha256=%s\nbuild B sha256=%s\ntar B (%s) sha256=%s\n' "$sha_a" "$sha_b" "$TAR_B_NAME" "$sha_tar_b"

# --------------------------------------------------------- install + seed ---
step "Install v$OLD_VER as the app and seed application data"
DATA="$WORK/app/data"
mkdir -p "$DATA"
# `--self-check` is strictly read-only and never creates or migrates the database.
# Initialize the isolated E2E test DB via the authoritative Storage::open_file path.
cargo run --manifest-path "$ROOT/Cargo.toml" --release -q -p zenkai-core \
  --example init_db "$DATA/zenkai.db"
assert_ok "isolated E2E DB schema initialized via Storage::open_file" $?
"$WORK/app/${LINUX_BIN_NAME}" --self-check --data-dir "$DATA" > "$WORK/install_check.txt" 2>&1
assert_ok "v$OLD_VER self-check" $?
expect_contain "self-check reports initial version" "$WORK/install_check.txt" "version=$OLD_VER"
expect_contain "self-check reports db ok" "$WORK/install_check.txt" "state=ok"
python3 - "$DATA/zenkai.db" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
assert "watchlist" in tables, f"missing watchlist table after schema init: {sorted(tables)}"
db.execute("INSERT OR REPLACE INTO watchlist (media_id, media_type, title, list_status, progress, updated_at) VALUES (21, 'ANIME', 'ONE PIECE', 'WATCHING', 1120, 1762000000000)")
db.commit()
print("seeded watchlist rows:", db.execute("SELECT COUNT(*) FROM watchlist").fetchone()[0])
PY
data_intact() {
  local expect="$1"
  python3 - "$DATA/zenkai.db" "$expect" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
n, t = db.execute("SELECT COUNT(*), COALESCE(MAX(title),'') FROM watchlist").fetchone()
assert n == int(sys.argv[2]) and t == "ONE PIECE", (n, t)
PY
}
data_intact 1
assert_ok "application data intact after seed" $?

# ------------------------------------------------------------- tamper manifest ---
step "Tampered manifest rejected before extraction/installation"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/v$NEW_VER" 1 "$WORK/tampered.json"
sign "$WORK/signing.key" "$WORK/tampered.json" "$WORK/tampered.sig"
python3 -c "
import json
m = json.load(open('$WORK/tampered.json'))
m['version'] = '9.9.9'
open('$WORK/tampered.json','w').write(json.dumps(m))
"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/tampered.json" \
  --signature "$WORK/tampered.sig" --asset "$TAR_B" \
  --data-dir "$DATA" > "$WORK/tamper_out.txt" 2>&1
assert_ok "tampered manifest rejected" $? ne0
set -e
expect_contain "tamper error mentions signature verification" "$WORK/tamper_out.txt" "signature verification failed"
data_intact 1; assert_ok "data intact after tamper rejection" $?
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after tamper rejection" $?
test "$(cat "$WORK/app/renderer/.zenkai-e2e-rev")" = "$OLD_VER"
assert_ok "renderer untouched after tamper rejection" $?

# ------------------------------------------------------- tampered archive test ---
step "Tampered .tar.gz archive SHA-256 mismatch rejected pre-extraction"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/v$NEW_VER" 1 "$WORK/good_for_tamper.json"
sign "$WORK/signing.key" "$WORK/good_for_tamper.json" "$WORK/good_for_tamper.sig"
cp "$TAR_B" "$WORK/tampered_archive.tar.gz"
python3 -c "
p = '$WORK/tampered_archive.tar.gz'
b = bytearray(open(p, 'rb').read())
b[-12] ^= 0xff
open(p, 'wb').write(b)
"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/good_for_tamper.json" \
  --signature "$WORK/good_for_tamper.sig" --asset "$WORK/tampered_archive.tar.gz" \
  --data-dir "$DATA" > "$WORK/badsha_out.txt" 2>&1
assert_ok "tampered .tar.gz rejected pre-extraction" $? ne0
set -e
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after tampered archive" $?

# ------------------------------------------------- malicious traversal archive ---
step "Signed malicious .tar.gz containing ../traversal rejected without escaping"
mkdir -p "$WORK/bundles/evil"
python3 - "$WORK/bundles/evil/zenkai-desktop-evil-linux-x86_64.tar.gz" <<'PY'
import io, sys, tarfile
with tarfile.open(sys.argv[1], "w:gz") as tf:
    info = tarfile.TarInfo(name="../e2e_escape_marker.txt")
    payload = b"pwned"
    info.size = len(payload)
    info.mode = 0o644
    tf.addfile(info, io.BytesIO(payload))
PY
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/evil" 1 "$WORK/evil_trav.json"
sign "$WORK/signing.key" "$WORK/evil_trav.json" "$WORK/evil_trav.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/evil_trav.json" \
  --signature "$WORK/evil_trav.sig" --asset "$WORK/bundles/evil/zenkai-desktop-evil-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/evil_trav_out.txt" 2>&1
assert_ok "malicious traversal .tar.gz rejected" $? ne0
set -e
test ! -e "$WORK/e2e_escape_marker.txt" && test ! -e "$WORK/app/e2e_escape_marker.txt"
assert_ok "traversal archive wrote zero files outside staging" $?
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after malicious traversal rejection" $?

# ------------------------------------------------- negative layout/symlink tests ---
step "Signed negative archive tests: symlink escape, wrong root, missing exe, missing index.html, truncated"
mkdir -p "$WORK/bundles/sym"
python3 - "$WORK/bundles/sym/zenkai-desktop-sym-linux-x86_64.tar.gz" "$LINUX_PORTABLE_DIR" <<'PY'
import sys, tarfile
with tarfile.open(sys.argv[1], "w:gz") as tf:
    info = tarfile.TarInfo(name=f"{sys.argv[2]}/escape_link")
    info.type = tarfile.SYMTYPE
    info.linkname = "/etc/passwd"
    tf.addfile(info)
PY
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/sym" 1 "$WORK/evil_sym.json"
sign "$WORK/signing.key" "$WORK/evil_sym.json" "$WORK/evil_sym.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/evil_sym.json" \
  --signature "$WORK/evil_sym.sig" --asset "$WORK/bundles/sym/zenkai-desktop-sym-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/evil_sym_out.txt" 2>&1
assert_ok "symlink escape .tar.gz rejected" $? ne0
set -e

package_malformed_tar_gz "zenkai-desktop-linux-x64" "zenkai-desktop" "$WORK/zenkai-$NEW_VER" 1 \
  "$WORK/bundles/wrong_root" "zenkai-desktop-wrongroot-linux-x86_64.tar.gz"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/wrong_root" 1 "$WORK/wrong_root.json"
sign "$WORK/signing.key" "$WORK/wrong_root.json" "$WORK/wrong_root.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/wrong_root.json" \
  --signature "$WORK/wrong_root.sig" --asset "$WORK/bundles/wrong_root/zenkai-desktop-wrongroot-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/wrong_root_out.txt" 2>&1
assert_ok "legacy wrong archive root rejected" $? ne0
set -e

package_malformed_tar_gz "$LINUX_PORTABLE_DIR" "" "$WORK/zenkai-$NEW_VER" 1 \
  "$WORK/bundles/no_exe" "zenkai-desktop-noexe-linux-x86_64.tar.gz"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/no_exe" 1 "$WORK/no_exe.json"
sign "$WORK/signing.key" "$WORK/no_exe.json" "$WORK/no_exe.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/no_exe.json" \
  --signature "$WORK/no_exe.sig" --asset "$WORK/bundles/no_exe/zenkai-desktop-noexe-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/no_exe_out.txt" 2>&1
assert_ok "missing executable archive rejected" $? ne0
set -e

package_malformed_tar_gz "$LINUX_PORTABLE_DIR" "$LINUX_BIN_NAME" "$WORK/zenkai-$NEW_VER" 0 \
  "$WORK/bundles/no_idx" "zenkai-desktop-noidx-linux-x86_64.tar.gz"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/no_idx" 1 "$WORK/no_idx.json"
sign "$WORK/signing.key" "$WORK/no_idx.json" "$WORK/no_idx.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/no_idx.json" \
  --signature "$WORK/no_idx.sig" --asset "$WORK/bundles/no_idx/zenkai-desktop-noidx-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/no_idx_out.txt" 2>&1
assert_ok "missing renderer/index.html archive rejected" $? ne0
set -e

mkdir -p "$WORK/bundles/trunc"
head -c 512 "$TAR_B" > "$WORK/bundles/trunc/zenkai-desktop-trunc-linux-x86_64.tar.gz"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/trunc" 1 "$WORK/trunc.json"
sign "$WORK/signing.key" "$WORK/trunc.json" "$WORK/trunc.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/trunc.json" \
  --signature "$WORK/trunc.sig" --asset "$WORK/bundles/trunc/zenkai-desktop-trunc-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/trunc_out.txt" 2>&1
assert_ok "truncated/incomplete staging archive rejected" $? ne0
set -e

test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after negative archive suite" $?

# Legacy target refusal (must never overwrite Electron-named zenkai-desktop binary)
mkdir -p "$WORK/legacy_app"
cp "$WORK/zenkai-$OLD_VER" "$WORK/legacy_app/zenkai-desktop"
cp -r "$WEB_DIST" "$WORK/legacy_app/renderer"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/v$NEW_VER" 1 "$WORK/legacy_target.json"
sign "$WORK/signing.key" "$WORK/legacy_target.json" "$WORK/legacy_target.sig"
set +e
"$WORK/legacy_app/zenkai-desktop" --apply-update --manifest "$WORK/legacy_target.json" \
  --signature "$WORK/legacy_target.sig" --asset "$TAR_B" \
  --data-dir "$WORK/legacy_data" > "$WORK/legacy_target_out.txt" 2>&1
assert_ok "legacy zenkai-desktop target refused" $? ne0
set -e
expect_contain "legacy target error mentions refusal" "$WORK/legacy_target_out.txt" "legacy executable"
test "$(sha256sum "$WORK/legacy_app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_a"
assert_ok "legacy zenkai-desktop binary untouched" $?

# --------------------------------------------------------- downgrade test ----
step "Unauthorized downgrade rejected"
gen_manifest_from_dir "1.2.1" "v1.2.1" "$WORK/bundles/v$NEW_VER" 1 "$WORK/downgrade.json"
sign "$WORK/signing.key" "$WORK/downgrade.json" "$WORK/downgrade.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/downgrade.json" \
  --signature "$WORK/downgrade.sig" --asset "$TAR_B" \
  --data-dir "$DATA" > "$WORK/downgrade_out.txt" 2>&1
assert_ok "downgrade rejected" $? ne0
set -e
expect_contain "downgrade error mentions version policy" "$WORK/downgrade_out.txt" "downgrade or non-newer"

# ------------------------------------------------------- invalid signature ---
step "Invalid (garbage) signature rejected before extraction/installation"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/v$NEW_VER" 1 "$WORK/badsig.json"
printf 'not-a-valid-ed25519-signature' > "$WORK/badsig.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/badsig.json" \
  --signature "$WORK/badsig.sig" --asset "$TAR_B" \
  --data-dir "$DATA" > "$WORK/badsig_out.txt" 2>&1
assert_ok "invalid signature rejected" $? ne0
set -e
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after invalid-signature rejection" $?

# ------------------------------------------------- archive upgrade success ---
step "Successful signed REAL .tar.gz archive upgrade v$OLD_VER -> v$NEW_VER (untrusted local filename)"
gen_manifest_from_dir "$NEW_VER" "v$NEW_VER" "$WORK/bundles/v$NEW_VER" 1 "$WORK/upgrade.json"
sign "$WORK/signing.key" "$WORK/upgrade.json" "$WORK/upgrade.sig"
# Rename staged local file to an arbitrary `.untrusted` extension to ensure format
# is driven by signed manifest metadata rather than local filename.
cp "$TAR_B" "$WORK/staged_archive.untrusted"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/upgrade.json" \
  --signature "$WORK/upgrade.sig" --asset "$WORK/staged_archive.untrusted" \
  --data-dir "$DATA" > "$WORK/upgrade_out.txt" 2>&1
assert_ok "signed .tar.gz upgrade applied with passing health check" $?
set -e
cat "$WORK/upgrade_out.txt"
expect_contain "activation log verifies manifest first" "$WORK/upgrade_out.txt" "manifest verified"
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_b"
assert_ok "active binary is now build B" $?
test ! -e "$WORK/app/renderer/.zenkai-e2e-rev"
assert_ok "renderer directory replaced cleanly from real .tar.gz archive" $?
test -f "$WORK/app/renderer/index.html"
assert_ok "updated renderer/index.html present" $?

step "Restart survival of the updated archive installation"
"$WORK/app/${LINUX_BIN_NAME}" --self-check --data-dir "$DATA" > "$WORK/restart.txt" 2>&1
assert_ok "updated app starts and passes self-check" $?
expect_contain "restart reports upgraded version" "$WORK/restart.txt" "version=$NEW_VER"
data_intact 1; assert_ok "application data intact after upgrade + restart" $?

# ------------------------------------------------------------- replay test ---
step "Replayed manifest sequence rejected after successful update"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/upgrade.json" \
  --signature "$WORK/upgrade.sig" --asset "$TAR_B" \
  --data-dir "$DATA" > "$WORK/replay_out.txt" 2>&1
assert_ok "replayed sequence rejected" $? ne0
set -e
expect_contain "replay rejected by version policy" "$WORK/replay_out.txt" "downgrade or non-newer"

# ----------------------------------------------------- archive rollback test ---
step "Failed .tar.gz upgrade (unhealthy payload) rolls back binary AND renderer"
printf '%s\n' "$NEW_VER" > "$WORK/app/renderer/.zenkai-e2e-rev"
printf '#!/bin/sh\necho unhealthy >&2\nexit 134\n' > "$WORK/broken_bin.sh"
chmod 755 "$WORK/broken_bin.sh"
mkdir -p "$WORK/bundles/v$ROLLOUT_VER"
package_malformed_tar_gz "$LINUX_PORTABLE_DIR" "$LINUX_BIN_NAME" "$WORK/broken_bin.sh" 1 \
  "$WORK/bundles/v$ROLLOUT_VER" "${LINUX_BIN_NAME}-${ROLLOUT_VER}-linux-x86_64.tar.gz"
gen_manifest_from_dir "$ROLLOUT_VER" "v$ROLLOUT_VER" "$WORK/bundles/v$ROLLOUT_VER" 2 "$WORK/rollout.json"
sign "$WORK/signing.key" "$WORK/rollout.json" "$WORK/rollout.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/rollout.json" \
  --signature "$WORK/rollout.sig" \
  --asset "$WORK/bundles/v$ROLLOUT_VER/${LINUX_BIN_NAME}-${ROLLOUT_VER}-linux-x86_64.tar.gz" \
  --data-dir "$DATA" > "$WORK/rollout_out.txt" 2>&1
assert_ok "unhealthy .tar.gz update rolled back (nonzero exit)" $? ne0
set -e
expect_contain "rollback message present" "$WORK/rollout_out.txt" "health check failed"
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_b"
assert_ok "binary restored to build B after archive rollback" $?
test "$(cat "$WORK/app/renderer/.zenkai-e2e-rev")" = "$NEW_VER"
assert_ok "renderer restored to v$NEW_VER after archive rollback" $?
data_intact 1; assert_ok "application data intact after rollback" $?
"$WORK/app/${LINUX_BIN_NAME}" --self-check --data-dir "$DATA" > /dev/null 2>&1
assert_ok "restored installation still passes self-check" $?

# ------------------------------------------------------ concurrency test -----
step "Concurrent REAL .tar.gz update attempts serialized (no installation corruption)"
mkdir -p "$WORK/bundles/v$CONC_VER"
package_real_linux_tar_gz "$CONC_VER" "$WORK/bundles/v$CONC_VER"
cp "$ROOT/target/release/zenkai-ui" "$WORK/zenkai-$CONC_VER"
sha_c="$(sha256sum "$WORK/zenkai-$CONC_VER" | cut -d' ' -f1)"
TAR_C_NAME="${LINUX_BIN_NAME}-${CONC_VER}-linux-x86_64.tar.gz"
TAR_C="$WORK/bundles/v$CONC_VER/$TAR_C_NAME"
gen_manifest_from_dir "$CONC_VER" "v$CONC_VER" "$WORK/bundles/v$CONC_VER" 3 "$WORK/concurrent.json"
sign "$WORK/signing.key" "$WORK/concurrent.json" "$WORK/concurrent.sig"
set +e
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/concurrent.json" \
  --signature "$WORK/concurrent.sig" --asset "$TAR_C" \
  --data-dir "$DATA" > "$WORK/conc_out_1.txt" 2>&1 &
pid1=$!
"$WORK/app/${LINUX_BIN_NAME}" --apply-update --manifest "$WORK/concurrent.json" \
  --signature "$WORK/concurrent.sig" --asset "$TAR_C" \
  --data-dir "$DATA" > "$WORK/conc_out_2.txt" 2>&1 &
pid2=$!
wait $pid1; c1=$?
wait $pid2; c2=$?
set -e
wins=0; rejects=0
[ "$c1" -eq 0 ] && wins=$((wins+1)) || rejects=$((rejects+1))
[ "$c2" -eq 0 ] && wins=$((wins+1)) || rejects=$((rejects+1))
if [ "$wins" -ge 1 ] && [ "$((wins+rejects))" -eq 2 ]; then
  printf 'PASS: concurrent archive updates resolved without corruption (wins=%s rejects=%s)\n' "$wins" "$rejects"; PASS=$((PASS+1))
else
  printf 'FAIL: concurrent archive updates outcome wins=%s rejects=%s\n' "$wins" "$rejects"; FAIL=$((FAIL+1))
fi
if [ "$rejects" -ge 1 ]; then
  grep -qE "another update installation|Replayed or stale" "$WORK/conc_out_1.txt" "$WORK/conc_out_2.txt" \
    && { printf 'PASS: rejected attempt reports lock or anti-replay reason\n'; PASS=$((PASS+1)); } \
    || { printf 'FAIL: rejected attempt did not report a reason\n'; FAIL=$((FAIL+1)); }
fi
test "$(sha256sum "$WORK/app/${LINUX_BIN_NAME}" | cut -d' ' -f1)" = "$sha_c"
assert_ok "active binary is the concurrency-test version after attempts" $?
test ! -e "$WORK/app/renderer/.zenkai-e2e-rev"
assert_ok "renderer replaced cleanly from concurrency-test real archive" $?
test ! -e "$WORK/app/${LINUX_BIN_NAME}.update.lock"
assert_ok "install lock released after concurrent attempts" $?
test -z "$(find "$WORK/app" -maxdepth 1 -name '.zenkai-update-*' 2>/dev/null)"
assert_ok "no staging or backup dir debris after concurrent attempts" $?
data_intact 1; assert_ok "application data intact after concurrent attempts" $?
"$WORK/app/${LINUX_BIN_NAME}" --self-check --data-dir "$DATA" > "$WORK/conc_restart.txt" 2>&1
assert_ok "post-concurrency installation starts" $?
expect_contain "post-concurrency version is $CONC_VER" "$WORK/conc_restart.txt" "version=$CONC_VER"

printf '\n===== E2E summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
